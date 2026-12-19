//! The OCPP extension on the PLC, as Studio uses it (runtime v0.79.0): the adapter installs it,
//! the chargers' password is saved as a secret of the PLC, a program package with
//! `services.json` starts the central system, and a charger of the test's own connects over
//! WebSocket: the program sees its status and transaction, and the program's limit, start and
//! stop reach the charger.
//!
//! Needs the tools as `deploy.rs` (`PROCERION_COMPILER` and `PROCERION_ZIG`, `PROCERION_VCVARS`
//! or `PROCERION_CXX`) and the built service in `PROCERION_OCPP`
//! (scripts/build-ocpp-extension.ps1 -NoArm), else it is skipped.
use plc_runtime_client::{
    BuildJob, ConnectOptions, IecValue, RpcClient, Symbol, SymbolTable, Task, WriteMode,
    WriteTarget,
};
use procerion_runtime::config::RuntimeConfig;
use procerion_runtime::control::{ControlServer, Controller, Credentials};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tungstenite::client::IntoClientRequest;
use tungstenite::WebSocket;

const PASSWORD: &str = "lader-passord-1";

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

fn basic(user: &str, password: &str) -> String {
    const CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = format!("{user}:{password}").into_bytes();
    let mut out = String::from("Basic ");
    for chunk in bytes.chunks(3) {
        let bits = chunk
            .iter()
            .enumerate()
            .fold(0u32, |b, (i, c)| b | (u32::from(*c) << (16 - 8 * i)));
        for i in 0..4 {
            out.push(if i <= chunk.len() {
                char::from(CHARS[(bits >> (18 - 6 * i) & 63) as usize])
            } else {
                '='
            });
        }
    }
    out
}

/// A charger as the test plays it: answers the central system's calls with Accepted.
struct Charger {
    socket: WebSocket<TcpStream>,
    next: u32,
    received: VecDeque<(String, Value)>,
}

impl Charger {
    /// Connects, trying again while the service starts.
    fn connect(port: u16, id: &str) -> Charger {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let attempt = TcpStream::connect(("127.0.0.1", port))
                .map_err(|e| e.to_string())
                .and_then(|stream| {
                    let mut request = format!("ws://127.0.0.1:{port}/ocpp/{id}")
                        .into_client_request()
                        .unwrap();
                    let headers = request.headers_mut();
                    headers.insert("Sec-WebSocket-Protocol", "ocpp1.6".parse().unwrap());
                    headers.insert("Authorization", basic(id, PASSWORD).parse().unwrap());
                    tungstenite::client::client(request, stream).map_err(|e| e.to_string())
                });
            match attempt {
                Ok((socket, _)) => {
                    socket
                        .get_ref()
                        .set_read_timeout(Some(Duration::from_millis(50)))
                        .unwrap();
                    return Charger {
                        socket,
                        next: 0,
                        received: VecDeque::new(),
                    };
                }
                Err(e) => {
                    assert!(Instant::now() < deadline, "the central system: {e}");
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        }
    }

    fn read(&mut self) -> Option<Value> {
        match self.socket.read() {
            Ok(tungstenite::Message::Text(text)) => {
                let message: Value = serde_json::from_str(text.as_str()).unwrap();
                if message[0] == 2 {
                    let reply = json!([3, message[1], {"status": "Accepted"}]);
                    self.socket
                        .send(tungstenite::Message::text(reply.to_string()))
                        .unwrap();
                    self.received
                        .push_back((message[2].as_str().unwrap().to_owned(), message[3].clone()));
                }
                Some(message)
            }
            Ok(_) => None,
            Err(tungstenite::Error::Io(e))
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                None
            }
            Err(e) => panic!("{e}"),
        }
    }

    fn call(&mut self, action: &str, payload: Value) -> Value {
        self.next += 1;
        let id = format!("t{}", self.next);
        self.socket
            .send(tungstenite::Message::text(
                json!([2, id, action, payload]).to_string(),
            ))
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            assert!(Instant::now() < deadline, "no answer to {action}");
            if let Some(message) = self.read() {
                if message[0] == 3 && message[1] == id.as_str() {
                    return message[2].clone();
                }
            }
        }
    }

    fn expect(&mut self, action: &str) -> Value {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            while let Some((name, payload)) = self.received.pop_front() {
                if name == action {
                    return payload;
                }
            }
            assert!(Instant::now() < deadline, "no {action}");
            self.read();
        }
    }
}

fn limit(profile: &Value) -> f64 {
    profile["csChargingProfiles"]["chargingSchedule"]["chargingSchedulePeriod"][0]["limit"]
        .as_f64()
        .unwrap()
}

#[test]
fn a_charger_meets_the_programs_central_system_through_the_runtime() {
    let Some(service) = std::env::var_os("PROCERION_OCPP").filter(|_| tools()) else {
        eprintln!("skipped: set PROCERION_OCPP and PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let service = PathBuf::from(service);
    assert!(service.is_file());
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
    // The chargers' password is a secret of the PLC, as Studio saves it.
    client
        .call(
            plc_runtime_client::datasources::SECRET_SET_METHOD,
            json!({"name": "OCPP_PASSWORD", "value": PASSWORD}),
        )
        .unwrap();
    // The adapter installs the extension as Studio does before an upload.
    let id = "org.procerion.ocpp";
    let program = service.file_name().unwrap().to_string_lossy().into_owned();
    let package = plc_runtime_client::extensions::write_package(
        id,
        "0.2.0",
        &format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
        "OCPP central system",
        &program,
        &[(program.clone(), std::fs::read(&service).unwrap(), true)],
    )
    .unwrap();
    let file = dir.path().join("ocpp.prcext");
    std::fs::write(&file, package).unwrap();
    client
        .call(
            plc_runtime_client::extensions::INSTALL_METHOD,
            json!({ "file": file }),
        )
        .unwrap();
    // A program that uses it, with the setup the setup tool builds.
    let ocpp_port = free_port();
    let path = |name: &str| format!("MAININSTANCE.EV1_{}", name.to_ascii_uppercase());
    let point = |name: &str, kind: &str| json!({"path": path(name), "type": kind});
    let setup = json!({"format": 1, "services": [{
        "id": id, "version": "0.2.0", "secrets": ["OCPP_PASSWORD"],
        "config": {"format": 1, "host": "127.0.0.1", "port": ocpp_port,
            "password_secret": "OCPP_PASSWORD", "interval_ms": 100,
            "charge_points": [{"id": "EVC04-1", "name": "Garage", "connector": 1, "points": {
                "limit": point("LimitA", "REAL"),
                "start": point("Start", "BOOL"),
                "online": point("Online", "BOOL"),
                "status": point("Status", "INT"),
                "transaction": point("Transaction", "DINT"),
                "power": point("PowerKW", "REAL")}}]},
        "reads": [path("LimitA"), path("Start")],
        "writes": [path("Online"), path("Status"), path("Transaction"), path("PowerKW")]}]});
    let services_json = dir.path().join("services.json");
    std::fs::write(&services_json, setup.to_string()).unwrap();
    let output = dir.path().join("build");
    std::fs::create_dir_all(&output).unwrap();
    let source = output.join("Main.st");
    std::fs::write(
        &source,
        "PROGRAM Main\nVAR\n    Ev1_LimitA : REAL := 16.0;\n    Ev1_Start : BOOL;\n    Ev1_Online : BOOL;\n    Ev1_Status : INT;\n    Ev1_Transaction : DINT;\n    Ev1_PowerKW : REAL;\nEND_VAR\nEND_PROGRAM\n",
    )
    .unwrap();
    let job = BuildJob {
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
    let built = client.build(&job, |_| {}).unwrap();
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
    let mut eventually = |name: &str, value: IecValue| {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let now = client.read(&table.program, &[symbol(name)]).unwrap()[0].clone();
            if now == value {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "{name} is {now:?}, not {value:?}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    };

    let mut charger = Charger::connect(ocpp_port, "EVC04-1");
    let boot = charger.call(
        "BootNotification",
        json!({"chargePointVendor": "Vestel", "chargePointModel": "EVC04"}),
    );
    assert_eq!(boot["status"], "Accepted");
    assert_eq!(limit(&charger.expect("SetChargingProfile")), 16.0);
    eventually("Online", IecValue::Bool(true));
    charger.call(
        "StatusNotification",
        json!({"connectorId": 1, "errorCode": "NoError", "status": "Preparing"}),
    );
    eventually("Status", IecValue::Int(1));

    let write = |client: &mut RpcClient, name: &str, value: IecValue| {
        client
            .write(
                &table.program,
                WriteMode::Write,
                vec![WriteTarget::with_value(symbol(name), value).unwrap()],
            )
            .unwrap();
    };
    write(&mut client, "Start", IecValue::Bool(true));
    let start = charger.expect("RemoteStartTransaction");
    assert_eq!(start["idTag"], "PROCERION");
    let started = charger.call(
        "StartTransaction",
        json!({"connectorId": 1, "idTag": "PROCERION", "meterStart": 0, "timestamp": "2026-12-14T10:00:00Z"}),
    );
    let transaction = started["transactionId"].as_i64().unwrap() as i32;
    charger.call(
        "StatusNotification",
        json!({"connectorId": 1, "errorCode": "NoError", "status": "Charging"}),
    );
    charger.call(
        "MeterValues",
        json!({"connectorId": 1, "meterValue": [{"timestamp": "2026-12-14T10:00:10Z", "sampledValue": [
            {"value": "7.3", "measurand": "Power.Active.Import", "unit": "kW"}]}]}),
    );
    let mut eventually = |name: &str, value: IecValue| {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let now = client.read(&table.program, &[symbol(name)]).unwrap()[0].clone();
            if now == value {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "{name} is {now:?}, not {value:?}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    eventually("Transaction", IecValue::Dint(transaction));
    eventually("Status", IecValue::Int(2));
    eventually("PowerKW", IecValue::Real(7.3));

    write(&mut client, "LimitA", IecValue::Real(10.0));
    assert_eq!(limit(&charger.expect("SetChargingProfile")), 10.0);
    let status = client.status().unwrap();
    assert!(
        status
            .services
            .iter()
            .any(|s| s.name == format!("extension:{id}")),
        "{:?}",
        status.services
    );
    // What the central system wrote is in its log on the PLC (runtime v0.84.0).
    assert!(status.capabilities.service_logs);
    let log: plc_runtime_client::ServiceLog = serde_json::from_value(
        client
            .call(
                plc_runtime_client::SERVICE_LOG_METHOD,
                json!({ "name": format!("extension:{id}") }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(
        log.lines.iter().any(|line| line.text.contains("EVC04-1 connected from")),
        "{:?}",
        log.lines
    );
    drop(charger);
    services.stop();
}
