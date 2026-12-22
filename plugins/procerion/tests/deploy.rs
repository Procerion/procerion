//! Build and deploy as Studio does it: the adapter process builds ST into a program package,
//! deploys it to an empty Procerion runtime over the control port, then deploys a changed
//! program over the running one. The runtime loads the last program again after a restart.
//!
//! Needs the tools, so it is skipped unless `PROCERION_COMPILER` (STruC++ 0.8.1) and
//! `PROCERION_VCVARS` or `PROCERION_CXX` are set, with `node` on PATH. The PFC200 test also
//! needs `PROCERION_ZIG`.
use plc_runtime_client::{
    BuildJob, ConnectOptions, IecValue, RpcClient, RunState, SymbolTable, Task,
};
use procerion_runtime::config::RuntimeConfig;
use procerion_runtime::control::{ControlServer, Controller, Credentials};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const CONFIG: &str = r#"{
  "programs_dir": "programs",
  "control": { "listen": "127.0.0.1:0", "plaintext_loopback": true }
}"#;

fn source(step: u32) -> String {
    format!(
        "PROGRAM Main\nVAR\n    Count : DINT;\n    Lamp AT %QX0.0 : BOOL;\nEND_VAR\nCount := Count + {step};\nLamp := TRUE;\nEND_PROGRAM\n"
    )
}

fn tools() -> bool {
    std::env::var_os("PROCERION_COMPILER").is_some()
        && (std::env::var_os("PROCERION_ZIG").is_some()
            || std::env::var_os("PROCERION_VCVARS").is_some()
            || std::env::var_os("PROCERION_CXX").is_some())
}

struct Runtime {
    controller: Arc<Controller>,
    server: ControlServer,
}

fn start_runtime(base: &Path) -> Runtime {
    let config = RuntimeConfig::load(&base.join("runtime.json")).unwrap();
    let (scanner, _) = config.scanner(base).unwrap();
    let controller =
        Arc::new(
            Controller::new(scanner, None, true)
                .with_store(config.store(base).unwrap())
                .with_retain(Some(procerion_runtime::retain::RetainStore::new(base.join("retain.json"), Duration::ZERO))),
        );
    let server = ControlServer::start(
        config.control.as_ref().unwrap(),
        base,
        controller.clone(),
        Credentials::new("lab", "secret").unwrap(),
    )
    .unwrap();
    Runtime { controller, server }
}

fn connect(runtime: &Runtime) -> RpcClient {
    let mut client =
        RpcClient::spawn(Path::new(env!("CARGO_BIN_EXE_procerion-runtime-adapter"))).unwrap();
    client
        .connect(ConnectOptions {
            endpoint: format!("tcp://127.0.0.1:{}", runtime.server.address().port()),
            username: "lab".into(),
            password: "secret".into(),
            ca_pem: None,
            allow_loopback_http: true,
        })
        .unwrap();
    client
}

fn build(client: &mut RpcClient, dir: &Path, name: &str, text: &str) -> plc_runtime_client::Build {
    build_for(client, dir, name, text, None)
}

fn build_for(
    client: &mut RpcClient,
    dir: &Path,
    name: &str,
    text: &str,
    target: Option<&str>,
) -> plc_runtime_client::Build {
    build_with(client, dir, name, text, target, Vec::new()).unwrap()
}

fn build_with(
    client: &mut RpcClient,
    dir: &Path,
    name: &str,
    text: &str,
    target: Option<&str>,
    files: Vec<plc_runtime_client::PackageFile>,
) -> Result<plc_runtime_client::Build, plc_runtime_client::RpcError> {
    let output = dir.join(name);
    std::fs::create_dir_all(&output).unwrap();
    let file = output.join("Main.st");
    std::fs::write(&file, text).unwrap();
    let job = BuildJob {
        toolchain: "procerion-strucpp".into(),
        source: file.to_string_lossy().into(),
        output: output.to_string_lossy().into(),
        cache: dir.join("cache").to_string_lossy().into(),
        task: Task {
            name: "MainTask".into(),
            instance: "MainInstance".into(),
            interval_ms: 10,
        },
        runtime_io: vec![],
        target: target.map(str::to_owned),
        files,
    };
    let mut stages = Vec::new();
    let build = client.build(&job, |stage| stages.push(stage.to_owned()))?;
    eprintln!("build stages: {stages:?}");
    Ok(build)
}

fn count(client: &mut RpcClient, table: &SymbolTable) -> i32 {
    let symbol = table
        .symbols
        .iter()
        .find(|s| s.path == "MAININSTANCE.COUNT")
        .unwrap()
        .clone();
    match client.read(&table.program, &[symbol]).unwrap()[0] {
        IecValue::Dint(n) => n,
        ref other => panic!("{other:?}"),
    }
}

#[test]
fn studio_builds_and_deploys_to_an_empty_runtime_and_replaces_the_program() {
    if !tools() {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    }
    // The adapter finds the build scripts here instead of next to its executable.
    let scripts = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
    // SAFETY: set before any adapter process starts; no other thread reads it.
    unsafe { std::env::set_var("PROCERION_SCRIPTS", scripts) };
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("runtime");
    std::fs::create_dir_all(&base).unwrap();
    std::fs::write(base.join("runtime.json"), CONFIG).unwrap();
    let runtime = start_runtime(&base);
    let mut client = connect(&runtime);
    assert_eq!(client.status().unwrap().state, RunState::Empty);
    assert!(client.capabilities().deploy);
    assert_eq!(client.plugin().roles, ["runtime", "compiler"]);

    // A compile error comes back with its log.
    let failed = build(
        &mut client,
        dir.path(),
        "broken",
        "PROGRAM Main\nCount := ;\nEND_PROGRAM\n",
    );
    assert!(failed.result.is_err());
    assert!(!failed.log.is_empty());

    let first = build(&mut client, dir.path(), "first", &source(1));
    let first = first
        .result
        .unwrap_or_else(|e| panic!("{e}\n{}", first.log));
    assert!(first.artifact.path.ends_with("program.prcpkg"));
    let table: SymbolTable =
        serde_json::from_slice(&std::fs::read(&first.symbol_table).unwrap()).unwrap();
    assert_eq!(table.program, first.artifact.program);
    let mut stages = Vec::new();
    let snapshot = client
        .deploy(&first.artifact, |stage| stages.push(stage.to_owned()))
        .unwrap();
    eprintln!("deploy stages: {stages:?}");
    assert_eq!(snapshot.state, RunState::Running);
    let deadline = Instant::now() + Duration::from_secs(5);
    while count(&mut client, &table) < 5 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    }

    // The changed program replaces the running one.
    let second = build(&mut client, dir.path(), "second", &source(100));
    let second = second.result.unwrap();
    assert_ne!(second.artifact.program, first.artifact.program);
    let table2: SymbolTable =
        serde_json::from_slice(&std::fs::read(&second.symbol_table).unwrap()).unwrap();
    client.deploy(&second.artifact, |_| {}).unwrap();
    assert!(
        client.read(&table.program, &table.symbols[..1]).is_err(),
        "old program"
    );
    std::thread::sleep(Duration::from_millis(100));
    let n = count(&mut client, &table2);
    assert!(n >= 100 && n % 100 == 0, "{n}");

    // A changed package is refused before anything is sent.
    let mut tampered = second.artifact.clone();
    tampered.sha256 = "0".repeat(64);
    assert!(client.deploy(&tampered, |_| {}).is_err());

    // Compare with the PLC (runtime v0.88.0, API v1.48): a program without a copy says so; one
    // whose package carries the project copy gives it back whole, in pieces.
    assert!(client.capabilities().project_copy);
    let without = client.project_copy(|_, _| {}).unwrap();
    assert_eq!(without.program, second.artifact.program);
    assert!(without.bytes.is_none());
    let copy: Vec<u8> = (0..1_500_000u32).map(|i| (i * 7 % 251) as u8).collect();
    let copy_path = dir.path().join("copy.gz");
    std::fs::write(&copy_path, &copy).unwrap();
    let with_copy = build_with(
        &mut client,
        dir.path(),
        "with-copy",
        &source(100),
        None,
        vec![plc_runtime_client::PackageFile {
            name: plc_runtime_client::project_copy::FILE.into(),
            path: copy_path.to_string_lossy().into(),
        }],
    )
    .unwrap()
    .result
    .unwrap();
    client.deploy(&with_copy.artifact, |_| {}).unwrap();
    let mut pieces = 0;
    let fetched = client.project_copy(|_, _| pieces += 1).unwrap();
    assert_eq!(fetched.program, with_copy.artifact.program);
    assert_eq!(fetched.bytes.as_deref(), Some(&copy[..]));
    assert_eq!(pieces, 3, "1.5 MB in pieces of 512 KiB");
    client.deploy(&second.artifact, |_| {}).unwrap();

    // After a restart the runtime loads the last deployed program.
    drop(client);
    let Runtime { controller, server } = runtime;
    drop(server);
    drop(Arc::try_unwrap(controller).ok().unwrap().into_scanner());
    let runtime = start_runtime(&base);
    assert_eq!(runtime.controller.identity(), second.artifact.program);
    assert_eq!(runtime.controller.run_state(), RunState::Running);
    let mut client = connect(&runtime);
    std::thread::sleep(Duration::from_millis(50));
    assert!(count(&mut client, &table2) >= 100);
    let programs = std::fs::read_dir(base.join("programs"))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with("program-"))
        .count();
    assert_eq!(programs, 1, "older programs are cleaned up");

    // RETAIN reset (runtime v0.59.0, API v1.30): refused while the program runs; stopped, the
    // installed program is loaded again with its initial values and the saved ones are deleted.
    assert!(client.capabilities().retain_reset);
    assert!(client.call(plc_runtime_client::RETAIN_RESET_METHOD, serde_json::json!({})).is_err());
    client.stop().unwrap();
    let reset: plc_runtime_client::RetainReset = serde_json::from_value(
        client.call(plc_runtime_client::RETAIN_RESET_METHOD, serde_json::json!({})).unwrap(),
    )
    .unwrap();
    assert_eq!(reset.retained, 0, "the test program has no RETAIN variables");
    assert_eq!(count(&mut client, &table2), 0, "every variable has its initial value");
    assert!(!base.join("retain.json").exists());
    assert_eq!(client.status().unwrap().state, RunState::Stopped);
    // Again: the earlier copy is replaced by a new one.
    client.call(plc_runtime_client::RETAIN_RESET_METHOD, serde_json::json!({})).unwrap();
    client.start().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(count(&mut client, &table2) >= 100);
}

/// Studio builds for the connected runtime's platform (plugin API v1.7): a WAGO PFC200 program
/// is cross-built with Zig on this PC, and a runtime on another platform refuses it.
#[test]
fn a_program_is_cross_built_for_pfc200_and_refused_by_another_platform() {
    if !tools() || std::env::var_os("PROCERION_ZIG").is_none() {
        eprintln!(
            "skipped: set PROCERION_COMPILER, PROCERION_VCVARS or PROCERION_CXX, and PROCERION_ZIG"
        );
        return;
    }
    let scripts = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
    // SAFETY: set before any adapter process starts; no other thread reads it.
    unsafe { std::env::set_var("PROCERION_SCRIPTS", scripts) };
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("runtime");
    std::fs::create_dir_all(&base).unwrap();
    std::fs::write(base.join("runtime.json"), CONFIG).unwrap();
    let runtime = start_runtime(&base);
    let mut client = connect(&runtime);
    let here = procerion_runtime::bundle::current_target();
    assert_eq!(
        client.status().unwrap().target.as_deref(),
        Some(here.as_str())
    );

    let built = build_for(
        &mut client,
        dir.path(),
        "pfc",
        &source(1),
        Some("linux-arm"),
    );
    let log = std::fs::read_to_string(&built.log).unwrap_or_default();
    let built = built.result.unwrap_or_else(|e| panic!("{e}\n{log}"));
    let header = procerion_runtime::bundle::header(Path::new(&built.artifact.path)).unwrap();
    assert_eq!(header.target, "linux-arm");
    assert_eq!(header.library, "libprogram.so");
    let library = std::fs::read(dir.path().join("pfc/generated/libprogram.so")).unwrap();
    // ELF, 32-bit, little endian, ARM (e_machine 40).
    assert_eq!(&library[..6], b"ELF");
    assert_eq!(u16::from_le_bytes([library[18], library[19]]), 40);

    let refused = client.deploy(&built.artifact, |_| {}).unwrap_err();
    assert!(refused.to_string().contains("linux-arm"), "{refused}");
    assert_eq!(client.status().unwrap().state, RunState::Empty);
    drop(client);
    drop(runtime);
}

const BUS_LAYOUT: &str = r#"{"format":1,"groups":[
  {"name":"Tank","owner":"script.tank","period_ms":100,"stale_ms":300,
   "signals":[{"name":"Level","type":"REAL"}]}]}"#;
const BUS_BINDINGS: &str =
    r#"{"bindings":[{"group":"Tank","signal":"Level","variable":"MainInstance.Level"}]}"#;

fn level_source() -> &'static str {
    "PROGRAM Main\nVAR\n    Level : REAL;\n    Count : DINT;\nEND_VAR\nCount := Count + 1;\nEND_PROGRAM\n"
}

fn package_file(dir: &Path, name: &str, text: &str) -> plc_runtime_client::PackageFile {
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    plc_runtime_client::PackageFile {
        name: name.into(),
        path: path.to_string_lossy().into(),
    }
}

/// The program package carries the signal bus setup (plugin API v1.8, runtime v0.4.0): the
/// runtime makes the regions, binds the program to them, refuses a KNX setup it cannot run,
/// and closes the bus again for a program without one.
#[test]
fn a_deploy_brings_its_own_signal_bus() {
    if !tools() {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    }
    let scripts = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
    // SAFETY: set before any adapter process starts; no other thread reads it.
    unsafe { std::env::set_var("PROCERION_SCRIPTS", scripts) };
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("runtime");
    std::fs::create_dir_all(&base).unwrap();
    std::fs::write(base.join("runtime.json"), CONFIG).unwrap();
    let config = RuntimeConfig::load(&base.join("runtime.json")).unwrap();
    let start = config.start(&base).unwrap();
    let root = config.bus_root(&base);
    let controller = Arc::new(
        Controller::new(start.scanner, None, true)
            .with_store(config.store(&base).unwrap())
            .with_bus_setup(
                procerion_runtime::control::BusSetup {
                    services: procerion_runtime::services::Services::new(Some(
                        dir.path().join("no-gateway"),
                    )),
                    root: root.clone(),
                },
                false,
            ),
    );
    let server = ControlServer::start(
        config.control.as_ref().unwrap(),
        &base,
        controller.clone(),
        Credentials::new("lab", "secret").unwrap(),
    )
    .unwrap();
    let runtime = Runtime { controller, server };
    let mut client = connect(&runtime);
    assert!(client
        .plugin()
        .capabilities
        .compile
        .package_files
        .contains(&"bus.json".to_string()));

    let files_dir = dir.path().join("files");
    std::fs::create_dir_all(&files_dir).unwrap();
    let files = vec![
        package_file(&files_dir, "bus.json", BUS_LAYOUT),
        package_file(&files_dir, "bus-bindings.json", BUS_BINDINGS),
    ];
    let first = build_with(
        &mut client,
        dir.path(),
        "first",
        level_source(),
        None,
        files.clone(),
    )
    .unwrap()
    .result
    .unwrap();
    client.deploy(&first.artifact, |_| {}).unwrap();
    let table: SymbolTable =
        serde_json::from_slice(&std::fs::read(&first.symbol_table).unwrap()).unwrap();

    // The regions exist; a script publishes the level and the program sees it.
    let layout = procerion_bus::Layout::parse(BUS_LAYOUT).unwrap();
    let regions = std::fs::read_dir(&root)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("layout-")
        })
        .unwrap();
    let mut tank = procerion_bus::Writer::open(&regions, &layout, "Tank", "script.tank").unwrap();
    tank.publish(procerion_bus::Published::Good, |p| {
        p.set("Level", procerion_bus::Value::Real(4.5))
    })
    .unwrap();
    let symbol = table
        .symbols
        .iter()
        .find(|s| s.path == "MAININSTANCE.LEVEL")
        .unwrap()
        .clone();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match client
            .read(&table.program, std::slice::from_ref(&symbol))
            .unwrap()[0]
        {
            IecValue::Real(4.5) => break,
            ref other => assert!(Instant::now() < deadline, "{other:?}"),
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    // A KNX setup without the gateway program is refused before anything changes.
    let mut knx = files.clone();
    knx.push(package_file(
        &files_dir,
        "knx-gateway.json",
        r#"{"bus":{"dir":"x","layout":"y"},"knx":{"tunnel":"10.0.0.5"}}"#,
    ));
    let with_knx = build_with(&mut client, dir.path(), "knx", level_source(), None, knx)
        .unwrap()
        .result
        .unwrap();
    let error = client.deploy(&with_knx.artifact, |_| {}).unwrap_err();
    assert!(error.message.contains("KNX gateway"), "{error}");
    assert_eq!(runtime.controller.identity(), first.artifact.program);

    // A file the plugin does not know is refused by the host before the build.
    let unknown = vec![package_file(&files_dir, "other.json", "{}")];
    assert!(build_with(
        &mut client,
        dir.path(),
        "other",
        level_source(),
        None,
        unknown
    )
    .unwrap_err()
    .message
    .contains("other.json"));

    // A program without a bus setup closes the package bus.
    let plain = build(&mut client, dir.path(), "plain", &source(1))
        .result
        .unwrap();
    client.deploy(&plain.artifact, |_| {}).unwrap();
    assert_eq!(runtime.controller.identity(), plain.artifact.program);
    assert_eq!(client.status().unwrap().state, RunState::Running);
}

/// The tests that use the lab coupler run one at a time: two masters on one coupler fight.
static LAB_COUPLER: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// One holding register from a Modbus TCP coupler (FC03), for checking outputs.
fn read_register(address: &str, register: u16) -> u16 {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let [high, low] = register.to_be_bytes();
    stream
        .write_all(&[0, 1, 0, 0, 0, 6, 1, 3, high, low, 0, 1])
        .unwrap();
    let mut reply = [0u8; 11];
    stream.read_exact(&mut reply).unwrap();
    assert_eq!(reply[7], 3, "exception {}", reply[8]);
    u16::from_be_bytes([reply[9], reply[10]])
}

/// A program whose coupler variables live in a GVL in the coupler's part of the image
/// (`%IB1000`/`%QB1000`), deployed with io.json (runtime v0.6.0). With PROCERION_LAB_COUPLER
/// (the lab 750-362 with a 750-508 in slot 3 and a 750-466 in slot 8) the output and the
/// analog input go through the real coupler.
#[test]
fn a_deploy_brings_its_couplers() {
    if !tools() {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    }
    let scripts = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
    // SAFETY: set before any adapter process starts; no other thread reads it.
    unsafe { std::env::set_var("PROCERION_SCRIPTS", scripts) };
    let _lab = LAB_COUPLER.lock().unwrap_or_else(|e| e.into_inner());
    let lab = std::env::var("PROCERION_LAB_COUPLER").ok();
    let coupler = lab.clone().unwrap_or_else(|| "127.0.0.1:9".into());
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("runtime");
    std::fs::create_dir_all(&base).unwrap();
    std::fs::write(base.join("runtime.json"), CONFIG).unwrap();
    let runtime = start_runtime(&base);
    let mut client = connect(&runtime);
    assert!(client
        .plugin()
        .capabilities
        .compile
        .package_files
        .contains(&"io.json".to_string()));
    let files_dir = dir.path().join("files");
    std::fs::create_dir_all(&files_dir).unwrap();
    let io = format!(
        r#"{{"format":1,"remote":[{{"kind":"modbus","address":"{coupler}","unit":1,"watchdog_ms":500,"input_offset":1000,"output_offset":1000}}]}}"#
    );
    let program = "VAR_GLOBAL\n    R1_S3_DO1 AT %QX1024.0 : BOOL;\n    R1_S8_AI1 AT %IW500 : INT;\nEND_VAR\nPROGRAM Main\nVAR\n    Count : DINT;\n    Level : INT;\nEND_VAR\nCount := Count + 1;\nR1_S3_DO1 := TRUE;\nLevel := R1_S8_AI1;\nEND_PROGRAM\n";
    let built = build_with(
        &mut client,
        dir.path(),
        "couplers",
        program,
        None,
        vec![package_file(&files_dir, "io.json", &io)],
    )
    .unwrap()
    .result
    .unwrap();
    client.deploy(&built.artifact, |_| {}).unwrap();
    let sources = runtime.controller.remote_sources();
    assert_eq!(sources.len(), 1);
    assert_eq!(
        (sources[0].input_offset, sources[0].output_offset),
        (1000, 1000)
    );
    let table: SymbolTable =
        serde_json::from_slice(&std::fs::read(&built.symbol_table).unwrap()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while count(&mut client, &table) < 10 {
        assert!(Instant::now() < deadline, "the program does not run");
        std::thread::sleep(Duration::from_millis(20));
    }
    if let Some(address) = lab {
        // Slot 3 DO1 is bit 0 of output word 12 (after the 753-1646's 12 words), read back at
        // 0x0200 + 12.
        let deadline = Instant::now() + Duration::from_secs(5);
        while read_register(&address, 0x020C) & 1 == 0 {
            assert!(
                Instant::now() < deadline,
                "the coupler output did not switch on"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        let level = table
            .symbols
            .iter()
            .find(|s| s.path == "MAININSTANCE.LEVEL")
            .unwrap()
            .clone();
        let value = client.read(&table.program, &[level]).unwrap()[0].clone();
        eprintln!("750-466 slot 8 AI1 through %IW500: {value:?}");
        assert_ne!(value, IecValue::Int(0));
    }
    // The runtime closes the coupler when it goes: outputs off.
    drop(client);
    drop(runtime);
    if let Ok(address) = std::env::var("PROCERION_LAB_COUPLER") {
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(read_register(&address, 0x020C) & 1, 0, "outputs stay on");
    }
}

/// On the lab PFC200 (runtime v0.6.0 with K-bus): a program cross-built with io.json drives
/// the 750-362 beside the K-bus. Needs the tools and PROCERION_ZIG, PROCERION_LAB_RUNTIME
/// (tls://IP:7400), PROCERION_LAB_RUNTIME_CA, PROCERION_LAB_RUNTIME_PASSWORD and
/// PROCERION_LAB_COUPLER. Ends with a program without couplers, so the coupler is let go.
#[test]
fn the_lab_pfc_runs_its_kbus_and_a_coupler() {
    let (Ok(endpoint), Ok(ca), Ok(password), Ok(coupler)) = (
        std::env::var("PROCERION_LAB_RUNTIME"),
        std::env::var("PROCERION_LAB_RUNTIME_CA"),
        std::env::var("PROCERION_LAB_RUNTIME_PASSWORD"),
        std::env::var("PROCERION_LAB_COUPLER"),
    ) else {
        eprintln!("skipped: set PROCERION_LAB_RUNTIME, _CA, _PASSWORD and PROCERION_LAB_COUPLER");
        return;
    };
    if !tools() || std::env::var_os("PROCERION_ZIG").is_none() {
        eprintln!("skipped: needs the tools and PROCERION_ZIG");
        return;
    }
    let _lab = LAB_COUPLER.lock().unwrap_or_else(|e| e.into_inner());
    let scripts = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
    // SAFETY: set before any adapter process starts; no other thread reads it.
    unsafe { std::env::set_var("PROCERION_SCRIPTS", scripts) };
    let dir = tempfile::tempdir().unwrap();
    let mut client =
        RpcClient::spawn(Path::new(env!("CARGO_BIN_EXE_procerion-runtime-adapter"))).unwrap();
    let snapshot = client
        .connect(ConnectOptions {
            endpoint,
            username: "lab".into(),
            password,
            ca_pem: Some(std::fs::read_to_string(ca).unwrap()),
            allow_loopback_http: false,
        })
        .unwrap();
    assert_eq!(snapshot.target.as_deref(), Some("linux-arm"));
    assert!(snapshot.io.is_some_and(|bus| bus.modules.len() == 29));
    let files_dir = dir.path().join("files");
    std::fs::create_dir_all(&files_dir).unwrap();
    let io = format!(
        r#"{{"format":1,"remote":[{{"kind":"modbus","address":"{coupler}","unit":1,"watchdog_ms":500,"input_offset":1000,"output_offset":1000}}]}}"#
    );
    // %IW0 is the 750-459 on the K-bus; R1_* are on the 750-362.
    let program = "VAR_GLOBAL\n    K_S7_AI1 AT %IW0 : INT;\n    R1_S3_DO1 AT %QX1024.0 : BOOL;\n    R1_S8_AI1 AT %IW500 : INT;\nEND_VAR\nPROGRAM Main\nVAR\n    Count : DINT;\n    Kbus : INT;\n    Remote : INT;\nEND_VAR\nCount := Count + 1;\nR1_S3_DO1 := TRUE;\nKbus := K_S7_AI1;\nRemote := R1_S8_AI1;\nEND_PROGRAM\n";
    let built = build_with(
        &mut client,
        dir.path(),
        "pfc-couplers",
        program,
        Some("linux-arm"),
        vec![package_file(&files_dir, "io.json", &io)],
    )
    .unwrap();
    let log = std::fs::read_to_string(&built.log).unwrap_or_default();
    let built = built.result.unwrap_or_else(|e| panic!("{e}\n{log}"));
    client.deploy(&built.artifact, |_| {}).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while read_register(&coupler, 0x020C) & 1 == 0 {
        assert!(
            Instant::now() < deadline,
            "the PFC did not switch the coupler output on"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    let table: SymbolTable =
        serde_json::from_slice(&std::fs::read(&built.symbol_table).unwrap()).unwrap();
    let symbols: Vec<_> = table
        .symbols
        .iter()
        .filter(|s| ["MAININSTANCE.KBUS", "MAININSTANCE.REMOTE"].contains(&s.path.as_str()))
        .cloned()
        .collect();
    let values = client.read(&table.program, &symbols).unwrap();
    eprintln!("K-bus 750-459 %IW0 and 750-362 750-466 %IW500: {values:?}");
    assert!(values.iter().any(|v| *v != IecValue::Int(0)));

    // The status has the coupler's module list beside the K-bus (runtime v0.7.0, API v1.11).
    let status = client.status().unwrap();
    assert!(status.io.is_some_and(|bus| bus.kind == "kbus"));
    let host = coupler
        .rsplit_once(':')
        .map_or(coupler.as_str(), |(h, _)| h);
    let remote = status
        .remote_io
        .iter()
        .find(|bus| bus.address.as_deref().is_some_and(|a| a.starts_with(host)))
        .unwrap_or_else(|| panic!("no module list for {coupler}: {:?}", status.remote_io));
    let labels: Vec<&str> = remote.modules.iter().map(|m| m.label.as_str()).collect();
    eprintln!(
        "750-362 through the runtime: {labels:?}, {:?}",
        remote.sizes
    );
    assert_eq!(remote.kind, "modbus");
    assert_eq!(
        labels,
        [
            "2DI", "2DI", "2DI/2DO", "2DI/2DO", "2DI/2DO", "2DI/2DO", "4DO", "750-466", "750-466",
            "753-1646"
        ]
    );
    assert!(remote.sizes.is_some());

    // A program without couplers: the runtime lets the coupler go, its outputs go off.
    let plain = build_with(
        &mut client,
        dir.path(),
        "pfc-plain",
        // No outputs: on the lab node %QX0.0 is a control byte of the 750-643 in slot 13.
        "PROGRAM Main\nVAR\n    Count : DINT;\nEND_VAR\nCount := Count + 1;\nEND_PROGRAM\n",
        Some("linux-arm"),
        vec![package_file(
            &files_dir,
            "io.json",
            r#"{"format":1,"remote":[]}"#,
        )],
    )
    .unwrap()
    .result
    .unwrap();
    client.deploy(&plain.artifact, |_| {}).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        read_register(&coupler, 0x020C) & 1,
        0,
        "the coupler output stayed on"
    );
}

/// A free TCP port on this computer.
fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// The smallest WebSocket client for the test: the handshake, masked text frames out, text
/// frames in.
/// A TLS connection to 127.0.0.1 checked against the PEM CA `ca`.
fn tls_stream(port: u16, ca: &str) -> rustls::StreamOwned<rustls::ClientConnection, std::net::TcpStream> {
    use rustls::pki_types::pem::PemObject;
    let mut roots = rustls::RootCertStore::empty();
    for der in rustls::pki_types::CertificateDer::pem_slice_iter(ca.as_bytes()) {
        roots.add(der.unwrap()).unwrap();
    }
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from("127.0.0.1").unwrap();
    let connection = rustls::ClientConnection::new(Arc::new(config), name).unwrap();
    let tcp = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    rustls::StreamOwned::new(connection, tcp)
}

struct WebSocket(rustls::StreamOwned<rustls::ClientConnection, std::net::TcpStream>);

impl WebSocket {
    /// A wss connection (runtime v0.72.0: the gateway on the PLC serves with the control
    /// port's certificate).
    fn connect(port: u16, path: &str, ca: &str) -> Self {
        use std::io::{Read, Write};
        let mut stream = tls_stream(port, ca);
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
        )
        .unwrap();
        // The answer's head, byte by byte so nothing after it is taken.
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            let mut byte = [0u8];
            stream.read_exact(&mut byte).unwrap();
            head.push(byte[0]);
        }
        let head = String::from_utf8_lossy(&head);
        assert!(head.starts_with("HTTP/1.1 101"), "{head}");
        Self(stream)
    }

    fn send(&mut self, text: &str) {
        use std::io::Write;
        let payload = text.as_bytes();
        let mask = [0x12u8, 0x34, 0x56, 0x78];
        let mut frame = vec![0x81u8];
        match payload.len() {
            n if n < 126 => frame.push(0x80 | n as u8),
            n => {
                frame.push(0x80 | 126);
                frame.extend_from_slice(&(n as u16).to_be_bytes());
            }
        }
        frame.extend_from_slice(&mask);
        frame.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
        self.0.write_all(&frame).unwrap();
    }

    fn receive(&mut self) -> serde_json::Value {
        use std::io::Read;
        loop {
            let mut head = [0u8; 2];
            self.0.read_exact(&mut head).unwrap();
            let length = match head[1] & 0x7f {
                126 => {
                    let mut n = [0u8; 2];
                    self.0.read_exact(&mut n).unwrap();
                    u16::from_be_bytes(n) as usize
                }
                127 => {
                    let mut n = [0u8; 8];
                    self.0.read_exact(&mut n).unwrap();
                    u64::from_be_bytes(n) as usize
                }
                n => n as usize,
            };
            let mut payload = vec![0u8; length];
            self.0.read_exact(&mut payload).unwrap();
            if head[0] & 0x0f == 1 {
                return serde_json::from_slice(&payload).unwrap();
            }
        }
    }

    /// Messages until one of type `kind` that `done` accepts.
    fn until(&mut self, kind: &str, mut done: impl FnMut(&serde_json::Value) -> bool) -> serde_json::Value {
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut seen = Vec::new();
        while Instant::now() < deadline {
            let message = self.receive();
            assert_ne!(message["type"], "error", "{message}");
            if message["type"] == kind && done(&message) {
                return message;
            }
            seen.push(message);
        }
        panic!("no {kind} message; saw {seen:?}");
    }
}

/// The program package carries an HMI setup (runtime v0.17.0): the runtime writes the
/// gateway's symbol table, starts procerion-hmi-gateway, which logs in with this run's service
/// secret; a browser gets the page over HTTPS with the control port's certificate, and with the panels' access token reads values
/// and writes an operator input. Needs PROCERION_HMI_GATEWAY (the gateway built from
/// crates/studio) besides the tools.
#[test]
fn a_deploy_with_an_hmi_setup_runs_the_hmi_gateway() {
    let Some(gateway) = std::env::var_os("PROCERION_HMI_GATEWAY").filter(|_| tools()) else {
        eprintln!("skipped: set PROCERION_HMI_GATEWAY and PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    assert!(Path::new(&gateway).is_file());
    let scripts = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
    // SAFETY: set before any adapter process starts or the runtime reads them; no other
    // thread reads them.
    unsafe {
        std::env::set_var("PROCERION_SCRIPTS", scripts);
        std::env::set_var("PROCERION_RUNTIME_ADAPTER", env!("CARGO_BIN_EXE_procerion-runtime-adapter"));
    }
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("runtime");
    std::fs::create_dir_all(base.join("tls")).unwrap();
    procerion_runtime::certificate::issue(&base.join("tls"), &["127.0.0.1".into()]).unwrap();
    let control_port = free_port();
    let hmi_port = free_port();
    std::fs::write(
        base.join("runtime.json"),
        format!(
            r#"{{"programs_dir": "programs", "control": {{"listen": "127.0.0.1:{control_port}", "tls": {{"certificate": "tls/server.pem", "key": "tls/server.key"}}}}}}"#
        ),
    )
    .unwrap();
    let config = RuntimeConfig::load(&base.join("runtime.json")).unwrap();
    let (scanner, _) = config.scanner(&base).unwrap();
    // SAFETY: as above.
    unsafe { std::env::set_var("PROCERION_HMI_GATEWAY", &gateway) };
    let certificates = Arc::new(
        procerion_runtime::certificate::Store::open(
            &base,
            Some((Path::new("tls/server.pem"), Path::new("tls/server.key"))),
        )
        .unwrap(),
    );
    let ca = std::fs::read_to_string(base.join("tls/ca.pem")).unwrap();
    let host = Arc::new(
        procerion_runtime::hmi::Host::new(&format!("127.0.0.1:{control_port}"), Some(&certificates), &base).unwrap(),
    );
    let services = procerion_runtime::services::Services::new(None);
    let controller = Arc::new(
        Controller::new(scanner, None, true)
            .with_store(config.store(&base).unwrap())
            .with_certificates(Some(certificates.clone()))
            .with_hmi(procerion_runtime::control::HmiSetup { host: host.clone(), services: services.clone() }),
    );
    let _server = ControlServer::start(
        config.control.as_ref().unwrap(),
        &base,
        controller.clone(),
        Credentials::new("lab", "secret").unwrap().with_service(host.secret()),
    )
    .unwrap();
    let mut client = RpcClient::spawn(Path::new(env!("CARGO_BIN_EXE_procerion-runtime-adapter"))).unwrap();
    client
        .connect(ConnectOptions {
            endpoint: format!("tls://127.0.0.1:{control_port}"),
            username: "lab".into(),
            password: "secret".into(),
            ca_pem: Some(std::fs::read_to_string(base.join("tls/ca.pem")).unwrap()),
            allow_loopback_http: false,
        })
        .unwrap();
    let design = r#"{"target":"web","canvas":"standard","widgets":[{"x":20,"y":20,"width":380,"height":300,"preset":{"kind":"parameters","title":"Test","binding":"","button_margin":2,"rows":[{"label":"Count","binding":"MAININSTANCE.COUNT"},{"label":"Setpoint","binding":"MAININSTANCE.SETPOINT","kind":"number","input":{"min":"0","max":"100"}}]}}]}"#;
    let setup = format!(
        r#"{{"gateway":{{"host":"127.0.0.1","port":{hmi_port},"writes":true,"interval_ms":100}},"hmis":[{{"id":"visu","name":"Test","design":{design}}}]}}"#
    );
    let files = vec![package_file(dir.path(), "hmi.json", &setup)];
    let source = "PROGRAM Main\nVAR\n    Count : DINT;\n    Setpoint : DINT;\nEND_VAR\nCount := Count + 1;\nEND_PROGRAM\n";
    let built = build_with(&mut client, dir.path(), "hmi", source, None, files).unwrap();
    let build = built.result.unwrap_or_else(|e| panic!("{e}
{}", built.log));
    client.deploy(&build.artifact, |_| {}).unwrap();
    let table: SymbolTable = serde_json::from_slice(&std::fs::read(&build.symbol_table).unwrap()).unwrap();
    // The gateway serves the page.
    let deadline = Instant::now() + Duration::from_secs(30);
    let page = loop {
        use std::io::{Read, Write};
        if std::net::TcpStream::connect(("127.0.0.1", hmi_port)).is_ok() {
            let mut stream = tls_stream(hmi_port, &ca);
            let _ = write!(stream, "GET /visu HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
            let mut response = String::new();
            if stream.read_to_string(&mut response).is_ok() && response.starts_with("HTTP/1.1 200") {
                break response;
            }
        }
        assert!(Instant::now() < deadline, "the HMI gateway did not answer: {:?}", services.hmi_status());
        std::thread::sleep(Duration::from_millis(200));
    };
    assert!(page.contains(r#""hmi":"visu""#) && page.contains(r#""token":true"#));
    // Without the token, no values; with it, values from the runtime through the service login.
    let mut refused = WebSocket::connect(hmi_port, "/visu", &ca);
    refused.send(r#"{"type":"hello","protocol":1,"client":"test","hmi":"visu"}"#);
    let answer = refused.receive();
    assert_eq!(answer["type"], "error", "{answer}");
    let token = host.token(false).unwrap();
    let mut panel = WebSocket::connect(hmi_port, "/visu", &ca);
    panel.send(&format!(r#"{{"type":"hello","protocol":1,"client":"test","token":"{token}","hmi":"visu"}}"#));
    let welcome = panel.until("welcome", |_| true);
    assert_eq!(welcome["writes"], true, "{welcome}");
    // Values travel as the HMI shows them: a number or its text.
    let counted = |message: &serde_json::Value| {
        let value = &message["values"]["MAININSTANCE.COUNT"];
        value.as_f64().or_else(|| value.as_str().and_then(|text| text.parse().ok())).is_some_and(|n: f64| n > 0.)
    };
    panel.until("values", counted);
    // An operator input goes through the gateway into the program.
    panel.send(r#"{"type":"command","id":7,"path":"MAININSTANCE.SETPOINT","action":"input","value":"42"}"#);
    let result = panel.until("command_result", |_| true);
    assert_eq!(result["ok"], true, "{result}");
    let setpoint = table.symbols.iter().find(|s| s.path == "MAININSTANCE.SETPOINT").unwrap().clone();
    assert_eq!(client.read(&table.program, &[setpoint]).unwrap()[0], IecValue::Dint(42));
    // The status names the gateway; the service login may not deploy or stop.
    let status = client.status().unwrap();
    assert!(status.services.iter().any(|s| s.name == "hmi-gateway"), "{:?}", status.services);
    services.stop();
}
