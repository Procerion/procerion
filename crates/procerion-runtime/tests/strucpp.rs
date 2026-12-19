//! ST → STruC++ → C++ compiler → shared library → Procerion runtime, with simulated I/O and
//! the signal bus.
//!
//! Needs the tools, so it is skipped unless these are set (absolute paths):
//! - `PROCERION_COMPILER`: the STruC++ package (0.8.1 from Studio 0.999.176; 0.7.0 still builds)
//! - `PROCERION_VCVARS` (Windows, vcvars64.bat) or `PROCERION_CXX` (g++)
//! - `node` on PATH
use plc_runtime_client::{write_frame, FrameDecoder};
use procerion_bus::{create_all, Layout, Published, Value, Writer};
use procerion_runtime::config::RuntimeConfig;
use procerion_runtime::control::{ControlConfig, ControlServer, Controller, Credentials};
use procerion_runtime::scan::Running;
use procerion_runtime::toolchain::{Cxx, TaskSettings, Toolchain};
use std::io::Read;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// A bare client for the control port.
struct Port {
    stream: TcpStream,
    decoder: FrameDecoder,
    id: u64,
}

impl Port {
    fn open(address: std::net::SocketAddr) -> Self {
        let stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        Self {
            stream,
            decoder: FrameDecoder::default(),
            id: 0,
        }
    }

    fn call(&mut self, method: &str, params: serde_json::Value) -> serde_json::Value {
        self.id += 1;
        let request =
            serde_json::json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params});
        write_frame(&mut self.stream, &request).unwrap();
        loop {
            if let Some(reply) = self.decoder.frame().unwrap() {
                assert_eq!(reply["id"], self.id);
                assert!(reply.get("error").is_none(), "{method}: {reply}");
                return reply["result"].clone();
            }
            let mut buffer = [0; 4096];
            let n = self.stream.read(&mut buffer).unwrap();
            assert!(n > 0, "closed");
            self.decoder.push(&buffer[..n]);
        }
    }
}

const SOURCE: &str = "PROGRAM Main
VAR
    Start AT %IX0.0 : BOOL;
    Lamp AT %QX0.0 : BOOL;
    Count AT %QW2 : INT;
    Level : REAL;
    Doubled : REAL;
END_VAR
Lamp := Start;
IF Start THEN
    Count := Count + 1;
END_IF;
Doubled := Level * 2.0;
END_PROGRAM
";

const LAYOUT: &str = r#"{"format":1,"groups":[
  {"name":"Tank","owner":"script.tank","period_ms":100,"stale_ms":300,
   "signals":[{"name":"Level","type":"REAL"}]},
  {"name":"Plant","owner":"runtime","period_ms":1000,"stale_ms":3000,
   "signals":[{"name":"Doubled","type":"REAL"}]}]}"#;

const CONFIG: &str = r#"{
  "program": { "library": "PROGRAM_LIBRARY", "debug_map": "generated/debug-map.json" },
  "cycle_ms": 10,
  "io": { "kind": "simulated" },
  "bus": {
    "dir": "bus",
    "layout": "bus.json",
    "bindings": [
      { "group": "Tank", "signal": "Level", "variable": "MainInstance.Level" },
      { "group": "Plant", "signal": "Doubled", "variable": "MainInstance.Doubled" }
    ]
  }
}"#;

fn toolchain() -> Option<Toolchain> {
    let strucpp = PathBuf::from(std::env::var_os("PROCERION_COMPILER")?);
    let cxx = Cxx::from_environment()?;
    Some(Toolchain {
        node: "node".into(),
        strucpp,
        scripts: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts"),
        cxx,
    })
}

#[test]
fn an_st_program_runs_in_the_procerion_runtime() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("Main.st");
    std::fs::write(&source, SOURCE).unwrap();
    let task = TaskSettings {
        interval_ms: 10,
        ..Default::default()
    };
    let built = toolchain.build(&source, dir.path(), &task).unwrap();
    let library = built
        .library
        .strip_prefix(dir.path())
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/");
    std::fs::write(
        dir.path().join("runtime.json"),
        CONFIG.replace("PROGRAM_LIBRARY", &library),
    )
    .unwrap();
    std::fs::write(dir.path().join("bus.json"), LAYOUT).unwrap();
    let layout = Layout::parse(LAYOUT).unwrap();
    create_all(&dir.path().join("bus"), &layout).unwrap();
    let mut tank = Writer::open(&dir.path().join("bus"), &layout, "Tank", "script.tank").unwrap();
    tank.publish(Published::Good, |p| p.set("Level", Value::Real(21.5)))
        .unwrap();

    let config = RuntimeConfig::load(&dir.path().join("runtime.json")).unwrap();
    let (mut scanner, io) = config.scanner(dir.path()).unwrap();
    let io = io.unwrap();
    {
        let program = scanner.program();
        assert_eq!(program.tasks()[0].name, "MAINTASK");
        assert_eq!(program.tasks()[0].interval_ns, 10_000_000);
        let mut addresses: Vec<_> = program.located().iter().map(|l| l.address()).collect();
        addresses.sort();
        assert_eq!(addresses, ["%IX0.0", "%QW2", "%QX0.0"]);
        assert!(program.variable("MAININSTANCE.DOUBLED").is_some());
    }
    for _ in 0..3 {
        scanner.scan();
    }
    assert!(!io.output_bit(0, 0));
    io.set_input_bit(0, 0, true);
    for _ in 0..5 {
        scanner.scan();
    }
    assert!(io.output_bit(0, 0), "%QX0.0 follows %IX0.0");
    assert_eq!(
        io.output_bytes(4, 2),
        5i16.to_le_bytes(),
        "%QW2 (bytes 4–5) counts"
    );
    let doubled = {
        let program = scanner.program();
        program.read(program.variable("MAININSTANCE.DOUBLED").unwrap())
    };
    assert_eq!(doubled, 43.0f32.to_le_bytes(), "Level came from the bus");
    let mut plant = procerion_bus::Reader::open(&dir.path().join("bus"), &layout, "Plant").unwrap();
    assert_eq!(
        plant
            .read()
            .unwrap()
            .values(plant.layout())
            .get("Doubled")
            .unwrap(),
        Value::Real(43.0),
        "Doubled was published on the bus"
    );

    // The same program on the scan thread.
    io.set_input_bit(0, 0, false);
    let running = Running::start(scanner, None);
    std::thread::sleep(Duration::from_millis(200));
    let status = running.status();
    let scanner = running.stop();
    assert!(status.scans >= 5, "{status:?}");
    assert_eq!(status.bus_errors, 0);
    assert!(!io.output_bit(0, 0));
    eprintln!("native program: {status:?}");

    // Read through the control port with the addresses from STruC++'s debug map, as Studio's
    // symbol table has them.
    let identity = scanner.program().identity().to_owned();
    let symbols: Vec<_> = [
        "MAININSTANCE.COUNT",
        "MAININSTANCE.DOUBLED",
        "MAININSTANCE.LAMP",
    ]
    .iter()
    .map(|path| {
        let v = scanner.program().variable(path).unwrap();
        serde_json::json!({"path": v.path, "type": v.kind,
                               "address": {"array": v.array, "element": v.element}})
    })
    .collect();
    io.set_input_bit(0, 0, true);
    let controller = Arc::new(Controller::new(scanner, None, true));
    let control = ControlConfig {
        listen: "127.0.0.1:0".into(),
        tls: None,
        plaintext_loopback: true,
        system_users: Vec::new(),
    };
    let server = ControlServer::start(
        &control,
        dir.path(),
        controller.clone(),
        Credentials::new("lab", "secret").unwrap(),
    )
    .unwrap();
    let mut port = Port::open(server.address());
    let login = port.call(
        "procerion.login",
        serde_json::json!({"username":"lab","password":"secret"}),
    );
    assert_eq!(login["state"], "RUNNING", "{login}");
    std::thread::sleep(Duration::from_millis(100));
    let read = port.call(
        "runtime.read",
        serde_json::json!({"program": identity, "symbols": symbols}),
    );
    let values = read["values"].as_array().unwrap();
    assert!(values[0]["value"].as_i64().unwrap() > 3, "{read}");
    assert_eq!(values[1]["value"], 43.0);
    assert_eq!(values[2]["value"], true);
    assert_eq!(
        port.call("runtime.stop", serde_json::json!({}))["state"],
        "STOPPED"
    );
    assert!(!io.output_bit(0, 0), "outputs off when stopped");
    drop(port);
    drop(server);
    drop(Arc::try_unwrap(controller).ok().unwrap().into_scanner());

    // The procerion-runtime binary with the same configuration.
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_procerion-runtime"))
        .arg("--config")
        .arg(dir.path().join("runtime.json"))
        .args(["--scans", "20"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(report["scans"].as_u64().unwrap() >= 20, "{report}");
    assert_eq!(report["cycle_ns"], 10_000_000);
    assert_eq!(report["tasks"][0]["interval_ns"], 10_000_000, "{report}");
    assert_eq!(report["tasks"][0]["every"], 1, "{report}");
    assert_eq!(report["bus_errors"], 0);

    // The binary with the control port; the user and password come from its environment.
    let config = std::fs::read_to_string(dir.path().join("runtime.json")).unwrap();
    let config = config.trim_end().strip_suffix('}').unwrap().to_owned()
        + r#", "control": { "listen": "127.0.0.1:0", "plaintext_loopback": true } }"#;
    std::fs::write(dir.path().join("control.json"), config).unwrap();
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_procerion-runtime"))
        .arg("--config")
        .arg(dir.path().join("control.json"))
        .env("PROCERION_RUNTIME_USER", "lab")
        .env("PROCERION_RUNTIME_PASSWORD", "from-the-environment")
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stderr = std::io::BufReader::new(child.stderr.take().unwrap());
    let mut line = String::new();
    let address = loop {
        line.clear();
        assert!(
            std::io::BufRead::read_line(&mut stderr, &mut line).unwrap() > 0,
            "no control port"
        );
        if let Some(rest) = line.split("control port on ").nth(1) {
            break rest.split(' ').next().unwrap().parse().unwrap();
        }
    };
    let mut port = Port::open(address);
    let login = port.call(
        "procerion.login",
        serde_json::json!({"username":"lab","password":"from-the-environment"}),
    );
    assert_eq!(login["state"], "RUNNING");
    let scan = port.call("procerion.scanStatus", serde_json::json!({}));
    assert_eq!(scan["scan"]["cycle_ns"], 10_000_000, "{scan}");
    child.kill().unwrap();
    let _ = child.wait();
}
