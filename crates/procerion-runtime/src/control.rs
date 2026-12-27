//! The control port: the network side of the plugin API (docs/PROCERION-RUNTIME.md,
//! «Kontrollporten»). Studio's adapter connects here over TLS, logs in and then sends plugin
//! API requests (`runtime.status`, `start`, `stop`, `read`, `subscribe`, `unsubscribe`) with
//! the same JSON-RPC framing as on stdio; subscriptions come back as `runtime.update`.
//!
//! The scan thread never waits for the network: reads are queued and answered between two
//! scans ([`crate::scan::ReadQueue`]), so all values in one answer come from the same scan.
use plc_runtime_client::debug::DebugState;
use crate::program::{Program, Variable};
use crate::run_switch::Position;
use crate::scan::{Guard, Running, Scanner, Status};
use plc_runtime_client::scope::{
    ScopeData, ScopeNote, ScopeRead, ScopeTrigger, ScopeStart, ScopeStarted, ScopeStop, MAX_SCOPE_READ,
    SCOPE_NOTE_METHOD, SCOPE_READ_METHOD, SCOPE_START_METHOD, SCOPE_STOP_METHOD,
};
use plc_runtime_client::{
    validate_symbols, write_frame, Capabilities, ErrorKind, FrameDecoder, IecValue, ReadRequest,
    ReadResult, Reading, RpcError, RunState, Sampler, Snapshot, Symbol, Unsubscribe,
    VariableAccess, WriteMode, WriteRequest, WriteResult, SUBSCRIBE_METHOD, UNSUBSCRIBE_METHOD,
    UPDATE_NOTIFICATION,
};
use plc_runtime_client::users::{Level, Login, Source};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Version of the control protocol: login and vendor methods. Plugin API methods follow the
/// plugin API's own version.
pub const PROTOCOL: u64 = 1;
pub const HELLO_METHOD: &str = "procerion.hello";
pub const LOGIN_METHOD: &str = "procerion.login";
pub const SCAN_STATUS_METHOD: &str = "procerion.scanStatus";
/// Symbols per read and per subscription.
pub const MAX_SYMBOLS: usize = 512;
/// Shortest subscription interval.
pub const MIN_INTERVAL_MS: u32 = 10;
/// Subscriptions per connection.
pub const MAX_SUBSCRIPTIONS: usize = 8;
/// Connections from other machines: Studio, mostly.
const MAX_CONNECTIONS: usize = 8;
/// Connections from this machine: the HMI gateway, the OPC UA server and the extensions, each
/// of which holds one. Counted apart, so they never keep Studio out.
const MAX_LOCAL_CONNECTIONS: usize = 32;
/// Failed logins before the connection is closed; each failure also waits a second.
const MAX_LOGIN_FAILURES: u32 = 3;
/// A connection that has not logged in by then is closed.
const LOGIN_DEADLINE: Duration = Duration::from_secs(30);

pub fn runtime_version() -> String {
    format!("procerion-runtime {}", env!("CARGO_PKG_VERSION"))
}

/// The control port's part of the runtime configuration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlConfig {
    /// Address and port, for example `0.0.0.0:7400`.
    pub listen: String,
    /// Required unless the address is loopback and `plaintext_loopback` is set.
    #[serde(default)]
    pub tls: Option<TlsFiles>,
    /// Allows a connection without TLS on 127.0.0.1/::1, for development and tests.
    #[serde(default)]
    pub plaintext_loopback: bool,
    /// Device users that may log in with their own password from `/etc/shadow` (for example
    /// `["admin"]` on a PFC200, managed under Users in its web-based management). Used when
    /// the runtime is started without `PROCERION_RUNTIME_USER`/`PROCERION_RUNTIME_PASSWORD`,
    /// as it is when the PFC starts it (runtime v0.15.0).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub system_users: Vec<String>,
}

/// PEM files. Relative paths are relative to the configuration file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TlsFiles {
    /// The server certificate, followed by any intermediate certificates.
    pub certificate: PathBuf,
    pub key: PathBuf,
}

/// Who may log in: the one user from the environment (only digests are kept), or device
/// users checked against the system's password file. Passwords are never logged.
pub struct Credentials {
    kind: CredentialKind,
    /// The users the runtime keeps itself, with their roles (runtime v0.70.0).
    store: Option<Arc<crate::users::UserStore>>,
    /// The digest of the HMI gateway's secret for this run (see [`crate::hmi`]).
    service: Option<[u8; 32]>,
    /// The digest of the OPC UA server's secret for this run (see [`crate::opcua`]).
    opcua: Option<[u8; 32]>,
    /// The secrets of the services of extensions (runtime v0.79.0).
    extensions: Option<Arc<crate::extensions::Host>>,
}

/// A process the runtime started that logs in with this run's secret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    /// The HMI gateway: reads, writes, subscribes, notes alarms.
    Hmi,
    /// The OPC UA server (runtime v0.73.0): reads, writes, subscribes, and checks its clients'
    /// logins with `runtime.users.verify`.
    Opcua,
    /// The service of an extension (runtime v0.79.0): reads, writes and subscribes to the
    /// variables its program's `services.json` gives it.
    Extension,
}

impl Service {
    fn name(self) -> &'static str {
        match self {
            Service::Hmi => "HMI gateway",
            Service::Opcua => "OPC UA server",
            Service::Extension => "extension service",
        }
    }
}

/// What a login may do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Role {
    /// A person through Studio, with a role (runtime v0.70.0).
    User(Login),
    /// Only read, write and subscribe: the HMI gateway or the OPC UA server the runtime started.
    Service(Service),
}

enum CredentialKind {
    Fixed { user: [u8; 32], password: [u8; 32] },
    System { users: Vec<String>, shadow: PathBuf },
}

pub const USER_VARIABLE: &str = "PROCERION_RUNTIME_USER";
pub const PASSWORD_VARIABLE: &str = "PROCERION_RUNTIME_PASSWORD";

impl Credentials {
    pub fn new(user: &str, password: &str) -> Result<Self, String> {
        if user.trim().is_empty() || password.is_empty() {
            return Err("user name and password must not be empty".into());
        }
        Ok(Self {
            kind: CredentialKind::Fixed {
                user: Sha256::digest(user.as_bytes()).into(),
                password: Sha256::digest(password.as_bytes()).into(),
            },
            service: None,
            opcua: None,
            extensions: None,
            store: None,
        })
    }

    /// Device users from `shadow` (normally [`crate::shadow::SHADOW`]); `users` are the
    /// names that may log in.
    pub fn system(users: &[String], shadow: &Path) -> Result<Self, String> {
        let users: Vec<String> = users.iter().map(|u| u.trim().to_owned()).filter(|u| !u.is_empty()).collect();
        if users.is_empty() {
            return Err("system_users names no user".into());
        }
        Ok(Self { kind: CredentialKind::System { users, shadow: shadow.to_owned() }, service: None, opcua: None, extensions: None, store: None })
    }

    /// The environment's user when `PROCERION_RUNTIME_USER` or `PROCERION_RUNTIME_PASSWORD` is
    /// set, otherwise the configured device users.
    pub fn for_control(config: &ControlConfig) -> Result<Self, String> {
        let from_env = std::env::var_os(USER_VARIABLE).is_some() || std::env::var_os(PASSWORD_VARIABLE).is_some();
        if from_env || config.system_users.is_empty() {
            Self::from_env().map_err(|e| {
                format!("{e} (or name device users in control.system_users to log in with their own passwords)")
            })
        } else {
            Self::system(&config.system_users, Path::new(crate::shadow::SHADOW))
        }
    }

    /// For the start-up log: who may log in, without any secret.
    pub fn describe(&self) -> String {
        match &self.kind {
            CredentialKind::Fixed { .. } => format!("the user from {USER_VARIABLE}"),
            CredentialKind::System { users, shadow } => {
                format!("device users {} ({})", users.join(", "), shadow.display())
            }
        }
    }

    /// From `PROCERION_RUNTIME_USER` and `PROCERION_RUNTIME_PASSWORD`, never from arguments or
    /// files.
    pub fn from_env() -> Result<Self, String> {
        let user =
            std::env::var(USER_VARIABLE).map_err(|_| format!("{USER_VARIABLE} is not set"))?;
        let password = std::env::var(PASSWORD_VARIABLE)
            .map_err(|_| format!("{PASSWORD_VARIABLE} is not set"))?;
        Self::new(&user, &password)
    }

    /// Lets the HMI gateway log in as [`crate::hmi::SERVICE_USER`] with `secret`.
    pub fn with_service(mut self, secret: &str) -> Self {
        self.service = Some(Sha256::digest(secret.as_bytes()).into());
        self
    }

    /// Lets the OPC UA server log in as [`crate::opcua::SERVICE_USER`] with `secret`.
    pub fn with_opcua(mut self, secret: &str) -> Self {
        self.opcua = Some(Sha256::digest(secret.as_bytes()).into());
        self
    }

    /// Lets the services of extensions log in with their secrets of this run.
    pub fn with_extensions(mut self, host: Arc<crate::extensions::Host>) -> Self {
        self.extensions = Some(host);
        self
    }

    /// Whether `name` is one of the services' logins, which no person may have.
    pub fn is_service_name(name: &str) -> bool {
        name == crate::hmi::SERVICE_USER
            || name == crate::opcua::SERVICE_USER
            || name.starts_with("extension:")
    }

    /// Also lets the users `store` keeps log in, with their roles.
    pub fn with_store(mut self, store: Arc<crate::users::UserStore>) -> Self {
        self.store = Some(store);
        self
    }

    pub fn store(&self) -> Option<&Arc<crate::users::UserStore>> {
        self.store.as_ref()
    }

    /// The names that log in without the store (the environment's user is not named, only
    /// its digest is kept): the device users.
    pub fn device_users(&self) -> &[String] {
        match &self.kind {
            CredentialKind::Fixed { .. } => &[],
            CredentialKind::System { users, .. } => users,
        }
    }

    /// Whether `name` logs in without the store: a device user, or the environment's user.
    pub fn outside_store(&self, name: &str) -> bool {
        match &self.kind {
            CredentialKind::Fixed { user, .. } => <[u8; 32]>::from(Sha256::digest(name.as_bytes())) == *user,
            CredentialKind::System { users, .. } => users.iter().any(|u| u == name),
        }
    }

    /// Who logs in, if the password is right.
    fn role(&self, user: &str, password: &str) -> Option<Role> {
        let service = match user {
            crate::hmi::SERVICE_USER => Some((Service::Hmi, self.service)),
            crate::opcua::SERVICE_USER => Some((Service::Opcua, self.opcua)),
            _ => None,
        };
        if let Some(id) = plc_runtime_client::extensions::service_of(user) {
            let host = self.extensions.as_ref()?;
            return host.verify(id, password).then_some(Role::Service(Service::Extension));
        }
        if let Some((service, expected)) = service {
            let expected = expected?;
            let given: [u8; 32] = Sha256::digest(password.as_bytes()).into();
            let difference = (0..32).fold(0u8, |d, i| d | (given[i] ^ expected[i]));
            return (difference == 0).then_some(Role::Service(service));
        }
        if let Some(store) = self.store.as_ref().filter(|store| store.has(user)) {
            let level = store.check(user, password)?;
            return Some(Role::User(Login { name: user.to_owned(), level, source: Source::Runtime }));
        }
        let source = match self.kind {
            CredentialKind::Fixed { .. } => Source::Environment,
            CredentialKind::System { .. } => Source::Device,
        };
        self.check(user, password)
            .then(|| Role::User(Login { name: user.to_owned(), level: Level::Admin, source }))
    }

    /// Compares digests in constant time, or checks the device user's password.
    fn check(&self, user: &str, password: &str) -> bool {
        match &self.kind {
            CredentialKind::Fixed { user: expected_user, password: expected } => {
                let user: [u8; 32] = Sha256::digest(user.as_bytes()).into();
                let password: [u8; 32] = Sha256::digest(password.as_bytes()).into();
                let mut difference = 0u8;
                for i in 0..32 {
                    difference |= (user[i] ^ expected_user[i]) | (password[i] ^ expected[i]);
                }
                difference == 0
            }
            CredentialKind::System { users, shadow } => {
                match crate::shadow::check(shadow, users, user, password) {
                    Ok(()) => true,
                    Err(crate::shadow::Refusal::Denied) => false,
                    Err(crate::shadow::Refusal::Unsupported(kind)) => {
                        eprintln!("control: the password hash of {user:?} is of kind {kind}, which this runtime cannot check");
                        false
                    }
                    Err(crate::shadow::Refusal::Unreadable(error)) => {
                        eprintln!("control: cannot read the device users: {error}");
                        false
                    }
                }
            }
        }
    }
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Credentials(..)")
    }
}

/// The Modbus TCP server and the status page while they run (runtime v0.24.0).
#[derive(Default)]
struct RunningServices {
    modbus: Option<crate::modbus_server::Server>,
    page: Option<crate::status_page::Page>,
}

// One per controller, switched under its lock: the size of Running costs nothing worth a box.
#[allow(clippy::large_enum_variant)]
enum State {
    Running(Running),
    Stopped(Box<Scanner>),
    /// Only while switching.
    Switching,
}

/// The loaded program's identity and variables, replaced at deploy.
/// The alarm variables read for the history: each alarm's active BOOL, then the unacknowledged
/// ones, for the program `program`.
#[derive(Clone)]
struct AlarmWatch {
    program: String,
    variables: Vec<Variable>,
    /// Per alarm, its unacknowledged BOOL's place in `variables`.
    unacked: Vec<Option<usize>>,
}

/// The recipe control variables read (runtime v0.60.0): per definition its four INT variables
/// (load, save, loaded, status) and its recipe variables, for the program `program`.
#[derive(Clone)]
struct RecipeWatch {
    program: String,
    control: Vec<[Variable; 4]>,
    variables: Vec<Vec<Variable>>,
}

struct ProgramInfo {
    identity: String,
    /// The tasks' names and periods, in the program's order.
    tasks: Vec<(String, u64)>,
    variables: Vec<Variable>,
    /// The RETAIN/PERSISTENT variables (runtime v0.21.0).
    retained: Vec<Variable>,
    /// The debugger, in a program built for it (runtime v0.91.0).
    debugger: Option<crate::debug::Debugger>,
}

/// Owns the scan loop and starts, stops, reads and replaces its program for any number of
/// connections.
pub struct Controller {
    state: Mutex<State>,
    /// The scope recording (runtime v0.25.0); the scanner records into it.
    recorder: crate::scope::Recorder,
    /// The black box (runtime v0.27.0): its recording in the scanner, its setup and files.
    black_box_recorder: crate::scope::Recorder,
    black_box: Mutex<crate::blackbox::BlackBox>,
    /// The alarm history on the PLC (runtime v0.43.0) and the alarm variables it watches.
    alarm_history: Mutex<crate::alarm_history::History>,
    alarm_watch: Mutex<Option<AlarmWatch>>,
    alarm_dir: bool,
    /// Recipes on the PLC (runtime v0.60.0) and the variables that control them.
    recipes: Mutex<crate::recipes::Store>,
    recipe_watch: Mutex<Option<RecipeWatch>>,
    recipe_dir: bool,
    /// Data sources (runtime v0.65.0): web data fetched on threads of their own, and the
    /// secrets their headers use, kept on the PLC.
    data_sources: Mutex<crate::datasources::Sources>,
    secrets: Arc<Mutex<crate::datasources::Secrets>>,
    /// The symbol configuration of the running program (runtime v0.42.0): none, the HMI
    /// gateway reaches every variable; some, only those listed.
    symbols: Mutex<Option<Arc<crate::symbols::Symbols>>>,
    guard: Guard,
    /// Why the watchdog stopped the program before the runtime was restarted (from the halt
    /// file); cleared by a start or a deploy.
    halted: Mutex<Option<String>>,
    info: Mutex<Arc<ProgramInfo>>,
    deployer: Option<crate::deploy::Deployer>,
    /// Helper processes and where bus regions live, for programs that bring a bus setup.
    bus_setup: Option<BusSetup>,
    /// True while the running program's bus came from its package.
    package_bus: Mutex<bool>,
    /// The modules on the I/O adapter's own bus (K-bus), read when it was opened.
    io_modules: Option<plc_runtime_client::IoBus>,
    /// Reads them instead when they can change (a Modbus coupler as the runtime's own I/O).
    io_live: Option<crate::io::ModuleSource>,
    /// Reads the module tables of the couplers in use (plugin API v1.11).
    remote_modules: Mutex<Vec<crate::io::ModuleSource>>,
    /// The couplers in use, and those from the runtime configuration.
    remote_sources: Mutex<Vec<crate::remote_io::RemoteSource>>,
    configured_remotes: Vec<crate::remote_io::RemoteSource>,
    /// Bus drivers installed beside the runtime (runtime v0.12.0).
    drivers: Vec<procerion_driver::Installed>,
    /// Takes updates of the runtime itself (runtime v0.14.0).
    updater: Option<crate::update::Updater>,
    /// The RUN/STOP switch's last position; `None` without a switch (runtime v0.16.0).
    switch: Mutex<Option<Position>>,
    /// Starts the HMI gateway for programs with an HMI setup (runtime v0.17.0).
    hmi: Option<HmiSetup>,
    /// Starts the OPC UA server for programs with an OPC UA setup (runtime v0.73.0).
    opcua: Option<OpcuaHost>,
    /// Installs extensions and starts the services programs use (runtime v0.79.0).
    extensions: Option<ExtensionHost>,
    /// The services the running program uses.
    extension_setup: Mutex<Option<plc_runtime_client::extensions::ServiceSetup>>,
    /// Where RETAIN/PERSISTENT values are kept; `None` when retain is off.
    retain: Option<Arc<crate::retain::RetainStore>>,
    /// The image the Modbus server serves (runtime v0.24.0), given to the scanner at start.
    slave: Option<Arc<crate::modbus_server::SlaveImage>>,
    /// The runtime configuration's `modbus_server` and `status_page`, used while the program's
    /// package sets no PLC services.
    base_services: (Option<crate::modbus_server::ModbusServerConfig>, Option<crate::status_page::StatusPageConfig>),
    running_services: Mutex<RunningServices>,
    /// This controller, for the status page (set by [`Self::set_self`]).
    this: std::sync::OnceLock<std::sync::Weak<Controller>>,
    created: Instant,
    /// The certificate store (runtime v0.72.0): the control port, the status page and the
    /// HMI gateway serve with its certificate.
    certificates: Option<Arc<crate::certificate::Store>>,
}

/// What a program with an HMI setup needs: how to start the gateway, and where it runs.
#[derive(Clone)]
pub struct HmiSetup {
    pub host: Arc<crate::hmi::Host>,
    pub services: crate::services::Services,
}

/// What a program with an OPC UA setup needs: how to start the server, and where it runs.
#[derive(Clone)]
pub struct OpcuaHost {
    pub host: Arc<crate::opcua::Host>,
    pub services: crate::services::Services,
}

/// What the services of extensions need: the installed extensions, how to start a service, and
/// where they run.
#[derive(Clone)]
pub struct ExtensionHost {
    pub host: Arc<crate::extensions::Host>,
    pub store: Arc<crate::extensions::Store>,
    pub services: crate::services::Services,
}

/// What a deploy with a bus setup needs.
#[derive(Clone)]
pub struct BusSetup {
    pub services: crate::services::Services,
    /// Regions go in `<root>/layout-<hash>` (see [`crate::package_bus`]).
    pub root: std::path::PathBuf,
}

fn stuck() -> RpcError {
    invalid_state(
        "The program hangs in a scan and cannot be stopped. Restart the runtime; the program is then not started automatically.",
    )
}

fn info_of(scanner: &Scanner) -> Arc<ProgramInfo> {
    Arc::new(ProgramInfo {
        identity: scanner.program().identity().to_owned(),
        tasks: scanner.tasks().into_iter().map(|t| (t.name, t.period_ns)).collect(),
        variables: scanner.program().variables().to_vec(),
        retained: scanner.program().retained().to_vec(),
        debugger: scanner.program().debugger(),
    })
}

/// Why a start is refused while the switch is at STOP.
pub const SWITCH_AT_STOP: &str =
    "The RUN/STOP switch on the controller is at STOP. Set it to RUN to start the program.";

fn unsupported_debug(info: &ProgramInfo) -> RpcError {
    invalid_state(if info.identity.is_empty() {
        "No program is loaded"
    } else {
        "The program was not built for the debugger. Turn on debugging in Studio and upload it again."
    })
}

fn invalid_state(message: &str) -> RpcError {
    RpcError::new(ErrorKind::InvalidState, message)
}

impl Controller {
    /// `start`: run the scan loop at once if a program is loaded; otherwise it waits for
    /// `runtime.start`.
    pub fn new(scanner: Scanner, priority: Option<i32>, start: bool) -> Self {
        Self::guarded(
            scanner,
            Guard {
                priority,
                ..Guard::default()
            },
            start,
        )
    }

    /// Like [`Self::new`], with the watchdog settings. If the guard's halt file holds a reason,
    /// the watchdog stopped the program last time: it is then not started, and the state is
    /// `ERROR` until a start or a deploy.
    pub fn guarded(scanner: Scanner, guard: Guard, start: bool) -> Self {
        let info = info_of(&scanner);
        let recorder = scanner.recorder();
        let black_box_recorder = scanner.black_box_recorder();
        let io_modules = scanner.io_modules();
        let (io_live, remote_modules) = scanner.io_module_sources();
        let remote_sources = Mutex::new(scanner.remote_sources());
        let halted = guard
            .halt_file
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .filter(|_| !scanner.is_empty());
        let state = if start && halted.is_none() && !scanner.is_empty() {
            State::Running(Running::start_guarded(scanner, guard.clone()))
        } else {
            State::Stopped(Box::new(scanner))
        };
        Self {
            state: Mutex::new(state),
            recorder,
            black_box_recorder,
            black_box: Mutex::new(crate::blackbox::BlackBox::default()),
            alarm_history: Mutex::new(crate::alarm_history::History::default()),
            alarm_watch: Mutex::new(None),
            alarm_dir: false,
            recipes: Mutex::new(crate::recipes::Store::default()),
            recipe_watch: Mutex::new(None),
            recipe_dir: false,
            data_sources: Mutex::new(crate::datasources::Sources::default()),
            secrets: Arc::new(Mutex::new(crate::datasources::Secrets::default())),
            symbols: Mutex::new(None),
            guard,
            halted: Mutex::new(halted),
            info: Mutex::new(info),
            deployer: None,
            bus_setup: None,
            package_bus: Mutex::new(false),
            io_modules,
            io_live,
            remote_modules: Mutex::new(remote_modules),
            remote_sources,
            configured_remotes: Vec::new(),
            drivers: Vec::new(),
            updater: None,
            switch: Mutex::new(None),
            hmi: None,
            opcua: None,
            extensions: None,
            extension_setup: Mutex::new(None),
            retain: None,
            slave: None,
            base_services: (None, None),
            running_services: Mutex::new(RunningServices::default()),
            this: std::sync::OnceLock::new(),
            created: Instant::now(),
            certificates: None,
        }
    }

    /// Lets programs with an HMI setup run the HMI gateway (runtime v0.17.0).
    pub fn with_hmi(self, setup: HmiSetup) -> Self {
        Self { hmi: Some(setup), ..self }
    }

    /// Checks that the program in `dir` can have its HMI gateway, before a deploy changes
    /// anything.
    pub(crate) fn check_hmi(&self, dir: &std::path::Path) -> Result<(), String> {
        if crate::hmi::settings(dir)?.is_none() {
            return Ok(());
        }
        match &self.hmi {
            Some(setup) => setup.host.check(),
            None => Err("the program has an HMI setup, but this runtime has no control port to run the HMI gateway with".into()),
        }
    }

    /// Runs the HMI gateway for the program in `dir`, or stops it when the program has no HMI
    /// setup (or there is no program).
    pub fn apply_hmi(&self, dir: Option<&std::path::Path>) -> Result<(), String> {
        let Some(setup) = &self.hmi else {
            return match dir.map(crate::hmi::settings).transpose()?.flatten() {
                Some(_) => Err("the program has an HMI setup, but this runtime has no control port".into()),
                None => Ok(()),
            };
        };
        let launch = match dir {
            Some(dir) => setup.host.launch(dir)?,
            None => None,
        };
        if let (Some(dir), Some(_)) = (dir, &launch) {
            crate::hmi::write_symbols(dir)?;
        }
        setup.services.set_hmi(launch);
        Ok(())
    }

    /// Lets programs use services of extensions (runtime v0.79.0).
    pub fn with_extensions(self, setup: ExtensionHost) -> Self {
        Self { extensions: Some(setup), ..self }
    }

    fn extension_host(&self) -> Result<&ExtensionHost, RpcError> {
        self.extensions.as_ref().ok_or_else(|| {
            RpcError::new(ErrorKind::Unsupported, "This runtime has no control port to run services with")
        })
    }

    pub(crate) fn extension_store(&self) -> Result<&crate::extensions::Store, RpcError> {
        Ok(&self.extension_host()?.store)
    }

    /// The service of extension `id` the running program uses.
    pub fn extension_use(&self, id: &str) -> Option<plc_runtime_client::extensions::ServiceUse> {
        self.extension_setup.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.service(id).cloned()
    }

    /// Checks that the program in `dir` can have its services, before a deploy changes
    /// anything.
    pub(crate) fn check_extensions(&self, dir: &std::path::Path) -> Result<(), String> {
        if crate::extensions::settings(dir)?.is_none() {
            return Ok(());
        }
        match &self.extensions {
            Some(setup) => setup.host.check(dir, &setup.store),
            None => Err("the program uses services of extensions, but this runtime has no control port to run them with".into()),
        }
    }

    /// Runs the services the program in `dir` uses, or none. Call after
    /// [`Self::apply_symbols`]: the symbol configuration limits what they reach.
    pub fn apply_extensions(&self, dir: Option<&std::path::Path>) -> Result<(), String> {
        let setup = dir.map(crate::extensions::settings).transpose()?.flatten();
        let Some(host) = &self.extensions else {
            return match setup {
                Some(_) => Err("the program uses services of extensions, but this runtime has no control port".into()),
                None => Ok(()),
            };
        };
        let prepared = match (dir, &setup) {
            (Some(dir), Some(_)) => {
                let secrets = self.secrets.lock().unwrap_or_else(|e| e.into_inner());
                let lookup = |name: &str| secrets.get(name).map(str::to_owned);
                host.host.prepare(dir, &host.store, self.symbols().as_deref(), &lookup)
            }
            _ => Ok(Vec::new()),
        };
        let prepared = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                host.services.set_extensions(Vec::new());
                *self.extension_setup.lock().unwrap_or_else(|e| e.into_inner()) = None;
                return Err(error);
            }
        };
        for service in &prepared {
            eprintln!("control: the program uses the service {} ({})", service.title, service.id);
        }
        *self.extension_setup.lock().unwrap_or_else(|e| e.into_inner()) = setup;
        host.services.set_extensions(prepared.into_iter().map(|p| (p.id, p.title, p.launch)).collect());
        Ok(())
    }

    #[cfg(test)]
    fn use_services_for_test(&self, setup: plc_runtime_client::extensions::ServiceSetup) {
        *self.extension_setup.lock().unwrap_or_else(|e| e.into_inner()) = Some(setup);
    }

    /// A piece of the project copy that went with the running program (`runtime.project.get`,
    /// v1.48). The copy is read from the program's folder each time; it belongs to the program
    /// only while the installed program is the one that runs.
    pub fn project_get(
        &self,
        request: &plc_runtime_client::project_copy::ProjectRequest,
    ) -> Result<plc_runtime_client::project_copy::ProjectChunk, RpcError> {
        use base64::Engine;
        use plc_runtime_client::project_copy::{ProjectChunk, FILE, MAX_BYTES, MAX_CHUNK};
        let program = self.identity();
        let none = ProjectChunk { program: program.clone(), available: false, ..Default::default() };
        let installed = self.deployer()?.current_installed();
        let Some(installed) = installed.filter(|i| !program.is_empty() && i.program == program) else {
            return Ok(none);
        };
        let path = installed.dir.join(FILE);
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(none),
            Err(error) => return Err(RpcError::from(format!("{}: {error}", path.display()))),
        };
        if bytes.len() as u64 > MAX_BYTES {
            return Err(invalid("The project copy is too large"));
        }
        let max = if request.max == 0 { MAX_CHUNK } else { request.max.min(MAX_CHUNK) } as usize;
        let start = usize::try_from(request.offset).ok().filter(|s| *s <= bytes.len())
            .ok_or_else(|| invalid("The offset is past the end of the project copy"))?;
        let end = (start + max).min(bytes.len());
        Ok(ProjectChunk {
            program,
            available: true,
            size: bytes.len() as u64,
            sha256: plc_runtime_client::project_copy::sha256_hex(&bytes),
            offset: start as u64,
            data: base64::engine::general_purpose::STANDARD.encode(&bytes[start..end]),
        })
    }

    fn current_program_dir(&self) -> Option<std::path::PathBuf> {
        self.deployer.as_ref().and_then(|deployer| deployer.current_dir())
    }

    /// The services' processes again for the running program, after an install or a secret.
    fn restart_extensions(&self) {
        if self.extensions.is_none() {
            return;
        }
        if let Err(error) = self.apply_extensions(self.current_program_dir().as_deref()) {
            eprintln!("control: {error}");
        }
    }

    /// `runtime.extensions.list`.
    /// The helper processes, whichever part of the controller holds them (they are one).
    fn services(&self) -> Option<&crate::services::Services> {
        self.bus_setup
            .as_ref()
            .map(|setup| &setup.services)
            .or(self.hmi.as_ref().map(|setup| &setup.services))
            .or(self.opcua.as_ref().map(|setup| &setup.services))
            .or(self.extensions.as_ref().map(|setup| &setup.services))
    }

    /// `runtime.services.log` (API v1.46): the last lines the helper process `name` wrote.
    pub fn service_log(&self, params: Value) -> Result<plc_runtime_client::ServiceLog, RpcError> {
        let request: plc_runtime_client::ServiceLogRequest = serde_json::from_value(params)
            .map_err(|e| RpcError::new(ErrorKind::InvalidRequest, e.to_string()))?;
        self.services()
            .and_then(|services| services.log(&request.name))
            .map(|lines| plc_runtime_client::ServiceLog { name: request.name.clone(), lines })
            .ok_or_else(|| RpcError::new(ErrorKind::InvalidRequest, format!("no helper process {} runs here", request.name)))
    }

    pub fn extension_list(&self) -> Result<plc_runtime_client::extensions::ExtensionList, RpcError> {
        let host = self.extension_host()?;
        Ok(host.store.answer_list(&host.services.running_extensions()))
    }

    /// Finishes an install by `by`; a service the running program uses starts with it.
    pub fn extension_finish(&self, session: u64, params: Value, by: &str) -> Result<plc_runtime_client::extensions::InstallDone, RpcError> {
        let host = self.extension_host()?;
        let done = host.store.finish(session, params)?;
        eprintln!(
            "control: extension {} {} installed by {by:?}{}",
            done.id,
            done.version,
            done.replaced.as_deref().map(|v| format!(" (was {v})")).unwrap_or_default()
        );
        self.restart_extensions();
        Ok(done)
    }

    /// Removes an extension the running program does not use.
    pub fn extension_remove(&self, id: &str, by: &str) -> Result<(), RpcError> {
        let host = self.extension_host()?;
        if self.extension_use(id).is_some() {
            return Err(RpcError::new(ErrorKind::InvalidState, format!("The running program uses {id}")));
        }
        host.store.remove(id)?;
        eprintln!("control: extension {id} removed by {by:?}");
        Ok(())
    }

    /// Lets programs with an OPC UA setup run the OPC UA server (runtime v0.73.0).
    pub fn with_opcua(self, setup: OpcuaHost) -> Self {
        Self { opcua: Some(setup), ..self }
    }

    /// Checks that the program in `dir` can have its OPC UA server, before a deploy changes
    /// anything.
    pub(crate) fn check_opcua(&self, dir: &std::path::Path) -> Result<(), String> {
        if crate::opcua::settings(dir)?.is_none() {
            return Ok(());
        }
        match &self.opcua {
            Some(setup) => setup.host.check(),
            None => Err("the program has an OPC UA setup, but this runtime has no control port to run the OPC UA server with".into()),
        }
    }

    /// Runs the OPC UA server for the program in `dir`, or stops it when the program has no
    /// OPC UA setup (or there is no program). Call after [`Self::apply_symbols`]: the symbol
    /// configuration decides what the server offers.
    pub fn apply_opcua(&self, dir: Option<&std::path::Path>) -> Result<(), String> {
        let Some(setup) = &self.opcua else {
            return match dir.map(crate::opcua::settings).transpose()?.flatten() {
                Some(_) => Err("the program has an OPC UA setup, but this runtime has no control port".into()),
                None => Ok(()),
            };
        };
        let launch = match dir {
            Some(dir) => setup.host.launch(dir)?,
            None => None,
        };
        if let (Some(dir), Some(_)) = (dir, &launch) {
            let count = crate::opcua::write_symbols(dir, self.symbols().as_deref())?;
            eprintln!("control: the OPC UA server offers {count} variables");
        }
        setup.services.set_opcua(launch);
        Ok(())
    }

    /// The panels' access token, renewed on request; the gateway is restarted with a new one.
    fn hmi_token(&self, renew: bool) -> Result<String, RpcError> {
        let setup = self.hmi.as_ref().ok_or_else(|| {
            RpcError::new(ErrorKind::Unsupported, "This runtime does not run an HMI gateway")
        })?;
        let token = setup.host.token(renew).map_err(|e| RpcError::new(ErrorKind::Failed, e))?;
        if renew {
            let dir = self.deployer.as_ref().and_then(|d| d.current_dir());
            if let Err(error) = self.apply_hmi(None).and_then(|()| self.apply_hmi(dir.as_deref())) {
                eprintln!("control: the HMI gateway did not start with the new access token: {error}");
            }
        }
        Ok(token)
    }

    /// Lets deploys bring their own bus setup and helper processes. `package_bus`: the program
    /// loaded at start already runs with its package's bus.
    pub fn with_bus_setup(self, setup: BusSetup, package_bus: bool) -> Self {
        *self.package_bus.lock().unwrap_or_else(|e| e.into_inner()) = package_bus;
        Self {
            bus_setup: Some(setup),
            ..self
        }
    }

    pub(crate) fn bus_setup(&self) -> Option<&BusSetup> {
        self.bus_setup.as_ref()
    }

    pub(crate) fn package_bus(&self) -> bool {
        *self.package_bus.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn set_package_bus(&self, value: bool) {
        *self.package_bus.lock().unwrap_or_else(|e| e.into_inner()) = value;
    }

    /// Why the watchdog stopped the program, now or before the last restart.
    pub fn fault(&self) -> Option<String> {
        match &*self.lock() {
            State::Running(running) => running.fault(),
            _ => self
                .halted
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
        }
    }

    /// Starts the loop with the watchdog, after a start or deploy has cleared an old fault.
    fn run(&self, scanner: Scanner) -> State {
        self.clear_halt();
        State::Running(Running::start_guarded(scanner, self.guard.clone()))
    }

    fn clear_halt(&self) {
        *self.halted.lock().unwrap_or_else(|e| e.into_inner()) = None;
        if let Some(path) = &self.guard.halt_file {
            let _ = std::fs::remove_file(path);
        }
    }

    /// True while the RUN/STOP switch is at STOP.
    pub fn switch_at_stop(&self) -> bool {
        *self.switch.lock().unwrap_or_else(|e| e.into_inner()) == Some(Position::Stop)
    }

    /// Follows the RUN/STOP switch ([`crate::run_switch`]): STOP stops the program with the
    /// outputs off, a change from STOP to RUN starts it. The first position only records it;
    /// whether the program runs then is decided at start-up.
    pub fn set_switch(&self, position: Position) {
        let previous = self
            .switch
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replace(position);
        if previous == Some(position) {
            return;
        }
        match position {
            Position::Stop => match self.stop() {
                Ok(()) => eprintln!("run switch: STOP, the program is stopped"),
                Err(error) => eprintln!("run switch: STOP, but {}", error.message),
            },
            Position::Run if previous.is_none() => eprintln!("run switch: RUN"),
            Position::Run => match self.start() {
                Ok(()) => eprintln!("run switch: RUN, the program is started"),
                Err(error) => eprintln!("run switch: RUN, not started: {}", error.message),
            },
        }
    }

    /// The Modbus server's image (already given to the scanner) and the runtime configuration's
    /// services (runtime v0.24.0); [`Self::apply_plc_services`] starts them.
    pub fn with_plc_services(
        mut self,
        slave: Arc<crate::modbus_server::SlaveImage>,
        modbus: Option<crate::modbus_server::ModbusServerConfig>,
        page: Option<crate::status_page::StatusPageConfig>,
    ) -> Self {
        self.slave = Some(slave);
        self.base_services = (modbus, page);
        self
    }

    /// Takes the symbol configuration of the program in `dir` (`symbols.json`), or none. A file
    /// that cannot be read leaves the gateway with no symbols at all, rather than all of them.
    pub fn apply_symbols(&self, dir: Option<&std::path::Path>) {
        let symbols = match dir.map(crate::symbols::load).transpose() {
            Ok(config) => config.flatten().map(|config| Arc::new(crate::symbols::Symbols::new(&config))),
            Err(error) => {
                eprintln!("procerion-runtime: {error}; the HMI gateway may see no variables");
                Some(Arc::new(crate::symbols::Symbols::default()))
            }
        };
        if let Some(symbols) = &symbols {
            eprintln!("control: symbol configuration with {} symbols for the HMI gateway", symbols.len());
        }
        *self.symbols.lock().unwrap_or_else(|e| e.into_inner()) = symbols;
    }

    /// The running program's symbol configuration, if it has one.
    pub fn symbols(&self) -> Option<Arc<crate::symbols::Symbols>> {
        self.symbols.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Remembers this controller (shared), for the status page.
    pub fn set_self(self: &Arc<Self>) {
        let _ = self.this.set(Arc::downgrade(self));
    }

    /// Starts, changes or stops the Modbus TCP server and the status page for the program in
    /// `dir`: its package's `plc-services.json` when it has one, else the runtime
    /// configuration's. A service whose settings did not change keeps running.
    pub fn apply_plc_services(&self, dir: Option<&std::path::Path>) -> Result<(), String> {
        let from_package = dir.map(crate::plc_services::load).transpose()?.flatten();
        let (modbus, page) = match &from_package {
            Some(services) => (services.modbus_server.clone(), services.status_page.clone()),
            None => self.base_services.clone(),
        };
        let mut running = self.running_services.lock().unwrap_or_else(|e| e.into_inner());
        let mut errors = Vec::new();
        if running.modbus.as_ref().map(|s| &s.config) != modbus.as_ref() {
            // Stopped first: the new one may take the same port.
            if running.modbus.take().is_some() {
                eprintln!("procerion-runtime: Modbus TCP server stopped");
            }
            if let Some(config) = modbus {
                match self.slave.clone().ok_or_else(|| "the runtime was started without a Modbus image".to_string())
                    .and_then(|slave| crate::modbus_server::start(config.clone(), slave))
                {
                    Ok(server) => {
                        eprintln!(
                            "procerion-runtime: Modbus TCP server on {} ({}{})",
                            server.address,
                            if config.writable { "read and write" } else { "read only" },
                            if config.allow.is_empty() { String::new() } else { format!(", {} allowed client(s)", config.allow.len()) }
                        );
                        running.modbus = Some(server);
                    }
                    Err(error) => errors.push(error),
                }
            }
        }
        if running.page.as_ref().map(|p| &p.config) != page.as_ref() {
            if running.page.take().is_some() {
                eprintln!("procerion-runtime: status page stopped");
            }
            if let Some(config) = page {
                match self.this.get().cloned().ok_or_else(|| "the status page needs the shared controller".to_string())
                    .and_then(|this| crate::status_page::start(config, this, self.created, self.certificates.clone()))
                {
                    Ok(page) => {
                        eprintln!(
                            "procerion-runtime: status page on {}://{}/",
                            if page.tls { "https" } else { "http" },
                            page.address
                        );
                        running.page = Some(page);
                    }
                    Err(error) => errors.push(error),
                }
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }

    /// Keeps the black box's files in `dir` (runtime v0.27.0); without it there is none.
    pub fn with_black_box_dir(self, dir: PathBuf) -> Self {
        self.black_box.lock().unwrap_or_else(|e| e.into_inner()).dir = Some(dir);
        self
    }

    /// Sets up the black box the program in `dir` brought (`blackbox.json`), or none. With
    /// the same setup as before and a recording that went on through the upload (runtime
    /// v0.29.0, [`Scanner::swap_program`]), that recording is kept with what came before.
    pub fn apply_black_box(&self, dir: Option<&std::path::Path>) -> Result<(), String> {
        let loaded = dir.map(crate::blackbox::load).transpose();
        let mut black_box = self.black_box.lock().unwrap_or_else(|e| e.into_inner());
        let previous = black_box.setup.take().map(|setup| setup.config);
        black_box.message = None;
        let carried = self.black_box_recorder.lock().unwrap_or_else(|e| e.into_inner()).recording.take();
        let config = match loaded {
            Ok(config) => config.flatten(),
            Err(error) => {
                black_box.message = Some(error.clone());
                return Err(error);
            }
        };
        let Some(config) = config.filter(|_| black_box.dir.is_some()) else { return Ok(()) };
        let info = self.info();
        let mut variables = Vec::new();
        for channel in &config.channels {
            match info.variables.iter().find(|v| v.path.eq_ignore_ascii_case(&channel.path) && v.kind == channel.kind) {
                Some(variable) => variables.push(variable.clone()),
                None => {
                    let error = format!("black box: {} ({}) is not in the program", channel.path, channel.kind);
                    black_box.message = Some(error.clone());
                    return Err(error);
                }
            }
        }
        // The named task, else the one with the shortest period (the bus cycle task).
        let index = match &config.task {
            Some(name) => info.tasks.iter().position(|(task, _)| task.eq_ignore_ascii_case(name)).ok_or_else(|| {
                let error = format!("black box: the program has no task {name}");
                black_box.message = Some(error.clone());
                error
            })?,
            None => info.tasks.iter().enumerate().min_by_key(|(_, (_, period))| *period).map_or(0, |(i, _)| i),
        };
        let (task, period) = info.tasks.get(index).cloned().unwrap_or_default();
        let kinds = config.channels.iter().map(|c| c.kind.clone()).collect();
        let trigger = config.trigger.map(|t| ScopeTrigger { channel: t.channel, edge: t.edge, level: t.level, pre: config.pre, window: config.window, single: false, source: Default::default(), auto: false });
        let mut slot = self.black_box_recorder.lock().unwrap_or_else(|e| e.into_inner());
        match carried.filter(|recording| previous.as_ref() == Some(&config) && recording.task == index) {
            Some(recording) => slot.recording = Some(recording),
            None => {
                slot.start(crate::scope::Recording::black_box(index, config.every, variables, kinds, config.window, config.pre, trigger));
            }
        }
        drop(slot);
        eprintln!(
            "black box: {} channel(s) after task {task}, {} samples a window, {}{}{}",
            config.channels.len(),
            config.window,
            if config.trigger.is_some() { "saved at its trigger" } else { "saved when asked" },
            if config.on_watchdog { " and when the watchdog stops the program" } else { "" },
            if config.on_alarm { ", and at alarms from the HMI gateway" } else { "" }
        );
        black_box.setup = Some(crate::blackbox::Setup { period_ns: period * u64::from(config.every), config, program: info.identity.clone(), task });
        black_box.arm(self.fault());
        Ok(())
    }

    /// The black box's writer, every quarter of a second: windows ready are saved, and when the
    /// watchdog has stopped the program what came before.
    pub fn black_box_tick(&self) {
        let fault = self.fault();
        let mut black_box = self.black_box.lock().unwrap_or_else(|e| e.into_inner());
        let Some(on_watchdog) = black_box.setup.as_ref().map(|s| s.config.on_watchdog) else { return };
        let new_fault = black_box.new_fault(fault.clone());
        let frames = {
            let mut slot = self.black_box_recorder.lock().unwrap_or_else(|e| e.into_inner());
            match slot.recording.as_mut() {
                Some(recording) => {
                    if new_fault.is_some() && on_watchdog {
                        recording.capture_now("watchdog");
                    }
                    recording.take_frames()
                }
                None => Vec::new(),
            }
        };
        for frame in frames {
            match black_box.write(frame, fault.as_deref()) {
                Ok(Some(id)) => eprintln!("black box: saved {id}"),
                Ok(None) => {}
                Err(error) => eprintln!("procerion-runtime: {error}"),
            }
        }
    }

    /// Runs the black box's writer on a thread of its own.
    pub fn keep_black_box(self: &Arc<Self>) {
        if self.black_box.lock().unwrap_or_else(|e| e.into_inner()).dir.is_none() {
            return;
        }
        let controller = Arc::downgrade(self);
        let _ = std::thread::Builder::new().name("procerion-blackbox".into()).spawn(move || loop {
            std::thread::sleep(Duration::from_millis(250));
            match controller.upgrade() {
                Some(controller) => controller.black_box_tick(),
                None => return,
            }
        });
    }

    /// Saves the window around now (`runtime.blackbox.save`); it is written once the part after
    /// now has been recorded.
    pub fn save_black_box(&self) -> Result<(), RpcError> {
        let mut slot = self.black_box_recorder.lock().unwrap_or_else(|e| e.into_inner());
        let recording = slot.recording.as_mut().ok_or_else(|| invalid_state("The running program has no black box"))?;
        if recording.force("request") {
            Ok(())
        } else {
            Err(invalid_state("A window is being saved already, or nothing was recorded yet"))
        }
    }

    pub fn black_box_list(&self) -> plc_runtime_client::blackbox::BlackBoxList {
        self.black_box.lock().unwrap_or_else(|e| e.into_inner()).list()
    }

    pub fn black_box_get(&self, id: &str) -> Result<plc_runtime_client::blackbox::BlackBoxRecording, RpcError> {
        self.black_box.lock().unwrap_or_else(|e| e.into_inner()).get(id).map_err(invalid)
    }

    pub fn black_box_delete(&self, id: &str) -> Result<(), RpcError> {
        self.black_box.lock().unwrap_or_else(|e| e.into_inner()).delete(id).map_err(invalid)
    }

    /// Keeps the alarm history in `dir` (runtime v0.43.0); without it there is none.
    pub fn with_alarm_dir(mut self, dir: PathBuf) -> Self {
        let history = crate::alarm_history::History::open_dir(dir);
        if let Some(message) = &history.message {
            eprintln!("procerion-runtime: {message}");
        }
        self.alarm_history = Mutex::new(history);
        self.alarm_dir = true;
        self
    }

    /// Watches the alarms the program in `dir` brought (`alarms.json`), or none. Each alarm's
    /// variables must be BOOLs of the program.
    pub fn apply_alarms(&self, dir: Option<&std::path::Path>) -> Result<(), String> {
        let loaded = dir.map(crate::alarm_history::load).transpose().map(Option::flatten);
        let mut history = self.alarm_history.lock().unwrap_or_else(|e| e.into_inner());
        history.write(crate::alarm_history::now_ms(), true);
        *self.alarm_watch.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let fail = |history: &mut crate::alarm_history::History, error: String| {
            history.set_setup(None);
            history.message = Some(error.clone());
            Err(error)
        };
        let setup = match loaded {
            Ok(Some(setup)) if self.alarm_dir => setup,
            Ok(_) => {
                history.set_setup(None);
                history.message = None;
                return Ok(());
            }
            Err(error) => return fail(&mut history, error),
        };
        let info = self.info();
        let find = |path: &str| {
            info.variables
                .iter()
                .find(|v| v.path.eq_ignore_ascii_case(path) && v.kind == "BOOL")
                .cloned()
                .ok_or_else(|| format!("alarm history: {path} is not a BOOL of the program"))
        };
        let mut variables = Vec::new();
        for alarm in &setup.alarms {
            match find(&alarm.active) {
                Ok(variable) => variables.push(variable),
                Err(error) => return fail(&mut history, error),
            }
        }
        let mut unacked = Vec::new();
        for alarm in &setup.alarms {
            match alarm.unacked.as_deref().map(find).transpose() {
                Ok(Some(variable)) => {
                    unacked.push(Some(variables.len()));
                    variables.push(variable);
                }
                Ok(None) => unacked.push(None),
                Err(error) => return fail(&mut history, error),
            }
        }
        eprintln!("alarm history: {} alarm(s) watched, {} events kept", setup.alarms.len(), setup.keep);
        history.message = None;
        history.set_setup(Some(setup));
        *self.alarm_watch.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(AlarmWatch { program: info.identity.clone(), variables, unacked });
        Ok(())
    }

    /// One reading of the alarms for the history (every tenth of a second).
    pub fn alarm_tick(&self) {
        let Some(watch) = self.alarm_watch.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
            return;
        };
        // Between an upload and its `apply_alarms`, the variables are the old program's.
        if self.info().identity != watch.program {
            return;
        }
        let Ok(values) = self.read(watch.variables.clone()) else { return };
        if self.info().identity != watch.program {
            return;
        }
        let on = |index: usize| values.get(index).and_then(|bytes| bytes.first()).is_some_and(|b| *b != 0);
        let states: Vec<crate::alarm_history::State> = watch
            .unacked
            .iter()
            .enumerate()
            .map(|(alarm, unacked)| (on(alarm), unacked.map(on)))
            .collect();
        let now = crate::alarm_history::now_ms();
        let fresh = {
            let mut history = self.alarm_history.lock().unwrap_or_else(|e| e.into_inner());
            let before = history.last_seq();
            history.observe(&states, now);
            history.write(now, false);
            history.events_after(before)
        };
        // With the history's lock let go: the recorders have locks of their own.
        self.mark_alarms(&fresh);
    }

    /// The alarms' events as marks in the scope recording and the black box (runtime v0.45.0),
    /// as the HMI gateway's notes are: an alarm that came saves the black box's window around
    /// it when its setup has `on_alarm`. The gateway and Studio leave these alarms to the
    /// runtime when it has `capabilities.alarm_marks`.
    fn mark_alarms(&self, events: &[plc_runtime_client::alarms::AlarmEvent]) {
        use plc_runtime_client::alarms::{EVENT_ACKNOWLEDGED, EVENT_CLEARED, EVENT_RAISED, EVENT_SUPPRESSED};
        for event in events {
            let text = match event.event.as_str() {
                EVENT_RAISED | EVENT_CLEARED | EVENT_ACKNOWLEDGED if event.message.is_empty() => {
                    format!("{}: {}", event.event, event.alarm)
                }
                EVENT_RAISED | EVENT_CLEARED | EVENT_ACKNOWLEDGED => {
                    format!("{}: {} ({})", event.event, event.message, event.alarm)
                }
                EVENT_SUPPRESSED => format!("{}: {}", event.event, event.message),
                _ => continue,
            };
            let text: String = text
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .take(plc_runtime_client::scope::MAX_NOTE_CHARS)
                .collect();
            let note = ScopeNote {
                kind: plc_runtime_client::scope::EVENT_ALARM.into(),
                text,
                raised: event.event == EVENT_RAISED,
                ..Default::default()
            };
            let _ = self.scope_note(&note);
        }
    }

    /// Runs the alarm watcher on a thread of its own.
    pub fn keep_alarm_history(self: &Arc<Self>) {
        if !self.alarm_dir {
            return;
        }
        let controller = Arc::downgrade(self);
        let _ = std::thread::Builder::new().name("procerion-alarms".into()).spawn(move || loop {
            std::thread::sleep(Duration::from_millis(100));
            match controller.upgrade() {
                Some(controller) => controller.alarm_tick(),
                None => return,
            }
        });
    }

    /// `runtime.alarms.erase` (runtime v0.44.0), by the user `by`.
    pub fn alarm_erase(&self, by: &str) -> plc_runtime_client::alarms::AlarmErase {
        let result = self
            .alarm_history
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .erase(by, crate::alarm_history::now_ms());
        eprintln!("control: alarm history erased by {by:?} ({} events)", result.erased);
        result
    }

    /// `runtime.alarms.history`.
    pub fn alarm_history(&self, request: &plc_runtime_client::alarms::AlarmHistoryRequest) -> plc_runtime_client::alarms::AlarmHistory {
        self.alarm_history.lock().unwrap_or_else(|e| e.into_inner()).read(request)
    }

    /// Keeps the recipes' saved values in `dir` (runtime v0.60.0); without it there are none.
    pub fn with_recipe_dir(mut self, dir: PathBuf) -> Self {
        let store = crate::recipes::Store::open_dir(dir);
        if let Some(message) = &store.message {
            eprintln!("procerion-runtime: {message}");
        }
        self.recipes = Mutex::new(store);
        self.recipe_dir = true;
        self
    }

    /// Uses the recipes the program in `dir` brought (`recipes.json`), or none. The control
    /// variables must be INTs of the program, the recipe variables of their types.
    pub fn apply_recipes(&self, dir: Option<&std::path::Path>) -> Result<(), String> {
        let loaded = dir.map(crate::recipes::load).transpose().map(Option::flatten);
        let mut store = self.recipes.lock().unwrap_or_else(|e| e.into_inner());
        *self.recipe_watch.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let setup = match loaded {
            Ok(Some(setup)) if self.recipe_dir => setup,
            Ok(_) => {
                store.set_setup(None);
                return Ok(());
            }
            Err(error) => {
                store.set_setup(None);
                store.message = Some(error.clone());
                return Err(error);
            }
        };
        let info = self.info();
        let find = |path: &str, kind: &str| {
            info.variables
                .iter()
                .find(|v| v.path.eq_ignore_ascii_case(path) && v.kind == kind)
                .cloned()
                .ok_or_else(|| format!("recipes: {path} is not a {kind} of the program"))
        };
        let watch = (|| {
            let mut control = Vec::new();
            let mut variables = Vec::new();
            for definition in &setup.definitions {
                let c = &definition.control;
                control.push([find(&c.load, "INT")?, find(&c.save, "INT")?, find(&c.loaded, "INT")?, find(&c.status, "INT")?]);
                variables.push(
                    definition
                        .variables
                        .iter()
                        .map(|v| find(&v.path, &v.kind))
                        .collect::<Result<Vec<_>, String>>()?,
                );
            }
            Ok::<_, String>(RecipeWatch { program: info.identity.clone(), control, variables })
        })();
        match watch {
            Ok(watch) => {
                eprintln!("recipes: {} definition(s) on the PLC", setup.definitions.len());
                store.message = None;
                store.set_setup(Some(setup));
                *self.recipe_watch.lock().unwrap_or_else(|e| e.into_inner()) = Some(watch);
                Ok(())
            }
            Err(error) => {
                store.set_setup(None);
                store.message = Some(error.clone());
                Err(error)
            }
        }
    }

    /// One reading of the recipe control variables (every tenth of a second): a recipe's number
    /// in `load` writes its values into the program, one in `save` keeps the program's values.
    pub fn recipe_tick(&self) {
        use plc_runtime_client::recipes::{STATUS_LOADED, STATUS_NO_RECIPE, STATUS_SAVED, STATUS_SAVE_FAILED, STATUS_WRITE_FAILED};
        let Some(watch) = self.recipe_watch.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
            return;
        };
        if self.info().identity != watch.program {
            return;
        }
        let asked: Vec<Variable> = watch.control.iter().flat_map(|c| [c[0].clone(), c[1].clone()]).collect();
        let Ok(values) = self.read(asked) else { return };
        if self.info().identity != watch.program {
            return;
        }
        let int = |bytes: &[u8]| bytes.get(..2).map_or(0, |b| i16::from_le_bytes([b[0], b[1]]));
        let set = |variable: &Variable, value: i16| crate::scan::WriteJob {
            variable: variable.clone(),
            kind: crate::scan::WriteKind::Write,
            bytes: plc_runtime_client::IecValue::Int(value).to_le_bytes(),
        };
        for (d, control) in watch.control.iter().enumerate() {
            let (load, save) = (int(&values[2 * d]), int(&values[2 * d + 1]));
            if load != 0 {
                let (count, recipe) = {
                    let store = self.recipes.lock().unwrap_or_else(|e| e.into_inner());
                    let count = store.setup().and_then(|s| s.definitions.get(d)).map_or(0, |d| d.recipes.len());
                    let recipe = (load >= 1 && load as usize <= count).then(|| store.values(d, load as usize - 1));
                    (count, recipe)
                };
                let Some(recipe) = recipe else {
                    eprintln!("recipes: load {load}: the definition has {count} recipe(s)");
                    let _ = self.write(vec![set(&control[3], STATUS_NO_RECIPE), set(&control[0], 0)]);
                    continue;
                };
                let mut jobs: Vec<crate::scan::WriteJob> = Vec::new();
                let mut failed = None;
                for (value, variable) in recipe.iter().zip(&watch.variables[d]) {
                    if value.is_null() {
                        continue;
                    }
                    match plc_runtime_client::IecValue::from_json(&variable.kind, value) {
                        Ok(value) => jobs.push(crate::scan::WriteJob {
                            variable: variable.clone(),
                            kind: crate::scan::WriteKind::Write,
                            bytes: value.to_le_bytes(),
                        }),
                        Err(error) => failed = Some(format!("{}: {error}", variable.path)),
                    }
                }
                jobs.extend([set(&control[2], load), set(&control[3], STATUS_LOADED), set(&control[0], 0)]);
                let result = match failed {
                    Some(error) => Err(error),
                    None => self.write(jobs).map_err(|e| e.message),
                };
                if let Err(error) = result {
                    eprintln!("recipes: load {load}: {error}");
                    let _ = self.write(vec![set(&control[3], STATUS_WRITE_FAILED), set(&control[0], 0)]);
                }
            } else if save != 0 {
                let count = self
                    .recipes
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .setup()
                    .and_then(|s| s.definitions.get(d))
                    .map_or(0, |d| d.recipes.len());
                if save < 1 || save as usize > count {
                    eprintln!("recipes: save {save}: the definition has {count} recipe(s)");
                    let _ = self.write(vec![set(&control[3], STATUS_NO_RECIPE), set(&control[1], 0)]);
                    continue;
                }
                let status = match self.read(watch.variables[d].clone()) {
                    Ok(read) => {
                        let values: Vec<serde_json::Value> = read
                            .iter()
                            .zip(&watch.variables[d])
                            .map(|(bytes, v)| {
                                plc_runtime_client::IecValue::from_le_bytes(&v.kind, bytes)
                                    .map_or(serde_json::Value::Null, |value| value.to_json())
                            })
                            .collect();
                        let now = crate::alarm_history::now_ms();
                        match self.recipes.lock().unwrap_or_else(|e| e.into_inner()).save(d, save as usize - 1, &values, now) {
                            Ok(()) => STATUS_SAVED,
                            Err(error) => {
                                eprintln!("{error}");
                                STATUS_SAVE_FAILED
                            }
                        }
                    }
                    Err(error) => {
                        eprintln!("recipes: save {save}: {}", error.message);
                        STATUS_SAVE_FAILED
                    }
                };
                let _ = self.write(vec![set(&control[3], status), set(&control[1], 0)]);
            }
        }
    }

    /// The certificate store the control port, the status page and the HMI gateway use.
    pub fn with_certificates(mut self, store: Option<Arc<crate::certificate::Store>>) -> Self {
        self.certificates = store;
        self
    }

    pub fn certificates(&self) -> Option<&Arc<crate::certificate::Store>> {
        self.certificates.as_ref()
    }

    /// Keeps the secrets of the data sources in `dir` (runtime v0.65.0); without it there are none.
    pub fn with_secrets_dir(self, dir: &std::path::Path) -> Self {
        *self.secrets.lock().unwrap_or_else(|e| e.into_inner()) = crate::datasources::Secrets::open(dir);
        self
    }

    /// Runs the data sources the program in `dir` brought (`datasources.json`), or none. Their
    /// variables must be in the program with the types the file gives. Needs [`Self::set_self`].
    pub fn apply_data_sources(&self, dir: Option<&std::path::Path>) -> Result<(), String> {
        let loaded = dir.map(crate::datasources::load).transpose().map(Option::flatten);
        let mut sources = self.data_sources.lock().unwrap_or_else(|e| e.into_inner());
        sources.stop();
        let setup = match loaded {
            Ok(Some(setup)) => setup,
            Ok(None) => {
                sources.message = None;
                return Ok(());
            }
            Err(error) => {
                sources.message = Some(error.clone());
                return Err(error);
            }
        };
        // Deploy checks this before the program changes; here it guards a start with an older
        // package.
        if let Some(problem) = self.symbols().and_then(|symbols| crate::symbols::publish_problem(&setup, &symbols)) {
            sources.message = Some(problem.clone());
            return Err(problem);
        }
        let info = self.info();
        let prepared = setup
            .http
            .iter()
            .map(|source| crate::datasources::prepare(source, &info.variables))
            .collect::<Result<Vec<_>, String>>()
            .and_then(|prepared| {
                let brokers = setup
                    .mqtt
                    .iter()
                    .map(|broker| crate::mqtt_sources::plan(broker, &info.variables))
                    .collect::<Result<Vec<_>, String>>()?;
                Ok((prepared, brokers))
            });
        let Some(this) = self.this.get().cloned() else {
            let error = "the data sources need the shared controller".to_owned();
            sources.message = Some(error.clone());
            return Err(error);
        };
        match prepared {
            Ok((prepared, brokers)) => {
                eprintln!("data sources: {} web sources and {} MQTT brokers on the PLC", prepared.len(), brokers.len());
                let program: std::sync::Weak<dyn crate::datasources::Program> = this;
                sources.start(setup, prepared, brokers, info.identity.clone(), program, self.secrets.clone());
                Ok(())
            }
            Err(error) => {
                sources.message = Some(error.clone());
                Err(error)
            }
        }
    }

    /// `runtime.datasources.status` (runtime v0.65.0).
    pub fn data_status(&self) -> plc_runtime_client::datasources::DataStatus {
        self.data_sources.lock().unwrap_or_else(|e| e.into_inner()).status()
    }

    /// `runtime.secrets.set` by the user `by`; the value is never logged.
    pub fn secret_set(&self, set: &plc_runtime_client::datasources::SecretSet, by: &str) -> Result<(), RpcError> {
        self.secrets.lock().unwrap_or_else(|e| e.into_inner()).set(set).map_err(invalid)?;
        eprintln!(
            "control: secret {} {} by {by:?}",
            set.name,
            if set.value.is_empty() { "removed" } else { "set" }
        );
        // A service that gets the secret starts again with it.
        let uses = self
            .extension_setup
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|setup| setup.services.iter().any(|s| s.secrets.contains(&set.name)));
        if uses {
            self.restart_extensions();
        }
        Ok(())
    }

    /// `runtime.secrets.list`: the names only.
    pub fn secret_list(&self) -> plc_runtime_client::datasources::SecretList {
        self.secrets.lock().unwrap_or_else(|e| e.into_inner()).list()
    }

    /// Runs the recipe watcher on a thread of its own.
    pub fn keep_recipes(self: &Arc<Self>) {
        if !self.recipe_dir {
            return;
        }
        let controller = Arc::downgrade(self);
        let _ = std::thread::Builder::new().name("procerion-recipes".into()).spawn(move || loop {
            std::thread::sleep(Duration::from_millis(100));
            match controller.upgrade() {
                Some(controller) => controller.recipe_tick(),
                None => return,
            }
        });
    }

    /// `runtime.recipes.list` (runtime v0.60.0).
    pub fn recipe_list(&self) -> plc_runtime_client::recipes::RecipeList {
        self.recipes.lock().unwrap_or_else(|e| e.into_inner()).list()
    }

    /// `runtime.retain.reset` (runtime v0.59.0), by the user `by`: the stopped program loaded
    /// again from a fresh copy of its library, so every variable has its initial value, RETAIN
    /// and PERSISTENT too, and the saved values deleted. The program stays stopped.
    pub fn retain_reset(&self, by: &str) -> Result<plc_runtime_client::RetainReset, RpcError> {
        if self.retain.is_none() {
            return Err(RpcError::new(
                ErrorKind::Unsupported,
                "RETAIN values are not kept by this runtime (retain is off in runtime.json)",
            ));
        }
        if !matches!(&*self.settled(), State::Stopped(scanner) if !scanner.is_empty()) {
            return Err(invalid_state("Stop the program before its RETAIN values are reset."));
        }
        let program = self.deployer()?.reload()?;
        self.retain_reset_with(Box::new(program), by)
    }

    /// Like [`Self::retain_reset`] with the fresh program given (the same build, loaded again).
    pub fn retain_reset_with(
        &self,
        program: Box<dyn Program>,
        by: &str,
    ) -> Result<plc_runtime_client::RetainReset, RpcError> {
        let mut state = self.settled();
        let mut scanner = match std::mem::replace(&mut *state, State::Switching) {
            State::Stopped(scanner) if !scanner.is_empty() => scanner,
            other => {
                *state = other;
                return Err(invalid_state("Stop the program before its RETAIN values are reset."));
            }
        };
        if scanner.program().identity() != program.identity() {
            *state = State::Stopped(scanner);
            return Err(RpcError::new(
                ErrorKind::Failed,
                "The installed program is not the one loaded; upload it again first",
            ));
        }
        match scanner.swap_program(program) {
            Ok(old) => {
                let retained = scanner.program().retained().len();
                *self.info.lock().unwrap_or_else(|e| e.into_inner()) = info_of(&scanner);
                *state = State::Stopped(scanner);
                drop(state);
                drop(old);
                if let Some(store) = &self.retain {
                    store.clear().map_err(|error| RpcError::new(ErrorKind::Failed, error))?;
                }
                eprintln!("control: RETAIN values reset by {by:?} ({retained} variables)");
                Ok(plc_runtime_client::RetainReset { retained })
            }
            Err((error, _)) => {
                *state = State::Stopped(scanner);
                Err(RpcError::new(ErrorKind::Failed, format!("The program could not be loaded again: {error}")))
            }
        }
    }

    /// Keeps RETAIN/PERSISTENT values in `store` (runtime v0.21.0). Restore them into the
    /// first program before the controller is made: see [`crate::retain::restore`].
    pub fn with_retain(mut self, store: Option<crate::retain::RetainStore>) -> Self {
        self.retain = store.map(Arc::new);
        self
    }

    /// Saves the retained values if they changed. `due_only`: only when the interval since
    /// the last write has passed (the periodic save); a stop or a deploy saves at once.
    pub fn save_retained(&self, due_only: bool) {
        let Some(store) = &self.retain else {
            return;
        };
        let info = self.info();
        if info.identity.is_empty() || info.retained.is_empty() {
            return;
        }
        let values = match self.read(info.retained.clone()) {
            Ok(values) => values,
            Err(error) => {
                eprintln!("retain: not saved, the values could not be read: {}", error.message);
                return;
            }
        };
        let saved = crate::retain::from_values(&info.retained, values);
        match store.save(&info.identity, saved, due_only) {
            Ok(_) => {}
            Err(error) => eprintln!("retain: not saved: {error}"),
        }
    }

    /// Saves the retained values every interval while the runtime runs, when they changed
    /// (`retain.interval_ms`; none with 0). The thread ends with the controller.
    pub fn keep_retained(self: &Arc<Self>) {
        let Some(interval) = self.retain.as_ref().and_then(|store| store.periodic()) else {
            return;
        };
        let controller = Arc::downgrade(self);
        let tick = interval.min(Duration::from_secs(1));
        let _ = std::thread::Builder::new().name("procerion-retain".into()).spawn(move || loop {
            std::thread::sleep(tick);
            match controller.upgrade() {
                Some(controller) => controller.save_retained(true),
                None => return,
            }
        });
    }

    /// Takes updates of itself beside its executable (`runtime.update`), signed by a key of
    /// `trust`.
    pub fn with_updates(mut self, trust: crate::update_trust::Trust) -> Self {
        self.updater = crate::update::Updater::beside_executable(trust);
        self
    }

    /// Uses the bus drivers installed in `root`.
    pub fn with_drivers(mut self, root: &std::path::Path) -> Self {
        self.drivers = crate::drivers::discover(root);
        self
    }

    /// Uses the drivers [`crate::config::RuntimeConfig::start`] found.
    pub fn with_installed_drivers(mut self) -> Self {
        self.drivers = crate::drivers::installed();
        self
    }

    /// Accepts deploys into `store`.
    pub fn with_store(mut self, store: crate::store::ProgramStore) -> Self {
        self.deployer = Some(crate::deploy::Deployer::new(store));
        self
    }

    pub(crate) fn deployer(&self) -> Result<&crate::deploy::Deployer, RpcError> {
        self.deployer.as_ref().ok_or_else(|| {
            RpcError::new(
                ErrorKind::Unsupported,
                "The runtime was started without a program folder and does not take programs",
            )
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn info(&self) -> Arc<ProgramInfo> {
        self.info.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The loaded program's identity; empty when none is loaded.
    pub fn identity(&self) -> String {
        self.info().identity.clone()
    }

    /// The lock, after a loop the watchdog stopped for overload has been joined: its program is
    /// then stopped with the reason kept, so it can be read, started or replaced again.
    fn settled(&self) -> std::sync::MutexGuard<'_, State> {
        let mut state = self.lock();
        if let State::Running(running) = &*state {
            if let Some(fault) = running.fault().filter(|_| !running.is_stuck()) {
                if let State::Running(running) = std::mem::replace(&mut *state, State::Switching) {
                    *self.halted.lock().unwrap_or_else(|e| e.into_inner()) = Some(fault);
                    *state = State::Stopped(Box::new(running.stop()));
                }
            }
        }
        state
    }

    fn is_halted(&self) -> bool {
        self.halted
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    pub fn run_state(&self) -> RunState {
        match &*self.settled() {
            State::Running(running) if running.fault().is_some() => RunState::Error,
            State::Running(_) => RunState::Running,
            State::Stopped(scanner) if scanner.is_empty() => RunState::Empty,
            State::Stopped(_) if self.is_halted() => RunState::Error,
            State::Stopped(_) => RunState::Stopped,
            State::Switching => RunState::Transitioning,
        }
    }

    /// Figures from the scan loop while it runs.
    pub fn scan_status(&self) -> Option<Status> {
        match &*self.settled() {
            State::Running(running) => Some(running.status()),
            _ => None,
        }
    }

    /// Starts the scan loop; does nothing if it runs. Refused while no program is loaded or
    /// while a scan hangs. A start clears a watchdog fault.
    pub fn start(&self) -> Result<(), RpcError> {
        if self.switch_at_stop() {
            return Err(invalid_state(SWITCH_AT_STOP));
        }
        let mut state = self.settled();
        match std::mem::replace(&mut *state, State::Switching) {
            State::Stopped(scanner) if scanner.is_empty() => {
                *state = State::Stopped(scanner);
                Err(invalid_state(
                    "No program is loaded. Upload a program from Studio first.",
                ))
            }
            State::Stopped(scanner) => {
                *state = self.run(*scanner);
                Ok(())
            }
            State::Running(running) if running.is_stuck() => {
                *state = State::Running(running);
                Err(stuck())
            }
            other => {
                *state = other;
                Ok(())
            }
        }
    }

    /// Stops after the current scan and sends all-zero outputs; does nothing if stopped.
    /// Refused while a scan hangs.
    pub fn stop(&self) -> Result<(), RpcError> {
        let result = self.stop_loop();
        if result.is_ok() {
            self.save_retained(false);
        }
        result
    }

    fn stop_loop(&self) -> Result<(), RpcError> {
        let mut state = self.settled();
        match std::mem::replace(&mut *state, State::Switching) {
            State::Running(running) if running.is_stuck() => {
                *state = State::Running(running);
                Err(stuck())
            }
            State::Running(running) => {
                let mut scanner = running.stop();
                scanner.outputs_off();
                *state = State::Stopped(Box::new(scanner));
                Ok(())
            }
            other => {
                *state = other;
                Ok(())
            }
        }
    }

    /// Ends the runtime in order: the program stopped with the outputs off, the retained
    /// values saved, the helper processes (KNX and HMI gateways) ended.
    pub fn shutdown(&self) {
        self.alarm_history.lock().unwrap_or_else(|e| e.into_inner()).write(crate::alarm_history::now_ms(), true);
        if let Err(error) = self.stop() {
            eprintln!("procerion-runtime: the program could not be stopped: {}", error.message);
        }
        if let Some(setup) = self.bus_setup() {
            setup.services.stop();
        }
    }

    /// Stops the program (outputs off) and lets go of it and its I/O: the K-bus, the buses and
    /// the drivers are closed, so a runtime that takes this process's place can open them.
    /// Afterwards no program is loaded and none can be; only for an update, just before the
    /// process is replaced.
    pub fn release(&self) -> Result<(), RpcError> {
        self.stop()?;
        let mut state = self.lock();
        if let State::Stopped(scanner) = std::mem::replace(&mut *state, State::Switching) {
            drop(scanner);
        }
        Ok(())
    }

    /// Replaces the program and starts it. The scan loop stops between two scans and starts
    /// again with the new program at once. If the new program does not fit (process image,
    /// bus bindings), the old one goes on as before and nothing changes. Refused while a scan
    /// hangs. A deploy clears a watchdog fault.
    pub fn replace(&self, program: Box<dyn Program>) -> Result<(), RpcError> {
        self.replace_using(program, None, crate::retain::Carry::Retained, |scanner, program| {
            scanner.swap_program(program)
        })
    }

    /// Like [`Self::replace`] or [`Self::replace_with_bus`] (`bus`: `Some` for a program with its
    /// own bus setup or none), and the couplers swapped with the program when `remotes` is
    /// `Some` (runtime v0.6.0). `carry`: which values of the old program the new one takes
    /// over (runtime v0.87.0).
    pub fn replace_with_io(
        &self,
        program: Box<dyn Program>,
        bus: Option<Option<(crate::bus_link::BusConfig, std::path::PathBuf)>>,
        remotes: Option<Vec<crate::remote_io::Remote>>,
        carry: crate::retain::Carry,
    ) -> Result<(), RpcError> {
        match bus {
            Some(bus) => self.replace_using(program, remotes, carry, |scanner, program| {
                scanner.swap_program_with_bus(program, bus)
            }),
            None => self.replace_using(program, remotes, carry, |scanner, program| {
                scanner.swap_program(program)
            }),
        }
    }

    /// The couplers in use (runtime v0.6.0).
    pub fn remote_sources(&self) -> Vec<crate::remote_io::RemoteSource> {
        self.remote_sources
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// The couplers from the runtime configuration, used when a package brings none.
    pub fn configured_remotes(&self) -> &[crate::remote_io::RemoteSource] {
        &self.configured_remotes
    }

    /// Sets the couplers from the runtime configuration (at start).
    pub fn with_configured_remotes(mut self, sources: Vec<crate::remote_io::RemoteSource>) -> Self {
        self.configured_remotes = sources;
        self
    }

    /// Like [`Self::replace`], with the program's own bus setup (or none): see
    /// [`Scanner::swap_program_with_bus`].
    pub fn replace_with_bus(
        &self,
        program: Box<dyn Program>,
        bus: Option<(crate::bus_link::BusConfig, std::path::PathBuf)>,
    ) -> Result<(), RpcError> {
        self.replace_using(program, None, crate::retain::Carry::Retained, |scanner, program| {
            scanner.swap_program_with_bus(program, bus)
        })
    }

    #[allow(clippy::type_complexity)]
    fn replace_using(
        &self,
        program: Box<dyn Program>,
        remotes: Option<Vec<crate::remote_io::Remote>>,
        carry: crate::retain::Carry,
        swap: impl FnOnce(
            &mut Scanner,
            Box<dyn Program>,
        ) -> Result<Box<dyn Program>, (String, Box<dyn Program>)>,
    ) -> Result<(), RpcError> {
        let mut state = self.settled();
        let (mut scanner, was_running) = match std::mem::replace(&mut *state, State::Switching) {
            State::Running(running) if running.is_stuck() => {
                *state = State::Running(running);
                return Err(stuck());
            }
            State::Running(running) => (running.stop(), true),
            State::Stopped(scanner) => (*scanner, false),
            State::Switching => unreachable!("a switch is always finished under the lock"),
        };
        // Online change (runtime v0.87.0): every value of the program being replaced, by path and
        // type, read while the scan loop stands.
        let all = (carry == crate::retain::Carry::All && !scanner.is_empty())
            .then(|| crate::retain::read(scanner.program(), scanner.program().variables()));
        scanner.keep_clock(all.is_some());
        // The retained values of the program being replaced, or (no program yet) the saved ones.
        let carried = match &self.retain {
            _ if all.is_some() => Vec::new(),
            None => Vec::new(),
            Some(_) if !scanner.is_empty() => {
                crate::retain::read(scanner.program(), scanner.program().retained())
            }
            Some(store) => store.load().unwrap_or_else(|error| {
                eprintln!("retain: {error}");
                Vec::new()
            }),
        };
        let result = match swap(&mut scanner, program) {
            Ok(old) => {
                if let Some(all) = &all {
                    crate::retain::report_carried(&crate::retain::carry_all(scanner.program_mut(), all));
                } else if !carried.is_empty() {
                    let (restored, skipped) = crate::retain::restore(scanner.program_mut(), &carried);
                    crate::retain::report("deploy", restored, &skipped);
                }
                if let Some(remotes) = remotes {
                    scanner.set_remotes(remotes);
                    *self
                        .remote_sources
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = scanner.remote_sources();
                    *self
                        .remote_modules
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = scanner.io_module_sources().1;
                }
                *self.info.lock().unwrap_or_else(|e| e.into_inner()) = info_of(&scanner);
                // The old library is unloaded here, after the scan loop has let go of it.
                drop(old);
                // At STOP the new program is kept but not started.
                *state = if self.switch_at_stop() {
                    self.clear_halt();
                    State::Stopped(Box::new(scanner))
                } else {
                    self.run(scanner)
                };
                Ok(())
            }
            Err((error, _rejected)) => {
                scanner.keep_clock(false);
                *state = if was_running {
                    State::Running(Running::start_guarded(scanner, self.guard.clone()))
                } else {
                    State::Stopped(Box::new(scanner))
                };
                Err(RpcError::new(
                    ErrorKind::Failed,
                    format!("The new program does not fit, the old one keeps running: {error}"),
                ))
            }
        };
        drop(state);
        if result.is_ok() {
            self.save_retained(false);
        }
        result
    }

    /// Stops the loop and returns the scanner, for shutdown and tests. Panics if a scan hangs.
    pub fn into_scanner(self) -> Scanner {
        if let Err(error) = self.stop() {
            panic!("{}", error.message);
        }
        match self.state.into_inner().unwrap_or_else(|e| e.into_inner()) {
            State::Stopped(scanner) => *scanner,
            _ => unreachable!("stopped above"),
        }
    }

    /// Raw values, all from the same scan.
    pub fn read(&self, variables: Vec<Variable>) -> Result<Vec<Vec<u8>>, RpcError> {
        // A task waits in a breakpoint: the values where it stands, at once (the scan thread
        // would not answer).
        if let Some(debugger) = self.info().debugger.clone().filter(|d| d.paused()) {
            let values: Option<Vec<Vec<u8>>> = variables.iter().map(|v| debugger.read(v)).collect();
            if let Some(values) = values {
                return Ok(values);
            }
        }
        for _ in 0..2 {
            let (answer, wait) = {
                let state = self.settled();
                match &*state {
                    State::Stopped(scanner) => return Ok(scanner.read(&variables)),
                    State::Running(running) if running.is_stuck() => return Err(stuck()),
                    State::Running(running) => (
                        running.reads().request(variables.clone()),
                        Duration::from_nanos(running.status().cycle_ns * 5)
                            .max(Duration::from_secs(1)),
                    ),
                    State::Switching => unreachable!("a switch is always finished under the lock"),
                }
            };
            match answer.recv_timeout(wait) {
                Ok(values) => return Ok(values),
                // The loop stopped before it answered: read from the stopped scanner.
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => continue,
                // The watchdog may have stopped the loop meanwhile: try again.
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) if self.fault().is_some() => {
                    continue
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
            }
        }
        Err(RpcError::new(
            ErrorKind::Failed,
            "The scan thread did not answer the read",
        ))
    }

    /// Applies writes, forces and releases between two scans, or at once while stopped.
    pub fn write(&self, writes: Vec<crate::scan::WriteJob>) -> Result<(), RpcError> {
        let failed = |error: String| RpcError::new(ErrorKind::Failed, error);
        // A task waits in a breakpoint: a plain write goes to the program at once; a force waits
        // for the scan loop, which stands.
        if let Some(debugger) = self.info().debugger.clone().filter(|d| d.paused()) {
            if writes.iter().any(|w| w.kind != crate::scan::WriteKind::Write) {
                return Err(invalid_state(
                    "The program waits in a breakpoint: values can be written, but not forced or released. Continue first.",
                ));
            }
            let mut done = 0;
            for job in &writes {
                match debugger.write(&job.variable, &job.bytes) {
                    Some(result) => result.map_err(failed)?,
                    // It went on meanwhile: the rest through the scan loop.
                    None => break,
                }
                done += 1;
            }
            if done == writes.len() {
                return Ok(());
            }
            return self.write(writes[done..].to_vec());
        }
        for _ in 0..2 {
            let (answer, wait) = {
                let mut state = self.settled();
                match &mut *state {
                    State::Stopped(scanner) => return scanner.apply(&writes).map_err(failed),
                    State::Running(running) if running.is_stuck() => return Err(stuck()),
                    State::Running(running) => (
                        running.writes().request(writes.clone()),
                        Duration::from_nanos(running.status().cycle_ns * 5)
                            .max(Duration::from_secs(1)),
                    ),
                    State::Switching => unreachable!("a switch is always finished under the lock"),
                }
            };
            match answer.recv_timeout(wait) {
                Ok(result) => return result.map_err(failed),
                // The loop stopped before it answered: apply to the stopped scanner.
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) if self.fault().is_some() => {
                    continue
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
            }
        }
        Err(RpcError::new(
            ErrorKind::Failed,
            "The scan thread did not answer the write; check the values before trying again",
        ))
    }

    /// `runtime.debug.set` (plugin API v1.49): the breakpoints, on build lines.
    pub fn debug_set(&self, request: &plc_runtime_client::debug::Breakpoints) -> Result<DebugState, RpcError> {
        plc_runtime_client::debug::validate_breakpoints(request).map_err(invalid)?;
        let info = self.info();
        let Some(debugger) = &info.debugger else {
            return Err(unsupported_debug(&info));
        };
        let mut rules = Vec::new();
        for rule in &request.conditions {
            let condition = match rule.when.trim() {
                "" => None,
                when => {
                    let condition = plc_runtime_client::debug_expr::parse(when).map_err(invalid)?;
                    let mut variables = Vec::new();
                    for path in &condition.paths {
                        let variable = info
                            .variables
                            .iter()
                            .find(|v| v.path.eq_ignore_ascii_case(path))
                            .ok_or_else(|| invalid(format!("line {}: {path} is not a variable of the program", rule.line)))?;
                        if !crate::debug::is_number(&variable.kind) {
                            return Err(invalid(format!("line {}: {path} is {}; a condition reads numbers, BOOL and TIME", rule.line, variable.kind)));
                        }
                        variables.push(variable.clone());
                    }
                    Some((condition, variables))
                }
            };
            rules.push(crate::debug::WhenToStop { line: rule.line, condition, hits: rule.hits, count: Default::default() });
        }
        debugger.set_with(&request.lines, rules).map_err(|e| invalid_state(&e))?;
        Ok(debugger.state(&info.identity))
    }

    /// `runtime.debug.state`: where the program stands; `available` false when it was not
    /// built for the debugger.
    pub fn debug_state(&self) -> DebugState {
        let info = self.info();
        match &info.debugger {
            Some(debugger) => debugger.state(&info.identity),
            None => DebugState { program: info.identity.clone(), ..DebugState::default() },
        }
    }

    /// `runtime.debug.resume`: the waiting task goes on, or takes a step.
    pub fn debug_resume(&self, mode: plc_runtime_client::debug::Resume) -> Result<DebugState, RpcError> {
        let info = self.info();
        let Some(debugger) = &info.debugger else {
            return Err(unsupported_debug(&info));
        };
        debugger.resume(mode);
        Ok(debugger.state(&info.identity))
    }

    /// `runtime.write` (plugin API v1.5): write, force or release, all against the loaded
    /// program. Not atomic: after an error any of the targets may have been applied.
    pub fn write_symbols(&self, request: &WriteRequest) -> Result<WriteResult, RpcError> {
        request.validate().map_err(invalid)?;
        let info = self.info();
        if info.identity.is_empty() {
            return Err(invalid_state("No program is loaded"));
        }
        if request.program != info.identity {
            return Err(RpcError::new(
                ErrorKind::IdentityMismatch,
                "The runtime runs a different program than the request is for",
            ));
        }
        let kind = match request.mode {
            WriteMode::Write => crate::scan::WriteKind::Write,
            WriteMode::Force => crate::scan::WriteKind::Force,
            WriteMode::Release => crate::scan::WriteKind::Release,
        };
        let jobs = request
            .targets
            .iter()
            .map(|target| {
                let variable = Self::variable(&info, &target.symbol)?;
                let bytes = target
                    .typed()
                    .map_err(invalid)?
                    .map(|value| value.to_le_bytes())
                    .unwrap_or_default();
                Ok(crate::scan::WriteJob {
                    variable,
                    kind,
                    bytes,
                })
            })
            .collect::<Result<Vec<_>, RpcError>>()?;
        // Checked again under the state lock by the scanner: a deploy in between drops forces.
        if self.info().identity != info.identity {
            return Err(RpcError::new(
                ErrorKind::IdentityMismatch,
                "The program was swapped before the write",
            ));
        }
        self.write(jobs)?;
        Ok(WriteResult {
            program: request.program.clone(),
        })
    }

    fn variable(info: &ProgramInfo, symbol: &Symbol) -> Result<Variable, RpcError> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Address {
            array: u8,
            element: u16,
        }
        let address: Address = serde_json::from_value(symbol.address.clone()).map_err(|_| {
            invalid(format!(
                "{} has an address the runtime does not know",
                symbol.path
            ))
        })?;
        info.variables
            .iter()
            .find(|v| {
                v.array == address.array
                    && v.element == address.element
                    && v.path.eq_ignore_ascii_case(&symbol.path)
                    && v.kind == symbol.kind
            })
            .cloned()
            .ok_or_else(|| invalid(format!("{} does not exist in the program", symbol.path)))
    }

    /// `runtime.read`: all values from the same scan.
    /// Starts a scope recording (runtime v0.25.0), replacing one that runs: the variables after
    /// every `every`-th run of the task, into a ring buffer of `samples`.
    pub fn scope_start(&self, request: &ScopeStart) -> Result<ScopeStarted, RpcError> {
        plc_runtime_client::scope::validate_start(request).map_err(invalid)?;
        validate_symbols(&request.program, &request.channels, MAX_SYMBOLS).map_err(invalid)?;
        let info = self.info();
        if info.identity.is_empty() {
            return Err(invalid_state("No program is loaded"));
        }
        if request.program != info.identity {
            return Err(RpcError::new(
                ErrorKind::IdentityMismatch,
                "The runtime runs a different program than the recording is for",
            ));
        }
        let status = self.scan_status().ok_or_else(|| invalid_state("Start the program to record it"))?;
        let index = match &request.task {
            Some(name) => status
                .tasks
                .iter()
                .position(|t| t.name.eq_ignore_ascii_case(name))
                .ok_or_else(|| invalid(format!("The program has no task {name}")))?,
            None => status.bus_task.as_ref().and_then(|bus| status.tasks.iter().position(|t| &t.name == bus)).unwrap_or(0),
        };
        let task = status.tasks.get(index).ok_or_else(|| invalid_state("The program has no task"))?;
        let variables = request.channels.iter().map(|symbol| Self::variable(&info, symbol)).collect::<Result<Vec<_>, _>>()?;
        let kinds = request.channels.iter().map(|symbol| symbol.kind.clone()).collect();
        let recording = crate::scope::Recording::new(index, request.every, variables, kinds, request.samples, request.trigger);
        let id = self.recorder.lock().unwrap_or_else(|e| e.into_inner()).start(recording);
        Ok(ScopeStarted {
            recording: id,
            task: task.name.clone(),
            period_ns: task.period_ns * u64::from(request.every),
            every: request.every,
            samples: request.samples,
        })
    }

    /// The samples of a recording after `after`.
    pub fn scope_read(&self, request: &ScopeRead) -> Result<ScopeData, RpcError> {
        let slot = self.recorder.lock().unwrap_or_else(|e| e.into_inner());
        match &slot.recording {
            Some(recording) if recording.id == request.recording => {
                let message = slot.ended.as_ref().filter(|(id, _)| *id == recording.id).map(|(_, why)| why.clone());
                let max = request.max.unwrap_or(MAX_SCOPE_READ).min(MAX_SCOPE_READ);
                Ok(recording.read(request.after, max, message))
            }
            _ => Err(invalid_state("No such recording; start a new one")),
        }
    }

    /// `runtime.scope.note` (runtime v0.29.0, API v1.22): an alarm from the HMI gateway as an
    /// event at the newest sample of the scope recording and the black box.
    pub fn scope_note(&self, note: &ScopeNote) -> Result<(), RpcError> {
        plc_runtime_client::scope::validate_note(note).map_err(invalid)?;
        let kind = if note.kind == plc_runtime_client::scope::EVENT_NOTE { plc_runtime_client::scope::EVENT_NOTE } else { plc_runtime_client::scope::EVENT_ALARM };
        // At a sample of a scope recording (runtime v0.31.0): there, and at the black box's
        // sample of the same moment, as long as their buffers hold it.
        if let (Some(id), Some(time_ns)) = (note.recording, note.time_ns) {
            let moment = {
                let mut slot = self.recorder.lock().unwrap_or_else(|e| e.into_inner());
                match slot.recording.as_mut().filter(|r| r.id == id) {
                    Some(recording) => {
                        let moment = recording.program_ns(time_ns);
                        recording.note_at(kind, note.text.clone(), moment);
                        moment
                    }
                    None => return Err(invalid_state("That scope recording is gone; a new one has started")),
                }
            };
            let mut slot = self.black_box_recorder.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(recording) = &mut slot.recording {
                recording.note_at(kind, note.text.clone(), moment);
            }
            return Ok(());
        }
        // An alarm that came saves the black box's window around it (runtime v0.30.0) when
        // its setup asks; one already being filled has the alarm in it.
        let save = note.raised
            && self.black_box.lock().unwrap_or_else(|e| e.into_inner()).setup.as_ref().is_some_and(|s| s.config.on_alarm);
        for (recorder, black_box) in [(&self.recorder, false), (&self.black_box_recorder, true)] {
            let mut slot = recorder.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(recording) = &mut slot.recording {
                recording.note(kind, note.text.clone(), true);
                if black_box && save {
                    recording.force(plc_runtime_client::scope::EVENT_ALARM);
                }
            }
        }
        Ok(())
    }

    /// Stops a recording; its samples can still be read until the next start.
    pub fn scope_stop(&self, request: &ScopeStop) -> Result<(), RpcError> {
        let mut slot = self.recorder.lock().unwrap_or_else(|e| e.into_inner());
        if slot.recording.as_ref().is_some_and(|r| r.id == request.recording) {
            slot.end("Stopped");
        }
        Ok(())
    }

    pub fn read_symbols(&self, request: &ReadRequest) -> Result<ReadResult, RpcError> {
        validate_symbols(&request.program, &request.symbols, MAX_SYMBOLS).map_err(invalid)?;
        let info = self.info();
        if info.identity.is_empty() {
            return Err(invalid_state("No program is loaded"));
        }
        if request.program != info.identity {
            return Err(RpcError::new(
                ErrorKind::IdentityMismatch,
                "The runtime runs a different program than the request is for",
            ));
        }
        let variables = request
            .symbols
            .iter()
            .map(|symbol| Self::variable(&info, symbol))
            .collect::<Result<Vec<_>, _>>()?;
        let raw = self.read(variables)?;
        // A deploy between the lookup and the read would give values of another program.
        if self.info().identity != info.identity {
            return Err(RpcError::new(
                ErrorKind::IdentityMismatch,
                "The program was swapped during the read",
            ));
        }
        let values = request
            .symbols
            .iter()
            .zip(raw)
            .map(|(symbol, bytes)| {
                let value = IecValue::from_le_bytes(&symbol.kind, &bytes).map_err(|error| {
                    RpcError::new(ErrorKind::Failed, format!("{}: {error}", symbol.path))
                })?;
                Ok(Reading {
                    path: symbol.path.clone(),
                    value,
                    quality: None,
                    quality_text: None,
                })
            })
            .collect::<Result<Vec<_>, RpcError>>()?;
        Ok(ReadResult {
            program: request.program.clone(),
            values,
            // Proof for the HMI that the program runs (v1.34): 0 while it is stopped.
            scans: Some(self.scan_status().map_or(0, |status| status.scans)),
        })
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            version: runtime_version(),
            state: self.run_state(),
            capabilities: Capabilities {
                update: self.updater.is_some(),
                signed_updates: self.updater.as_ref().is_some_and(|updater| !updater.trust().unsigned),
                update_keys: self.updater.as_ref().map(|updater| updater.trust().key_ids()).unwrap_or_default(),
                opcua: self.opcua.as_ref().is_some_and(|opcua| opcua.host.installed()),
                extensions: self.extensions.is_some(),
                ..capabilities(self.deployer.is_some(), &self.drivers)
            },
            test_server: false,
            target: Some(crate::bundle::current_target()),
            services: self.services().map(|services| services.statuses()).unwrap_or_default(),
            io: match &self.io_live {
                Some(read) => read(),
                None => self.io_modules.clone(),
            },
            remote_io: self
                .remote_modules
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .filter_map(|read| read())
                .collect(),
            tasks: self.scan_status().map(|status| task_statuses(&status)).unwrap_or_default(),
            drivers: crate::drivers::statuses(&self.drivers),
            login: None,
        }
    }
}

/// The tasks for `runtime.status` (plugin API v1.17).
pub fn task_statuses(status: &Status) -> Vec<plc_runtime_client::TaskStatus> {
    status
        .tasks
        .iter()
        .map(|task| plc_runtime_client::TaskStatus {
            name: task.name.clone(),
            priority: task.priority,
            period_ns: task.period_ns,
            runs: task.runs,
            overruns: task.overruns,
            last_ns: task.last_ns,
            max_ns: task.max_ns,
            max_jitter_ns: task.max_jitter_ns,
            thread: status.threads > 1,
            bus: status.bus_task.as_deref() == Some(task.name.as_str()),
        })
        .collect()
}

/// What the runtime offers over the control port.
pub fn capabilities(deploy: bool, drivers: &[procerion_driver::Installed]) -> Capabilities {
    // Modbus it drives itself; the rest through its installed drivers.
    let mut fieldbus = vec![
        "modbus".to_owned(),
        "modbus-rtu".to_owned(),
        "bacnet".to_owned(),
        "ethernetip".to_owned(),
    ];
    for protocol in drivers.iter().flat_map(|d| &d.manifest.protocols) {
        if !fieldbus.contains(protocol) {
            fieldbus.push(protocol.clone());
        }
    }
    Capabilities {
        status: true,
        start_stop: true,
        deploy,
        // Breakpoints and steps in a program built for them (runtime v0.91.0).
        debug: true,
        // Conditions and hit counts (runtime v0.92.0).
        debug_conditions: true,
        variables: VariableAccess {
            read: true,
            write: true,
            subscribe: true,
            max_symbols: MAX_SYMBOLS as u32,
            min_interval_ms: MIN_INTERVAL_MS,
            write_modes: vec![WriteMode::Write, WriteMode::Force, WriteMode::Release],
            strings: true,
        },
        compile: Default::default(),
        points: false,
        // fieldbus.json (runtime v0.10.0) and bus.scan (v0.11.0) for the buses it drives itself
        // or through a driver (v0.12.0).
        fieldbus,
        scan: true,
        // Scope recordings (runtime v0.25.0, API v1.18).
        scope: true,
        // Scope triggers (runtime v0.26.0, API v1.19).
        scope_trigger: true,
        scope_auto: true,
        life: true,
        // The black box on the PLC (runtime v0.27.0, API v1.20).
        blackbox: true,
        // Writes, forces, releases and overruns in recordings (runtime v0.28.0, API v1.21).
        scope_events: true,
        // Alarms from the HMI gateway, and recordings that go on through uploads (runtime
        // v0.29.0, API v1.22).
        scope_notes: true,
        // The black box saves at alarms from the HMI gateway (runtime v0.30.0, API v1.23).
        alarm_saves: true,
        // Notes from an IDE at a sample (runtime v0.31.0, API v1.24).
        user_notes: true,
        // The alarm history on the PLC (runtime v0.43.0, API v1.25).
        alarm_history: true,
        alarm_erase: true,
        alarm_marks: true,
        // Recipes on the PLC, loaded and saved by the program (runtime v0.60.0, API v1.32).
        recipes: true,
        // Web data fetched by the runtime, secrets on the PLC (runtime v0.65.0, API v1.35).
        data_sources: true,
        mqtt: true,
        mqtt_publish: true,
        url_templates: true,
        // Roles and the runtime's own users (runtime v0.70.0, API v1.38).
        users: true,
        certificates: true,
        // PINs for the touch panels, checked for the HMI gateway (runtime v0.76.0, API v1.42).
        pins: true,
        // The last lines of each helper process (runtime v0.84.0, API v1.46).
        service_logs: true,
        // An upload can carry every value over by path and type (runtime v0.87.0, API v1.47).
        keep_values: true,
        // The project copy with the program (runtime v0.88.0, API v1.48).
        project_copy: deploy,
        // Set by the controller when the OPC UA server lies beside the runtime (API v1.40).
        opcua: false,
        extensions: false,
        // Set by the controller from its update keys (API v1.41).
        signed_updates: false,
        update_keys: Vec::new(),
        // Initial values again for the stopped program, RETAIN too (runtime v0.59.0, API v1.30).
        retain_reset: true,
        // Devices named and addressed over the bus by their driver (runtime v0.46.0, API v1.28).
        configure: drivers.iter().filter(|d| d.manifest.configures()).flat_map(|d| d.manifest.protocols.clone()).collect(),
        // Set by the controller when it takes updates.
        update: false,
    }
}

fn invalid(message: impl Into<String>) -> RpcError {
    RpcError::new(ErrorKind::InvalidRequest, message)
}

pub fn status_json(status: &Status) -> Value {
    json!({
        "scans": status.scans,
        "overruns": status.overruns,
        "cycle_ns": status.cycle_ns,
        "tasks": status
            .tasks
            .iter()
            .map(|task| json!({
                "name": task.name,
                "interval_ns": task.interval_ns,
                "every": task.every,
                // Runtime v0.18.0: the figures per task.
                "period_ns": task.period_ns,
                "priority": task.priority,
                "runs": task.runs,
                "overruns": task.overruns,
                "last_ns": task.last_ns,
                "max_ns": task.max_ns,
                "max_jitter_ns": task.max_jitter_ns,
                "recent_max_ns": task.recent_max_ns,
                "watchdog_ns": task.watchdog_ns,
            }))
            .collect::<Vec<_>>(),
        "threads": status.threads,
        "bus_task": status.bus_task,
        "last_ns": status.last_ns,
        "max_ns": status.max_ns,
        "max_jitter_ns": status.max_jitter_ns,
        "recent_max_ns": status.recent_max_ns,
        "recent_jitter_ns": status.recent_jitter_ns,
        // Scans started less than 10, 20, ... 1000 µs late, and the rest.
        "jitter_below_us": crate::scan::JITTER_BUCKETS_US,
        "jitter_counts": status.jitter_counts,
        "bus_errors": status.bus_errors,
        "io": status.io,
        "io_errors": status.io_errors,
        "realtime": status.realtime,
        "watchdog_ns": status.watchdog_ns,
        "fault": status.fault,
    })
}

/// What a service's login may do: status, read, write and subscribe. Never deploy, start,
/// stop, update, scan buses or see the panels' access token. The OPC UA server may also check
/// its clients' logins; the HMI gateway may note alarms and read their history.
fn service_may(service: Service, method: &str) -> bool {
    match service {
        // Operators log in on the HMI panels as runtime users (Studio 0.999.273, runtime v0.75.0).
        Service::Hmi => service_allowed(method) || method == plc_runtime_client::users::USERS_VERIFY_METHOD,
        Service::Opcua => {
            matches!(method, "runtime.status" | SUBSCRIBE_METHOD | UNSUBSCRIBE_METHOD | plc_runtime_client::users::USERS_VERIFY_METHOD)
                || method == plc_runtime_client::READ_METHOD
                || method == plc_runtime_client::WRITE_METHOD
        }
        Service::Extension => {
            matches!(method, "runtime.status" | SUBSCRIBE_METHOD | UNSUBSCRIBE_METHOD)
                || method == plc_runtime_client::READ_METHOD
                || method == plc_runtime_client::WRITE_METHOD
        }
    }
}

/// What the HMI gateway's login may do.
fn service_allowed(method: &str) -> bool {
    // The gateway's alarms in the recordings (runtime v0.29.0).
    matches!(method, "runtime.status" | SUBSCRIBE_METHOD | UNSUBSCRIBE_METHOD | SCOPE_NOTE_METHOD | plc_runtime_client::alarms::ALARM_HISTORY_METHOD)
        || method == plc_runtime_client::READ_METHOD
        || method == plc_runtime_client::WRITE_METHOD
}

/// Whether a service's login may reach `paths` under the symbol configuration `symbols`
/// (runtime v0.42.0): `write` needs read_write. Without a configuration, every path.
fn service_reaches<'a>(symbols: Option<&crate::symbols::Symbols>, paths: impl IntoIterator<Item = &'a str>, write: bool) -> Result<(), RpcError> {
    let Some(symbols) = symbols else { return Ok(()) };
    for path in paths {
        let access = symbols.access(path);
        let allowed = if write { access == Some(crate::symbols::Access::ReadWrite) } else { access.is_some() };
        if !allowed {
            let what = if write { "write to" } else { "read" };
            return Err(RpcError::new(ErrorKind::Authentication, format!("The symbol configuration does not let the service {what} {path}")));
        }
    }
    Ok(())
}

/// One connection's protocol state.
struct Session {
    controller: Arc<Controller>,
    credentials: Arc<Credentials>,
    /// The certificate store (runtime v0.71.0).
    certificates: Arc<crate::certificate::Store>,
    /// Distinguishes connections, for example whose upload a chunk belongs to.
    id: u64,
    peer: String,
    user: Option<String>,
    /// A service's login: only read, write and subscribe.
    service: Option<Service>,
    /// The extension whose service logged in (runtime v0.79.0).
    extension: Option<String>,
    /// A person's login and role (runtime v0.70.0).
    login: Option<Login>,
    failures: u32,
    sampler: Sampler,
    /// The successful writes of an extension's service not yet in the log (runtime v0.83.0).
    write_log: WriteLog,
}

/// An extension's service writes what it measures as often as it changes (an EV charger's
/// power every few seconds), so its successful writes go into the log as a count at most every
/// [`WRITE_LOG_EVERY`]; a failed write is logged at once, as every write of a person or the HMI.
#[derive(Default)]
struct WriteLog {
    since: Option<Instant>,
    writes: u64,
    targets: u64,
}

const WRITE_LOG_EVERY: Duration = Duration::from_secs(600);

impl WriteLog {
    /// Counts a successful write; gives the line to log when the time has come.
    fn count(&mut self, targets: usize, now: Instant) -> Option<String> {
        self.writes += 1;
        self.targets += targets as u64;
        let first = self.since.is_none();
        let since = *self.since.get_or_insert(now);
        if !first && now.duration_since(since) < WRITE_LOG_EVERY {
            return None;
        }
        let line = format!("{} writes of {} values", self.writes, self.targets);
        *self = WriteLog {
            since: Some(now),
            ..WriteLog::default()
        };
        Some(line)
    }
}

impl Session {
    /// The reply, and whether to close the connection afterwards.
    fn respond(&mut self, message: &Value) -> (Option<Value>, bool) {
        let Some(id) = message.get("id").cloned() else {
            // Notifications from the client are ignored.
            return (None, false);
        };
        let method = message.get("method").and_then(Value::as_str);
        let result = match method {
            Some(method)
                if message.get("jsonrpc").and_then(Value::as_str) == Some("2.0") && id.is_u64() =>
            {
                self.dispatch(
                    method,
                    message.get("params").cloned().unwrap_or(Value::Null),
                )
            }
            _ => Err(invalid("Invalid JSON-RPC request")),
        };
        let close = self.failures >= MAX_LOGIN_FAILURES;
        let reply = match result {
            Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
            Err(error) => json!({"jsonrpc":"2.0","id":id,"error":error.to_json()}),
        };
        (Some(reply), close)
    }

    fn dispatch(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        let encode = |value: Result<Value, serde_json::Error>| {
            value.map_err(|_| RpcError::new(ErrorKind::Failed, "Could not encode the answer"))
        };
        match method {
            HELLO_METHOD => {
                return Ok(json!({
                    "runtime": runtime_version(),
                    "protocol": PROTOCOL,
                    "target": crate::bundle::current_target(),
                    "deploy": self.controller.deployer().is_ok(),
                    // `keep` on procerion.deploy.finish (runtime v0.87.0).
                    "keep_values": true,
                    "program": self.controller.identity(),
                    "api": {"major": plc_runtime_client::API_MAJOR, "minor": plc_runtime_client::API_MINOR},
                }))
            }
            LOGIN_METHOD => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Login {
                    username: String,
                    password: String,
                }
                let login: Login =
                    serde_json::from_value(params).map_err(|_| invalid("Invalid login"))?;
                let Some(role) = self.credentials.role(&login.username, &login.password) else {
                    self.failures += 1;
                    self.user = None;
                    self.service = None;
                    self.extension = None;
                    self.login = None;
                    self.sampler.clear();
                    eprintln!(
                        "control: login refused for {:?} from {}",
                        login.username, self.peer
                    );
                    std::thread::sleep(Duration::from_secs(1));
                    return Err(RpcError::new(
                        ErrorKind::Authentication,
                        "Wrong user name or password",
                    ));
                };
                self.service = match role {
                    Role::Service(service) => Some(service),
                    Role::User(_) => None,
                };
                self.extension = (self.service == Some(Service::Extension))
                    .then(|| plc_runtime_client::extensions::service_of(&login.username).map(str::to_owned))
                    .flatten();
                self.login = match role {
                    Role::User(person) => {
                        eprintln!("control: {:?} logged in from {} as {}", login.username, self.peer, person.level.key());
                        Some(person)
                    }
                    Role::Service(_) => {
                        eprintln!("control: {:?} logged in from {}", login.username, self.peer);
                        None
                    }
                };
                self.user = Some(login.username);
                self.failures = 0;
                self.sampler.clear();
                return encode(serde_json::to_value(self.snapshot()));
            }
            _ => {}
        }
        if self.user.is_none() {
            return Err(RpcError::new(ErrorKind::NotConnected, "Log in first"));
        }
        if let Some(service) = self.service {
            if !service_may(service, method) {
                return Err(RpcError::new(
                    ErrorKind::Authentication,
                    format!("The {}'s login may only read, write and subscribe", service.name()),
                ));
            }
            if method == plc_runtime_client::users::USERS_VERIFY_METHOD {
                return self.verify(params);
            }
        }
        if self.service.is_none() {
            let needed = plc_runtime_client::users::required(method, &params);
            let have = self.login.as_ref().map(|login| login.level);
            if have.is_none_or(|have| have < needed) {
                return Err(RpcError::new(
                    ErrorKind::Forbidden,
                    plc_runtime_client::users::refusal(method, needed, have.unwrap_or(Level::Viewer)),
                ));
            }
        }
        match method {
            "runtime.status" => {}
            plc_runtime_client::users::USERS_LIST_METHOD
            | plc_runtime_client::users::USERS_SET_METHOD
            | plc_runtime_client::users::USERS_DELETE_METHOD
            | plc_runtime_client::users::PASSWORD_METHOD => return self.users(method, params),
            // An administrator's HMI gateway on a PC checks its operators' logins too.
            plc_runtime_client::users::USERS_VERIFY_METHOD => return self.verify(params),
            plc_runtime_client::certificate::CERTIFICATES_LIST_METHOD
            | plc_runtime_client::certificate::CERTIFICATES_RENEW_METHOD
            | plc_runtime_client::certificate::CERTIFICATES_REQUEST_METHOD
            | plc_runtime_client::certificate::CERTIFICATES_INSTALL_METHOD
            | plc_runtime_client::certificate::CERTIFICATES_TRUST_METHOD
            | plc_runtime_client::certificate::CERTIFICATES_REJECT_METHOD
            | plc_runtime_client::certificate::CERTIFICATES_DELETE_METHOD => {
                return self.certificates(method, params)
            }
            crate::hmi::TOKEN_METHOD => {
                let renew = params.get("renew").and_then(Value::as_bool).unwrap_or(false);
                let token = self.controller.hmi_token(renew)?;
                eprintln!(
                    "control: HMI access token {} by {:?}",
                    if renew { "renewed" } else { "shown" },
                    self.user.as_deref().unwrap_or("")
                );
                return Ok(json!({"token": token}));
            }
            "runtime.start" => self.controller.start()?,
            crate::deploy::BEGIN_METHOD => {
                return self.controller.deployer()?.begin(self.id, params)
            }
            crate::deploy::CHUNK_METHOD => {
                return self.controller.deployer()?.chunk(self.id, params)
            }
            crate::deploy::FINISH_METHOD => {
                let controller = self.controller.clone();
                return controller.deployer()?.finish(self.id, params, &controller);
            }
            "runtime.stop" => self.controller.stop()?,
            plc_runtime_client::alarms::ALARM_HISTORY_METHOD => {
                let request: plc_runtime_client::alarms::AlarmHistoryRequest = serde_json::from_value(params)
                    .map_err(|error| invalid(format!("Invalid alarm history request: {error}")))?;
                return encode(serde_json::to_value(self.controller.alarm_history(&request)));
            }
            plc_runtime_client::recipes::RECIPE_LIST_METHOD => {
                return encode(serde_json::to_value(self.controller.recipe_list()));
            }
            plc_runtime_client::datasources::STATUS_METHOD => {
                return encode(serde_json::to_value(self.controller.data_status()));
            }
            plc_runtime_client::datasources::SECRET_LIST_METHOD => {
                return encode(serde_json::to_value(self.controller.secret_list()));
            }
            plc_runtime_client::extensions::LIST_METHOD => {
                return encode(serde_json::to_value(self.controller.extension_list()?));
            }
            plc_runtime_client::SERVICE_LOG_METHOD => {
                return encode(serde_json::to_value(self.controller.service_log(params)?));
            }
            plc_runtime_client::extensions::BEGIN_METHOD => {
                eprintln!("control: extension install begun by {:?}", self.user.as_deref().unwrap_or(""));
                return self.controller.extension_store()?.begin(self.id, params);
            }
            plc_runtime_client::extensions::CHUNK_METHOD => {
                return self.controller.extension_store()?.chunk(self.id, params);
            }
            plc_runtime_client::extensions::FINISH_METHOD => {
                let by = self.user.clone().unwrap_or_default();
                return encode(serde_json::to_value(self.controller.extension_finish(self.id, params, &by)?));
            }
            plc_runtime_client::extensions::REMOVE_METHOD => {
                let remove: plc_runtime_client::extensions::Remove = serde_json::from_value(params)
                    .map_err(|_| invalid("Invalid removal: give the extension's id"))?;
                let by = self.user.clone().unwrap_or_default();
                self.controller.extension_remove(&remove.id, &by)?;
                return Ok(json!({}));
            }
            plc_runtime_client::datasources::SECRET_SET_METHOD => {
                let set: plc_runtime_client::datasources::SecretSet = serde_json::from_value(params)
                    .map_err(|_| invalid("Invalid secret: give name and value"))?;
                self.controller.secret_set(&set, self.user.as_deref().unwrap_or(""))?;
                return Ok(json!({}));
            }
            plc_runtime_client::RETAIN_RESET_METHOD => {
                let by = self.user.clone().unwrap_or_default();
                return encode(serde_json::to_value(self.controller.retain_reset(&by)?));
            }
            plc_runtime_client::alarms::ALARM_ERASE_METHOD => {
                let by = self.user.clone().unwrap_or_default();
                return encode(serde_json::to_value(self.controller.alarm_erase(&by)));
            }
            plc_runtime_client::project_copy::GET_METHOD => {
                let request: plc_runtime_client::project_copy::ProjectRequest = serde_json::from_value(params)
                    .map_err(|error| invalid(format!("Invalid project copy request: {error}")))?;
                return encode(serde_json::to_value(self.controller.project_get(&request)?));
            }
            plc_runtime_client::blackbox::BLACKBOX_LIST_METHOD => {
                return encode(serde_json::to_value(self.controller.black_box_list()));
            }
            plc_runtime_client::blackbox::BLACKBOX_GET_METHOD => {
                let request: plc_runtime_client::blackbox::BlackBoxId = serde_json::from_value(params)
                    .map_err(|error| invalid(format!("Invalid black box request: {error}")))?;
                return encode(serde_json::to_value(self.controller.black_box_get(&request.id)?));
            }
            plc_runtime_client::blackbox::BLACKBOX_DELETE_METHOD => {
                let request: plc_runtime_client::blackbox::BlackBoxId = serde_json::from_value(params)
                    .map_err(|error| invalid(format!("Invalid black box request: {error}")))?;
                self.controller.black_box_delete(&request.id)?;
                eprintln!("control: black box {} deleted by {:?}", request.id, self.user.as_deref().unwrap_or(""));
                return Ok(json!({}));
            }
            plc_runtime_client::blackbox::BLACKBOX_SAVE_METHOD => {
                self.controller.save_black_box()?;
                return Ok(json!({}));
            }
            SCOPE_START_METHOD => {
                let request: ScopeStart = serde_json::from_value(params)
                    .map_err(|error| invalid(format!("Invalid scope start: {error}")))?;
                return encode(serde_json::to_value(self.controller.scope_start(&request)?));
            }
            SCOPE_READ_METHOD => {
                let request: ScopeRead = serde_json::from_value(params)
                    .map_err(|error| invalid(format!("Invalid scope read: {error}")))?;
                return encode(serde_json::to_value(self.controller.scope_read(&request)?));
            }
            SCOPE_STOP_METHOD => {
                let request: ScopeStop = serde_json::from_value(params)
                    .map_err(|error| invalid(format!("Invalid scope stop: {error}")))?;
                self.controller.scope_stop(&request)?;
            }
            plc_runtime_client::debug::SET_METHOD => {
                let request: plc_runtime_client::debug::Breakpoints = serde_json::from_value(params)
                    .map_err(|error| invalid(format!("Invalid breakpoints: {error}")))?;
                return encode(serde_json::to_value(self.controller.debug_set(&request)?));
            }
            plc_runtime_client::debug::STATE_METHOD => {
                return encode(serde_json::to_value(self.controller.debug_state()));
            }
            plc_runtime_client::debug::RESUME_METHOD => {
                let request: plc_runtime_client::debug::ResumeRequest = serde_json::from_value(params)
                    .map_err(|error| invalid(format!("Invalid resume: {error}")))?;
                return encode(serde_json::to_value(self.controller.debug_resume(request.mode)?));
            }
            SCOPE_NOTE_METHOD => {
                let note: ScopeNote = serde_json::from_value(params)
                    .map_err(|error| invalid(format!("Invalid scope note: {error}")))?;
                self.controller.scope_note(&note)?;
            }
            plc_runtime_client::READ_METHOD => {
                let request: ReadRequest = serde_json::from_value(params)
                    .map_err(|error| invalid(format!("Invalid read request: {error}")))?;
                if self.service.is_some() {
                    service_reaches(self.controller.symbols().as_deref(), request.symbols.iter().map(|s| s.path.as_str()), false)?;
                    self.extension_reaches(request.symbols.iter().map(|s| s.path.as_str()), false)?;
                }
                return encode(serde_json::to_value(
                    self.controller.read_symbols(&request)?,
                ));
            }
            plc_runtime_client::WRITE_METHOD => {
                let request: WriteRequest = serde_json::from_value(params)
                    .map_err(|error| invalid(format!("Invalid write request: {error}")))?;
                if self.service.is_some() {
                    let symbols = self.controller.symbols();
                    if symbols.is_some() && request.mode != plc_runtime_client::WriteMode::Write {
                        return Err(RpcError::new(ErrorKind::Authentication, "With a symbol configuration the HMI gateway may only write, not force or release"));
                    }
                    service_reaches(symbols.as_deref(), request.targets.iter().map(|t| t.symbol.path.as_str()), true)?;
                    if self.extension.is_some() && request.mode != plc_runtime_client::WriteMode::Write {
                        return Err(RpcError::new(ErrorKind::Authentication, "An extension's service may only write, not force or release"));
                    }
                    self.extension_reaches(request.targets.iter().map(|t| t.symbol.path.as_str()), true)?;
                }
                let reply = self.controller.write_symbols(&request);
                // Every write is logged with who asked; values are not secrets.
                let paths: Vec<_> = request
                    .targets
                    .iter()
                    .map(|t| t.symbol.path.as_str())
                    .collect();
                let by = self.user.as_deref().unwrap_or("");
                match &reply {
                    Ok(_) if self.extension.is_some() => {
                        if let Some(count) = self.write_log.count(paths.len(), Instant::now()) {
                            eprintln!("control: {by:?}: {count} applied (logged every {} min)", WRITE_LOG_EVERY.as_secs() / 60);
                        }
                    }
                    _ => eprintln!(
                        "control: {} {} {:?} by {:?}: {}",
                        request.mode.as_str(),
                        paths.len(),
                        paths,
                        by,
                        match &reply {
                            Ok(_) => "applied".to_owned(),
                            Err(error) => error.message.clone(),
                        }
                    ),
                }
                return encode(serde_json::to_value(reply?));
            }
            SUBSCRIBE_METHOD => {
                let request: plc_runtime_client::SubscribeRequest = serde_json::from_value(params)
                    .map_err(|error| invalid(format!("Invalid subscription request: {error}")))?;
                if self.service.is_some() {
                    service_reaches(self.controller.symbols().as_deref(), request.symbols.iter().map(|s| s.path.as_str()), false)?;
                    self.extension_reaches(request.symbols.iter().map(|s| s.path.as_str()), false)?;
                }
                let reply = self.sampler.subscribe(request, Instant::now())?;
                return encode(serde_json::to_value(reply));
            }
            UNSUBSCRIBE_METHOD => {
                let request: Unsubscribe = serde_json::from_value(params)
                    .map_err(|error| invalid(format!("Invalid unsubscribe: {error}")))?;
                self.sampler.unsubscribe(&request.subscription);
                return encode(serde_json::to_value(request));
            }
            plc_runtime_client::bus::SCAN_METHOD => {
                let request: plc_runtime_client::bus::ScanRequest = serde_json::from_value(params)
                    .map_err(|error| invalid(format!("Invalid scan request: {error}")))?;
                request.validate().map_err(invalid)?;
                let result = match request.protocol.as_str() {
                    "modbus" => crate::modbus_io::scan(&request)
                        .map_err(|error| RpcError::new(ErrorKind::Failed, error))?,
                    "bacnet" => crate::bacnet::scan(&request)
                        .map_err(|error| RpcError::new(ErrorKind::Failed, error))?,
                    "ethernetip" => crate::eip::scan(&request)
                        .map_err(|error| RpcError::new(ErrorKind::Failed, error))?,
                    other if procerion_driver::for_protocol(&self.controller.drivers, other).is_some() => {
                        let driver = procerion_driver::for_protocol(&self.controller.drivers, other).unwrap();
                        crate::drivers::scan(driver, &request)
                            .map_err(|error| RpcError::new(ErrorKind::Failed, error))?
                    }
                    other => {
                        return Err(RpcError::new(
                            ErrorKind::Unsupported,
                            format!("The runtime has no driver for {other}"),
                        ))
                    }
                };
                eprintln!("control: bus.scan {} by {:?}: {} device(s)", request.protocol, self.user.as_deref().unwrap_or(""), result.devices.len());
                return encode(serde_json::to_value(result));
            }
            plc_runtime_client::bus::CONFIGURE_METHOD => {
                let request: plc_runtime_client::bus::ConfigureRequest = serde_json::from_value(params)
                    .map_err(|error| invalid(format!("Invalid device setting: {error}")))?;
                request.validate().map_err(invalid)?;
                let driver = procerion_driver::for_protocol(&self.controller.drivers, &request.protocol)
                    .filter(|d| d.manifest.configures())
                    .ok_or_else(|| RpcError::new(ErrorKind::Unsupported, format!("The runtime cannot set devices up on {}", request.protocol)))?;
                let result = crate::drivers::configure(driver, &request)
                    .map_err(|error| RpcError::new(ErrorKind::Failed, error))?;
                // Who changed what on the bus, for the log (no secrets in it).
                eprintln!("control: bus.configure {} {} {:?} by {:?}: {}", request.protocol, request.device, request.action, self.user.as_deref().unwrap_or(""), result.message);
                return encode(serde_json::to_value(result));
            }
            crate::update::BEGIN_METHOD | crate::update::CHUNK_METHOD | crate::update::FINISH_METHOD => {
                let updater = self.controller.updater.as_ref().ok_or_else(|| {
                    RpcError::new(ErrorKind::Unsupported, "The runtime was started without updates")
                })?;
                if method == crate::update::BEGIN_METHOD {
                    eprintln!("control: update begun by {:?}", self.user.as_deref().unwrap_or(""));
                    return updater.begin(self.id, params);
                }
                if method == crate::update::CHUNK_METHOD {
                    return updater.chunk(self.id, params);
                }
                let (header, staged) = updater.finish(self.id, params)?;
                eprintln!("control: update to v{} by {:?}; the runtime restarts", header.version, self.user.as_deref().unwrap_or(""));
                // Answer first; the new runtime takes this process's place shortly after.
                let controller = self.controller.clone();
                let home = updater.home().to_path_buf();
                let version = header.version.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    let error = crate::update::apply(&header, &staged, &home, &controller);
                    eprintln!("update: {error}");
                    // Not installed: the old runtime runs on; start its program again.
                    let _ = controller.start();
                });
                return Ok(json!({"version": version, "restarting": true}));
            }
            SCAN_STATUS_METHOD => {
                return Ok(json!({
                    "state": self.controller.run_state(),
                    "scan": self.controller.scan_status().as_ref().map(status_json),
                }))
            }
            _ => {
                return Err(RpcError::new(
                    ErrorKind::Unsupported,
                    "The action is not supported by the runtime",
                ))
            }
        }
        encode(serde_json::to_value(self.snapshot()))
    }

    /// Whether an extension's service may read (or write) `paths`: only those its program's
    /// `services.json` gives it. Other logins pass.
    fn extension_reaches<'a>(&self, paths: impl IntoIterator<Item = &'a str>, write: bool) -> Result<(), RpcError> {
        let Some(id) = &self.extension else { return Ok(()) };
        let service = self.controller.extension_use(id).ok_or_else(|| {
            RpcError::new(ErrorKind::Authentication, format!("The running program does not use {id}"))
        })?;
        for path in paths {
            let allowed = if write { service.may_write(path) } else { service.may_read(path) };
            if !allowed {
                let what = if write { "write to" } else { "read" };
                return Err(RpcError::new(ErrorKind::Authentication, format!("{id} may not {what} {path}")));
            }
        }
        Ok(())
    }

    /// The controller's snapshot with this connection's login.
    fn snapshot(&self) -> Snapshot {
        let mut snapshot = self.controller.snapshot();
        snapshot.login = self.login.clone();
        snapshot
    }

    /// `runtime.users.verify` for the OPC UA server: whether a person's name and password log in,
    /// and with which role. A service's own name never does. A wrong answer takes a second, as a
    /// refused login does, and is logged with the name only.
    fn verify(&mut self, params: Value) -> Result<Value, RpcError> {
        use plc_runtime_client::users::{Verified, VerifyUser};
        let request: VerifyUser = serde_json::from_value(params).map_err(|_| invalid("Invalid login"))?;
        if let Some(pin) = &request.pin {
            return self.verify_pin(pin, &request);
        }
        let login = if Credentials::is_service_name(&request.name) {
            None
        } else {
            match self.credentials.role(&request.name, &request.password) {
                Some(Role::User(login)) => Some(login),
                _ => None,
            }
        };
        if login.is_none() {
            let by = self.service.map_or("HMI gateway of an administrator", Service::name);
            eprintln!("control: login refused for {:?} (checked by the {by})", request.name);
            std::thread::sleep(Duration::from_secs(1));
        }
        serde_json::to_value(Verified { login }).map_err(|e| RpcError::new(ErrorKind::Failed, e.to_string()))
    }

    /// A PIN from the HMI gateway (runtime v0.76.0): the user the store keeps it for. Only the HMI
    /// gateway and administrators may ask; a wrong PIN takes a second and is logged without it.
    fn verify_pin(&mut self, pin: &str, request: &plc_runtime_client::users::VerifyUser) -> Result<Value, RpcError> {
        use plc_runtime_client::users::Verified;
        if self.service == Some(Service::Opcua) {
            return Err(RpcError::new(ErrorKind::Forbidden, "PINs are for the HMI panels only"));
        }
        if !request.name.is_empty() || !request.password.is_empty() {
            return Err(invalid("A PIN comes alone, without a name or password"));
        }
        let store = self
            .credentials
            .store()
            .cloned()
            .ok_or_else(|| RpcError::new(ErrorKind::Unsupported, "This runtime keeps no users of its own (see its log)"))?;
        let found = store.check_pin(pin).map_err(|e| RpcError::new(ErrorKind::Busy, e))?;
        let login = found.map(|(name, level)| Login { name, level, source: Source::Runtime });
        if login.is_none() {
            let by = self.service.map_or("HMI gateway of an administrator", Service::name);
            eprintln!("control: wrong PIN (checked by the {by})");
            std::thread::sleep(Duration::from_secs(1));
        }
        serde_json::to_value(Verified { login }).map_err(|e| RpcError::new(ErrorKind::Failed, e.to_string()))
    }

    /// `runtime.users.*` (runtime v0.70.0): the store's users for administrators, and the own
    /// password for a user the store keeps.
    fn users(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        use plc_runtime_client::users::*;
        let failed = |e: String| RpcError::new(ErrorKind::Failed, e);
        let login = self.login.clone().ok_or_else(|| RpcError::new(ErrorKind::NotConnected, "Log in first"))?;
        let store = self.credentials.store().cloned();
        let no_store = || RpcError::new(ErrorKind::Unsupported, "This runtime keeps no users of its own (see its log)");
        match method {
            USERS_LIST_METHOD => {
                let device = self
                    .credentials
                    .device_users()
                    .iter()
                    .map(|name| UserInfo { name: name.clone(), level: Level::Admin, disabled: false, has_pin: false })
                    .collect();
                let users = store.map(|s| s.list()).unwrap_or_default();
                serde_json::to_value(UserList { you: login, device, users })
                    .map_err(|e| failed(e.to_string()))
            }
            USERS_SET_METHOD => {
                let set: SetUser = serde_json::from_value(params).map_err(|_| invalid("Invalid user"))?;
                let store = store.ok_or_else(no_store)?;
                if Credentials::is_service_name(&set.name) || self.credentials.outside_store(&set.name) {
                    return Err(failed(format!("{} logs in as a device or environment user and cannot be kept here", set.name)));
                }
                store.set(&set, &login.name).map_err(failed)?;
                eprintln!(
                    "control: user {:?} set to {}{}{}{} by {:?}",
                    set.name,
                    set.level.key(),
                    if set.disabled { ", disabled" } else { "" },
                    if set.password.is_some() { ", new password" } else { "" },
                    match set.pin.as_deref() {
                        Some("") => ", PIN removed",
                        Some(_) => ", new PIN",
                        None => "",
                    },
                    login.name
                );
                Ok(json!({}))
            }
            USERS_DELETE_METHOD => {
                let delete: DeleteUser = serde_json::from_value(params).map_err(|_| invalid("Invalid user"))?;
                store.ok_or_else(no_store)?.delete(&delete.name, &login.name).map_err(failed)?;
                eprintln!("control: user {:?} removed by {:?}", delete.name, login.name);
                Ok(json!({}))
            }
            _ => {
                let change: ChangePassword = serde_json::from_value(params).map_err(|_| invalid("Invalid password change"))?;
                if login.source != Source::Runtime {
                    return Err(failed("A device or environment user changes the password on the device".into()));
                }
                store.ok_or_else(no_store)?.change_password(&login.name, &change.old, &change.new).map_err(failed)?;
                eprintln!("control: {:?} changed the own password", login.name);
                Ok(json!({}))
            }
        }
    }

    /// `runtime.certificates.*` (runtime v0.71.0): the store's certificates, and changes to
    /// them by an administrator.
    fn certificates(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        use plc_runtime_client::certificate::*;
        let failed = |e: String| RpcError::new(ErrorKind::Failed, e);
        let encode = |value: Result<Value, serde_json::Error>| value.map_err(|e| failed(e.to_string()));
        let by = self.user.clone().unwrap_or_default();
        let store = self.certificates.clone();
        match method {
            CERTIFICATES_LIST_METHOD => encode(serde_json::to_value(store.list())),
            CERTIFICATES_RENEW_METHOD => {
                let request: RenewRequest = serde_json::from_value(params).map_err(|_| invalid("Invalid renewal"))?;
                encode(serde_json::to_value(store.renew(&request, &by).map_err(failed)?))
            }
            CERTIFICATES_REQUEST_METHOD => {
                let request: SigningRequest = serde_json::from_value(params).map_err(|_| invalid("Invalid signing request"))?;
                encode(serde_json::to_value(store.request(&request, &by).map_err(failed)?))
            }
            CERTIFICATES_INSTALL_METHOD => {
                let request: InstallRequest = serde_json::from_value(params).map_err(|_| invalid("Invalid certificate"))?;
                encode(serde_json::to_value(store.install(&request, &by).map_err(failed)?))
            }
            _ => {
                let target: CertificateTarget = serde_json::from_value(params).map_err(|_| invalid("Invalid certificate"))?;
                match method {
                    CERTIFICATES_TRUST_METHOD => store.trust(&target, &by),
                    CERTIFICATES_REJECT_METHOD => store.reject(&target, &by),
                    _ => store.delete(&target, &by),
                }
                .map_err(failed)?;
                Ok(json!({}))
            }
        }
    }

    fn sample(&mut self) -> Vec<Value> {
        let controller = &self.controller;
        self.sampler
            .sample(Instant::now(), |request| controller.read_symbols(request))
            .into_iter()
            .map(|update| json!({"jsonrpc":"2.0","method":UPDATE_NOTIFICATION,"params":update}))
            .collect()
    }
}

enum Stream {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ServerConnection, TcpStream>>),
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

/// Reads requests and answers them, and sends subscription updates when they are due.
fn serve(mut stream: Stream, mut session: Session, stop: &AtomicBool) -> io::Result<()> {
    let opened = Instant::now();
    stream
        .tcp()
        .set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut decoder = FrameDecoder::default();
    let mut buffer = vec![0; 16 * 1024];
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        if session.user.is_none() && opened.elapsed() > LOGIN_DEADLINE {
            return Ok(());
        }
        let wait = session
            .sampler
            .next_due()
            .map(|due| due.saturating_duration_since(Instant::now()))
            .unwrap_or(Duration::from_millis(200))
            .clamp(Duration::from_millis(1), Duration::from_millis(200));
        stream.tcp().set_read_timeout(Some(wait))?;
        match stream.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(n) => decoder.push(&buffer[..n]),
            Err(error) if timed_out(&error) => {}
            Err(error) => return Err(error),
        }
        while let Some(message) = decoder.frame()? {
            let (reply, close) = session.respond(&message);
            if let Some(reply) = reply {
                write_frame(&mut stream, &reply)?;
            }
            if close {
                return Ok(());
            }
        }
        for update in session.sample() {
            write_frame(&mut stream, &update)?;
        }
    }
}

/// The listening control port. Dropping it stops accepting and ends the connections.
pub struct ControlServer {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    certificates: Arc<crate::certificate::Store>,
}

impl ControlServer {
    /// Binds the port. Relative TLS paths are relative to `base`.
    pub fn start(
        config: &ControlConfig,
        base: &Path,
        controller: Arc<Controller>,
        credentials: Credentials,
    ) -> Result<Self, String> {
        let address = config
            .listen
            .to_socket_addrs()
            .map_err(|e| format!("control.listen {:?}: {e}", config.listen))?
            .next()
            .ok_or_else(|| format!("control.listen {:?}: no address", config.listen))?;
        if config.tls.is_none() && !(address.ip().is_loopback() && config.plaintext_loopback) {
            return Err(
                "the control port needs TLS (control.tls) unless it listens on loopback with plaintext_loopback"
                    .into(),
            );
        }
        // The controller's store when the runtime made one (runtime v0.72.0), so the status
        // page and the HMI gateway follow a renewal; else one of its own.
        let certificates = match controller.certificates() {
            Some(store) => store.clone(),
            None => Arc::new(crate::certificate::Store::open(
                base,
                config.tls.as_ref().map(|files| (files.certificate.as_path(), files.key.as_path())),
            )?),
        };
        if let Some(warning) = certificates.expiry_warning() {
            eprintln!("control: WARNING: {warning}; renew it from Studio");
        }
        // A runtime that has just replaced itself (an update) may find the port still held by
        // the one it replaced for a moment: try again for a few seconds.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let listener = loop {
            match TcpListener::bind(address) {
                Ok(listener) => break listener,
                Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
                Err(e) => return Err(format!("{address}: {e}")),
            }
        };
        let address = listener.local_addr().map_err(|e| e.to_string())?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        let credentials = Arc::new(credentials);
        let thread = {
            let (stop, certificates) = (stop.clone(), certificates.clone());
            std::thread::Builder::new()
                .name("procerion-control".into())
                .spawn(move || accept(listener, certificates, controller, credentials, stop))
                .map_err(|e| e.to_string())?
        };
        Ok(Self {
            address,
            stop,
            thread: Some(thread),
            certificates,
        })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// The certificate store the port takes its TLS setup from.
    pub fn certificates(&self) -> &Arc<crate::certificate::Store> {
        &self.certificates
    }
}

impl Drop for ControlServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn accept(
    listener: TcpListener,
    certificates: Arc<crate::certificate::Store>,
    controller: Arc<Controller>,
    credentials: Arc<Credentials>,
    stop: Arc<AtomicBool>,
) {
    let remote = Arc::new(AtomicUsize::new(0));
    let local = Arc::new(AtomicUsize::new(0));
    let next_session = std::sync::atomic::AtomicU64::new(1);
    let mut connections = Vec::new();
    let mut expiry_checked = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        // A certificate that ends soon is warned about once a day.
        if expiry_checked.elapsed() > Duration::from_secs(24 * 3600) {
            expiry_checked = Instant::now();
            if let Some(warning) = certificates.expiry_warning() {
                eprintln!("control: WARNING: {warning}; renew it from Studio");
            }
        }
        connections.retain(|c: &std::thread::JoinHandle<()>| !c.is_finished());
        let (tcp, peer) = match listener.accept() {
            Ok(connection) => connection,
            Err(error) if timed_out(&error) => {
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
            Err(error) => {
                eprintln!("control: accept failed: {error}");
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
        };
        let own = tcp.local_addr().is_ok_and(|own| from_this_machine(peer.ip(), own.ip()));
        let (open, most) = if own { (&local, MAX_LOCAL_CONNECTIONS) } else { (&remote, MAX_CONNECTIONS) };
        if open.load(Ordering::Relaxed) >= most {
            eprintln!("control: refused {peer}: {most} connections are open");
            continue;
        }
        open.fetch_add(1, Ordering::Relaxed);
        let session = Session {
            id: next_session.fetch_add(1, Ordering::Relaxed),
            controller: controller.clone(),
            credentials: credentials.clone(),
            certificates: certificates.clone(),
            peer: peer.to_string(),
            user: None,
            service: None,
            extension: None,
            write_log: WriteLog::default(),
            login: None,
            failures: 0,
            sampler: Sampler::new(
                MIN_INTERVAL_MS,
                MAX_SUBSCRIPTIONS,
                MAX_SYMBOLS,
                "The connection",
            ),
        };
        let (tls, stop, open) = (certificates.server_config(), stop.clone(), open.clone());
        let spawned = std::thread::Builder::new()
            .name("procerion-connection".into())
            .spawn(move || {
                let result = connect(tcp, tls).and_then(|stream| serve(stream, session, &stop));
                match result {
                    Ok(()) => eprintln!("control: {peer} closed"),
                    Err(error) => eprintln!("control: {peer} closed: {error}"),
                }
                open.fetch_sub(1, Ordering::Relaxed);
            });
        match spawned {
            Ok(connection) => connections.push(connection),
            Err(error) => eprintln!("control: no thread for {peer}: {error}"),
        }
    }
    for connection in connections {
        let _ = connection.join();
    }
}

/// Whether a connection comes from the machine the runtime runs on: over loopback, or over the
/// address its certificate names.
fn from_this_machine(peer: std::net::IpAddr, own: std::net::IpAddr) -> bool {
    peer.to_canonical().is_loopback() || peer.to_canonical() == own.to_canonical()
}

/// Lets the system find out that the other end is gone without a word (Wi-Fi lost, cable out,
/// PC asleep), so its connection ends within about a minute instead of staying open for good.
#[cfg(target_os = "linux")]
fn notice_a_dead_peer(tcp: &TcpStream) {
    use std::os::fd::AsRawFd;
    let options = [
        (libc::SOL_SOCKET, libc::SO_KEEPALIVE, 1),
        (libc::IPPROTO_TCP, libc::TCP_KEEPIDLE, 20),
        (libc::IPPROTO_TCP, libc::TCP_KEEPINTVL, 10),
        (libc::IPPROTO_TCP, libc::TCP_KEEPCNT, 3),
        (libc::IPPROTO_TCP, libc::TCP_USER_TIMEOUT, 45_000),
    ];
    for (level, name, value) in options {
        let value: libc::c_int = value;
        // SAFETY: the descriptor is open, and the option is an int of the size given.
        unsafe {
            libc::setsockopt(
                tcp.as_raw_fd(),
                level,
                name,
                (&value as *const libc::c_int).cast(),
                std::mem::size_of::<libc::c_int>() as libc::socklen_t,
            )
        };
    }
}

#[cfg(not(target_os = "linux"))]
fn notice_a_dead_peer(_tcp: &TcpStream) {}

/// Finishes the TLS handshake, within ten seconds.
fn connect(tcp: TcpStream, tls: Option<Arc<rustls::ServerConfig>>) -> io::Result<Stream> {
    tcp.set_nonblocking(false)?;
    tcp.set_nodelay(true)?;
    notice_a_dead_peer(&tcp);
    let Some(config) = tls else {
        return Ok(Stream::Plain(tcp));
    };
    tcp.set_read_timeout(Some(Duration::from_secs(10)))?;
    tcp.set_write_timeout(Some(Duration::from_secs(10)))?;
    let connection = rustls::ServerConnection::new(config).map_err(io::Error::other)?;
    let mut stream = rustls::StreamOwned::new(connection, tcp);
    while stream.conn.is_handshaking() {
        stream.conn.complete_io(&mut stream.sock)?;
    }
    Ok(Stream::Tls(Box::new(stream)))
}

impl crate::datasources::Program for Controller {
    fn identity(&self) -> String {
        self.info().identity.clone()
    }

    fn read(&self, variables: Vec<Variable>) -> Result<Vec<Vec<u8>>, String> {
        Controller::read(self, variables).map_err(|e| e.message)
    }

    fn write(&self, jobs: Vec<crate::scan::WriteJob>) -> Result<(), String> {
        Controller::write(self, jobs).map_err(|e| e.message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plcs_own_services_are_told_from_other_machines() {
        let ip = |text: &str| text.parse().unwrap();
        assert!(from_this_machine(ip("127.0.0.1"), ip("127.0.0.1")));
        assert!(from_this_machine(ip("192.168.10.90"), ip("192.168.10.90")));
        assert!(from_this_machine(ip("::ffff:192.168.10.90"), ip("192.168.10.90")));
        assert!(!from_this_machine(ip("192.168.10.20"), ip("192.168.10.90")));
    }

    /// An extension's successful writes are one log line at first and then a count at most every
    /// ten minutes.
    #[test]
    fn an_extensions_writes_are_logged_as_a_count() {
        let start = Instant::now();
        let mut log = WriteLog::default();
        assert_eq!(log.count(2, start).as_deref(), Some("1 writes of 2 values"));
        for second in 1..600 {
            assert_eq!(log.count(1, start + Duration::from_secs(second)), None);
        }
        assert_eq!(
            log.count(3, start + Duration::from_secs(601)).as_deref(),
            Some("600 writes of 602 values")
        );
        assert_eq!(log.count(1, start + Duration::from_secs(602)), None);
    }

    /// A store without TLS and without lists, for sessions in tests.
    fn test_certificates() -> Arc<crate::certificate::Store> {
        Arc::new(crate::certificate::Store::open(&std::env::temp_dir().join("procerion-test-no-pki"), None).unwrap())
    }

    fn test_admin() -> Login {
        Login { name: "lab".into(), level: Level::Admin, source: Source::Environment }
    }

    /// Device users log in with their own password from the shadow file; the environment's
    /// user is still taken when it is set.
    #[test]
    fn device_users_log_in_with_their_system_password() {
        let dir = tempfile::tempdir().unwrap();
        let shadow = dir.path().join("shadow");
        std::fs::write(
            &shadow,
            "admin:$5$saltstring$5B8vYYiY.CVt1RlTTf8KbXBH3hsxY/GNooZaBBGWEc5:19000:0:99999:7:::\n",
        )
        .unwrap();
        let credentials = Credentials::system(&["admin".into()], &shadow).unwrap();
        assert!(credentials.check("admin", "Hello world!"));
        assert!(!credentials.check("admin", "Hello world"));
        assert!(!credentials.check("root", "Hello world!"));
        assert!(credentials.describe().contains("admin"));
        assert!(Credentials::system(&[" ".into()], &shadow).is_err());
        let fixed = Credentials::new("lab", "secret").unwrap();
        assert!(fixed.check("lab", "secret") && !fixed.check("lab", "Secret"));
    }

    /// The HMI gateway logs in with this run's secret, as a service that may only read, write
    /// and subscribe; without a secret no one logs in as the service.
    #[test]
    fn the_hmi_gateway_logs_in_as_a_service_with_limited_rights() {
        let service = crate::hmi::SERVICE_USER;
        let plain = Credentials::new("lab", "secret").unwrap();
        assert_eq!(plain.role(service, ""), None);
        assert_eq!(plain.role(service, "secret"), None);
        let credentials = Credentials::new("lab", "secret").unwrap().with_service("run-secret-0123456789");
        assert_eq!(credentials.role(service, "run-secret-0123456789"), Some(Role::Service(Service::Hmi)));
        assert_eq!(credentials.role(service, "secret"), None);
        assert_eq!(credentials.role("lab", "secret"), Some(Role::User(test_admin())));
        assert_eq!(credentials.role("lab", "run-secret-0123456789"), None);
        for method in ["runtime.status", plc_runtime_client::READ_METHOD, plc_runtime_client::WRITE_METHOD, SUBSCRIBE_METHOD, UNSUBSCRIBE_METHOD, SCOPE_NOTE_METHOD] {
            assert!(service_allowed(method), "{method}");
        }
        for method in [
            "runtime.start",
            "runtime.stop",
            crate::deploy::BEGIN_METHOD,
            crate::update::BEGIN_METHOD,
            crate::hmi::TOKEN_METHOD,
            plc_runtime_client::bus::SCAN_METHOD,
            plc_runtime_client::bus::CONFIGURE_METHOD,
        ] {
            assert!(!service_allowed(method), "{method}");
        }
    }

    /// The alarm history (runtime v0.43.0): the alarms the package names are watched, their
    /// changes become events that the IDE and the HMI gateway can read, and a package naming a
    /// variable the program lacks is refused.
    #[test]
    fn the_alarm_history_follows_the_alarm_variables_of_the_program() {
        use crate::program::fake::FakeProgram;
        use crate::program::Task;
        use plc_runtime_client::alarms::{AlarmHistoryRequest, ALARM_HISTORY_METHOD, FILE};
        let program = FakeProgram::new(
            vec![Task { name: "Main".into(), interval_ns: 10_000_000 }],
            vec![
                ("Main.Alarm_Tank_Active", "BOOL", None),
                ("Main.Alarm_Tank_Unacked", "BOOL", None),
                ("Main.Level", "INT", None),
            ],
            Box::new(|_, _| {}),
        );
        let (io, _handle) = crate::io::SimulatedIo::new(8);
        let scanner = crate::scan::Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
        let history = tempfile::tempdir().unwrap();
        let controller = Arc::new(Controller::new(scanner, None, true).with_alarm_dir(history.path().join("alarms")));
        let identity = controller.info().identity.clone();
        let package = tempfile::tempdir().unwrap();
        // Not a BOOL: refused, and nothing is watched.
        std::fs::write(
            package.path().join(FILE),
            r#"{"format":1,"alarms":[{"name":"Tank","message":"Tank high","severity":4,"active":"MAIN.LEVEL"}]}"#,
        )
        .unwrap();
        assert!(controller.apply_alarms(Some(package.path())).unwrap_err().contains("MAIN.LEVEL"));
        assert!(!controller.alarm_history(&AlarmHistoryRequest::default()).configured);
        std::fs::write(
            package.path().join(FILE),
            r#"{"format":1,"alarms":[{"name":"Tank","message":"Tank high","severity":4,"active":"MAIN.ALARM_TANK_ACTIVE","unacked":"Main.Alarm_Tank_Unacked"}]}"#,
        )
        .unwrap();
        controller.apply_alarms(Some(package.path())).unwrap();
        let set = |path: &str, value: bool| {
            let variable = controller.info().variables.iter().find(|v| v.path.eq_ignore_ascii_case(path)).cloned().unwrap();
            let address = json!({"array": variable.array, "element": variable.element});
            let request: WriteRequest = serde_json::from_value(json!({"program": identity, "mode": "write", "targets": [{"path": path, "type": "BOOL", "address": address, "value": value}]})).unwrap();
            controller.write_symbols(&request).unwrap();
        };
        controller.alarm_tick();
        set("Main.Alarm_Tank_Active", true);
        set("Main.Alarm_Tank_Unacked", true);
        controller.alarm_tick();
        set("Main.Alarm_Tank_Unacked", false);
        controller.alarm_tick();
        set("Main.Alarm_Tank_Active", false);
        controller.alarm_tick();
        let read = controller.alarm_history(&AlarmHistoryRequest::default());
        assert!(read.configured && read.alarms == 1 && read.last == 3, "{read:?}");
        let events: Vec<_> = read.events.iter().map(|e| (e.alarm.as_str(), e.event.as_str(), e.message.as_str())).collect();
        assert_eq!(events, [("Tank", "raised", "Tank high"), ("Tank", "acknowledged", "Tank high"), ("Tank", "cleared", "Tank high")]);
        // The gateway's login may read it; written to the file at shutdown at the latest.
        assert!(service_allowed(ALARM_HISTORY_METHOD));
        let mut session = Session {
            id: 1,
            controller: controller.clone(),
            credentials: Arc::new(Credentials::new("lab", "secret").unwrap()),
            certificates: test_certificates(),
            peer: "test".into(),
            user: Some(crate::hmi::SERVICE_USER.into()),
            service: Some(Service::Hmi),
            extension: None,
            write_log: WriteLog::default(),
            login: None,
            failures: 0,
            sampler: Sampler::new(MIN_INTERVAL_MS, MAX_SUBSCRIPTIONS, MAX_SYMBOLS, "The connection"),
        };
        let reply = session.respond(&json!({"jsonrpc": "2.0", "id": 1, "method": ALARM_HISTORY_METHOD, "params": {"after": 2}})).0.unwrap();
        assert_eq!(reply["result"]["events"][0]["event"], "cleared", "{reply}");
        // Erasing (runtime v0.44.0): not for the gateway's login, but for a user.
        let erase = json!({"jsonrpc": "2.0", "id": 2, "method": plc_runtime_client::alarms::ALARM_ERASE_METHOD, "params": {}});
        let reply = session.respond(&erase).0.unwrap();
        assert!(reply.get("error").is_some(), "{reply}");
        session.service = None;
        session.user = Some("lab".into());
        session.login = Some(test_admin());
        let reply = session.respond(&erase).0.unwrap();
        assert_eq!(reply["result"], json!({"erased": 3, "seq": 4}), "{reply}");
        let read = controller.alarm_history(&AlarmHistoryRequest::default());
        assert_eq!(read.events.len(), 1);
        assert_eq!(read.events[0].message, "3 events erased by lab");
        controller.shutdown();
        let text = std::fs::read_to_string(history.path().join("alarms").join(crate::alarm_history::HISTORY)).unwrap();
        assert_eq!(text.lines().count(), 1);
    }

    /// Recipes on the PLC (runtime v0.60.0): the program's `load` writes a recipe's values and
    /// says so in `loaded` and `status`, `save` keeps the program's values on the PLC (also
    /// across a restart), a number with no recipe is refused, and a package naming a variable
    /// the program lacks is refused.
    #[test]
    fn the_program_loads_and_saves_recipes_on_the_plc() {
        use crate::program::fake::FakeProgram;
        use crate::program::Task;
        use plc_runtime_client::recipes::{FILE, RECIPE_LIST_METHOD};
        let program = || {
            FakeProgram::new(
                vec![Task { name: "Main".into(), interval_ns: 10_000_000 }],
                vec![
                    ("Main.Recipe_Beer_Load", "INT", None),
                    ("Main.Recipe_Beer_Save", "INT", None),
                    ("Main.Recipe_Beer_Loaded", "INT", None),
                    ("Main.Recipe_Beer_Status", "INT", None),
                    ("Main.Mash", "REAL", None),
                    ("Main.Hops", "INT", None),
                ],
                Box::new(|_, _| {}),
            )
        };
        let folder = tempfile::tempdir().unwrap();
        let start = || {
            let (io, _handle) = crate::io::SimulatedIo::new(8);
            let scanner = crate::scan::Scanner::new(Box::new(program()), Box::new(io), None, None).unwrap();
            Arc::new(Controller::new(scanner, None, true).with_recipe_dir(folder.path().join("recipes")))
        };
        let controller = start();
        let package = tempfile::tempdir().unwrap();
        let setup = |hops: &str| {
            format!(
                r#"{{"format":1,"definitions":[{{"name":"Beer","control":{{"load":"Main.Recipe_Beer_Load","save":"Main.Recipe_Beer_Save","loaded":"Main.Recipe_Beer_Loaded","status":"Main.Recipe_Beer_Status"}},"variables":[{{"path":"Main.Mash","type":"REAL"}},{{"path":"{hops}","type":"INT"}}],"recipes":[{{"name":"IPA","values":[66.5,4]}},{{"name":"Stout","values":[64.0,null]}}]}}]}}"#
            )
        };
        std::fs::write(package.path().join(FILE), setup("Main.Malt")).unwrap();
        assert!(controller.apply_recipes(Some(package.path())).unwrap_err().contains("Main.Malt"));
        assert!(!controller.recipe_list().configured);
        std::fs::write(package.path().join(FILE), setup("Main.Hops")).unwrap();
        controller.apply_recipes(Some(package.path())).unwrap();
        let identity = controller.info().identity.clone();
        let variable = |controller: &Controller, path: &str| controller.info().variables.iter().find(|v| v.path.eq_ignore_ascii_case(path)).cloned().unwrap();
        let set = |controller: &Controller, path: &str, kind: &str, value: serde_json::Value| {
            let v = variable(controller, path);
            let address = json!({"array": v.array, "element": v.element});
            let request: WriteRequest = serde_json::from_value(json!({"program": identity, "mode": "write", "targets": [{"path": path, "type": kind, "address": address, "value": value}]})).unwrap();
            controller.write_symbols(&request).unwrap();
        };
        let get = |controller: &Controller, path: &str| {
            let v = variable(controller, path);
            let bytes = controller.read(vec![v.clone()]).unwrap().remove(0);
            plc_runtime_client::IecValue::from_le_bytes(&v.kind, &bytes).unwrap().to_json()
        };
        set(&controller, "Main.Recipe_Beer_Load", "INT", json!(1));
        controller.recipe_tick();
        assert_eq!(get(&controller, "Main.Mash"), json!(66.5));
        assert_eq!(get(&controller, "Main.Hops"), json!(4));
        assert_eq!(get(&controller, "Main.Recipe_Beer_Loaded"), json!(1));
        assert_eq!(get(&controller, "Main.Recipe_Beer_Status"), json!(1));
        assert_eq!(get(&controller, "Main.Recipe_Beer_Load"), json!(0));
        // A recipe without a value for the hops leaves them as they are.
        set(&controller, "Main.Recipe_Beer_Load", "INT", json!(2));
        controller.recipe_tick();
        assert_eq!(get(&controller, "Main.Mash"), json!(64.0));
        assert_eq!(get(&controller, "Main.Hops"), json!(4));
        // No recipe 3.
        set(&controller, "Main.Recipe_Beer_Load", "INT", json!(3));
        controller.recipe_tick();
        assert_eq!(get(&controller, "Main.Recipe_Beer_Status"), json!(-1));
        assert_eq!(get(&controller, "Main.Recipe_Beer_Loaded"), json!(2));
        // The program changes the values and saves them into the Stout.
        set(&controller, "Main.Mash", "REAL", json!(65.25));
        set(&controller, "Main.Hops", "INT", json!(7));
        set(&controller, "Main.Recipe_Beer_Save", "INT", json!(2));
        controller.recipe_tick();
        assert_eq!(get(&controller, "Main.Recipe_Beer_Status"), json!(2));
        assert_eq!(get(&controller, "Main.Recipe_Beer_Save"), json!(0));
        // A restart reads them back; the list shows what the PLC loads.
        drop(controller);
        let controller = start();
        controller.apply_recipes(Some(package.path())).unwrap();
        let mut session = Session {
            id: 1,
            controller: controller.clone(),
            credentials: Arc::new(Credentials::new("lab", "secret").unwrap()),
            certificates: test_certificates(),
            peer: "test".into(),
            user: Some("lab".into()),
            service: None,
            extension: None,
            write_log: WriteLog::default(),
            login: Some(test_admin()),
            failures: 0,
            sampler: Sampler::new(MIN_INTERVAL_MS, MAX_SUBSCRIPTIONS, MAX_SYMBOLS, "The connection"),
        };
        let reply = session.respond(&json!({"jsonrpc": "2.0", "id": 1, "method": RECIPE_LIST_METHOD, "params": {}})).0.unwrap();
        let stout = &reply["result"]["definitions"][0]["recipes"][1];
        assert_eq!(stout["values"], json!([65.25, 7]), "{reply}");
        assert!(stout["saved_ms"].as_u64().is_some(), "{reply}");
        set(&controller, "Main.Recipe_Beer_Load", "INT", json!(2));
        controller.recipe_tick();
        assert_eq!(get(&controller, "Main.Mash"), json!(65.25));
        assert_eq!(get(&controller, "Main.Hops"), json!(7));
        assert!(!service_allowed(RECIPE_LIST_METHOD));
    }

    /// Roles (runtime v0.70.0): the environment's user is an administrator who keeps users of the
    /// runtime's own; each logs in with the role given, and a method beyond it is refused with the
    /// role it needs. The login's role comes back in the snapshot.
    #[test]
    fn each_login_may_do_what_its_role_allows() {
        use crate::program::fake::FakeProgram;
        use crate::program::Task;
        use plc_runtime_client::users::*;
        let program = FakeProgram::new(
            vec![Task { name: "Main".into(), interval_ns: 10_000_000 }],
            vec![("Main.Level", "INT", None)],
            Box::new(|_, _| {}),
        );
        let (io, _handle) = crate::io::SimulatedIo::new(8);
        let scanner = crate::scan::Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
        let controller = Arc::new(Controller::new(scanner, None, true));
        let identity = controller.info().identity.clone();
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(crate::users::UserStore::open(dir.path()).unwrap());
        let credentials = Arc::new(Credentials::new("lab", "secret").unwrap().with_store(store));
        let session = || Session {
            id: 1,
            controller: controller.clone(),
            credentials: credentials.clone(),
            certificates: test_certificates(),
            peer: "test".into(),
            user: None,
            service: None,
            extension: None,
            write_log: WriteLog::default(),
            login: None,
            failures: 0,
            sampler: Sampler::new(MIN_INTERVAL_MS, MAX_SUBSCRIPTIONS, MAX_SYMBOLS, "The connection"),
        };
        let call = |session: &mut Session, method: &str, params: Value| {
            session.respond(&json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})).0.unwrap()
        };
        let login = |session: &mut Session, user: &str, password: &str| {
            call(session, LOGIN_METHOD, json!({"username": user, "password": password}))
        };
        let refused = |reply: &Value| reply["error"]["data"]["kind"] == "forbidden";
        let level = controller.info().variables.iter().find(|v| v.path.eq_ignore_ascii_case("Main.Level")).cloned().unwrap();
        let address = json!({"array": level.array, "element": level.element});
        let write = |mode: &str| json!({"program": identity, "mode": mode, "targets": [{"path": "Main.Level", "type": "INT", "address": address, "value": 3}]});

        let mut admin = session();
        let reply = login(&mut admin, "lab", "secret");
        assert_eq!(reply["result"]["login"]["level"], "admin", "{reply}");
        assert_eq!(reply["result"]["login"]["source"], "environment");
        for (name, level) in [("ola", "operator"), ("vera", "viewer"), ("eva", "engineer")] {
            let reply = call(&mut admin, USERS_SET_METHOD, json!({"name": name, "password": "passord-1", "level": level}));
            assert!(reply.get("result").is_some(), "{reply}");
        }
        // The environment's user cannot be kept by the runtime.
        assert!(call(&mut admin, USERS_SET_METHOD, json!({"name": "lab", "password": "passord-1", "level": "viewer"})).get("error").is_some());
        let list = call(&mut admin, USERS_LIST_METHOD, json!({}));
        assert_eq!(list["result"]["users"].as_array().unwrap().len(), 3, "{list}");

        let mut viewer = session();
        assert_eq!(login(&mut viewer, "vera", "passord-1")["result"]["login"]["level"], "viewer");
        assert!(call(&mut viewer, "runtime.status", json!({})).get("result").is_some());
        let reply = call(&mut viewer, plc_runtime_client::WRITE_METHOD, write("write"));
        assert!(refused(&reply), "{reply}");
        assert!(reply["error"]["message"].as_str().unwrap().contains("operator"), "{reply}");

        let mut operator = session();
        login(&mut operator, "ola", "passord-1");
        let reply = call(&mut operator, plc_runtime_client::WRITE_METHOD, write("write"));
        assert!(reply.get("result").is_some(), "{reply}");
        assert!(refused(&call(&mut operator, plc_runtime_client::WRITE_METHOD, write("force"))));
        assert!(refused(&call(&mut operator, "runtime.stop", json!({}))));
        assert!(refused(&call(&mut operator, USERS_SET_METHOD, json!({"name": "x", "password": "passord-1", "level": "admin"}))));
        // The own password, but not another's.
        let reply = call(&mut operator, PASSWORD_METHOD, json!({"old": "passord-1", "new": "passord-2"}));
        assert!(reply.get("result").is_some(), "{reply}");
        assert!(login(&mut session(), "ola", "passord-1").get("error").is_some());

        let mut engineer = session();
        login(&mut engineer, "eva", "passord-1");
        assert!(call(&mut engineer, "runtime.stop", json!({})).get("result").is_some());
        assert!(refused(&call(&mut engineer, "procerion.update.begin", json!({}))));

        // A disabled user no longer logs in; a removed one neither.
        call(&mut admin, USERS_SET_METHOD, json!({"name": "eva", "level": "engineer", "disabled": true}));
        assert!(login(&mut session(), "eva", "passord-1").get("error").is_some());
        call(&mut admin, USERS_DELETE_METHOD, json!({"name": "vera"}));
        assert!(login(&mut session(), "vera", "passord-1").get("error").is_some());
    }

    /// The OPC UA server (runtime v0.73.0) logs in as a service and checks its clients' logins
    /// with `runtime.users.verify`: a person's role comes back, a wrong password or a service's
    /// name gives none. No one else may call it, and the server may not do more than a service.
    #[test]
    fn the_opcua_server_checks_its_clients_logins_and_nothing_else() {
        use crate::program::fake::FakeProgram;
        use crate::program::Task;
        use plc_runtime_client::users::*;
        let program = FakeProgram::new(
            vec![Task { name: "Main".into(), interval_ns: 10_000_000 }],
            vec![("Main.Level", "INT", None)],
            Box::new(|_, _| {}),
        );
        let (io, _handle) = crate::io::SimulatedIo::new(8);
        let scanner = crate::scan::Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
        let controller = Arc::new(Controller::new(scanner, None, true));
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(crate::users::UserStore::open(dir.path()).unwrap());
        let credentials = Arc::new(
            Credentials::new("lab", "secret")
                .unwrap()
                .with_store(store)
                .with_service("hmi-secret-0123456789")
                .with_opcua("opcua-secret-0123456789"),
        );
        let session = || Session {
            id: 1,
            controller: controller.clone(),
            credentials: credentials.clone(),
            certificates: test_certificates(),
            peer: "test".into(),
            user: None,
            service: None,
            extension: None,
            write_log: WriteLog::default(),
            login: None,
            failures: 0,
            sampler: Sampler::new(MIN_INTERVAL_MS, MAX_SUBSCRIPTIONS, MAX_SYMBOLS, "The connection"),
        };
        let call = |session: &mut Session, method: &str, params: Value| {
            session.respond(&json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})).0.unwrap()
        };
        let login = |session: &mut Session, user: &str, password: &str| {
            call(session, LOGIN_METHOD, json!({"username": user, "password": password}))
        };
        let mut admin = session();
        login(&mut admin, "lab", "secret");
        call(&mut admin, USERS_SET_METHOD, json!({"name": "ola", "password": "passord-1", "level": "operator"}));
        // The service names stay the services'.
        assert!(call(&mut admin, USERS_SET_METHOD, json!({"name": crate::opcua::SERVICE_USER, "password": "passord-1", "level": "admin"})).get("error").is_some());
        // An administrator may check a login (an HMI gateway on a PC); an operator may not.
        assert!(call(&mut admin, USERS_VERIFY_METHOD, json!({"name": "ola", "password": "passord-1"}))["result"]["login"].is_object());
        let mut operator = session();
        login(&mut operator, "ola", "passord-1");
        assert!(call(&mut operator, USERS_VERIFY_METHOD, json!({"name": "ola", "password": "passord-1"})).get("error").is_some());

        let mut server = session();
        assert!(login(&mut server, crate::opcua::SERVICE_USER, "hmi-secret-0123456789").get("error").is_some());
        assert!(login(&mut server, crate::opcua::SERVICE_USER, "opcua-secret-0123456789").get("result").is_some());
        let verify = |server: &mut Session, name: &str, password: &str| {
            let reply = call(server, USERS_VERIFY_METHOD, json!({"name": name, "password": password}));
            serde_json::from_value::<Verified>(reply["result"].clone()).unwrap_or_else(|_| panic!("{reply}"))
        };
        let ola = verify(&mut server, "ola", "passord-1").login.unwrap();
        assert_eq!((ola.name.as_str(), ola.level, ola.source), ("ola", Level::Operator, Source::Runtime));
        assert_eq!(verify(&mut server, "lab", "secret").login.unwrap().level, Level::Admin);
        assert_eq!(verify(&mut server, "ola", "feil-passord").login, None);
        assert_eq!(verify(&mut server, crate::hmi::SERVICE_USER, "hmi-secret-0123456789").login, None);
        assert_eq!(verify(&mut server, crate::opcua::SERVICE_USER, "opcua-secret-0123456789").login, None);
        // Reading is a service's; stopping, users and alarm notes are not the server's.
        assert!(call(&mut server, "runtime.status", json!({})).get("result").is_some());
        for method in ["runtime.stop", USERS_LIST_METHOD, SCOPE_NOTE_METHOD, crate::hmi::TOKEN_METHOD] {
            assert!(call(&mut server, method, json!({})).get("error").is_some(), "{method}");
        }
        // The HMI gateway's login checks its operators' logins (runtime v0.75.0).
        let mut gateway = session();
        login(&mut gateway, crate::hmi::SERVICE_USER, "hmi-secret-0123456789");
        assert_eq!(verify(&mut gateway, "ola", "passord-1").login.unwrap().level, Level::Operator);

        // A PIN logs in on a touch panel through the HMI gateway (runtime v0.76.0), never
        // through the OPC UA server, and comes alone.
        call(&mut admin, USERS_SET_METHOD, json!({"name": "ola", "level": "operator", "pin": "4711"}));
        let pin = |session: &mut Session, params: Value| call(session, USERS_VERIFY_METHOD, params);
        let ola = pin(&mut gateway, json!({"pin": "4711"}));
        assert_eq!(ola["result"]["login"]["name"], "ola", "{ola}");
        assert_eq!(pin(&mut gateway, json!({"pin": "0000"}))["result"]["login"], Value::Null);
        assert!(pin(&mut gateway, json!({"name": "ola", "password": "x", "pin": "4711"})).get("error").is_some());
        assert!(pin(&mut server, json!({"pin": "4711"})).get("error").is_some());
        let users = call(&mut admin, USERS_LIST_METHOD, json!({}));
        assert_eq!(users["result"]["users"][0]["has_pin"], true, "{users}");
    }

    /// Runtime v0.79.0: an extension's service logs in with the secret of this run and reaches
    /// only the variables its program's `services.json` gives it: reads what it reads or writes,
    /// writes only what it writes, never forces, and does nothing a user does.
    #[test]
    fn an_extensions_service_reaches_only_its_own_variables() {
        use crate::program::fake::FakeProgram;
        use crate::program::Task;
        use plc_runtime_client::extensions::{service_user, ServiceSetup, ServiceUse};
        let program = FakeProgram::new(
            vec![Task { name: "Main".into(), interval_ns: 10_000_000 }],
            vec![("Main.Level", "INT", None), ("Main.Setpoint", "INT", None), ("Main.Secret", "INT", None)],
            Box::new(|_, _| {}),
        );
        let (io, _handle) = crate::io::SimulatedIo::new(8);
        let scanner = crate::scan::Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let host = Arc::new(crate::extensions::Host::with(4000, None, None, dir.path().join("data")));
        let controller = Arc::new(Controller::new(scanner, None, true).with_extensions(ExtensionHost {
            host: host.clone(),
            store: Arc::new(crate::extensions::Store::new(dir.path().join("extensions"))),
            services: crate::services::Services::new(None),
        }));
        let id = "org.example.echo";
        controller.use_services_for_test(ServiceSetup {
            format: 1,
            services: vec![ServiceUse {
                id: id.into(),
                reads: vec!["Main.Level".into()],
                writes: vec!["Main.Setpoint".into()],
                ..ServiceUse::default()
            }],
        });
        let identity = controller.info().identity.clone();
        let credentials = Arc::new(Credentials::new("lab", "secret").unwrap().with_extensions(host.clone()));
        let mut service = Session {
            id: 1,
            controller: controller.clone(),
            credentials,
            certificates: test_certificates(),
            peer: "test".into(),
            user: None,
            service: None,
            extension: None,
            write_log: WriteLog::default(),
            login: None,
            failures: 0,
            sampler: Sampler::new(MIN_INTERVAL_MS, MAX_SUBSCRIPTIONS, MAX_SYMBOLS, "The connection"),
        };
        let mut call = |method: &str, params: Value| {
            service.respond(&json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})).0.unwrap()
        };
        let ok = |reply: &Value| reply.get("result").is_some();
        // Refused for what it reaches (the fake program's values have no addresses to read).
        let reached = |reply: &Value| {
            !reply["error"]["message"].as_str().is_some_and(|m| m.contains("may not") || m.contains("does not use") || m.contains("only write"))
        };
        // Another extension's secret, or another run's, does not log in.
        assert!(!ok(&call(LOGIN_METHOD, json!({"username": service_user(id), "password": host.secret("org.example.other")}))));
        let symbol = |path: &str| json!({"path": path, "type": "INT", "address": null});
        let read = |path: &str| json!({"program": identity, "symbols": [symbol(path)]});
        // A service the program does not use logs in, but reaches nothing.
        assert!(ok(&call(LOGIN_METHOD, json!({"username": service_user("org.example.other"), "password": host.secret("org.example.other")}))));
        assert!(!reached(&call(plc_runtime_client::READ_METHOD, read("Main.Level"))));
        assert!(ok(&call(LOGIN_METHOD, json!({"username": service_user(id), "password": host.secret(id)}))));
        let write = |path: &str, mode: &str| json!({"program": identity, "mode": mode, "targets": [{"path": path, "type": "INT", "address": null, "value": 7}]});
        assert!(reached(&call(plc_runtime_client::READ_METHOD, read("Main.Level"))));
        assert!(reached(&call(plc_runtime_client::READ_METHOD, read("MAIN.SETPOINT"))));
        assert!(!reached(&call(plc_runtime_client::READ_METHOD, read("Main.Secret"))));
        assert!(!reached(&call(SUBSCRIBE_METHOD, json!({"subscription": "s", "program": identity, "symbols": [symbol("Main.Secret")], "interval_ms": 100}))));
        assert!(reached(&call(plc_runtime_client::WRITE_METHOD, write("Main.Setpoint", "write"))));
        assert!(!reached(&call(plc_runtime_client::WRITE_METHOD, write("Main.Level", "write"))));
        assert!(!reached(&call(plc_runtime_client::WRITE_METHOD, write("Main.Setpoint", "force"))));
        for method in ["runtime.stop", plc_runtime_client::extensions::LIST_METHOD, plc_runtime_client::datasources::SECRET_LIST_METHOD] {
            assert!(!ok(&call(method, json!({}))), "{method}");
        }
        let _ = controller.stop();
    }

    /// With a symbol configuration (runtime v0.42.0) the HMI gateway reads and subscribes to
    /// the listed symbols only, writes only to read_write ones and never forces; a user is not
    /// limited, and without the file the gateway reaches everything as before.
    #[test]
    fn the_symbol_configuration_limits_what_the_hmi_gateway_reaches() {
        use crate::program::fake::FakeProgram;
        use crate::program::{Area, Task, Width};
        let program = FakeProgram::new(
            vec![Task { name: "Main".into(), interval_ns: 10_000_000 }],
            vec![
                ("Main.Level", "INT", None),
                ("Main.Setpoint", "INT", None),
                ("Main.Secret", "INT", None),
                ("Main.Lamp", "BOOL", Some((Area::Output, Width::Bit, 0, 0))),
            ],
            Box::new(|_, _| {}),
        );
        let (io, _handle) = crate::io::SimulatedIo::new(8);
        let scanner = crate::scan::Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
        let controller = Arc::new(Controller::new(scanner, None, true));
        let identity = controller.info().identity.clone();
        let session = |service: bool| Session {
            id: 1,
            controller: controller.clone(),
            credentials: Arc::new(Credentials::new("lab", "secret").unwrap()),
            certificates: test_certificates(),
            peer: "test".into(),
            user: Some(if service { crate::hmi::SERVICE_USER.into() } else { "lab".into() }),
            service: service.then_some(Service::Hmi),
            extension: None,
            write_log: WriteLog::default(),
            login: (!service).then(test_admin),
            failures: 0,
            sampler: Sampler::new(MIN_INTERVAL_MS, MAX_SUBSCRIPTIONS, MAX_SYMBOLS, "The connection"),
        };
        let symbol = |path: &str, kind: &str| json!({"path": path, "type": kind, "address": null});
        let read = |path: &str, kind: &str| json!({"jsonrpc": "2.0", "id": 1, "method": plc_runtime_client::READ_METHOD, "params": {"program": identity, "symbols": [symbol(path, kind)]}});
        let write = |path: &str, mode: &str| json!({"jsonrpc": "2.0", "id": 2, "method": plc_runtime_client::WRITE_METHOD, "params": {"program": identity, "mode": mode, "targets": [{"path": path, "type": "INT", "address": null, "value": 7}]}});
        let subscribe = |path: &str| json!({"jsonrpc": "2.0", "id": 3, "method": SUBSCRIBE_METHOD, "params": {"subscription": "s", "program": identity, "symbols": [symbol(path, "INT")], "interval_ms": 100}});
        let refused = |reply: &(Option<Value>, bool)| {
            let reply = reply.0.as_ref().unwrap();
            reply.get("error").is_some_and(|e| e["message"].as_str().is_some_and(|m| m.contains("symbol configuration")))
        };
        let mut gateway = session(true);
        // Without a configuration the gateway reaches everything.
        assert!(!refused(&gateway.respond(&read("Main.Secret", "INT"))));
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(crate::symbols::FILE),
            r#"{"format":1,"symbols":[{"path":"MAIN.LEVEL","access":"read"},{"path":"Main.Setpoint","access":"read_write"}]}"#,
        )
        .unwrap();
        controller.apply_symbols(Some(dir.path()));
        assert!(!refused(&gateway.respond(&read("Main.Level", "INT"))));
        assert!(refused(&gateway.respond(&read("Main.Secret", "INT"))));
        assert!(refused(&gateway.respond(&subscribe("Main.Secret"))));
        assert!(!refused(&gateway.respond(&subscribe("Main.Level"))));
        assert!(refused(&gateway.respond(&write("Main.Level", "write"))));
        assert!(!refused(&gateway.respond(&write("Main.Setpoint", "write"))));
        assert!(refused(&gateway.respond(&write("Main.Setpoint", "force"))));
        // Studio's user is not limited.
        let mut user = session(false);
        assert!(!refused(&user.respond(&read("Main.Secret", "INT"))));
        // A file that cannot be read shuts the gateway out rather than letting it see everything.
        std::fs::write(dir.path().join(crate::symbols::FILE), "{").unwrap();
        controller.apply_symbols(Some(dir.path()));
        assert!(refused(&gateway.respond(&read("Main.Level", "INT"))));
        // A program without the file: everything again.
        controller.apply_symbols(None);
        assert!(!refused(&gateway.respond(&read("Main.Secret", "INT"))));
        let _ = controller.stop();
    }

    /// Runtime v0.65.0: a data source fetches its JSON on its own thread and writes the values,
    /// the status and the age into the program; `fetch` fetches at once, a failed fetch keeps
    /// the values, and a missing secret is named.
    #[test]
    fn a_data_source_fills_the_program_from_a_web_server() {
        use crate::program::fake::FakeProgram;
        use crate::program::Task;
        use plc_runtime_client::datasources::{FILE, STATUS_HTTP, STATUS_OK, STATUS_SECRET, STATUS_WAITING};
        let program = FakeProgram::new(
            vec![Task { name: "Main".into(), interval_ns: 10_000_000 }],
            vec![
                ("Main.Spot_Status", "INT", None),
                ("Main.Spot_Age", "DINT", None),
                ("Main.Spot_Fetch", "BOOL", None),
                ("Main.Price", "REAL", None),
                ("Main.Hours[0]", "REAL", None),
                ("Main.Hours[1]", "REAL", None),
                ("Main.HourCount", "DINT", None),
            ],
            Box::new(|_, _| {}),
        );
        let state = tempfile::tempdir().unwrap();
        let (io, _handle) = crate::io::SimulatedIo::new(8);
        let scanner = crate::scan::Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
        let controller = Arc::new(Controller::new(scanner, None, true).with_secrets_dir(state.path()));
        controller.set_self();
        let server = crate::datasources::tests::server(vec![
            crate::datasources::tests::ok(r#"{"price":1.5,"hours":[0.25,0.75,9]}"#),
            b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n".to_vec(),
            crate::datasources::tests::ok(r#"{"price":2.5,"hours":[1]}"#),
        ]);
        let package = tempfile::tempdir().unwrap();
        let setup = |secret: bool| {
            let header = if secret { r#","headers":[{"name":"Authorization","secret":"spot","prefix":"Bearer "}]"# } else { "" };
            format!(
                r#"{{"format":1,"http":[{{"name":"Spot","url":"http://{}/p","interval_s":3600,"timeout_ms":2000,"control":{{"status":"Main.Spot_Status","age":"Main.Spot_Age","fetch":"Main.Spot_Fetch"}}{header},"values":[{{"pointer":"/price","path":"Main.Price","type":"REAL"}},{{"pointer":"/hours","path":"Main.Hours","type":"REAL","count":2,"length":"Main.HourCount"}}]}}]}}"#,
                server.address
            )
        };
        let get = |path: &str| {
            let v = controller.info().variables.iter().find(|v| v.path.eq_ignore_ascii_case(path)).cloned().unwrap();
            let bytes = controller.read(vec![v.clone()]).unwrap().remove(0);
            plc_runtime_client::IecValue::from_le_bytes(&v.kind, &bytes).unwrap().to_json()
        };
        let wait = |what: &str, done: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !done() {
                assert!(Instant::now() < deadline, "{what}: {:?}", controller.data_status());
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        // A secret the PLC does not keep: named, nothing fetched.
        std::fs::write(package.path().join(FILE), setup(true)).unwrap();
        controller.apply_data_sources(Some(package.path())).unwrap();
        wait("the missing secret", &|| get("Main.Spot_Status") == json!(STATUS_SECRET));
        assert!(controller.data_status().sources[0].message.contains("spot"));
        assert!(server.requests.lock().unwrap().is_empty());
        controller.secret_set(&plc_runtime_client::datasources::SecretSet { name: "spot".into(), value: "tok-1".into() }, "lab").unwrap();
        assert_eq!(controller.secret_list().names, ["spot"]);
        // The secret is there now: TRUE in fetch fetches at once.
        let fetch = controller.info().variables.iter().find(|v| v.path.eq_ignore_ascii_case("Main.Spot_Fetch")).cloned().unwrap();
        let set_fetch = || controller.write(vec![crate::scan::WriteJob { variable: fetch.clone(), kind: crate::scan::WriteKind::Write, bytes: vec![1] }]).unwrap();
        set_fetch();
        wait("the first answer", &|| get("Main.Spot_Status") == json!(STATUS_OK));
        assert_eq!(get("Main.Price"), json!(1.5));
        assert_eq!(get("Main.Hours[0]"), json!(0.25));
        assert_eq!(get("Main.Hours[1]"), json!(0.75));
        assert_eq!(get("Main.HourCount"), json!(3));
        assert_eq!(get("Main.Spot_Fetch"), json!(false));
        assert_eq!(get("Main.Spot_Age"), json!(0));
        assert!(server.requests.lock().unwrap()[0].contains("Authorization: Bearer tok-1\r\n"));
        // The server fails: the values stay, the status says why.
        set_fetch();
        wait("the failure", &|| get("Main.Spot_Status") == json!(STATUS_HTTP));
        assert_eq!(get("Main.Price"), json!(1.5));
        assert!(controller.data_status().sources[0].message.contains("503"));
        set_fetch();
        wait("the next answer", &|| get("Main.Price") == json!(2.5));
        assert_eq!(get("Main.Hours[1]"), json!(0.0), "an element the answer lacks is 0");
        // A program without the source's variables is refused, and the old threads stop.
        std::fs::write(package.path().join(FILE), setup(false).replace("Main.Price", "Main.Missing")).unwrap();
        assert!(controller.apply_data_sources(Some(package.path())).unwrap_err().contains("Main.Missing"));
        assert!(!controller.data_status().configured);
        controller.apply_data_sources(None).unwrap();
        assert_eq!(STATUS_WAITING, 1);
    }

    /// Runtime v0.93.0: an address with placeholders: the date in the source's time zone, a
    /// variable of the program and a secret, filled in at each fetch; two days are
    /// fetched and joined into one series, and a second day the server does not have yet
    /// (404) is left out.
    #[test]
    fn an_address_takes_the_date_a_variable_and_a_secret_and_joins_the_days() {
        use crate::program::fake::FakeProgram;
        use crate::program::Task;
        use plc_runtime_client::datasources::{FILE, STATUS_OK};
        use plc_runtime_client::url_template::{date_text, parse_zone};
        let program = FakeProgram::new(
            vec![Task { name: "Main".into(), interval_ns: 10_000_000 }],
            vec![
                ("Main.Spot_Status", "INT", None),
                ("Main.Spot_Age", "DINT", None),
                ("Main.Spot_Fetch", "BOOL", None),
                ("Main.Zone", "DINT", None),
                ("Main.Price[1]", "REAL", None),
                ("Main.Price[2]", "REAL", None),
                ("Main.Price[3]", "REAL", None),
                ("Main.Price[4]", "REAL", None),
                ("Main.Count", "DINT", None),
            ],
            Box::new(|_, _| {}),
        );
        let state = tempfile::tempdir().unwrap();
        let (io, _handle) = crate::io::SimulatedIo::new(8);
        let scanner = crate::scan::Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
        let controller = Arc::new(Controller::new(scanner, None, true).with_secrets_dir(state.path()));
        controller.set_self();
        controller.secret_set(&plc_runtime_client::datasources::SecretSet { name: "key".into(), value: "a b".into() }, "lab").unwrap();
        let variable = |path: &str| controller.info().variables.iter().find(|v| v.path.eq_ignore_ascii_case(path)).cloned().unwrap();
        controller
            .write(vec![crate::scan::WriteJob { variable: variable("Main.Zone"), kind: crate::scan::WriteKind::Write, bytes: plc_runtime_client::IecValue::Dint(3).to_le_bytes() }])
            .unwrap();
        let day = |prices: &str| crate::datasources::tests::ok(&format!("[{prices}]"));
        let server = crate::datasources::tests::server(vec![
            day(r#"{"p":1.5},{"p":2.5}"#),
            day(r#"{"p":3.5},{"p":4.5}"#),
            day(r#"{"p":0.5},{"p":0.25},{"p":0.125}"#),
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec(),
        ]);
        let package = tempfile::tempdir().unwrap();
        let zone = "CET-1CEST,M3.5.0,M10.5.0/3";
        std::fs::write(
            package.path().join(FILE),
            format!(
                r#"{{"format":1,"http":[{{"name":"Spot","url":"http://{}/prices/{{date:YYYY/MM-DD}}_NO{{Main.Zone}}.json?k={{secret:key}}","days":2,"time_zone":"{zone}","interval_s":3600,"timeout_ms":2000,"control":{{"status":"Main.Spot_Status","age":"Main.Spot_Age","fetch":"Main.Spot_Fetch"}},"values":[{{"path":"Main.Price","type":"REAL","count":4,"first":1,"field":"/p","length":"Main.Count"}}]}}]}}"#,
                server.address
            ),
        )
        .unwrap();
        let get = |path: &str| {
            let v = variable(path);
            let bytes = controller.read(vec![v.clone()]).unwrap().remove(0);
            plc_runtime_client::IecValue::from_le_bytes(&v.kind, &bytes).unwrap().to_json()
        };
        let wait = |what: &str, done: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !done() {
                assert!(Instant::now() < deadline, "{what}: {:?}", controller.data_status());
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let Ok(plc_runtime_client::url_template::Zone::Rule(rule)) = parse_zone(zone) else { panic!() };
        let local = |days: i64| {
            let utc = (crate::datasources::now_ms() / 1000) as i64;
            date_text(utc + rule.offset_at(utc) + days * 86_400, "YYYY/MM-DD")
        };
        let (today, tomorrow) = (local(0), local(1));
        controller.apply_data_sources(Some(package.path())).unwrap();
        wait("both days", &|| get("Main.Count") == json!(4));
        assert_eq!(get("Main.Spot_Status"), json!(STATUS_OK));
        assert_eq!([1, 2, 3, 4].map(|i| get(&format!("Main.Price[{i}]"))), [json!(1.5), json!(2.5), json!(3.5), json!(4.5)]);
        let requests = server.requests.lock().unwrap().clone();
        assert!(requests[0].starts_with(&format!("GET /prices/{today}_NO3.json?k=a%20b HTTP/1.1")), "{}", requests[0]);
        assert!(requests[1].starts_with(&format!("GET /prices/{tomorrow}_NO3.json?k=a%20b HTTP/1.1")), "{}", requests[1]);
        assert!(controller.data_status().sources[0].message.starts_with("2 of 2 days"));
        // Tomorrow is not there yet: today alone, still OK.
        let fetch = variable("Main.Spot_Fetch");
        controller.write(vec![crate::scan::WriteJob { variable: fetch, kind: crate::scan::WriteKind::Write, bytes: vec![1] }]).unwrap();
        wait("one day", &|| get("Main.Count") == json!(3));
        assert_eq!(get("Main.Spot_Status"), json!(STATUS_OK));
        assert_eq!(get("Main.Price[3]"), json!(0.125));
        assert_eq!(get("Main.Price[4]"), json!(0.0));
        let status = controller.data_status().sources[0].clone();
        assert!(status.message.starts_with("1 of 2 days"), "{}", status.message);
        assert!(!status.message.contains("a%20b") && !status.message.contains("a b"));
        controller.apply_data_sources(None).unwrap();
    }

    /// Runtime v0.66.0: an MQTT broker among the data sources: the thread connects with the
    /// password from a secret, subscribes, writes each message's values and the ages, answers
    /// QoS 1 with PUBACK, connects again after the broker drops it, and a refused topic is named.
    #[test]
    fn an_mqtt_broker_fills_the_program_with_its_messages() {
        use crate::program::fake::FakeProgram;
        use crate::program::Task;
        use plc_runtime_client::datasources::{FILE, STATUS_OK, STATUS_REFUSED, STATUS_SECRET, STATUS_VALUE};
        let program = FakeProgram::new(
            vec![Task { name: "Main".into(), interval_ns: 10_000_000 }],
            vec![
                ("Main.Mq_Status", "INT", None),
                ("Main.Mq_Age", "DINT", None),
                ("Main.TempAge", "DINT", None),
                ("Main.Outdoor", "REAL", None),
                ("Main.Door", "BOOL", None),
            ],
            Box::new(|_, _| {}),
        );
        let state = tempfile::tempdir().unwrap();
        let (io, _handle) = crate::io::SimulatedIo::new(8);
        let scanner = crate::scan::Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
        let controller = Arc::new(Controller::new(scanner, None, true).with_secrets_dir(state.path()));
        controller.set_self();
        let broker = crate::mqtt_sources::tests::broker(Some("pw-1"));
        let package = tempfile::tempdir().unwrap();
        let setup = |second: &str| {
            format!(
                r#"{{"format":1,"mqtt":[{{"name":"Home","url":"mqtt://{}","username":"plc","password_secret":"mqtt","keepalive_s":10,"timeout_ms":2000,"control":{{"status":"Main.Mq_Status","age":"Main.Mq_Age"}},"topics":[{{"filter":"home/+/temp","qos":1,"age":"Main.TempAge","values":[{{"pointer":"/t","path":"Main.Outdoor","type":"REAL"}}]}},{{"filter":"{second}","values":[{{"path":"Main.Door","type":"BOOL"}}]}}]}}]}}"#,
                broker.address
            )
        };
        let get = |path: &str| {
            let v = controller.info().variables.iter().find(|v| v.path.eq_ignore_ascii_case(path)).cloned().unwrap();
            let bytes = controller.read(vec![v.clone()]).unwrap().remove(0);
            plc_runtime_client::IecValue::from_le_bytes(&v.kind, &bytes).unwrap().to_json()
        };
        let wait = |what: &str, done: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !done() {
                assert!(Instant::now() < deadline, "{what}: {:?}", controller.data_status());
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let send = |topic: &str, payload: &str, qos: u8| {
            broker.outbox.lock().unwrap().push(plc_runtime_client::mqtt::publish(topic, payload.as_bytes(), qos, false, Some(9)));
        };
        // No password kept yet: named, never connected.
        std::fs::write(package.path().join(FILE), setup("home/door")).unwrap();
        controller.apply_data_sources(Some(package.path())).unwrap();
        wait("the missing secret", &|| get("Main.Mq_Status") == json!(STATUS_SECRET));
        assert!(broker.connects.lock().unwrap().is_empty());
        assert_eq!(get("Main.Mq_Age"), json!(-1));
        controller.secret_set(&plc_runtime_client::datasources::SecretSet { name: "mqtt".into(), value: "pw-1".into() }, "lab").unwrap();
        // The next try (after 1 s) connects and subscribes.
        wait("the subscription", &|| get("Main.Mq_Status") == json!(STATUS_OK));
        assert_eq!(*broker.subscribed.lock().unwrap(), ["home/+/temp", "home/door"]);
        send("home/garden/temp", r#"{"t": -3.5}"#, 1);
        send("home/door", "true", 0);
        wait("the messages", &|| get("Main.Door") == json!(true));
        assert_eq!(get("Main.Outdoor"), json!(-3.5));
        assert_eq!(get("Main.TempAge"), json!(0));
        wait("the PUBACK", &|| broker.acks.lock().unwrap().as_slice() == [9]);
        let status = controller.data_status();
        assert_eq!(status.sources[0].name, "Home");
        assert_eq!(status.sources[0].fetches, 2);
        // A message without the value: named, the old value stays, the next good one clears it.
        send("home/garden/temp", "{}", 0);
        wait("the broken message", &|| get("Main.Mq_Status") == json!(STATUS_VALUE));
        assert_eq!(get("Main.Outdoor"), json!(-3.5));
        assert!(controller.data_status().sources[0].message.contains("/t"));
        send("home/garden/temp", r#"{"t": 4}"#, 0);
        wait("the next message", &|| get("Main.Outdoor") == json!(4.0));
        assert_eq!(get("Main.Mq_Status"), json!(STATUS_OK));
        // The broker drops the connection: the thread connects and subscribes again.
        broker.drop_now.store(true, std::sync::atomic::Ordering::SeqCst);
        wait("the new connection", &|| broker.subscribed.lock().unwrap().len() == 4);
        send("home/garden/temp", r#"{"t": 5}"#, 0);
        wait("a message after it", &|| get("Main.Outdoor") == json!(5.0));
        // A topic the broker refuses is named.
        std::fs::write(package.path().join(FILE), setup("refused/door")).unwrap();
        controller.apply_data_sources(Some(package.path())).unwrap();
        wait("the refused topic", &|| get("Main.Mq_Status") == json!(STATUS_REFUSED));
        assert!(controller.data_status().sources[0].message.contains("refused/door"));
        controller.apply_data_sources(None).unwrap();
        assert!(!controller.data_status().configured);
    }

    /// Runtime v0.67.0: a broker that only publishes: `online` on the status topic with the will
    /// `offline` in CONNECT, every value once at the start, then a value when it changes (and
    /// not faster than its interval), and everything again after a new connection.
    #[test]
    fn an_mqtt_broker_publishes_the_programs_values() {
        use crate::program::fake::FakeProgram;
        use crate::program::Task;
        use plc_runtime_client::datasources::{FILE, STATUS_OK};
        let program = FakeProgram::new(
            vec![Task { name: "Main".into(), interval_ns: 10_000_000 }],
            vec![
                ("Main.Mq_Status", "INT", None),
                ("Main.Mq_Age", "DINT", None),
                ("Main.Pump", "BOOL", None),
                ("Main.Level", "REAL", None),
            ],
            Box::new(|_, _| {}),
        );
        let (io, _handle) = crate::io::SimulatedIo::new(8);
        let scanner = crate::scan::Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
        let controller = Arc::new(Controller::new(scanner, None, true));
        controller.set_self();
        let broker = crate::mqtt_sources::tests::broker(None);
        let package = tempfile::tempdir().unwrap();
        std::fs::write(
            package.path().join(FILE),
            format!(
                r#"{{"format":1,"mqtt":[{{"name":"Out","url":"mqtt://{}","timeout_ms":2000,"status_topic":"plc/status","control":{{"status":"Main.Mq_Status","age":"Main.Mq_Age"}},"publish":[{{"topic":"plc/pump","path":"Main.Pump","type":"BOOL","min_interval_ms":100,"qos":1,"retain":true}},{{"topic":"plc/level","path":"Main.Level","type":"REAL","min_interval_ms":100}}]}}]}}"#,
                broker.address
            ),
        )
        .unwrap();
        let wait = |what: &str, done: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !done() {
                assert!(Instant::now() < deadline, "{what}: {:?} {:?}", controller.data_status(), broker.published.lock().unwrap());
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let has = |topic: &str, message: &str| {
            broker.published.lock().unwrap().iter().any(|(t, m, _)| t == topic && m == message)
        };
        let set = |path: &str, bytes: Vec<u8>| {
            let variable = controller.info().variables.iter().find(|v| v.path.eq_ignore_ascii_case(path)).cloned().unwrap();
            controller.write(vec![crate::scan::WriteJob { variable, kind: crate::scan::WriteKind::Write, bytes }]).unwrap();
        };
        // A symbol configuration that does not give out Main.Level stops the data sources
        // (runtime v0.77.0); with it listed they run.
        let symbols = |list: &str| {
            std::fs::write(package.path().join(crate::symbols::FILE), format!(r#"{{"format":1,"symbols":[{list}]}}"#)).unwrap();
            controller.apply_symbols(Some(package.path()));
        };
        symbols(r#"{"path":"Main.Pump","access":"read"}"#);
        let refused = controller.apply_data_sources(Some(package.path())).unwrap_err();
        assert!(refused.contains("Out: Main.Level"), "{refused}");
        assert!(broker.published.lock().unwrap().is_empty());
        symbols(r#"{"path":"Main.Pump","access":"read"},{"path":"main.level","access":"read"}"#);
        controller.apply_data_sources(Some(package.path())).unwrap();
        wait("the first values", &|| has("plc/status", "online") && has("plc/pump", "false") && has("plc/level", "0.0"));
        let will = broker.connects.lock().unwrap()[0].clone();
        assert_ne!(will[7] & 0x24, 0, "the will is retained");
        assert!(will.windows(7).any(|w| w == b"offline"));
        assert!(broker.published.lock().unwrap().iter().any(|(t, _, retain)| t == "plc/pump" && *retain));
        assert_eq!(controller.data_status().sources[0].status, STATUS_OK);
        set("Main.Pump", vec![1]);
        set("Main.Level", 2.5f32.to_le_bytes().to_vec());
        wait("the changed values", &|| has("plc/pump", "true") && has("plc/level", "2.5"));
        // Unchanged values are not sent again.
        let count = broker.published.lock().unwrap().len();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(broker.published.lock().unwrap().len(), count);
        // A new connection publishes everything again.
        broker.drop_now.store(true, std::sync::atomic::Ordering::SeqCst);
        wait("everything again", &|| {
            broker.published.lock().unwrap().iter().filter(|(t, m, _)| t == "plc/level" && m == "2.5").count() == 2
        });
        controller.apply_data_sources(None).unwrap();
    }
}
