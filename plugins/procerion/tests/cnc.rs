//! The CNC engine on the PLC, as Studio uses it (step 2 of the CNC plan): the adapter installs
//! the extension `org.procerion.cnc`, a program package with `services.json` starts the engine
//! beside the runtime, and a panel of the test's own stages a job on the engine's job port. The
//! program gives Enable, Feed hold and the override, and sees the engine's state and position.
//!
//! Needs the tools as `deploy.rs` (`PROCERION_COMPILER` and `PROCERION_ZIG`, `PROCERION_VCVARS`
//! or `PROCERION_CXX`) and the built engine in `PROCERION_CNC_ENGINE`
//! (scripts/build-cnc-tools.ps1 -NoArm), else it is skipped.
use plc_runtime_client::{
    BuildJob, ConnectOptions, IecValue, RpcClient, Symbol, SymbolTable, Task, WriteMode,
    WriteTarget,
};
use procerion_runtime::config::RuntimeConfig;
use procerion_runtime::control::{ControlServer, Controller, Credentials};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn tools() -> bool {
    std::env::var_os("PROCERION_COMPILER").is_some()
        && (std::env::var_os("PROCERION_ZIG").is_some()
            || std::env::var_os("PROCERION_VCVARS").is_some()
            || std::env::var_os("PROCERION_CXX").is_some())
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// A move of a CNC job, in the order the engine's job format has its fields.
#[derive(Serialize)]
struct Move {
    to: [f64; 3],
    seconds: f64,
    line: usize,
}

/// A job as the CNC tool makes it, with its revision.
fn job(title: &str, source: &str, moves: Vec<Move>) -> Value {
    let limits = [[0., 200.]; 3];
    let revision = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&(1_u32, title, source, limits, &moves)).unwrap())
    );
    json!({"schema_version": 1, "title": title, "source": source, "revision": revision,
        "limits_mm": limits, "moves": moves})
}

/// The panel's side of the job port.
struct Panel {
    stream: TcpStream,
    input: std::io::BufReader<TcpStream>,
    next: u64,
}

impl Panel {
    /// Connects, trying again while the engine starts.
    fn connect(port: u16) -> Panel {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            match TcpStream::connect(("127.0.0.1", port)) {
                Ok(stream) => {
                    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                    let input = std::io::BufReader::new(stream.try_clone().unwrap());
                    let mut panel = Panel { stream, input, next: 0 };
                    let answer = panel
                        .call("plugin.initialize", json!({"api": {"major": plc_runtime_client::API_MAJOR, "minor": 0}}))
                        .unwrap();
                    assert_eq!(answer["engine"], "0.3.0");
                    return panel;
                }
                Err(e) => {
                    assert!(Instant::now() < deadline, "the CNC engine's job port: {e}");
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        }
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.next += 1;
        let request = json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params});
        plc_runtime_client::write_frame(&mut self.stream, &request).unwrap();
        let reply = plc_runtime_client::read_frame(&mut self.input).unwrap().unwrap();
        assert_eq!(reply["id"], self.next);
        match reply.get("error") {
            Some(error) => Err(error["message"].as_str().unwrap_or_default().to_owned()),
            None => Ok(reply["result"].clone()),
        }
    }
}

#[test]
fn the_engine_runs_a_job_with_the_programs_permission_through_the_runtime() {
    let Some(engine) = std::env::var_os("PROCERION_CNC_ENGINE").filter(|_| tools()) else {
        eprintln!("skipped: set PROCERION_CNC_ENGINE and PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let engine = PathBuf::from(engine);
    assert!(engine.is_file());
    let scripts = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
    // SAFETY: set before any adapter process starts or the runtime reads them; no other thread
    // reads them.
    unsafe {
        std::env::set_var("PROCERION_SCRIPTS", scripts);
        std::env::set_var(
            "PROCERION_RUNTIME_ADAPTER",
            env!("CARGO_BIN_EXE_procerion-runtime-adapter"),
        );
    }
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("runtime");
    std::fs::create_dir_all(base.join("tls")).unwrap();
    procerion_runtime::certificate::issue(&base.join("tls"), &["127.0.0.1".into()]).unwrap();
    let control_port = free_port();
    let listen = format!("127.0.0.1:{control_port}");
    std::fs::write(
        base.join("runtime.json"),
        format!(
            r#"{{"programs_dir": "programs", "control": {{"listen": "{listen}", "tls": {{"certificate": "tls/server.pem", "key": "tls/server.key"}}}}}}"#
        ),
    )
    .unwrap();
    let config = RuntimeConfig::load(&base.join("runtime.json")).unwrap();
    let (scanner, _) = config.scanner(&base).unwrap();
    let certificates = Arc::new(
        procerion_runtime::certificate::Store::open(
            &base,
            Some((Path::new("tls/server.pem"), Path::new("tls/server.key"))),
        )
        .unwrap(),
    );
    let host = Arc::new(
        procerion_runtime::extensions::Host::new(&listen, Some(&certificates), &base).unwrap(),
    );
    let store = Arc::new(procerion_runtime::extensions::Store::new(
        base.join("extensions"),
    ));
    let services = procerion_runtime::services::Services::new(None);
    let controller = Arc::new(
        Controller::new(scanner, None, true)
            .with_store(config.store(&base).unwrap())
            .with_certificates(Some(certificates.clone()))
            .with_secrets_dir(&base)
            .with_extensions(procerion_runtime::control::ExtensionHost {
                host: host.clone(),
                store,
                services: services.clone(),
            }),
    );
    let _server = ControlServer::start(
        config.control.as_ref().unwrap(),
        &base,
        controller.clone(),
        Credentials::new("lab", "secret")
            .unwrap()
            .with_extensions(host.clone()),
    )
    .unwrap();
    let mut client =
        RpcClient::spawn(Path::new(env!("CARGO_BIN_EXE_procerion-runtime-adapter"))).unwrap();
    client
        .connect(ConnectOptions {
            endpoint: format!("tls://{listen}"),
            username: "lab".into(),
            password: "secret".into(),
            ca_pem: Some(std::fs::read_to_string(base.join("tls/ca.pem")).unwrap()),
            allow_loopback_http: false,
        })
        .unwrap();
    // The adapter installs the extension as Studio does before an upload.
    let id = "org.procerion.cnc";
    let program = engine.file_name().unwrap().to_string_lossy().into_owned();
    let package = plc_runtime_client::extensions::write_package(
        id,
        "0.3.0",
        &format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
        "CNC",
        &program,
        &[(program.clone(), std::fs::read(&engine).unwrap(), true)],
    )
    .unwrap();
    let file = dir.path().join("cnc.prcext");
    std::fs::write(&file, package).unwrap();
    client
        .call(
            plc_runtime_client::extensions::INSTALL_METHOD,
            json!({ "file": file }),
        )
        .unwrap();
    // A program that uses it, with the setup the CNC tool builds.
    let job_port = free_port();
    let path = |name: &str| format!("MAININSTANCE.CNC{}", name.to_ascii_uppercase());
    let point = |name: &str, kind: &str| json!({"path": path(name), "type": kind});
    let setup = json!({"format": 1, "services": [{
        "id": id, "version": "0.3.0",
        "config": {"format": 1, "listen": format!("127.0.0.1:{job_port}"), "cycle_ms": 4, "interval_ms": 20,
            "signals": {
                "enable": point("Enable", "BOOL"),
                "feed_hold": point("FeedHold", "BOOL"),
                "override_percent": point("Override", "INT"),
                "state": point("State", "INT"),
                "line": point("Line", "DINT"),
                "running": point("Running", "BOOL"),
                "position_x": point("X", "LREAL"),
                "reason": point("Reason", "STRING")}},
        "reads": [path("Enable"), path("FeedHold"), path("Override")],
        "writes": [path("State"), path("Line"), path("Running"), path("X"), path("Reason")]}]});
    let services_json = dir.path().join("services.json");
    std::fs::write(&services_json, setup.to_string()).unwrap();
    let output = dir.path().join("build");
    std::fs::create_dir_all(&output).unwrap();
    let source = output.join("Main.st");
    std::fs::write(
        &source,
        "PROGRAM Main\nVAR\n    CncEnable : BOOL := TRUE;\n    CncFeedHold : BOOL;\n    CncOverride : INT := 100;\n    CncState : INT;\n    CncLine : DINT;\n    CncRunning : BOOL;\n    CncX : LREAL;\n    CncReason : STRING;\nEND_VAR\nEND_PROGRAM\n",
    )
    .unwrap();
    let build_job = BuildJob {
        toolchain: "procerion-strucpp".into(),
        source: source.to_string_lossy().into(),
        output: output.to_string_lossy().into(),
        cache: dir.path().join("cache").to_string_lossy().into(),
        task: Task {
            name: "MainTask".into(),
            instance: "MainInstance".into(),
            interval_ms: 10,
        },
        runtime_io: vec![],
        target: None,
        files: vec![plc_runtime_client::PackageFile {
            name: "services.json".into(),
            path: services_json.to_string_lossy().into(),
        }],
    };
    let built = client.build(&build_job, |_| {}).unwrap();
    let build = built
        .result
        .unwrap_or_else(|e| panic!("{e}\n{}", built.log));
    client.deploy(&build.artifact, |_| {}).unwrap();
    let table: SymbolTable =
        serde_json::from_slice(&std::fs::read(&build.symbol_table).unwrap()).unwrap();
    let symbol = |name: &str| -> Symbol {
        table
            .symbols
            .iter()
            .find(|s| s.path == path(name))
            .unwrap_or_else(|| panic!("{} is not in {:?}", path(name), table.symbols))
            .clone()
    };
    let read = |client: &mut RpcClient, name: &str| client.read(&table.program, &[symbol(name)]).unwrap()[0].clone();
    let eventually = |client: &mut RpcClient, name: &str, value: IecValue| {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let now = read(client, name);
            if now == value {
                return;
            }
            assert!(Instant::now() < deadline, "{name} is {now:?}, not {value:?}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let write = |client: &mut RpcClient, name: &str, value: IecValue| {
        client
            .write(
                &table.program,
                WriteMode::Write,
                vec![WriteTarget::with_value(symbol(name), value).unwrap()],
            )
            .unwrap();
    };

    // A short job runs to its end, and the program sees where the machine stands.
    let mut panel = Panel::connect(job_port);
    let short = job("Short", "G1 X10 F600\nG1 X20", vec![
        Move { to: [10., 0., 0.], seconds: 0.2, line: 1 },
        Move { to: [20., 0., 0.], seconds: 0.2, line: 2 },
    ]);
    let revision = json!({"revision": short["revision"]});
    let staged = panel.call("cnc.stage", short.clone()).unwrap();
    assert_eq!(staged["state"], "Staged");
    eventually(&mut client, "State", IecValue::Int(1));
    panel.call("cnc.start", revision.clone()).unwrap();
    eventually(&mut client, "State", IecValue::Int(5));
    eventually(&mut client, "X", IecValue::Lreal(20.));

    // Feed hold from the program stops a long job along the path; released, it goes on.
    let long = job("Long", "G1 X120 F600", vec![Move { to: [120., 0., 0.], seconds: 6., line: 1 }]);
    panel.call("cnc.stage", long.clone()).unwrap();
    let revision = json!({"revision": long["revision"]});
    panel.call("cnc.start", revision.clone()).unwrap();
    eventually(&mut client, "Running", IecValue::Bool(true));
    write(&mut client, "FeedHold", IecValue::Bool(true));
    eventually(&mut client, "State", IecValue::Int(4));
    eventually(&mut client, "Reason", IecValue::String("Feed hold from the PLC.".into()));
    let IecValue::Lreal(stopped) = read(&mut client, "X") else { panic!() };
    assert!(stopped > 20. && stopped < 120., "{stopped}");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(read(&mut client, "X"), IecValue::Lreal(stopped));
    write(&mut client, "FeedHold", IecValue::Bool(false));
    eventually(&mut client, "State", IecValue::Int(5));
    eventually(&mut client, "X", IecValue::Lreal(120.));

    // The pendant's wheel: a jog moves the axis with no job running, and the program sees it.
    let jogged = panel.call("cnc.jog", json!({"axis": 0, "distance_mm": -0.5})).unwrap();
    assert_eq!(jogged["jogging"], true);
    eventually(&mut client, "X", IecValue::Lreal(119.5));

    // Without Enable from the program the engine does not start.
    write(&mut client, "Enable", IecValue::Bool(false));
    std::thread::sleep(Duration::from_millis(300));
    panel.call("cnc.stage", short.clone()).unwrap();
    let refused = panel.call("cnc.start", json!({"revision": short["revision"]})).unwrap_err();
    assert_eq!(refused, "Enable from the PLC is off.");
    let refused = panel.call("cnc.jog", json!({"axis": 1, "distance_mm": 1.})).unwrap_err();
    assert_eq!(refused, "Enable from the PLC is off.");

    let status = client.status().unwrap();
    assert!(
        status.services.iter().any(|s| s.name == format!("extension:{id}")),
        "{:?}",
        status.services
    );
    drop(panel);
    services.stop();
}
