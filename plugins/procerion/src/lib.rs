//! Plugin API adapter for the Procerion runtime. Studio talks to this process on stdio; the
//! adapter connects to the runtime's control port (TLS, or plain TCP on loopback for tests),
//! logs in and forwards the plugin API requests. Subscription updates from the runtime are
//! passed on as they arrive. See docs/PROCERION-RUNTIME.md, «Kontrollporten».
/// The adapter's messages in Norwegian, English, German and French (plugin API texts that
/// Studio shows). Installed with the runtime client's catalog at start.
pub const CATALOG: &str = include_str!("translations.tsv");

mod certificate;
pub mod compiler;
mod deploy;
mod extension;
mod update;
use plc_runtime_client::{
    write_frame, Capabilities, ConnectOptions, ErrorKind, FrameDecoder, Probe, RpcError, Snapshot,
    Update, VariableAccess, WriteMode, API_MAJOR, API_MINOR, READ_METHOD, SUBSCRIBE_METHOD,
    UNSUBSCRIBE_METHOD, UPDATE_NOTIFICATION, WRITE_METHOD,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The control protocol version this adapter speaks.
pub const PROTOCOL: u64 = 1;
pub const DEFAULT_PORT: u16 = 7400;
/// Shorter than the host's 20 s, so the host gets an answer instead of killing the adapter.
const REPLY_TIMEOUT: Duration = Duration::from_secs(15);

/// Where the runtime is: `tls://host[:port]`, or `tcp://127.0.0.1[:port]` for local tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
    pub tls: bool,
}

pub fn endpoint(value: &str, allow_loopback_plain: bool) -> Result<Endpoint, RpcError> {
    let malformed = || invalid(procerion_i18n::tr("Use tls://host:port, or tcp://127.0.0.1:port for a local test"));
    let (tls, rest) = if let Some(rest) = value.trim().strip_prefix("tls://") {
        (true, rest)
    } else if let Some(rest) = value.trim().strip_prefix("tcp://") {
        (false, rest)
    } else {
        return Err(malformed());
    };
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    if rest.is_empty() || rest.contains(['/', '@', '?', '#', ' ']) {
        return Err(malformed());
    }
    let (host, port) = if let Some(v6) = rest.strip_prefix('[') {
        let (host, after) = v6.split_once(']').ok_or_else(malformed)?;
        let port = match after {
            "" => None,
            _ => Some(after.strip_prefix(':').ok_or_else(malformed)?),
        };
        (host.to_owned(), port)
    } else {
        match rest.split_once(':') {
            Some((host, port)) => (host.to_owned(), Some(port)),
            None => (rest.to_owned(), None),
        }
    };
    let port = match port {
        Some(port) => port
            .parse::<u16>()
            .ok()
            .filter(|p| *p > 0)
            .ok_or_else(malformed)?,
        None => DEFAULT_PORT,
    };
    if host.is_empty() {
        return Err(malformed());
    }
    let loopback = host == "localhost"
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    if !tls && !(loopback && allow_loopback_plain) {
        return Err(invalid(
            procerion_i18n::tr("TLS is required. Unencrypted tcp:// can only be allowed explicitly for a localhost test"),
        ));
    }
    Ok(Endpoint { host, port, tls })
}

fn invalid(message: impl Into<String>) -> RpcError {
    RpcError::new(ErrorKind::InvalidRequest, message)
}

fn unavailable(message: impl Into<String>) -> RpcError {
    RpcError::new(ErrorKind::Unavailable, message)
}

fn not_connected() -> RpcError {
    RpcError::new(ErrorKind::NotConnected, procerion_i18n::tr("No runtime connected"))
}

/// What the adapter offers before it knows the runtime; status replies replace it.
pub fn capabilities() -> Capabilities {
    Capabilities {
        status: true,
        start_stop: true,
        deploy: true,
        debug: false,
        debug_conditions: false,
        variables: VariableAccess {
            read: true,
            write: true,
            subscribe: true,
            max_symbols: 512,
            min_interval_ms: 10,
            write_modes: vec![WriteMode::Write, WriteMode::Force, WriteMode::Release],
            // Only once the runtime says so in its status (an older runtime cannot).
            strings: false,
        },
        compile: Default::default(),
        points: false,
        // Also from the runtime's status: what it drives and whether it scans.
        fieldbus: Vec::new(),
        scan: false,
        update: false,
        // From the runtime's status too: runtime v0.25.0 records for the scope.
        scope: false,
        scope_trigger: false,
        scope_auto: false,
        life: false,
        data_sources: false,
        mqtt: false,
        mqtt_publish: false,
        url_templates: false,
        users: false,
        certificates: false,
        opcua: false,
        extensions: false,
        signed_updates: false,
        pins: false,
        service_logs: false,
        keep_values: false,
        project_copy: false,
        update_keys: Vec::new(),
        blackbox: false,
        scope_events: false,
        scope_notes: false,
        alarm_saves: false,
        user_notes: false,
        alarm_history: false,
        alarm_erase: false,
        alarm_marks: false,
        retain_reset: false,
        recipes: false,
        configure: vec![],
    }
}

enum Stream {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl Stream {
    fn tcp(&self) -> &TcpStream {
        match self {
            Stream::Plain(tcp) => tcp,
            Stream::Tls(tls) => &tls.sock,
        }
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Stream::Plain(tcp) => tcp.read(buf),
            Stream::Tls(tls) => tls.read(buf),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Stream::Plain(tcp) => tcp.write(buf),
            Stream::Tls(tls) => tls.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Stream::Plain(tcp) => tcp.flush(),
            Stream::Tls(tls) => tls.flush(),
        }
    }
}

fn timed_out(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

fn tls_config(ca_pem: Option<&str>) -> Result<Arc<rustls::ClientConfig>, RpcError> {
    use rustls::pki_types::{pem::PemObject, CertificateDer};
    let mut roots = rustls::RootCertStore::empty();
    match ca_pem.filter(|pem| !pem.trim().is_empty()) {
        Some(pem) => {
            if pem.len() > 64 * 1024 {
                return Err(invalid(procerion_i18n::tr("The CA certificate is too large")));
            }
            let certificates = CertificateDer::pem_slice_iter(pem.as_bytes())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| invalid(procerion_i18n::tr("The CA certificate is not valid PEM")))?;
            if certificates.is_empty() {
                return Err(invalid(procerion_i18n::tr("The CA certificate is not valid PEM")));
            }
            for certificate in certificates {
                roots
                    .add(certificate)
                    .map_err(|_| invalid(procerion_i18n::tr("The CA certificate cannot be used")))?;
            }
        }
        None => roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned()),
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| unavailable(procerion_i18n::tr("Could not create the TLS client")))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// One connection to the control port.
pub(crate) struct Link {
    stream: Stream,
    decoder: FrameDecoder,
    next_id: u64,
    /// What the runtime said about itself in `procerion.hello`.
    pub(crate) remote: Remote,
}

/// The runtime on the other end of a [`Link`].
#[derive(Clone, Debug, Default)]
pub(crate) struct Remote {
    /// Platform, see `procerion_runtime::bundle::current_target`.
    pub(crate) target: String,
    /// The runtime accepts deploys.
    pub(crate) deploy: bool,
    /// Identity of the loaded program; empty when none is.
    pub(crate) program: String,
    /// The runtime's version, for example 0.17.0.
    pub(crate) version: String,
    /// `keep` on procerion.deploy.finish: online change (runtime v0.87.0).
    pub(crate) keep_values: bool,
}

/// How long a network that is gone for a moment (Wi-Fi changing access point, a PLC that
/// has not been heard yet) is tried again. Well inside the host's 20 s for an answer.
const REACH_FOR: Duration = Duration::from_secs(8);

/// Whether the network, not the runtime, is what does not answer.
fn no_contact(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::HostUnreachable | io::ErrorKind::NetworkUnreachable | io::ErrorKind::NetworkDown | io::ErrorKind::TimedOut
    )
}

/// A TCP connection to the runtime; tries again for [`REACH_FOR`] without contact.
pub(crate) fn reach(host: &str, port: u16) -> Result<TcpStream, RpcError> {
    let addresses: Vec<_> = (host, port)
        .to_socket_addrs()
        .map_err(|e| unavailable(procerion_i18n::format("Could not find {}: {}", &[host, &e.to_string()])))?
        .collect();
    reach_with(host, port, REACH_FOR, || {
        let mut last = io::Error::from(io::ErrorKind::AddrNotAvailable);
        for address in &addresses {
            match TcpStream::connect_timeout(address, Duration::from_secs(3)) {
                Ok(stream) => return Ok(stream),
                Err(error) => last = error,
            }
        }
        Err(last)
    })
}

fn reach_with<T>(host: &str, port: u16, time: Duration, mut connect: impl FnMut() -> io::Result<T>) -> Result<T, RpcError> {
    let until = Instant::now() + time;
    loop {
        let error = match connect() {
            Ok(stream) => return Ok(stream),
            Err(error) => error,
        };
        let port = port.to_string();
        if !no_contact(&error) {
            return Err(unavailable(procerion_i18n::format("The runtime does not answer on {}:{}: {}", &[host, &port, &error.to_string()])));
        }
        if Instant::now() >= until {
            return Err(unavailable(procerion_i18n::format(
                "No contact with {}:{}. Check that this PC is on the PLC's network (cable or Wi-Fi) and that the PLC is on. {}",
                &[host, &port, &error.to_string()],
            )));
        }
        std::thread::sleep(Duration::from_millis(300).min(time));
    }
}

impl Link {
    fn open(options: &ConnectOptions) -> Result<Self, RpcError> {
        let endpoint = endpoint(&options.endpoint, options.allow_loopback_http)?;
        let tls = if endpoint.tls {
            Some(tls_config(options.ca_pem.as_deref())?)
        } else {
            None
        };
        let tcp = reach(&endpoint.host, endpoint.port)?;
        let io_error = |e: io::Error| unavailable(procerion_i18n::format("Network error: {}", &[&e.to_string()]));
        tcp.set_nodelay(true).map_err(io_error)?;
        tcp.set_write_timeout(Some(Duration::from_secs(5)))
            .map_err(io_error)?;
        let stream = match tls {
            None => Stream::Plain(tcp),
            Some(config) => {
                let name = rustls::pki_types::ServerName::try_from(endpoint.host.clone())
                    .map_err(|_| invalid(procerion_i18n::tr("Invalid host name for TLS")))?;
                let connection = rustls::ClientConnection::new(config, name)
                    .map_err(|_| unavailable(procerion_i18n::tr("Could not start TLS")))?;
                let mut stream = rustls::StreamOwned::new(connection, tcp);
                stream
                    .sock
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .map_err(io_error)?;
                while stream.conn.is_handshaking() {
                    stream
                        .conn
                        .complete_io(&mut stream.sock)
                        .map_err(|e| match e.kind() {
                            // The runtime takes no more connections (or restarts).
                            io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted | io::ErrorKind::UnexpectedEof => unavailable(
                                procerion_i18n::tr("The runtime closed the connection at once: all its connections may be taken. Close other Studio windows that are connected, or try again in a minute."),
                            ),
                            _ => unavailable(procerion_i18n::format("TLS error: {}", &[&e.to_string()])),
                        })?;
                }
                Stream::Tls(Box::new(stream))
            }
        };
        Ok(Self {
            stream,
            decoder: FrameDecoder::default(),
            next_id: 1,
            remote: Remote::default(),
        })
    }

    /// Sends a request and waits for its reply. Notifications that arrive meanwhile are
    /// added to `notifications`. The outer error is a broken connection.
    pub(crate) fn call(
        &mut self,
        method: &str,
        params: Value,
        notifications: &mut Vec<Value>,
    ) -> io::Result<Result<Value, RpcError>> {
        let id = self.next_id;
        self.next_id += 1;
        write_frame(
            &mut self.stream,
            &json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
        )?;
        let deadline = Instant::now() + REPLY_TIMEOUT;
        loop {
            while let Some(message) = self.decoder.frame()? {
                if message.get("id").and_then(Value::as_u64) == Some(id) {
                    return Ok(match message.get("error") {
                        Some(error) => Err(RpcError::from_json(error)),
                        None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
                    });
                }
                if message.get("id").is_none() {
                    notifications.push(message);
                }
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    procerion_i18n::tr("the runtime did not answer in time"),
                ));
            }
            self.receive(left)?;
        }
    }

    /// Reads what has arrived within `wait`. `Ok(false)`: nothing arrived.
    fn receive(&mut self, wait: Duration) -> io::Result<bool> {
        let mut buffer = [0; 16 * 1024];
        self.stream
            .tcp()
            .set_read_timeout(Some(wait.max(Duration::from_millis(1))))?;
        match self.stream.read(&mut buffer) {
            Ok(0) => Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                procerion_i18n::tr("the runtime closed the connection"),
            )),
            Ok(n) => {
                self.decoder.push(&buffer[..n]);
                Ok(true)
            }
            Err(error) if timed_out(&error) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Notifications that have arrived within `wait`.
    fn poll(&mut self, wait: Duration) -> io::Result<Vec<Value>> {
        let mut notifications = Vec::new();
        if self.receive(wait)? {
            while let Some(message) = self.decoder.frame()? {
                if message.get("id").is_none() {
                    notifications.push(message);
                }
            }
        }
        Ok(notifications)
    }
}

#[derive(Default)]
pub struct Adapter {
    initialized: bool,
    link: Option<Link>,
    /// Open subscriptions and the sequence number of their latest update, so a lost
    /// connection can end them with a final update.
    open: BTreeMap<String, u64>,
    builds: compiler::Builds,
    deployments: deploy::Deployments,
}

impl Adapter {
    pub fn new(builds: compiler::Builds) -> Self {
        Self {
            builds,
            ..Default::default()
        }
    }

    pub fn is_connected(&self) -> bool {
        self.link.is_some()
    }

    /// Runs a deploy step on the link; a broken connection ends the session and makes the
    /// outcome unknown to the host.
    fn deploy_step(
        &mut self,
        notifications: &mut Vec<Value>,
        step: impl FnOnce(
            &mut deploy::Deployments,
            &mut Link,
            &mut Vec<Value>,
        ) -> io::Result<Result<Value, RpcError>>,
    ) -> Result<Value, RpcError> {
        let link = self.link.as_mut().ok_or_else(not_connected)?;
        let mut arrived = Vec::new();
        let outcome = step(&mut self.deployments, link, &mut arrived);
        self.forward(arrived, notifications);
        match outcome {
            Ok(result) => result,
            Err(error) => {
                self.lost(&error.to_string(), notifications);
                Err(unavailable(procerion_i18n::format("The connection to the runtime broke during the upload: {}", &[&error.to_string()])))
            }
        }
    }

    /// Answers one host request. `notifications` gets the `runtime.update` messages to send
    /// before the reply.
    pub fn dispatch(
        &mut self,
        method: &str,
        params: Value,
        notifications: &mut Vec<Value>,
    ) -> Result<Value, RpcError> {
        if method == "plugin.initialize" {
            if params.pointer("/api/major").and_then(Value::as_u64) != Some(API_MAJOR) {
                return Err(RpcError::new(
                    ErrorKind::Unsupported,
                    "Uforenlig plugin-API",
                ));
            }
            self.initialized = true;
            let toolchains = self.builds.toolchains();
            return Ok(json!({
                "api": {"major": API_MAJOR, "minor": API_MINOR},
                "roles": if toolchains.is_empty() { json!(["runtime"]) } else { json!(["runtime", "compiler"]) },
                "capabilities": Capabilities {
                    compile: plc_runtime_client::Compile {
                        package_files: if toolchains.is_empty() {
                            Vec::new()
                        } else {
                            procerion_runtime::bundle::EXTRAS.iter().map(|n| n.to_string()).collect()
                        },
                        toolchains,
                    },
                    ..capabilities()
                },
            }));
        }
        if !self.initialized {
            return Err(invalid(procerion_i18n::tr("The adapter is not initialized")));
        }
        let encode = |value: Result<Value, serde_json::Error>| {
            value.map_err(|_| RpcError::from(procerion_i18n::tr("Could not encode the answer")))
        };
        let parse_error =
            |what: &str, error: serde_json::Error| invalid(procerion_i18n::format("Invalid {}: {}", &[what, &error.to_string()]));
        match method {
            plc_runtime_client::BUILD_METHOD => {
                let request = serde_json::from_value(params)
                    .map_err(|e| parse_error(procerion_i18n::tr("build request"), e))?;
                return encode(serde_json::to_value(self.builds.start(request)?));
            }
            plc_runtime_client::BUILD_OPERATION_METHOD => {
                let request = serde_json::from_value(params)
                    .map_err(|e| parse_error(procerion_i18n::tr("operation request"), e))?;
                return encode(serde_json::to_value(self.builds.poll(request)?));
            }
            plc_runtime_client::PREPARE_METHOD => {
                let request = serde_json::from_value(params)
                    .map_err(|e| parse_error(procerion_i18n::tr("upload request"), e))?;
                let link = self.link.as_ref().ok_or_else(not_connected)?;
                return encode(serde_json::to_value(
                    self.deployments.prepare(link, request)?,
                ));
            }
            plc_runtime_client::COMMIT_METHOD => {
                let request = serde_json::from_value(params)
                    .map_err(|e| parse_error(procerion_i18n::tr("upload request"), e))?;
                return self.deploy_step(notifications, |deployments, link, arrived| {
                    Ok(deployments
                        .commit(link, request, arrived)?
                        .and_then(|op| encode(serde_json::to_value(op))))
                });
            }
            plc_runtime_client::OPERATION_METHOD => {
                let request = serde_json::from_value(params)
                    .map_err(|e| parse_error(procerion_i18n::tr("operation request"), e))?;
                return self.deploy_step(notifications, |deployments, link, arrived| {
                    Ok(deployments
                        .poll(link, request, arrived)?
                        .and_then(|op| encode(serde_json::to_value(op))))
                });
            }
            _ => {}
        }
        match method {
            plc_runtime_client::certificate::CERTIFICATE_METHOD => {
                // Before any login: what the runtime presents, so the user can trust it.
                let request: plc_runtime_client::certificate::CertificateRequest =
                    serde_json::from_value(params).map_err(|e| parse_error(procerion_i18n::tr("certificate request"), e))?;
                return encode(serde_json::to_value(certificate::fetch(&request.endpoint)?));
            }
            "runtime.probe" => {
                let options: ConnectOptions = serde_json::from_value(params)
                    .map_err(|_| invalid(procerion_i18n::tr("Invalid connection options")))?;
                let mut link = Link::open(&options)?;
                let runtime = hello(&mut link)?;
                return serde_json::to_value(Probe {
                    version: runtime,
                    test_server: false,
                    needs_setup: false,
                })
                .map_err(|_| procerion_i18n::tr("Could not encode the first-time status").into());
            }
            "runtime.connect" => {
                // A new connection ends every subscription without notice (plugin API).
                self.deployments.clear();
                self.link = None;
                self.open.clear();
                let options: ConnectOptions = serde_json::from_value(params)
                    .map_err(|_| invalid(procerion_i18n::tr("Invalid connection options")))?;
                if options.username.is_empty() || options.password.is_empty() {
                    return Err(invalid(procerion_i18n::tr("Enter user name and password")));
                }
                let mut link = Link::open(&options)?;
                hello(&mut link)?;
                let login = json!({"username": options.username, "password": options.password});
                let reply = link
                    .call("procerion.login", login, &mut Vec::new())
                    .map_err(|e| unavailable(procerion_i18n::format("The connection to the runtime broke: {}", &[&e.to_string()])))??;
                let snapshot: Snapshot = serde_json::from_value(reply.clone())
                    .map_err(|_| procerion_i18n::tr("The runtime answered with an invalid status"))?;
                self.link = Some(link);
                return serde_json::to_value(snapshot)
                    .map_err(|_| procerion_i18n::tr("Could not encode the runtime status").into());
            }
            plc_runtime_client::extensions::INSTALL_METHOD => {
                #[derive(serde::Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Params {
                    file: std::path::PathBuf,
                }
                let params: Params = serde_json::from_value(params).map_err(|e| parse_error(procerion_i18n::tr("extension"), e))?;
                let link = self.link.as_mut().ok_or_else(not_connected)?;
                let mut arrived = Vec::new();
                let outcome = extension::send(link, &params.file, &mut arrived);
                self.forward(arrived, notifications);
                return outcome.map_err(|e| unavailable(procerion_i18n::format("The connection to the runtime broke: {}", &[&e.to_string()])))?;
            }
            plc_runtime_client::UPDATE_METHOD => {
                #[derive(serde::Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Params {
                    dir: std::path::PathBuf,
                }
                let params: Params = serde_json::from_value(params).map_err(|e| parse_error(procerion_i18n::tr("update"), e))?;
                let link = self.link.as_mut().ok_or_else(not_connected)?;
                let mut arrived = Vec::new();
                let outcome = update::send(link, &params.dir, &mut arrived);
                self.forward(arrived, notifications);
                let result = outcome.map_err(|e| unavailable(procerion_i18n::format("The connection to the runtime broke: {}", &[&e.to_string()])))??;
                // The runtime restarts: this connection ends with it.
                if result.get("restarting").and_then(Value::as_bool) == Some(true) {
                    self.link = None;
                    self.open.clear();
                }
                return Ok(result);
            }
            "runtime.createFirstUser" => {
                return Err(RpcError::new(
                    ErrorKind::Unsupported,
                    procerion_i18n::tr("The Procerion runtime gets its user and password from its environment (PROCERION_RUNTIME_USER and PROCERION_RUNTIME_PASSWORD)"),
                ))
            }
            "runtime.status" | "runtime.start" | "runtime.stop" | READ_METHOD
            | WRITE_METHOD | SUBSCRIBE_METHOD | UNSUBSCRIBE_METHOD
            | plc_runtime_client::bus::SCAN_METHOD
            | plc_runtime_client::bus::CONFIGURE_METHOD
            | plc_runtime_client::scope::SCOPE_START_METHOD
            | plc_runtime_client::scope::SCOPE_READ_METHOD
            | plc_runtime_client::scope::SCOPE_STOP_METHOD
            | plc_runtime_client::scope::SCOPE_NOTE_METHOD
            | plc_runtime_client::blackbox::BLACKBOX_LIST_METHOD
            | plc_runtime_client::blackbox::BLACKBOX_GET_METHOD
            | plc_runtime_client::blackbox::BLACKBOX_SAVE_METHOD
            | plc_runtime_client::blackbox::BLACKBOX_DELETE_METHOD
            | plc_runtime_client::alarms::ALARM_HISTORY_METHOD
            | plc_runtime_client::alarms::ALARM_ERASE_METHOD
            | plc_runtime_client::RETAIN_RESET_METHOD
            | plc_runtime_client::recipes::RECIPE_LIST_METHOD
            | plc_runtime_client::datasources::STATUS_METHOD
            | plc_runtime_client::datasources::SECRET_LIST_METHOD
            | plc_runtime_client::datasources::SECRET_SET_METHOD
            | plc_runtime_client::users::USERS_LIST_METHOD
            | plc_runtime_client::users::USERS_SET_METHOD
            | plc_runtime_client::users::USERS_DELETE_METHOD
            | plc_runtime_client::users::PASSWORD_METHOD
            | plc_runtime_client::users::USERS_VERIFY_METHOD
            | plc_runtime_client::certificate::CERTIFICATES_LIST_METHOD
            | plc_runtime_client::certificate::CERTIFICATES_RENEW_METHOD
            | plc_runtime_client::certificate::CERTIFICATES_REQUEST_METHOD
            | plc_runtime_client::certificate::CERTIFICATES_INSTALL_METHOD
            | plc_runtime_client::certificate::CERTIFICATES_TRUST_METHOD
            | plc_runtime_client::certificate::CERTIFICATES_REJECT_METHOD
            | plc_runtime_client::certificate::CERTIFICATES_DELETE_METHOD
            | plc_runtime_client::extensions::LIST_METHOD
            | plc_runtime_client::extensions::REMOVE_METHOD
            | plc_runtime_client::SERVICE_LOG_METHOD
            | plc_runtime_client::project_copy::GET_METHOD
            | plc_runtime_client::debug::SET_METHOD
            | plc_runtime_client::debug::STATE_METHOD
            | plc_runtime_client::debug::RESUME_METHOD
            | procerion_runtime::hmi::TOKEN_METHOD => {}
            _ => {
                return Err(RpcError::new(
                    ErrorKind::Unsupported,
                    procerion_i18n::tr("The action is not supported by the adapter"),
                ))
            }
        }
        let subscription = params
            .get("subscription")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let link = self.link.as_mut().ok_or_else(not_connected)?;
        let mut arrived = Vec::new();
        let outcome = link.call(method, params, &mut arrived);
        self.forward(arrived, notifications);
        let result = match outcome {
            Ok(result) => result,
            Err(error) => {
                self.lost(&error.to_string(), notifications);
                return Err(unavailable(procerion_i18n::format("The connection to the runtime broke: {}", &[&error.to_string()])));
            }
        };
        match (&result, method, subscription) {
            (Ok(_), SUBSCRIBE_METHOD, Some(id)) => {
                self.open.insert(id, 0);
            }
            (_, UNSUBSCRIBE_METHOD, Some(id)) => {
                self.open.remove(&id);
            }
            (Err(error), _, _) if error.ends_session() => {
                self.link = None;
                self.open.clear();
            }
            _ => {}
        }
        result
    }

    /// Notifications from the runtime that arrived within `wait`, ready to send.
    pub fn poll(&mut self, wait: Duration) -> Vec<Value> {
        let mut notifications = Vec::new();
        let Some(link) = self.link.as_mut() else {
            return notifications;
        };
        match link.poll(wait) {
            Ok(arrived) => self.forward(arrived, &mut notifications),
            Err(error) => self.lost(&error.to_string(), &mut notifications),
        }
        notifications
    }

    /// Passes on subscription updates and keeps track of which subscriptions are open.
    fn forward(&mut self, arrived: Vec<Value>, notifications: &mut Vec<Value>) {
        for message in arrived {
            if message.get("method").and_then(Value::as_str) != Some(UPDATE_NOTIFICATION) {
                continue;
            }
            let Some(update) = message
                .get("params")
                .and_then(|p| serde_json::from_value::<Update>(p.clone()).ok())
            else {
                continue;
            };
            if update.error.is_some() {
                self.open.remove(&update.subscription);
            } else if let Some(seq) = self.open.get_mut(&update.subscription) {
                *seq = update.seq;
            }
            notifications.push(message);
        }
    }

    /// The connection broke: end every open subscription with a final update.
    fn lost(&mut self, reason: &str, notifications: &mut Vec<Value>) {
        self.link = None;
        let error = unavailable(procerion_i18n::format("The connection to the runtime broke: {}", &[reason]));
        for (subscription, seq) in std::mem::take(&mut self.open) {
            let update = Update {
                subscription,
                seq: seq + 1,
                skipped: 0,
                program: None,
                values: Vec::new(),
                error: Some(error.to_json()),
                scans: None,
            };
            notifications
                .push(json!({"jsonrpc":"2.0","method":UPDATE_NOTIFICATION,"params":update}));
        }
    }
}

/// Checks that the runtime speaks this protocol and returns its version text.
fn hello(link: &mut Link) -> Result<String, RpcError> {
    let reply = link
        .call("procerion.hello", json!({}), &mut Vec::new())
        .map_err(|e| unavailable(procerion_i18n::format("The runtime did not answer: {}", &[&e.to_string()])))??;
    if reply.get("protocol").and_then(Value::as_u64) != Some(PROTOCOL)
        || reply.pointer("/api/major").and_then(Value::as_u64) != Some(API_MAJOR)
    {
        return Err(RpcError::new(
            ErrorKind::Unsupported,
            procerion_i18n::tr("The runtime uses a different protocol version than the adapter"),
        ));
    }
    let text = |key: &str| {
        reply
            .get(key)
            .and_then(Value::as_str)
            .filter(|v| v.len() <= 128)
            .map(str::to_owned)
    };
    let runtime = text("runtime").ok_or(procerion_i18n::tr("The runtime did not give its version"))?;
    link.remote = Remote {
        target: text("target").unwrap_or_default(),
        deploy: reply.get("deploy").and_then(Value::as_bool) == Some(true),
        program: text("program").unwrap_or_default(),
        version: runtime.clone(),
        keep_values: reply.get("keep_values").and_then(Value::as_bool) == Some(true),
    };
    Ok(runtime)
}

#[cfg(test)]
mod tests {
    use super::*;
    const CATALOG_UNDER_TEST: &str = CATALOG;

    #[test]
    fn a_network_that_is_gone_for_a_moment_is_tried_again() {
        let mut tries = 0;
        let reached = reach_with("192.168.10.90", 7400, Duration::from_secs(5), || {
            tries += 1;
            if tries < 3 { Err(io::ErrorKind::HostUnreachable.into()) } else { Ok(tries) }
        });
        assert_eq!(reached.unwrap(), 3);

        // Gone for good: what to check, with the address.
        let error = reach_with::<()>("192.168.10.90", 7400, Duration::from_millis(20), || Err(io::ErrorKind::HostUnreachable.into())).unwrap_err();
        assert!(error.message.contains("192.168.10.90:7400") && error.message.contains("Wi-Fi"), "{}", error.message);

        // A PLC that answers without a runtime on the port is said at once.
        let mut tries = 0;
        let error = reach_with::<()>("192.168.10.90", 7400, Duration::from_secs(60), || {
            tries += 1;
            Err(io::ErrorKind::ConnectionRefused.into())
        })
        .unwrap_err();
        assert!(tries == 1 && !error.message.contains("Wi-Fi"), "{}", error.message);
    }

    /// Every text the crate translates has a row in its catalog, and the catalog is valid.
    #[test]
    fn every_translated_text_has_a_catalog_row() {
        procerion_i18n::validate(CATALOG_UNDER_TEST).unwrap();
        let mut missing = Vec::new();
        for source in [include_str!("certificate.rs"), include_str!("compiler.rs"), include_str!("deploy.rs"), include_str!("lib.rs"), include_str!("main.rs"), include_str!("update.rs")] {
            missing.extend(procerion_i18n::missing_rows(CATALOG_UNDER_TEST, source));
        }
        assert!(missing.is_empty(), "texts without a catalog row: {missing:?}");
    }

    #[test]
    fn endpoints_need_tls_except_on_loopback_when_allowed() {
        assert_eq!(
            endpoint("tls://plc.local", false).unwrap(),
            Endpoint {
                host: "plc.local".into(),
                port: DEFAULT_PORT,
                tls: true
            }
        );
        assert_eq!(endpoint("tls://10.0.0.5:7401/", false).unwrap().port, 7401);
        assert_eq!(endpoint("tls://[::1]:7402", false).unwrap().host, "::1");
        assert!(endpoint("tcp://127.0.0.1:7400", true).is_ok());
        assert!(endpoint("tcp://localhost", true).is_ok());
        for bad in [
            "tcp://127.0.0.1:7400",
            "tcp://10.0.0.5:7400",
            "https://plc.local",
            "tls://user@plc.local",
            "tls://plc.local/api",
            "tls://plc.local:0",
            "tls://plc.local:x",
            "tls://",
        ] {
            let allow = bad != "tcp://127.0.0.1:7400";
            assert!(endpoint(bad, allow).is_err(), "{bad}");
        }
    }

    #[test]
    fn requests_before_initialize_and_connect_are_refused() {
        let mut adapter = Adapter::default();
        let mut out = Vec::new();
        assert!(adapter
            .dispatch("runtime.status", json!({}), &mut out)
            .is_err());
        adapter
            .dispatch(
                "plugin.initialize",
                json!({"api":{"major":1,"minor":6}}),
                &mut out,
            )
            .unwrap();
        assert_eq!(
            adapter.dispatch("runtime.status", json!({}), &mut out),
            Err(not_connected())
        );
        assert_eq!(
            adapter
                .dispatch("runtime.rollback", json!({}), &mut out)
                .unwrap_err()
                .kind,
            Some(ErrorKind::Unsupported)
        );
        let prepare = json!({"artifact": {"path": "program.prcpkg", "sha256": "a".repeat(64), "program": "a".repeat(32)}});
        assert_eq!(
            adapter.dispatch("runtime.prepare", prepare, &mut out),
            Err(not_connected())
        );
        assert_eq!(
            adapter
                .dispatch("runtime.prepare", json!({}), &mut out)
                .unwrap_err()
                .kind,
            Some(ErrorKind::InvalidRequest)
        );
    }
}
