//! An extension's service on the PLC, as Studio uses it (runtime v0.79.0): the adapter installs
//! the Home Assistant extension, a program package with `services.json` starts its service, the
//! service logs in to the runtime with its own login, announces the program to Home Assistant
//! through an MQTT broker, and writes what Home Assistant sets.
//!
//! Needs the tools as `deploy.rs` (`PROCERION_COMPILER` and `PROCERION_ZIG`, `PROCERION_VCVARS`
//! or `PROCERION_CXX`) and the built service in `PROCERION_HOMEASSISTANT`
//! (scripts/build-homeassistant-extension.ps1 -NoArm), else it is skipped.
use plc_runtime_client::mqtt::{self, Framer, Packet};
use plc_runtime_client::{BuildJob, ConnectOptions, IecValue, RpcClient, SymbolTable, Task};
use procerion_runtime::config::RuntimeConfig;
use procerion_runtime::control::{ControlServer, Controller, Credentials};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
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

fn text(body: &[u8], at: &mut usize) -> String {
    let length = u16::from_be_bytes([body[*at], body[*at + 1]]) as usize;
    let text = String::from_utf8_lossy(&body[*at + 2..*at + 2 + length]).into_owned();
    *at += 2 + length;
    text
}

/// A broker for one client at a time: answers CONNECT and SUBSCRIBE, records what is
/// published, and sends what is put in `outbox` once the client has subscribed.
struct Broker {
    port: u16,
    published: Arc<Mutex<Vec<(String, String)>>>,
    outbox: Arc<Mutex<Vec<Vec<u8>>>>,
}

fn broker() -> Broker {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let published: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let outbox: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
    let (seen, waiting) = (published.clone(), outbox.clone());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let _ = stream.set_read_timeout(Some(Duration::from_millis(20)));
            let mut framer = Framer::default();
            let mut chunk = [0u8; 4096];
            let mut ready = false;
            loop {
                match stream.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => framer.push(&chunk[..n]),
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                        ) => {}
                    Err(_) => break,
                }
                while let Ok(Some(packet)) = framer.next(1 << 20) {
                    match packet {
                        Packet::Other { kind: 1, .. } => {
                            let _ = stream.write_all(&[0x20, 2, 0, 0]);
                        }
                        Packet::Other { kind: 8, body, .. } => {
                            let mut at = 2;
                            let mut codes = Vec::new();
                            while at < body.len() {
                                let _filter = text(&body, &mut at);
                                codes.push(body[at]);
                                at += 1;
                            }
                            let mut answer = vec![0x90, 2 + codes.len() as u8, body[0], body[1]];
                            answer.extend(codes);
                            let _ = stream.write_all(&answer);
                            ready = true;
                        }
                        Packet::Publish {
                            topic,
                            payload,
                            qos,
                            packet_id,
                            ..
                        } => {
                            seen.lock()
                                .unwrap()
                                .push((topic, String::from_utf8_lossy(&payload).into_owned()));
                            if qos == 1 {
                                let _ = stream.write_all(&mqtt::puback(packet_id.unwrap_or(0)));
                            }
                        }
                        Packet::Other { kind: 12, .. } => {
                            let _ = stream.write_all(&[0xD0, 0]);
                        }
                        _ => {}
                    }
                }
                if ready {
                    for message in waiting.lock().unwrap().drain(..) {
                        let _ = stream.write_all(&message);
                    }
                }
            }
        }
    });
    Broker {
        port,
        published,
        outbox,
    }
}

#[test]
fn an_extensions_service_announces_the_program_to_home_assistant_and_takes_its_commands() {
    let Some(service) = std::env::var_os("PROCERION_HOMEASSISTANT").filter(|_| tools()) else {
        eprintln!("skipped: set PROCERION_HOMEASSISTANT and PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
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
    assert!(client.status().unwrap().capabilities.extensions);
    // The adapter installs the extension as Studio does before an upload.
    let id = "org.procerion.homeassistant";
    let program = service.file_name().unwrap().to_string_lossy().into_owned();
    let package = plc_runtime_client::extensions::write_package(
        id,
        "0.1.0",
        &format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
        "Home Assistant",
        &program,
        &[(program.clone(), std::fs::read(&service).unwrap(), true)],
    )
    .unwrap();
    let file = dir.path().join("homeassistant.prcext");
    std::fs::write(&file, package).unwrap();
    client
        .call(
            plc_runtime_client::extensions::INSTALL_METHOD,
            serde_json::json!({ "file": file }),
        )
        .unwrap();
    let list: plc_runtime_client::extensions::ExtensionList = serde_json::from_value(
        client
            .call(
                plc_runtime_client::extensions::LIST_METHOD,
                serde_json::json!({}),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(list.extensions[0].id, id);
    // A program that uses it.
    let broker = broker();
    let setup = serde_json::json!({"format": 1, "services": [{
        "id": id, "version": "0.1.0",
        "config": {"format": 1,
            "broker": {"url": format!("mqtt://127.0.0.1:{}", broker.port), "timeout_ms": 2000, "status_topic": "procerion/test/status"},
            "home_assistant": {"node_id": "test-plc", "base": "procerion/test", "min_interval_ms": 100, "device": {"name": "Test PLC"}, "entities": [
                {"id": "temp", "name": "Temperature", "component": "sensor", "path": "MAININSTANCE.TEMP", "type": "REAL", "unit": "°C", "device_class": "temperature"},
                {"id": "heat", "name": "Heat", "component": "switch", "path": "MAININSTANCE.HEAT", "type": "BOOL"}]}},
        "reads": ["MAININSTANCE.TEMP"], "writes": ["MAININSTANCE.HEAT"]}]});
    let services_json = dir.path().join("services.json");
    std::fs::write(&services_json, setup.to_string()).unwrap();
    let output = dir.path().join("build");
    std::fs::create_dir_all(&output).unwrap();
    let source = output.join("Main.st");
    std::fs::write(
        &source,
        "PROGRAM Main\nVAR\n    Temp : REAL := 21.5;\n    Heat : BOOL;\n    Count : DINT;\nEND_VAR\nCount := Count + 1;\nEND_PROGRAM\n",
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
    type Published = [(String, String)];
    let wait = |what: &str, done: &dyn Fn(&Published) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if done(&broker.published.lock().unwrap()) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "{what}: {:?} {:?}",
                broker.published.lock().unwrap(),
                services.running_extensions()
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let has = |list: &[(String, String)], topic: &str, message: &str| {
        list.iter()
            .any(|(t, m)| t == topic && (message.is_empty() || m == message))
    };
    wait("the service announces the program", &|list| {
        has(list, "homeassistant/sensor/test-plc/temp/config", "")
            && has(list, "procerion/test/temp/state", "21.5")
            && has(list, "procerion/test/heat/state", "false")
            && has(list, "procerion/test/status", "online")
    });
    // Home Assistant turns the heat on: the service writes it with its own login.
    broker.outbox.lock().unwrap().push(mqtt::publish(
        "procerion/test/heat/set",
        b"ON",
        0,
        false,
        None,
    ));
    wait("the state follows the command", &|list| {
        has(list, "procerion/test/heat/state", "true")
    });
    let heat = table
        .symbols
        .iter()
        .find(|s| s.path == "MAININSTANCE.HEAT")
        .unwrap()
        .clone();
    assert_eq!(
        client.read(&table.program, &[heat]).unwrap()[0],
        IecValue::Bool(true)
    );
    let status = client.status().unwrap();
    assert!(
        status
            .services
            .iter()
            .any(|s| s.name == format!("extension:{id}")),
        "{:?}",
        status.services
    );
    services.stop();
}
