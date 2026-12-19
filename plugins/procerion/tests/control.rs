//! Studio's view of the Procerion runtime: the adapter process, started like Studio starts
//! it, connects to a runtime's control port and logs in, reads, subscribes, stops and starts.
use plc_runtime_client::{
    ConnectOptions, ErrorKind, IecValue, RpcClient, RunState, Subscription, Symbol,
};
use procerion_runtime::control::{ControlConfig, ControlServer, Controller, Credentials, TlsFiles};
use procerion_runtime::io::{SimulatedHandle, SimulatedIo};
use procerion_runtime::program::fake::FakeProgram;
use procerion_runtime::program::{Area, Task, Width};
use procerion_runtime::scan::Scanner;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const PROGRAM: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f0";
const USER: &str = "lab";
const PASSWORD: &str = "test-password";

/// A copy of `tests/fixtures` in the temporary folder: the runtime writes into its base
/// (`pki/control-ca.pem` from v0.72.0), and the source tree stays as it is.
fn fixtures() -> PathBuf {
    static COPY: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    COPY.get_or_init(|| {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let copy = std::env::temp_dir().join(format!("procerion-control-fixtures-{}", std::process::id()));
        std::fs::create_dir_all(&copy).unwrap();
        for name in ["ca.pem", "server.pem", "server.key"] {
            std::fs::copy(source.join(name), copy.join(name)).unwrap();
        }
        copy
    })
    .clone()
}

/// %QX0.0 follows %IX0.0, and COUNT counts every scan while START is on.
fn runtime() -> (Arc<Controller>, SimulatedHandle) {
    let mut program = FakeProgram::new(
        vec![Task {
            name: "Main".into(),
            interval_ns: 10_000_000,
        }],
        vec![
            ("Main.Start", "BOOL", Some((Area::Input, Width::Bit, 0, 0))),
            ("Main.Lamp", "BOOL", Some((Area::Output, Width::Bit, 0, 0))),
            ("Main.Count", "DINT", None),
            ("Main.Level", "REAL", None),
        ],
        Box::new(|_, cells| {
            let start = cells[FakeProgram::cell(cells, "Main.Start")].bytes[0];
            let lamp = FakeProgram::cell(cells, "Main.Lamp");
            cells[lamp].bytes[0] = start;
            if start != 0 {
                let i = FakeProgram::cell(cells, "Main.Count");
                let n = i32::from_le_bytes(cells[i].bytes[..4].try_into().unwrap()) + 1;
                cells[i].bytes[..4].copy_from_slice(&n.to_le_bytes());
            }
            let level = FakeProgram::cell(cells, "Main.Level");
            cells[level].bytes[..4].copy_from_slice(&2.5f32.to_le_bytes());
        }),
    );
    program.identity = PROGRAM.into();
    let (io, handle) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    (Arc::new(Controller::new(scanner, None, true)), handle)
}

fn tls_server(controller: Arc<Controller>) -> ControlServer {
    let config = ControlConfig {
        listen: "127.0.0.1:0".into(),
        tls: Some(TlsFiles {
            certificate: "server.pem".into(),
            key: "server.key".into(),
        }),
        plaintext_loopback: false,
        system_users: Vec::new(),
    };
    ControlServer::start(
        &config,
        &fixtures(),
        controller,
        Credentials::new(USER, PASSWORD).unwrap(),
    )
    .unwrap()
}

fn adapter() -> RpcClient {
    RpcClient::spawn(Path::new(env!("CARGO_BIN_EXE_procerion-runtime-adapter"))).unwrap()
}

fn options(endpoint: String, password: &str, ca: bool) -> ConnectOptions {
    ConnectOptions {
        endpoint,
        username: USER.into(),
        password: password.into(),
        ca_pem: ca.then(|| std::fs::read_to_string(fixtures().join("ca.pem")).unwrap()),
        allow_loopback_http: false,
    }
}

fn symbol(path: &str, kind: &str, element: u16) -> Symbol {
    Symbol {
        path: path.into(),
        kind: kind.into(),
        address: json!({"array": 0, "element": element}),
    }
}

fn wait_for(subscription: &Subscription, what: &str, done: impl Fn(&[IecValue]) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let state = subscription.state();
        assert!(state.ended.is_none(), "{what}: ended {:?}", state.ended);
        if state.values.as_deref().is_some_and(&done) {
            return;
        }
        assert!(Instant::now() < deadline, "{what}: {state:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn studio_connects_over_tls_reads_subscribes_and_stops_the_runtime() {
    let (controller, io) = runtime();
    let server = tls_server(controller.clone());
    let endpoint = format!("tls://localhost:{}", server.address().port());
    let mut client = adapter();
    assert!(client.plugin().capabilities.variables.subscribe);

    let refused = client
        .connect(options(endpoint.clone(), "wrong", true))
        .unwrap_err();
    assert_eq!(refused.kind, Some(ErrorKind::Authentication), "{refused}");

    let snapshot = client
        .connect(options(endpoint.clone(), PASSWORD, true))
        .unwrap();
    assert_eq!(snapshot.state, RunState::Running);
    assert!(snapshot.version.starts_with("procerion-runtime "));
    assert!(snapshot.capabilities.variables.read && !snapshot.capabilities.deploy);

    let symbols = [
        symbol("MAIN.START", "BOOL", 0),
        symbol("MAIN.LAMP", "BOOL", 1),
        symbol("MAIN.COUNT", "DINT", 2),
        symbol("MAIN.LEVEL", "REAL", 3),
    ];
    let values = client.read(PROGRAM, &symbols).unwrap();
    assert_eq!(values[0], IecValue::Bool(false));
    assert_eq!(values[3], IecValue::Real(2.5));

    let subscription = client.subscribe("watch-1", PROGRAM, &symbols, 20).unwrap();
    assert_eq!(subscription.interval_ms(), 20);
    wait_for(&subscription, "first update", |v| {
        v[1] == IecValue::Bool(false)
    });
    io.set_input_bit(0, 0, true);
    wait_for(&subscription, "lamp and count follow the input", |v| {
        v[1] == IecValue::Bool(true) && matches!(v[2], IecValue::Dint(n) if n > 3)
    });
    assert!(io.output_bit(0, 0));

    // Stop: the loop halts and outputs go to zero; the variables keep their last values.
    let stopped = client.stop().unwrap();
    assert_eq!(stopped.state, RunState::Stopped);
    assert!(!io.output_bit(0, 0), "outputs are off when stopped");
    let first = client.read(PROGRAM, &symbols[2..3]).unwrap();
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(client.read(PROGRAM, &symbols[2..3]).unwrap(), first);
    assert_eq!(client.start().unwrap().state, RunState::Running);
    assert!(client.status().is_ok());

    // A symbol table from another build, and symbols the program does not have.
    let other = client.read(&"9".repeat(32), &symbols).unwrap_err();
    assert_eq!(other.kind, Some(ErrorKind::IdentityMismatch));
    let missing = client
        .read(PROGRAM, &[symbol("MAIN.COUNT", "DINT", 3)])
        .unwrap_err();
    assert_eq!(missing.kind, Some(ErrorKind::InvalidRequest), "{missing}");
    assert!(client.status().is_ok(), "these errors keep the session");

    client.unsubscribe(&subscription).unwrap();
    let again = client
        .subscribe("watch-2", PROGRAM, &symbols[..1], 5)
        .unwrap();
    assert_eq!(again.interval_ms(), 10, "the runtime's shortest interval");
    wait_for(&again, "second subscription", |_| true);

    // The runtime goes away: the subscription ends instead of going quiet.
    drop(server);
    let deadline = Instant::now() + Duration::from_secs(5);
    while again.state().ended.is_none() {
        assert!(Instant::now() < deadline, "subscription did not end");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        again.state().ended.unwrap().kind,
        Some(ErrorKind::Unavailable)
    );
    assert_eq!(
        client.status().unwrap_err().kind,
        Some(ErrorKind::NotConnected)
    );
    drop(client);
    Arc::try_unwrap(controller).ok().unwrap().into_scanner();
}

/// The scope through the adapter (runtime v0.25.0, API v1.18): every cycle of the task, on
/// the runtime's clock, read in blocks.
#[test]
fn the_scope_records_every_cycle_through_the_adapter() {
    let (controller, io) = runtime();
    let server = tls_server(controller.clone());
    let endpoint = format!("tls://localhost:{}", server.address().port());
    let mut client = adapter();
    let snapshot = client.connect(options(endpoint, PASSWORD, true)).unwrap();
    assert!(snapshot.capabilities.scope, "the runtime says it records");
    io.set_input_bit(0, 0, true);
    let started = client
        .call(
            plc_runtime_client::scope::SCOPE_START_METHOD,
            json!({"program": PROGRAM, "channels": [symbol("MAIN.COUNT", "DINT", 2), symbol("MAIN.LAMP", "BOOL", 1)], "samples": 1000}),
        )
        .unwrap();
    let started: plc_runtime_client::scope::ScopeStarted = serde_json::from_value(started).unwrap();
    assert_eq!((started.task.as_str(), started.period_ns), ("Main", 10_000_000));
    let (mut times, mut counts, mut after) = (Vec::new(), Vec::new(), 0);
    let deadline = Instant::now() + Duration::from_secs(5);
    while times.len() < 30 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
        let data = client
            .call(plc_runtime_client::scope::SCOPE_READ_METHOD, json!({"recording": started.recording, "after": after}))
            .unwrap();
        let data: plc_runtime_client::scope::ScopeData = serde_json::from_value(data).unwrap();
        assert_eq!((data.first, data.lost), (after, 0));
        after = data.next;
        times.extend(data.times_ns);
        counts.extend(data.values[0].iter().copied());
    }
    assert!(times.len() >= 30, "{} samples", times.len());
    assert!(counts.windows(2).all(|p| p[1] - p[0] == 1.), "every cycle: {counts:?}");
    assert!(times.windows(2).all(|p| p[1] - p[0] == 10_000_000), "on the task's clock: {times:?}");
    // A write is an event at the first sample that shows it (v1.21).
    assert!(snapshot.capabilities.scope_events);
    let mut target = serde_json::to_value(symbol("MAIN.COUNT", "DINT", 2)).unwrap();
    target["value"] = json!(500_000);
    client.call(plc_runtime_client::WRITE_METHOD, json!({"program": PROGRAM, "mode": "write", "targets": [target]})).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let event = loop {
        std::thread::sleep(Duration::from_millis(50));
        let data: plc_runtime_client::scope::ScopeData = serde_json::from_value(
            client.call(plc_runtime_client::scope::SCOPE_READ_METHOD, json!({"recording": started.recording, "after": after})).unwrap(),
        )
        .unwrap();
        let index = |sample: u64| (sample - data.first) as usize;
        if let Some(event) = data.events.first() {
            assert_eq!(data.values[0][index(event.sample)], 500_001., "written, then counted once");
            break event.clone();
        }
        after = data.next;
        assert!(Instant::now() < deadline, "no event");
    };
    assert_eq!((event.kind.as_str(), event.text.as_str()), ("write", "MAIN.COUNT := 500000"));
    // An alarm from the HMI gateway (v1.22) is an event at the newest sample.
    // One that came carries `raised` (v1.23), for a black box that saves at alarms.
    assert!(snapshot.capabilities.scope_notes && snapshot.capabilities.alarm_saves);
    client.call(plc_runtime_client::scope::SCOPE_NOTE_METHOD, json!({"kind": "alarm", "text": "raised: Zone 1 high", "raised": true})).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let data: plc_runtime_client::scope::ScopeData = serde_json::from_value(
            client.call(plc_runtime_client::scope::SCOPE_READ_METHOD, json!({"recording": started.recording, "after": after})).unwrap(),
        )
        .unwrap();
        after = data.next;
        if data.events.iter().any(|e| e.kind == "alarm" && e.text == "raised: Zone 1 high") {
            break;
        }
        assert!(Instant::now() < deadline, "no alarm");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(client.call(plc_runtime_client::scope::SCOPE_NOTE_METHOD, json!({"kind": "write", "text": "x"})).is_err());
    // The alarm history (v1.25): offered, and empty while the program brought no alarms.
    assert!(snapshot.capabilities.alarm_history);
    let history: plc_runtime_client::alarms::AlarmHistory =
        serde_json::from_value(client.call(plc_runtime_client::alarms::ALARM_HISTORY_METHOD, json!({"after": 0})).unwrap()).unwrap();
    assert!(!history.configured && history.events.is_empty(), "{history:?}");
    // Erased (v1.26): the erased event begins what is kept, with the user.
    assert!(snapshot.capabilities.alarm_erase);
    let erase: plc_runtime_client::alarms::AlarmErase =
        serde_json::from_value(client.call(plc_runtime_client::alarms::ALARM_ERASE_METHOD, json!({})).unwrap()).unwrap();
    assert_eq!(erase.erased, 0);
    let history: plc_runtime_client::alarms::AlarmHistory =
        serde_json::from_value(client.call(plc_runtime_client::alarms::ALARM_HISTORY_METHOD, json!({"after": 0})).unwrap()).unwrap();
    assert_eq!(history.events.len(), 1);
    assert_eq!(history.events[0].event, plc_runtime_client::alarms::EVENT_ERASED);
    // A note from an IDE (v1.24) at a sample it read: there in the recording.
    assert!(snapshot.capabilities.user_notes);
    let block: plc_runtime_client::scope::ScopeData = serde_json::from_value(
        client.call(plc_runtime_client::scope::SCOPE_READ_METHOD, json!({"recording": started.recording, "after": 0})).unwrap(),
    )
    .unwrap();
    let time_ns = block.times_ns[block.times_ns.len() / 2];
    client.call(plc_runtime_client::scope::SCOPE_NOTE_METHOD, json!({"kind": "note", "text": "valve opened", "recording": started.recording, "time_ns": time_ns})).unwrap();
    let again: plc_runtime_client::scope::ScopeData = serde_json::from_value(
        client.call(plc_runtime_client::scope::SCOPE_READ_METHOD, json!({"recording": started.recording, "after": 0})).unwrap(),
    )
    .unwrap();
    assert!(again.events.iter().any(|e| e.kind == "note" && e.time_ns == time_ns && e.text == "valve opened"), "{:?}", again.events);
    assert!(client.call(plc_runtime_client::scope::SCOPE_NOTE_METHOD, json!({"kind": "note", "text": "x", "recording": started.recording + 9, "time_ns": time_ns})).is_err());
    client.call(plc_runtime_client::scope::SCOPE_STOP_METHOD, json!({"recording": started.recording})).unwrap();
    let last: plc_runtime_client::scope::ScopeData = serde_json::from_value(
        client.call(plc_runtime_client::scope::SCOPE_READ_METHOD, json!({"recording": started.recording, "after": after})).unwrap(),
    )
    .unwrap();
    assert!(!last.running);
    // A single trigger (v1.19): the window around COUNT rising through a level it reaches soon,
    // half before it.
    assert!(snapshot.capabilities.scope_trigger);
    let now = client.read(PROGRAM, &[symbol("MAIN.COUNT", "DINT", 2)]).unwrap();
    let IecValue::Dint(count) = now[0] else { panic!("{now:?}") };
    let level = f64::from(count) + 30.5;
    let started: plc_runtime_client::scope::ScopeStarted = serde_json::from_value(
        client
            .call(
                plc_runtime_client::scope::SCOPE_START_METHOD,
                json!({"program": PROGRAM, "channels": [symbol("MAIN.COUNT", "DINT", 2)], "samples": 1000,
                       "trigger": {"channel": 0, "edge": "rising", "level": level, "window": 10, "pre": 50, "single": true}}),
            )
            .unwrap(),
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let frame = loop {
        let data: plc_runtime_client::scope::ScopeData = serde_json::from_value(
            client.call(plc_runtime_client::scope::SCOPE_READ_METHOD, json!({"recording": started.recording, "after": 0})).unwrap(),
        )
        .unwrap();
        if data.frame.is_some() {
            break data;
        }
        // Armed until it fires; then false while the window after the trigger fills.
        assert!(data.armed.is_some(), "a triggered recording says whether it is armed");
        assert!(Instant::now() < deadline, "no trigger");
        std::thread::sleep(Duration::from_millis(50));
    };
    let counts = &frame.values[0];
    assert_eq!(counts.len(), 10);
    assert_eq!(counts[5], level.ceil(), "the trigger sample is the sixth: {counts:?}");
    assert!(counts.windows(2).all(|p| p[1] - p[0] == 1.));
    assert_eq!(frame.trigger_ns, Some(frame.times_ns[5]));
    assert!(!frame.running, "single: done after one window");
    drop(client);
    drop(server);
    Arc::try_unwrap(controller).ok().unwrap().into_scanner();
}

/// The black box through the adapter (runtime v0.27.0, API v1.20): set up from the program's
/// folder, saved when asked, listed, fetched and deleted.
#[test]
fn the_black_box_is_saved_listed_and_fetched_through_the_adapter() {
    let folder = tempfile::tempdir().unwrap();
    let program_dir = folder.path().join("program");
    std::fs::create_dir_all(&program_dir).unwrap();
    std::fs::write(
        program_dir.join(plc_runtime_client::blackbox::FILE),
        r#"{"format": 1, "channels": [{"path": "MAIN.COUNT", "type": "DINT"}, {"path": "MAIN.LAMP", "type": "BOOL"}], "window": 10, "pre": 50}"#,
    )
    .unwrap();
    let (shared, io) = runtime();
    let controller = Arc::new(Arc::try_unwrap(shared).ok().unwrap().with_black_box_dir(folder.path().join("blackbox")));
    controller.apply_black_box(Some(&program_dir)).unwrap();
    controller.keep_black_box();
    let server = tls_server(controller.clone());
    let endpoint = format!("tls://localhost:{}", server.address().port());
    let mut client = adapter();
    let snapshot = client.connect(options(endpoint, PASSWORD, true)).unwrap();
    assert!(snapshot.capabilities.blackbox);
    io.set_input_bit(0, 0, true);
    std::thread::sleep(Duration::from_millis(200));
    client.call(plc_runtime_client::blackbox::BLACKBOX_SAVE_METHOD, json!({})).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let list = loop {
        let list: plc_runtime_client::blackbox::BlackBoxList =
            serde_json::from_value(client.call(plc_runtime_client::blackbox::BLACKBOX_LIST_METHOD, json!({})).unwrap()).unwrap();
        if !list.recordings.is_empty() {
            break list;
        }
        assert!(Instant::now() < deadline, "nothing saved");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(list.configured && list.channels.len() == 2);
    let entry = &list.recordings[0];
    assert_eq!((entry.reason.as_str(), entry.samples), ("request", 10));
    let recording: plc_runtime_client::blackbox::BlackBoxRecording = serde_json::from_value(
        client.call(plc_runtime_client::blackbox::BLACKBOX_GET_METHOD, json!({"id": entry.id})).unwrap(),
    )
    .unwrap();
    assert_eq!((recording.program.as_str(), recording.task.as_str()), (PROGRAM, "Main"));
    assert!(recording.values[0].windows(2).all(|p| p[1] - p[0] == 1.), "every cycle: {:?}", recording.values[0]);
    assert!(recording.values[1].iter().all(|v| *v == 1.), "the lamp follows the input");
    client.call(plc_runtime_client::blackbox::BLACKBOX_DELETE_METHOD, json!({"id": entry.id})).unwrap();
    let missing = client.call(plc_runtime_client::blackbox::BLACKBOX_GET_METHOD, json!({"id": entry.id})).unwrap_err();
    assert_eq!(missing.kind, Some(ErrorKind::InvalidRequest), "{missing}");
    drop(client);
    drop(server);
}

/// Users and roles through the adapter (runtime v0.70.0): the administrator adds an operator,
/// who logs in with that role, sees it in the snapshot and is refused a stop.
#[test]
fn an_operator_added_by_the_administrator_logs_in_with_that_role() {
    use plc_runtime_client::users::{Level, Source, UserList, USERS_LIST_METHOD, USERS_SET_METHOD};
    let folder = tempfile::tempdir().unwrap();
    let (controller, _io) = runtime();
    let store = Arc::new(procerion_runtime::users::UserStore::open(folder.path()).unwrap());
    let config = ControlConfig {
        listen: "127.0.0.1:0".into(),
        tls: Some(TlsFiles { certificate: "server.pem".into(), key: "server.key".into() }),
        plaintext_loopback: false,
        system_users: Vec::new(),
    };
    let server = ControlServer::start(&config, &fixtures(), controller, Credentials::new(USER, PASSWORD).unwrap().with_store(store)).unwrap();
    let endpoint = format!("tls://localhost:{}", server.address().port());

    let mut admin = adapter();
    let snapshot = admin.connect(options(endpoint.clone(), PASSWORD, true)).unwrap();
    assert!(snapshot.capabilities.users);
    let login = snapshot.login.expect("the login comes with the snapshot");
    assert_eq!((login.level, login.source), (Level::Admin, Source::Environment));
    admin.call(USERS_SET_METHOD, json!({"name": "operator-1", "password": "correct horse", "level": "operator"})).unwrap();
    let list: UserList = serde_json::from_value(admin.call(USERS_LIST_METHOD, json!({})).unwrap()).unwrap();
    assert_eq!(list.users.len(), 1);

    let mut operator = adapter();
    let mut as_operator = options(endpoint, "correct horse", true);
    as_operator.username = "operator-1".into();
    let snapshot = operator.connect(as_operator).unwrap();
    assert_eq!(snapshot.login.map(|l| l.level), Some(Level::Operator));
    let refused = operator.stop().unwrap_err();
    assert_eq!(refused.kind, Some(ErrorKind::Forbidden), "{refused}");
    assert!(refused.message.contains("engineer"), "{refused}");
    let refused = operator.call(USERS_SET_METHOD, json!({"name": "x", "password": "correct horse", "level": "admin"})).unwrap_err();
    assert_eq!(refused.kind, Some(ErrorKind::Forbidden), "{refused}");
    // The session went on.
    assert!(operator.status().is_ok());
    drop(operator);
    drop(admin);
    drop(server);
}

/// The runtime's own `certificate` set (what a PFC200 gets) is trusted through its CA, for the
/// address it was issued for and no other.
#[test]
fn an_issued_certificate_is_trusted_for_its_addresses() {
    let dir = tempfile::tempdir().unwrap();
    let hosts = ["127.0.0.1".to_owned(), "pfc200.lab".to_owned()];
    procerion_runtime::certificate::issue(dir.path(), &hosts).unwrap();
    assert!(procerion_runtime::certificate::issue(dir.path(), &hosts).is_err());
    let (controller, _io) = runtime();
    let config = ControlConfig {
        listen: "127.0.0.1:0".into(),
        tls: Some(TlsFiles {
            certificate: "server.pem".into(),
            key: "server.key".into(),
        }),
        plaintext_loopback: false,
        system_users: Vec::new(),
    };
    let server = ControlServer::start(
        &config,
        dir.path(),
        controller.clone(),
        Credentials::new(USER, PASSWORD).unwrap(),
    )
    .unwrap();
    let port = server.address().port();
    let ca = std::fs::read_to_string(dir.path().join("ca.pem")).unwrap();
    let mut client = adapter();
    let mut connect = |endpoint: String| {
        client.connect(ConnectOptions {
            endpoint,
            username: USER.into(),
            password: PASSWORD.into(),
            ca_pem: Some(ca.clone()),
            allow_loopback_http: false,
        })
    };
    assert_eq!(
        connect(format!("tls://127.0.0.1:{port}")).unwrap().state,
        RunState::Running
    );
    // Not issued for "localhost".
    let wrong_name = connect(format!("tls://localhost:{port}")).unwrap_err();
    assert_eq!(
        wrong_name.kind,
        Some(ErrorKind::Unavailable),
        "{wrong_name}"
    );
    // A renewal for "localhost" too reaches the next connection, from the same CA (runtime
    // v0.71.0), and the store lists it.
    connect(format!("tls://127.0.0.1:{port}")).unwrap();
    use plc_runtime_client::certificate::*;
    let renewed: Renewed = serde_json::from_value(
        client
            .call(CERTIFICATES_RENEW_METHOD, json!({"hosts": ["127.0.0.1", "localhost"], "days": 30}))
            .unwrap(),
    )
    .unwrap();
    assert!(!renewed.new_authority);
    assert_eq!(renewed.authority.replace('\r', ""), ca.replace('\r', ""));
    assert!(renewed.control.days_left <= 30);
    let mut client = adapter();
    client
        .connect(ConnectOptions {
            endpoint: format!("tls://localhost:{port}"),
            username: USER.into(),
            password: PASSWORD.into(),
            ca_pem: Some(ca.clone()),
            allow_loopback_http: false,
        })
        .unwrap();
    let list: CertificateList = serde_json::from_value(client.call(CERTIFICATES_LIST_METHOD, json!({})).unwrap()).unwrap();
    let control = list.control.unwrap();
    assert!(control.own_authority);
    assert!(control.hosts.contains(&"localhost".to_owned()));
    drop(client);
    drop(server);
    Arc::try_unwrap(controller).ok().unwrap().into_scanner();
}

#[test]
fn tls_is_verified_and_plaintext_is_loopback_only() {
    let (controller, _io) = runtime();
    let server = tls_server(controller.clone());
    let port = server.address().port();
    let mut client = adapter();
    // Without the lab CA the certificate is not trusted.
    let untrusted = client
        .connect(options(format!("tls://localhost:{port}"), PASSWORD, false))
        .unwrap_err();
    assert_eq!(untrusted.kind, Some(ErrorKind::Unavailable), "{untrusted}");
    // Plain TCP to a TLS port, and plain TCP without the explicit loopback permission.
    let mut plain = options(format!("tcp://127.0.0.1:{port}"), PASSWORD, false);
    assert_eq!(
        client.connect(plain.clone()).unwrap_err().kind,
        Some(ErrorKind::InvalidRequest)
    );
    plain.allow_loopback_http = true;
    assert!(client.connect(plain).is_err());
    let probe = client
        .probe(options(format!("tls://127.0.0.1:{port}"), "", true))
        .unwrap();
    assert!(probe.version.starts_with("procerion-runtime ") && !probe.needs_setup);
    drop(server);

    // A plaintext control port is refused unless it is loopback and explicitly allowed.
    let mut config = ControlConfig {
        listen: "0.0.0.0:0".into(),
        tls: None,
        plaintext_loopback: true,
        system_users: Vec::new(),
    };
    let credentials = || Credentials::new(USER, PASSWORD).unwrap();
    assert!(ControlServer::start(&config, &fixtures(), controller.clone(), credentials()).is_err());
    config.listen = "127.0.0.1:0".into();
    config.plaintext_loopback = false;
    assert!(ControlServer::start(&config, &fixtures(), controller.clone(), credentials()).is_err());
    config.plaintext_loopback = true;
    let server =
        ControlServer::start(&config, &fixtures(), controller.clone(), credentials()).unwrap();
    let mut plain = options(
        format!("tcp://127.0.0.1:{}", server.address().port()),
        PASSWORD,
        false,
    );
    plain.allow_loopback_http = true;
    assert_eq!(client.connect(plain).unwrap().state, RunState::Running);
    assert!(Credentials::new(USER, "").is_err());
}

/// With a runtime on a PFC200 using its K-bus (runtime v0.5.1 or later), checks through the
/// adapter that the status carries the module table (plugin API v1.10). Set
/// PROCERION_LAB_RUNTIME=tls://IP:7400, PROCERION_LAB_RUNTIME_CA=<CA file> and
/// PROCERION_LAB_RUNTIME_PASSWORD (user `lab` unless PROCERION_LAB_RUNTIME_USER is set).
#[test]
fn the_lab_pfc_reports_its_kbus_modules() {
    let (Ok(endpoint), Ok(ca), Ok(password)) = (
        std::env::var("PROCERION_LAB_RUNTIME"),
        std::env::var("PROCERION_LAB_RUNTIME_CA"),
        std::env::var("PROCERION_LAB_RUNTIME_PASSWORD"),
    ) else {
        eprintln!("skipped: set PROCERION_LAB_RUNTIME, PROCERION_LAB_RUNTIME_CA and PROCERION_LAB_RUNTIME_PASSWORD");
        return;
    };
    let mut client = adapter();
    let snapshot = client
        .connect(ConnectOptions {
            endpoint,
            username: std::env::var("PROCERION_LAB_RUNTIME_USER").unwrap_or_else(|_| USER.into()),
            password,
            ca_pem: Some(std::fs::read_to_string(ca).unwrap()),
            allow_loopback_http: false,
        })
        .unwrap();
    let status = client.status().unwrap();
    for bus in [snapshot.io, status.io] {
        let bus = bus.expect("the runtime reported no K-bus modules");
        assert_eq!(bus.kind, "kbus");
        assert!(!bus.modules.is_empty());
        for (i, module) in bus.modules.iter().enumerate() {
            eprintln!(
                "{:>3} {:<10} in {:>5}+{:<4} out {:>5}+{:<4}",
                module.position,
                module.label,
                module.input_offset_bits,
                module.input_bits,
                module.output_offset_bits,
                module.output_bits
            );
            assert_eq!(module.position as usize, i + 1);
        }
    }
}

/// The whole update as Studio does it: a runtime process (a copy of the built runtime in its
/// own folder) refuses a newer runtime that is not signed, takes one signed with the key in its
/// `update-keys/` over its control port, keeps the old file as `.old`, starts again in its own
/// place, and answers on the same port with its login unchanged.
#[test]
fn a_runtime_is_updated_over_its_control_port_and_starts_again() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let built = root.join(format!("target/debug/procerion-runtime{}", std::env::consts::EXE_SUFFIX));
    if !built.is_file() {
        eprintln!("skipped: build procerion-runtime first");
        return;
    }
    let exe = format!("procerion-runtime{}", std::env::consts::EXE_SUFFIX);
    let home = tempfile::tempdir().unwrap();
    std::fs::copy(&built, home.path().join(&exe)).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let (secret, key) = procerion_runtime::update_trust::new_secret("test").unwrap();
    std::fs::create_dir_all(home.path().join("update-keys")).unwrap();
    std::fs::write(home.path().join("update-keys/test.pub"), key.line()).unwrap();
    std::fs::write(
        home.path().join("runtime.json"),
        format!(r#"{{"programs_dir":"programs","io":{{"kind":"simulated"}},"control":{{"listen":"127.0.0.1:{port}","plaintext_loopback":true}}}}"#),
    )
    .unwrap();
    let child = std::process::Command::new(home.path().join(&exe))
        .arg("--config")
        .arg(home.path().join("runtime.json"))
        .env("PROCERION_RUNTIME_USER", "lab")
        .env("PROCERION_RUNTIME_PASSWORD", "update-secret")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::fs::File::create(home.path().join("runtime.log")).unwrap())
        .spawn()
        .unwrap();
    let _cleanup = Cleanup { child, path: home.path().join(&exe) };
    let options = || ConnectOptions {
        endpoint: format!("tcp://127.0.0.1:{port}"),
        username: "lab".into(),
        password: "update-secret".into(),
        ca_pem: None,
        allow_loopback_http: true,
    };
    let connect = || {
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            let mut client = RpcClient::spawn(Path::new(env!("CARGO_BIN_EXE_procerion-runtime-adapter"))).unwrap();
            match client.connect(options()) {
                Ok(snapshot) => return (client, snapshot),
                Err(error) if std::time::Instant::now() < deadline => {
                    let _ = error;
                    std::thread::sleep(Duration::from_millis(300));
                }
                Err(error) => panic!(
                    "{}
{}",
                    error.message,
                    std::fs::read_to_string(home.path().join("runtime.log")).unwrap_or_default()
                ),
            }
        }
    };
    let (mut client, snapshot) = connect();
    assert!(snapshot.capabilities.update, "the runtime takes updates");
    assert!(snapshot.capabilities.signed_updates && snapshot.capabilities.update_keys.contains(&key.id));
    // A "newer" runtime: the same program under a higher version.
    let package = home.path().join("package");
    std::fs::create_dir_all(package.join("drivers/ethercat")).unwrap();
    std::fs::copy(&built, package.join(&exe)).unwrap();
    std::fs::write(package.join("drivers/ethercat/driver.toml"), "name = \"ethercat\"\n").unwrap();
    std::fs::write(
        package.join("runtime.toml"),
        format!("version = \"9.9.9\"\ntarget = \"{}\"\n", procerion_runtime::bundle::current_target()),
    )
    .unwrap();
    let refused = client.update_runtime(&package).unwrap_err();
    assert!(refused.message.contains("not signed"), "{}", refused.message);
    procerion_runtime::update_trust::sign_folder(&package, &secret).unwrap();
    eprintln!("update: sending");
    assert_eq!(client.update_runtime(&package).unwrap(), "9.9.9");
    eprintln!("update: sent");
    drop(client);
    // The old process installs the new files (the old one kept as .old) and gives its place
    // to the new runtime, which answers on the same port.
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while !home.path().join(format!("{exe}.old")).is_file() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_millis(500));
    let (_client, snapshot) = connect();
    assert!(snapshot.version.starts_with("procerion-runtime "));
    assert!(home.path().join(format!("{exe}.old")).is_file(), "the old runtime is kept");
    assert!(home.path().join("drivers/ethercat/driver.toml").is_file());
}

/// Ends the runtime of the update test, also the one that took its place.
struct Cleanup {
    child: std::process::Child,
    // Read on Windows only, where the new runtime is another process.
    #[cfg_attr(not(windows), allow(dead_code))]
    path: PathBuf,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        // On Windows the new runtime is another process: end exactly the one in this folder.
        #[cfg(windows)]
        {
            // By the folder's own name: the path may be written long or short (8.3), and the
            // new runtime may still be starting.
            let folder = self
                .path
                .parent()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if folder.starts_with(".tmp") && folder.chars().all(|c| c.is_ascii_alphanumeric() || c == '.') {
                let script = format!(
                    "for ($i = 0; $i -lt 10; $i++) {{ $found = Get-Process | Where-Object {{ $_.Path -like '*\\{folder}\\procerion-runtime.exe' }}; if ($found) {{ $found | Stop-Process -Force }} elseif ($i -gt 2) {{ break }}; Start-Sleep -Milliseconds 300 }}"
                );
                let _ = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &script]).output();
            }
        }
    }
}
