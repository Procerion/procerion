//! The OPC UA server against a real OPC UA client: an unknown client certificate is refused and
//! lands in `rejected` until it is trusted, logins are checked by the runtime and give the
//! user's role, viewers read, operators write, and only writable variables take a value.
use opcua::client::{ClientBuilder, IdentityToken, Password};
use opcua::crypto::SecurityPolicy;
use opcua::types::{
    AttributeId, DataValue, MessageSecurityMode, NodeId, ReadValueId, StatusCode,
    TimestampsToReturn, Variant, WriteValue,
};
use plc_runtime_client::opcua::{OpcuaSymbol, OpcuaSymbols};
use plc_runtime_client::users::{Level, Login, Source};
use plc_runtime_client::{IecValue, Symbol};
use procerion_opcua::{Runtime, Settings, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

#[derive(Default)]
struct FakeRuntime {
    values: Mutex<HashMap<String, IecValue>>,
    writes: Mutex<Vec<(String, IecValue)>>,
}

impl Runtime for FakeRuntime {
    fn value(&self, path: &str) -> Value {
        match self.values.lock().unwrap().get(path) {
            Some(value) => Value::Good(value.clone(), SystemTime::now()),
            None => Value::Missing,
        }
    }

    fn write(&self, path: &str, value: IecValue) -> Result<(), String> {
        self.writes
            .lock()
            .unwrap()
            .push((path.to_owned(), value.clone()));
        self.values.lock().unwrap().insert(path.to_owned(), value);
        Ok(())
    }

    fn verify(&self, name: &str, password: &str) -> Option<Login> {
        let level = match (name, password) {
            ("ola", "passord-1") => Level::Operator,
            ("vera", "passord-1") => Level::Viewer,
            _ => return None,
        };
        Some(Login {
            name: name.into(),
            level,
            source: Source::Runtime,
        })
    }
}

fn symbol(path: &str, kind: &str, writable: bool) -> OpcuaSymbol {
    OpcuaSymbol {
        symbol: Symbol {
            path: path.into(),
            kind: kind.into(),
            address: serde_json::json!({}),
        },
        writable,
    }
}

fn client(pki: &Path) -> opcua::client::Client {
    ClientBuilder::new()
        .application_name("Procerion test client")
        .application_uri("urn:procerion:test-client")
        .product_uri("urn:procerion:test-client")
        .pki_dir(pki)
        .create_sample_keypair(true)
        .trust_server_certs(true)
        .session_retry_limit(0)
        .client()
        .unwrap()
}

/// Connects with `identity`; `None` when the server refuses the session.
async fn connect(
    pki: &Path,
    url: &str,
    identity: IdentityToken,
) -> Option<(
    Arc<opcua::client::Session>,
    tokio::task::JoinHandle<StatusCode>,
)> {
    connect_with(pki, url, identity, SecurityPolicy::Basic256Sha256).await
}

async fn connect_with(
    pki: &Path,
    url: &str,
    identity: IdentityToken,
    policy: SecurityPolicy,
) -> Option<(
    Arc<opcua::client::Session>,
    tokio::task::JoinHandle<StatusCode>,
)> {
    let mut client = client(pki);
    let mode = if policy == SecurityPolicy::None {
        MessageSecurityMode::None
    } else {
        MessageSecurityMode::SignAndEncrypt
    };
    let endpoint = (url, policy.to_uri(), mode);
    let (session, event_loop) = client
        .connect_to_matching_endpoint(endpoint, identity)
        .await
        .ok()?;
    let mut handle = event_loop.spawn();
    // A refused session ends the client's event loop (it does not retry).
    let connected = tokio::select! {
        connected = session.wait_for_connection() => connected,
        _ = &mut handle => false,
        _ = tokio::time::sleep(std::time::Duration::from_secs(30)) => false,
    };
    if connected {
        Some((session, handle))
    } else {
        handle.abort();
        None
    }
}

fn user(name: &str) -> IdentityToken {
    IdentityToken::UserName(name.into(), Password("passord-1".into()))
}

async fn read(session: &opcua::client::Session, node: &NodeId) -> DataValue {
    let id = ReadValueId {
        node_id: node.clone(),
        attribute_id: AttributeId::Value as u32,
        ..Default::default()
    };
    session
        .read(&[id], TimestampsToReturn::Both, 0.0)
        .await
        .unwrap()
        .remove(0)
}

async fn write(session: &opcua::client::Session, node: &NodeId, value: Variant) -> StatusCode {
    let write = WriteValue {
        node_id: node.clone(),
        attribute_id: AttributeId::Value as u32,
        index_range: Default::default(),
        value: DataValue::value_only(value),
    };
    session.write(&[write]).await.unwrap()[0]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn clients_log_in_as_runtime_users_and_write_what_their_role_allows() {
    let dir = tempfile::tempdir().unwrap();
    let (server_pki, client_pki) = (dir.path().join("pki"), dir.path().join("client"));
    let runtime = Arc::new(FakeRuntime::default());
    runtime
        .values
        .lock()
        .unwrap()
        .insert("MAIN.SPEED".into(), IecValue::Int(42));
    runtime
        .values
        .lock()
        .unwrap()
        .insert("MAIN.SETPOINT".into(), IecValue::Real(20.5));
    let symbols = OpcuaSymbols {
        program: "p1".into(),
        runtime: "org.procerion.runtime".into(),
        symbols: vec![
            symbol("MAIN.SPEED", "INT", false),
            symbol("MAIN.SETPOINT", "REAL", true),
        ],
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let settings = Settings {
        host: "127.0.0.1".into(),
        port: listener.local_addr().unwrap().port(),
        pki: server_pki.clone(),
        writes: true,
        anonymous: false,
        security_none: false,
        interval_ms: 500,
    };
    let (server, handle) = procerion_opcua::build(&settings, &symbols, runtime.clone()).unwrap();
    tokio::spawn(server.run_with(listener));
    let url = settings.endpoint();
    let ns = handle
        .get_namespace_index(procerion_opcua::NAMESPACE)
        .unwrap();
    let (speed, setpoint) = (
        NodeId::new(ns, "MAIN.SPEED"),
        NodeId::new(ns, "MAIN.SETPOINT"),
    );

    // An unknown client is refused, and its certificate waits in rejected to be trusted.
    assert!(connect(&client_pki, &url, user("ola")).await.is_none());
    let rejected: Vec<_> = std::fs::read_dir(server_pki.join("rejected"))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(rejected.len(), 1, "{rejected:?}");
    let name = rejected[0].file_name();
    assert!(name.to_string_lossy().ends_with("].der"), "{name:?}");
    std::fs::rename(rejected[0].path(), server_pki.join("trusted").join(&name)).unwrap();

    // A wrong password and anonymous clients are refused.
    let wrong = IdentityToken::UserName("ola".into(), Password("feil".into()));
    assert!(connect(&client_pki, &url, wrong).await.is_none());
    assert!(connect(&client_pki, &url, IdentityToken::Anonymous)
        .await
        .is_none());

    // A viewer reads but does not write.
    let (viewer, viewer_loop) = connect(&client_pki, &url, user("vera"))
        .await
        .expect("the viewer logs in");
    assert_eq!(read(&viewer, &speed).await.value, Some(Variant::Int16(42)));
    assert_eq!(
        read(&viewer, &setpoint).await.value,
        Some(Variant::Float(20.5))
    );
    assert_eq!(
        write(&viewer, &setpoint, Variant::Float(22.0)).await,
        StatusCode::BadUserAccessDenied
    );
    viewer.disconnect().await.unwrap();
    viewer_loop.abort();

    // An operator writes the writable variable, not the other.
    let (operator, operator_loop) = connect(&client_pki, &url, user("ola"))
        .await
        .expect("the operator logs in");
    assert_eq!(
        write(&operator, &setpoint, Variant::Float(22.0)).await,
        StatusCode::Good
    );
    assert_ne!(
        write(&operator, &speed, Variant::Int16(7)).await,
        StatusCode::Good
    );
    assert_eq!(
        write(&operator, &setpoint, Variant::Boolean(true)).await,
        StatusCode::BadTypeMismatch
    );
    assert_eq!(
        read(&operator, &setpoint).await.value,
        Some(Variant::Float(22.0))
    );
    assert_eq!(
        *runtime.writes.lock().unwrap(),
        vec![("MAIN.SETPOINT".to_owned(), IecValue::Real(22.0))]
    );
    operator.disconnect().await.unwrap();
    operator_loop.abort();
    handle.cancel();
}

/// Without security (only when the setup asks for it) clients may only be anonymous, never send
/// a password; anonymous clients read and never write.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_endpoint_without_security_takes_only_anonymous_readers() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = Arc::new(FakeRuntime::default());
    runtime
        .values
        .lock()
        .unwrap()
        .insert("MAIN.SETPOINT".into(), IecValue::Real(20.5));
    let symbols = OpcuaSymbols {
        program: "p1".into(),
        runtime: "org.procerion.runtime".into(),
        symbols: vec![symbol("MAIN.SETPOINT", "REAL", true)],
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let settings = Settings {
        host: "127.0.0.1".into(),
        port: listener.local_addr().unwrap().port(),
        pki: dir.path().join("pki"),
        writes: true,
        anonymous: true,
        security_none: true,
        interval_ms: 500,
    };
    let (server, handle) = procerion_opcua::build(&settings, &symbols, runtime.clone()).unwrap();
    tokio::spawn(server.run_with(listener));
    let url = settings.endpoint();
    let setpoint = NodeId::new(
        handle
            .get_namespace_index(procerion_opcua::NAMESPACE)
            .unwrap(),
        "MAIN.SETPOINT",
    );
    let client_pki = dir.path().join("client");
    assert!(
        connect_with(&client_pki, &url, user("ola"), SecurityPolicy::None)
            .await
            .is_none()
    );
    let (session, event_loop) = connect_with(
        &client_pki,
        &url,
        IdentityToken::Anonymous,
        SecurityPolicy::None,
    )
    .await
    .expect("anonymous over None");
    assert_eq!(
        read(&session, &setpoint).await.value,
        Some(Variant::Float(20.5))
    );
    assert_eq!(
        write(&session, &setpoint, Variant::Float(1.0)).await,
        StatusCode::BadUserAccessDenied
    );
    assert!(runtime.writes.lock().unwrap().is_empty());
    session.disconnect().await.unwrap();
    event_loop.abort();
    handle.cancel();
}
