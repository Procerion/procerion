//! The OPC UA server on the PLC (runtime v0.73.0): the program's variables over OPC UA, beside
//! the Procerion runtime.
//!
//! The runtime starts this process when the program package carries `opcua.json`. The server
//! offers the variables the runtime wrote to `opcua-symbols.json` in a folder per part of their
//! path (`PLC/MAIN/Pump/Speed`), each with the OPC UA data type of its IEC type. A client logs
//! in with the user name and password of a user of the runtime; the runtime checks them and the
//! client gets that user's role. Viewers read and subscribe; operators and above also write
//! the variables the symbol configuration lets them write, when the setup allows writing.
//! Anonymous clients are viewers, and only when the setup allows them.
//!
//! Endpoints sign and encrypt (Basic256Sha256, Aes128Sha256RsaOaep, Aes256Sha256RsaPss); one
//! without security is offered only when the setup asks for it, and takes only anonymous clients,
//! since a password would travel unprotected there. Client certificates must be trusted: an
//! unknown one lands in the certificate store's `rejected` folder, and an administrator trusts
//! it from Studio's Certificates card.
pub mod link;
pub mod values;

use opcua::crypto::SecurityPolicy;
use opcua::nodes::{ObjectBuilder, VariableBuilder};
use opcua::server::address_space::AccessLevel;
use opcua::server::authenticator::{
    user_pass_security_policy_id, AuthManager, Password, UserToken,
};
use opcua::server::diagnostics::NamespaceMetadata;
use opcua::server::node_manager::memory::{simple_node_manager, SimpleNodeManager};
use opcua::server::{ServerBuilder, ServerEndpoint, ServerHandle};
use opcua::types::{
    DataValue, DateTime, Error, LocalizedText, MessageSecurityMode, NodeId, ObjectId,
    QualifiedName, StatusCode, UAString, UserTokenPolicy, UserTokenType,
};
use plc_runtime_client::opcua::OpcuaSymbols;
pub use plc_runtime_client::users::{Level, Login};
use plc_runtime_client::IecValue;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// The namespace of the program's variables.
pub const NAMESPACE: &str = "urn:procerion:plc";
/// The folder under Objects that holds them.
pub const ROOT: &str = "PLC";
const ROOT_ID: &str = "procerion:plc";

/// A variable's value as the server knows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Good(IecValue, SystemTime),
    /// Connected, no value yet.
    Waiting,
    /// The runtime cannot be reached, and why.
    Unreachable(String),
    /// Not a variable the server offers.
    Missing,
}

/// What the server needs from the runtime. The real one is [`link::RuntimeLink`].
pub trait Runtime: Send + Sync + 'static {
    fn value(&self, path: &str) -> Value;
    /// Writes a value; only the variables marked writable.
    fn write(&self, path: &str, value: IecValue) -> Result<(), String>;
    /// The login of a person's user name and password, or none. May take a second.
    fn verify(&self, name: &str, password: &str) -> Option<Login>;
}

/// How the server runs.
#[derive(Clone, Debug)]
pub struct Settings {
    /// The name or address clients reach the PLC at; in the endpoint addresses and the
    /// application certificate.
    pub host: String,
    pub port: u16,
    /// The certificate store's folder: the server's own certificate under `own` and `private`,
    /// the clients' under `trusted` and `rejected`.
    pub pki: PathBuf,
    pub writes: bool,
    pub anonymous: bool,
    pub security_none: bool,
    /// The shortest sampling interval offered to clients, in ms.
    pub interval_ms: u32,
}

impl Settings {
    /// The address clients connect to.
    pub fn endpoint(&self) -> String {
        let host = if self.host.contains(':') && !self.host.starts_with('[') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        format!("opc.tcp://{host}:{}/", self.port)
    }

    fn application_uri(&self) -> String {
        format!("urn:procerion:runtime:{}", self.host)
    }
}

/// Logins checked by the runtime; each client's role decides what it may write.
struct Logins {
    runtime: Arc<dyn Runtime>,
    anonymous: bool,
    writes: bool,
    /// The role of each logged-in user, by token.
    levels: Mutex<HashMap<String, Level>>,
}

impl Logins {
    fn level(&self, token: &UserToken) -> Level {
        if token.is_anonymous() {
            return Level::Viewer;
        }
        self.levels
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&token.0)
            .copied()
            .unwrap_or(Level::Viewer)
    }
}

fn secured(endpoint: &ServerEndpoint) -> bool {
    endpoint.security_policy() != SecurityPolicy::None
}

#[async_trait::async_trait]
impl AuthManager for Logins {
    async fn authenticate_anonymous_token(&self, _endpoint: &ServerEndpoint) -> Result<(), Error> {
        if self.anonymous {
            Ok(())
        } else {
            Err(Error::new(
                StatusCode::BadIdentityTokenRejected,
                "Log in with a user name",
            ))
        }
    }

    async fn authenticate_username_identity_token(
        &self,
        endpoint: &ServerEndpoint,
        username: &str,
        password: &Password,
    ) -> Result<UserToken, Error> {
        if !secured(endpoint) {
            return Err(Error::new(
                StatusCode::BadIdentityTokenRejected,
                "A password is only taken over an encrypted endpoint",
            ));
        }
        let runtime = self.runtime.clone();
        let (name, secret) = (username.to_owned(), password.get().to_owned());
        let login = tokio::task::spawn_blocking(move || runtime.verify(&name, &secret))
            .await
            .ok()
            .flatten();
        let Some(login) = login else {
            return Err(Error::new(
                StatusCode::BadUserAccessDenied,
                "Wrong user name or password",
            ));
        };
        let token = format!("user:{}", login.name);
        eprintln!(
            "procerion-opcua: {:?} logged in as {}",
            login.name,
            login.level.key()
        );
        self.levels
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(token.clone(), login.level);
        Ok(UserToken(token))
    }

    fn effective_user_access_level(
        &self,
        token: &UserToken,
        level: AccessLevel,
        _node: &NodeId,
    ) -> AccessLevel {
        if self.writes && self.level(token) >= Level::Operator {
            level
        } else {
            level & !AccessLevel::CURRENT_WRITE
        }
    }

    fn user_token_policies(&self, endpoint: &ServerEndpoint) -> Vec<UserTokenPolicy> {
        let mut policies = Vec::new();
        if self.anonymous {
            policies.push(UserTokenPolicy {
                policy_id: UAString::from("anonymous"),
                token_type: UserTokenType::Anonymous,
                issued_token_type: UAString::null(),
                issuer_endpoint_url: UAString::null(),
                security_policy_uri: UAString::null(),
            });
        }
        if secured(endpoint) {
            policies.push(UserTokenPolicy {
                policy_id: user_pass_security_policy_id(endpoint),
                token_type: UserTokenType::UserName,
                issued_token_type: UAString::null(),
                issuer_endpoint_url: UAString::null(),
                security_policy_uri: UAString::null(),
            });
        }
        policies
    }
}

/// The folders a variable's path makes: `MAIN.Pump[2].Speed` → `MAIN`, `MAIN.Pump[2]`.
fn parents(path: &str) -> Vec<(String, String)> {
    let parts: Vec<&str> = path.split('.').collect();
    (1..parts.len())
        .map(|n| (parts[..n].join("."), parts[n - 1].to_owned()))
        .collect()
}

fn leaf(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// Builds the server: its endpoints, the logins, and the variables with their read and write
/// callbacks. Run it with [`opcua::server::Server::run_with`] on a listener of
/// `0.0.0.0:<port>`.
pub fn build(
    settings: &Settings,
    symbols: &OpcuaSymbols,
    runtime: Arc<dyn Runtime>,
) -> Result<(opcua::server::Server, ServerHandle), String> {
    let logins = Arc::new(Logins {
        runtime: runtime.clone(),
        anonymous: settings.anonymous,
        writes: settings.writes,
        levels: Mutex::new(HashMap::new()),
    });
    let none: &[&str] = &[];
    let mut builder = ServerBuilder::new()
        .application_name("Procerion runtime")
        .application_uri(settings.application_uri())
        .product_uri("urn:procerion:runtime")
        .build_info(opcua::types::BuildInfo {
            product_uri: "urn:procerion:runtime".into(),
            manufacturer_name: "Procerion".into(),
            product_name: "Procerion runtime".into(),
            software_version: env!("CARGO_PKG_VERSION").into(),
            build_number: env!("CARGO_PKG_VERSION").into(),
            build_date: DateTime::now(),
        })
        .with_node_manager(simple_node_manager(
            NamespaceMetadata {
                namespace_uri: NAMESPACE.into(),
                ..Default::default()
            },
            "procerion",
        ))
        .with_authenticator(logins)
        .pki_dir(&settings.pki)
        .certificate_path("own/cert.der")
        .private_key_path("private/private.pem")
        .create_sample_keypair(true)
        .trust_client_certs(false)
        .host(settings.host.clone())
        .port(settings.port)
        .discovery_urls(vec![settings.endpoint()])
        .max_sessions(32);
    for (id, policy) in [
        ("basic256sha256", SecurityPolicy::Basic256Sha256),
        ("aes128sha256rsaoaep", SecurityPolicy::Aes128Sha256RsaOaep),
        ("aes256sha256rsapss", SecurityPolicy::Aes256Sha256RsaPss),
    ] {
        builder =
            builder.add_endpoint(id, ("/", policy, MessageSecurityMode::SignAndEncrypt, none));
    }
    if settings.security_none {
        builder = builder.add_endpoint(
            "none",
            ("/", SecurityPolicy::None, MessageSecurityMode::None, none),
        );
    }
    builder = builder.default_endpoint("basic256sha256");
    builder.limits_mut().subscriptions.min_sampling_interval_ms =
        f64::from(settings.interval_ms.max(100));
    let (server, handle) = builder.build()?;
    let manager = handle
        .node_managers()
        .get_of_type::<SimpleNodeManager>()
        .ok_or("the node manager is missing")?;
    let ns = handle
        .get_namespace_index(NAMESPACE)
        .ok_or("the namespace is missing")?;
    let root = NodeId::new(ns, ROOT_ID);
    {
        let mut space = manager.address_space().write();
        ObjectBuilder::new(&root, QualifiedName::new(ns, ROOT), ROOT)
            .is_folder()
            .organized_by(ObjectId::ObjectsFolder)
            .insert(&mut *space);
        let mut folders = BTreeSet::new();
        for offered in &symbols.symbols {
            let path = &offered.symbol.path;
            let Some(data_type) = values::data_type(&offered.symbol.kind) else {
                continue;
            };
            let mut parent = root.clone();
            for (id, name) in parents(path) {
                let node = NodeId::new(ns, id.as_str());
                if folders.insert(id.clone()) {
                    ObjectBuilder::new(&node, QualifiedName::new(ns, name.as_str()), name.as_str())
                        .is_folder()
                        .organized_by(parent.clone())
                        .insert(&mut *space);
                }
                parent = node;
            }
            let writable = settings.writes && offered.writable;
            let access = if writable {
                AccessLevel::CURRENT_READ | AccessLevel::CURRENT_WRITE
            } else {
                AccessLevel::CURRENT_READ
            };
            let node = NodeId::new(ns, path.as_str());
            VariableBuilder::new(
                &node,
                QualifiedName::new(ns, leaf(path)),
                LocalizedText::from(leaf(path)),
            )
            .data_type(data_type)
            .value_rank(-1)
            .access_level(access)
            .user_access_level(access)
            .minimum_sampling_interval(f64::from(settings.interval_ms))
            .organized_by(parent)
            .insert(&mut *space);
        }
    }
    let callbacks = manager.inner();
    for offered in &symbols.symbols {
        if values::data_type(&offered.symbol.kind).is_none() {
            continue;
        }
        let node = NodeId::new(ns, offered.symbol.path.as_str());
        let (path, source) = (offered.symbol.path.clone(), runtime.clone());
        callbacks.add_read_callback(node.clone(), move |_, _, _| {
            Ok(data_value(source.value(&path)))
        });
        if settings.writes && offered.writable {
            let (path, kind, target) = (
                offered.symbol.path.clone(),
                offered.symbol.kind.clone(),
                runtime.clone(),
            );
            callbacks.add_write_callback(node, move |value, range| {
                if range.has_range() {
                    return StatusCode::BadIndexRangeInvalid;
                }
                let Some(variant) = value.value else {
                    return StatusCode::BadTypeMismatch;
                };
                let value = match values::iec(&kind, &variant) {
                    Ok(value) => value,
                    Err(_) => return StatusCode::BadTypeMismatch,
                };
                match target.write(&path, value) {
                    Ok(()) => StatusCode::Good,
                    Err(error) => {
                        eprintln!("procerion-opcua: writing {path} failed: {error}");
                        StatusCode::BadCommunicationError
                    }
                }
            });
        }
    }
    Ok((server, handle))
}

fn data_value(value: Value) -> DataValue {
    match value {
        Value::Good(value, at) => {
            let mut data = DataValue::new_now(values::variant(&value));
            data.source_timestamp = Some(DateTime::from(chrono_time(at)));
            data
        }
        Value::Waiting => DataValue {
            status: Some(StatusCode::BadWaitingForInitialData),
            server_timestamp: Some(DateTime::now()),
            ..Default::default()
        },
        Value::Unreachable(_) => DataValue {
            status: Some(StatusCode::BadCommunicationError),
            server_timestamp: Some(DateTime::now()),
            ..Default::default()
        },
        Value::Missing => DataValue {
            status: Some(StatusCode::BadNodeIdUnknown),
            ..Default::default()
        },
    }
}

fn chrono_time(at: SystemTime) -> opcua::types::DateTimeUtc {
    opcua::types::DateTimeUtc::from(at)
}

/// Lets only the runtime's user read the server's private key and its folder.
pub fn keep_key_private(pki: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let private = pki.join("private");
        let _ = std::fs::set_permissions(&private, std::fs::Permissions::from_mode(0o700));
        let _ = std::fs::set_permissions(
            private.join("private.pem"),
            std::fs::Permissions::from_mode(0o600),
        );
    }
    #[cfg(not(unix))]
    let _ = pki;
}
