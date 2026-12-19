use plc_runtime_client::{ConnectOptions, RpcClient, RunState};
use procerion_openplc::fixture::Fixture;
use std::path::Path;

#[test]
fn bootstrap_is_explicit_and_refuses_to_replace_existing_users() {
    let fixture = Fixture::spawn_unconfigured().unwrap();
    let mut client = RpcClient::spawn(Path::new(env!("CARGO_BIN_EXE_procerion-openplc"))).unwrap();
    let options = options(fixture.endpoint.clone());
    assert!(client.probe(options.clone()).unwrap().needs_setup);
    assert!(!fixture
        .requests
        .lock()
        .unwrap()
        .iter()
        .any(|p| p.contains("create-user")));
    let snapshot = client.create_first_user(options.clone()).unwrap();
    assert!(snapshot.test_server);
    assert!(!client.probe(options.clone()).unwrap().needs_setup);
    assert!(client.create_first_user(options).is_err());
    let calls = fixture.requests.lock().unwrap();
    assert_eq!(
        calls.iter().filter(|p| p.contains("create-user")).count(),
        1
    );
    assert!(!calls
        .iter()
        .any(|p| p.contains("start-plc") || p.contains("upload")));
}

fn options(endpoint: String) -> ConnectOptions {
    ConnectOptions {
        endpoint,
        username: "test".into(),
        password: "test".into(),
        ca_pem: None,
        allow_loopback_http: true,
    }
}
#[test]
fn real_adapter_process_authenticates_controls_and_does_not_deploy() {
    let fixture = Fixture::spawn().unwrap();
    let mut client = RpcClient::spawn(Path::new(env!("CARGO_BIN_EXE_procerion-openplc"))).unwrap();
    let first = client.connect(options(fixture.endpoint.clone())).unwrap();
    assert!(first.test_server);
    assert!(!first.capabilities.deploy);
    assert!(!first.capabilities.debug);
    assert_eq!(first.state, RunState::Stopped);
    assert_eq!(client.start().unwrap().state, RunState::Running);
    assert_eq!(client.stop().unwrap().state, RunState::Stopped);
    assert!(client
        .call("runtime.deploy", serde_json::json!({}))
        .is_err());
    let artifact = plc_runtime_client::Artifact {
        path: "missing.zip".into(),
        sha256: "a".repeat(64),
        program: "a".repeat(32),
    };
    let error = client.deploy(&artifact, |_| {}).unwrap_err();
    assert!(error.message.contains("does not support"), "{error}");
    let error = client
        .call(
            plc_runtime_client::PREPARE_METHOD,
            serde_json::json!({ "artifact": artifact }),
        )
        .unwrap_err();
    assert!(error.message.contains("v4.3.1"));
    assert_eq!(error.kind, Some(plc_runtime_client::ErrorKind::Unsupported));
    assert!(!error.ends_session());
    let calls = fixture.requests.lock().unwrap();
    assert_eq!(
        calls
            .iter()
            .filter(|p| p.ends_with("/api/start-plc"))
            .count(),
        1
    );
    assert!(calls.iter().all(|p| !p.contains("upload")));
}
#[test]
fn variable_reads_follow_the_connected_runtimes_capabilities() {
    let fixture = Fixture::spawn().unwrap();
    let mut client = RpcClient::spawn(Path::new(env!("CARGO_BIN_EXE_procerion-openplc"))).unwrap();
    assert_eq!(client.plugin().api.minor, plc_runtime_client::API_MINOR);
    assert!(client.capabilities().variables.read);
    let symbols = [plc_runtime_client::Symbol {
        path: "RES0.MAIN.RUN".into(),
        kind: "BOOL".into(),
        address: serde_json::json!({"array": 0, "element": 0}),
    }];
    let snapshot = client.connect(options(fixture.endpoint.clone())).unwrap();
    assert!(!snapshot.capabilities.variables.read);
    let error = client.read(&"a".repeat(32), &symbols).unwrap_err();
    assert!(error.message.contains("does not support"), "{error}");
    let error = client
        .call(
            plc_runtime_client::READ_METHOD,
            serde_json::json!({"program": "a".repeat(32), "symbols": symbols}),
        )
        .unwrap_err();
    assert!(error.message.contains("debug access"));
    assert_eq!(error.kind, Some(plc_runtime_client::ErrorKind::Unsupported));
}
#[test]
fn forcing_follows_the_connected_runtimes_capabilities() {
    use plc_runtime_client::{ErrorKind, IecValue, WriteMode, WriteTarget};
    let fixture = Fixture::spawn().unwrap();
    let mut client = RpcClient::spawn(Path::new(env!("CARGO_BIN_EXE_procerion-openplc"))).unwrap();
    let access = &client.capabilities().variables;
    assert!(access.write);
    assert_eq!(access.write_modes, [WriteMode::Force, WriteMode::Release]);
    let symbol = plc_runtime_client::Symbol {
        path: "RES0.MAIN.SPEED".into(),
        kind: "INT".into(),
        address: serde_json::json!({"array": 0, "element": 4}),
    };
    let target = WriteTarget::with_value(symbol, IecValue::Int(7)).unwrap();
    client.connect(options(fixture.endpoint.clone())).unwrap();
    assert!(!client.capabilities().variables.write);
    let error = client
        .write(&"a".repeat(32), WriteMode::Force, vec![target.clone()])
        .unwrap_err();
    assert_eq!(error.kind, Some(ErrorKind::Unsupported));
    let error = client
        .call(
            plc_runtime_client::WRITE_METHOD,
            serde_json::json!({"program": "a".repeat(32), "mode": "force", "targets": [target]}),
        )
        .unwrap_err();
    assert_eq!(error.kind, Some(ErrorKind::Unsupported));
    assert!(error.message.contains("debug access"));
    assert!(fixture
        .requests
        .lock()
        .unwrap()
        .iter()
        .all(|p| !p.contains("socket.io")));
}
#[test]
fn subscriptions_follow_the_connected_runtimes_capabilities() {
    use plc_runtime_client::ErrorKind;
    let fixture = Fixture::spawn().unwrap();
    let mut client = RpcClient::spawn(Path::new(env!("CARGO_BIN_EXE_procerion-openplc"))).unwrap();
    let access = &client.capabilities().variables;
    assert!(access.subscribe);
    assert_eq!(
        access.min_interval_ms,
        procerion_openplc::subscribe::MIN_INTERVAL_MS
    );
    let symbols = [plc_runtime_client::Symbol {
        path: "RES0.MAIN.RUN".into(),
        kind: "BOOL".into(),
        address: serde_json::json!({"array": 0, "element": 0}),
    }];
    // Before a runtime is connected, the plugin answers instead of sampling nothing.
    let error = client
        .call(
            plc_runtime_client::SUBSCRIBE_METHOD,
            serde_json::json!({"subscription":"w","program":"a".repeat(32),"symbols":symbols,"interval_ms":100}),
        )
        .unwrap_err();
    assert_eq!(error.kind, Some(ErrorKind::NotConnected));
    client.connect(options(fixture.endpoint.clone())).unwrap();
    assert!(!client.capabilities().variables.subscribe);
    let error = client
        .subscribe("w", &"a".repeat(32), &symbols, 100)
        .unwrap_err();
    assert_eq!(error.kind, Some(ErrorKind::Unsupported));
    let error = client
        .call(
            plc_runtime_client::SUBSCRIBE_METHOD,
            serde_json::json!({"subscription":"w","program":"a".repeat(32),"symbols":symbols,"interval_ms":100}),
        )
        .unwrap_err();
    assert_eq!(error.kind, Some(ErrorKind::Unsupported));
    // Unsubscribing an unknown id succeeds, and the process keeps answering.
    client
        .call(
            plc_runtime_client::UNSUBSCRIBE_METHOD,
            serde_json::json!({"subscription":"w"}),
        )
        .unwrap();
    client.status().unwrap();
}
#[test]
fn failed_reconnect_discards_previous_session_and_does_not_leak_credentials() {
    let fixture = Fixture::spawn().unwrap();
    let mut client = RpcClient::spawn(Path::new(env!("CARGO_BIN_EXE_procerion-openplc"))).unwrap();
    client.connect(options(fixture.endpoint.clone())).unwrap();
    let mut invalid = options(fixture.endpoint.clone());
    invalid.password = "secret-not-in-errors".into();
    let error = client.connect(invalid).unwrap_err();
    assert!(!error.message.contains("secret-not-in-errors"));
    assert_eq!(
        error.kind,
        Some(plc_runtime_client::ErrorKind::Authentication)
    );
    assert_eq!(
        client.status().unwrap_err().kind,
        Some(plc_runtime_client::ErrorKind::NotConnected)
    );
}

#[test]
fn redirects_are_rejected_before_credentials_are_sent() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .unwrap();
        let mut request = [0; 4096];
        let n = stream.read(&mut request).unwrap();
        let request = String::from_utf8_lossy(&request[..n]);
        assert!(request.starts_with("GET /api/version "));
        assert!(!request.contains("Authorization"));
        stream.write_all(b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:9/collect\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
    });
    let result = procerion_openplc::Session::connect(options(format!("http://{address}")));
    assert!(matches!(result, Err(ref e) if e.message.contains("302")));
    server.join().unwrap();
}

#[test]
fn fixture_accepts_headers_arriving_in_separate_writes() {
    use std::{
        io::{Read, Write},
        net::TcpStream,
        time::Duration,
    };
    let fixture = Fixture::spawn().unwrap();
    let mut stream = TcpStream::connect(fixture.endpoint.trim_start_matches("http://")).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    stream
        .write_all(b"GET /api/version HTTP/1.1\r\nHost:")
        .unwrap();
    std::thread::sleep(Duration::from_millis(30));
    stream.write_all(b" localhost\r\n\r\n").unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.contains("200 Response"));
    assert!(response.contains("procerionTestServer"));
}
