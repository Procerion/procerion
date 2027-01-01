//! Vendor-neutral, framed JSON-RPC client for separate runtime adapter processes.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    io::{self, BufRead, BufReader, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};

/// This crate's messages in Norwegian, English, German and French. The programs that show
/// them (Studio, the adapters) install it with `procerion_i18n::install`; without it the
/// messages stay English, as on a runtime.
pub const CATALOG: &str = include_str!("translations.tsv");
/// The environment variable that tells an adapter process the user's language.
pub const LANGUAGE_VARIABLE: &str = "PROCERION_LANGUAGE";

/// For an adapter process at start: installs this crate's catalog with the adapter's own
/// and takes the language its host passed in [`LANGUAGE_VARIABLE`].
pub fn adapter_language(own: &[&'static str]) {
    let mut catalogs = vec![CATALOG];
    catalogs.extend_from_slice(own);
    procerion_i18n::install(&catalogs);
    if let Ok(code) = std::env::var(LANGUAGE_VARIABLE) {
        procerion_i18n::set_code(&code);
    }
}

pub mod bus;
pub mod certificate;
mod compiler;
mod deploy;
mod device;
mod error;
mod sampler;
pub mod analysis;
pub mod instrument;
pub mod scope;
pub mod blackbox;
pub mod alarms;
pub mod recipes;
pub mod datasources;
pub mod url_template;
pub mod mqtt;
pub mod mdns;
pub mod node;
pub mod extensions;
pub mod extension_setup;
pub mod project_tool;
pub mod electrical;
pub mod device_settings;
pub mod engineering;
pub mod debug;
pub mod debug_expr;
pub mod project_copy;
pub mod service;
pub mod opcua;
pub mod users;
mod subscribe;
mod variables;
mod write;
pub use compiler::{
    Build, BuildJob, BuildOperation, BuildRequest, BuildResult, Compile, PackageFile, RuntimeIo,
    Task, BUILD_METHOD, BUILD_OPERATION_METHOD, MAX_BUILD_SECONDS,
};
pub use deploy::*;
pub use device::{Points, Quality, MAX_POINTS, MAX_QUALITY_TEXT_CHARS, POINTS_METHOD};
pub use error::{ErrorKind, RpcError, PLUGIN_ERROR_CODE};
pub use sampler::Sampler;
pub use subscribe::{
    Change, SubscribeRequest, SubscribeResult, Subscription, SubscriptionState, Unsubscribe,
    Update, MAX_INTERVAL_MS, MIN_INTERVAL_MS, SUBSCRIBE_METHOD, UNSUBSCRIBE_METHOD,
    UPDATE_NOTIFICATION,
};
pub use variables::*;
pub use write::*;

pub const API_MAJOR: u64 = 1;
/// 13: STRING values and `variables.strings`; 14: `bus.scan`, `capabilities.fieldbus` and the
/// state of each I/O bus; 15: `runtime.certificate`; 16: `runtime.update`; 17: `Snapshot.tasks`;
/// 18: scope recordings (`runtime.scope.*`, `capabilities.scope`); 19: scope triggers;
/// 20: the black box on the PLC (`runtime.blackbox.*`, `capabilities.blackbox`); 21: events in
/// scope recordings (`events`, `capabilities.scope_events`); 22: `runtime.scope.note`, upload and
/// alarm events (`capabilities.scope_notes`); 23: black box saves at alarms (`ScopeNote.raised`,
/// `on_alarm` in `blackbox.json`, `capabilities.alarm_saves`); 24: notes from an IDE (`note`,
/// `ScopeNote.recording` and `time_ns`, `capabilities.user_notes`); 25: the alarm history on the PLC
/// (`runtime.alarms.history`, `alarms.json` in a package, `capabilities.alarm_history`);
/// 26: erasing it (`runtime.alarms.erase`, the event `erased`, `capabilities.alarm_erase`);
/// 27: the runtime marks those alarms in the scope and black box itself (`capabilities.alarm_marks`);
/// 28: `bus.configure` names, addresses or signals a device on a bus (`capabilities.configure`);
/// 29: `Snapshot.drivers`; 30: `runtime.retain.reset` (`capabilities.retain_reset`);
/// 31: `SymbolTable.retained`; 32: recipes on the PLC (`recipes.json` in a package,
/// `runtime.recipes.list`, `capabilities.recipes`); 33: `ScopeTrigger.source`/`auto`; 34: `scans`
/// and heartbeat subscriptions (`capabilities.life`); 35: data sources (`datasources.json`,
/// `capabilities.data_sources`); 36: MQTT brokers among them (`mqtt`, `capabilities.mqtt`);
/// 37: publishing to them (`publish`, `status_topic`, `capabilities.mqtt_publish`); 38: users
/// and roles (`runtime.users.*`, `capabilities.users`, `Snapshot.login`); 39: the certificate
/// store (`runtime.certificates.*`, `capabilities.certificates`); 43: Home Assistant on an MQTT
/// broker; 44: extension services (`runtime.extensions.*`, `services.json`); 45: Home Assistant
/// withdrawn again (`home_assistant` on a broker and `capabilities.home_assistant`
/// are gone; Home Assistant is the extension org.procerion.homeassistant, a service beside the
/// runtime); 47: online change (`capabilities.keep_values`, `keep_values` on `runtime.commit`);
/// 48: the project copy with the program (`capabilities.project_copy`, `runtime.project.get`).
/// 49: the debugger (`capabilities.debug`, `runtime.debug.set/state/resume`).
/// 50: conditions and hit counts of breakpoints (`capabilities.debug_conditions`).
/// 51: placeholders in the address of a data source and several days joined
/// (`capabilities.url_templates`).
pub const API_MINOR: u64 = 51;
/// Updates the connected runtime from a folder of Studio's runtime package (v1.16).
pub const UPDATE_METHOD: &str = "runtime.update";
/// Gives the stopped program its initial values again, RETAIN and PERSISTENT too, and deletes
/// the saved ones (v1.30, no parameters; a user's login only).
pub const RETAIN_RESET_METHOD: &str = "runtime.retain.reset";
/// The result of `runtime.retain.reset` (v1.30).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetainReset {
    /// The program's RETAIN and PERSISTENT variables (leaves), now at their initial values.
    pub retained: usize,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TestValues {
    pub expected: u16,
    pub counter: u32,
    pub pulse: bool,
    pub scan: u32,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MilestoneReport {
    pub program_md5: String,
    pub first: TestValues,
    pub second: TestValues,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Probe {
    pub version: String,
    pub test_server: bool,
    pub needs_setup: bool,
}
const MAX_BODY: usize = 1024 * 1024;

pub fn read_frame(reader: &mut impl BufRead) -> io::Result<Option<Value>> {
    let mut header = Vec::new();
    loop {
        let mut byte = [0];
        if reader.read(&mut byte)? == 0 {
            if header.is_empty() {
                return Ok(None);
            }
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Incomplete header",
            ));
        }
        header.push(byte[0]);
        if header.len() > MAX_HEADER {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Header too large",
            ));
        }
        if header.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let size = content_length(&header)?;
    let mut bytes = vec![0; size];
    reader.read_exact(&mut bytes)?;
    parse_body(&bytes).map(Some)
}

const MAX_HEADER: usize = 8192;

fn content_length(header: &[u8]) -> io::Result<usize> {
    let text = std::str::from_utf8(header)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Invalid header"))?;
    let lengths: Vec<_> = text
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case("Content-Length")
                .then_some(value.trim())
        })
        .collect();
    let size = if lengths.len() == 1 {
        lengths[0].parse::<usize>().ok()
    } else {
        None
    };
    size.filter(|s| *s <= MAX_BODY)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid content length"))
}

fn parse_body(bytes: &[u8]) -> io::Result<Value> {
    serde_json::from_slice(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Invalid JSON"))
}

/// The same framing as [`read_frame`] for bytes that arrive in pieces, for example from a
/// socket with a read timeout or a TLS stream that cannot be split between threads.
#[derive(Default)]
pub struct FrameDecoder {
    buffer: Vec<u8>,
}

impl FrameDecoder {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    /// The next complete message, if one has arrived. An error means the stream is unusable.
    pub fn frame(&mut self) -> io::Result<Option<Value>> {
        let too_large = || io::Error::new(io::ErrorKind::InvalidData, "Header too large");
        let Some(end) = self.buffer.windows(4).position(|w| w == b"\r\n\r\n") else {
            if self.buffer.len() > MAX_HEADER {
                return Err(too_large());
            }
            return Ok(None);
        };
        let header = end + 4;
        if header > MAX_HEADER {
            return Err(too_large());
        }
        let size = content_length(&self.buffer[..header])?;
        if self.buffer.len() < header + size {
            return Ok(None);
        }
        let value = parse_body(&self.buffer[header..header + size]);
        self.buffer.drain(..header + size);
        value.map(Some)
    }
}
pub fn write_frame(writer: &mut impl Write, value: &Value) -> io::Result<()> {
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() > MAX_BODY {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Message too large",
        ));
    }
    write!(writer, "Content-Length: {}\r\n\r\n", bytes.len())?;
    writer.write_all(&bytes)?;
    writer.flush()
}

/// Applies a notification (a method and no id) and returns `None`, or returns a response
/// for the caller. Unknown notifications are ignored so later minor versions can add them.
fn route(message: Value, subscriptions: &subscribe::Registry) -> Option<Value> {
    if message.get("id").is_some() || message.get("method").is_none() {
        return Some(message);
    }
    if message.get("method").and_then(Value::as_str) == Some(UPDATE_NOTIFICATION) {
        subscriptions.apply(message.get("params").cloned().unwrap_or(Value::Null));
    }
    None
}

/// Unknown capabilities are ignored and missing ones are false, so minor versions can
/// add capabilities without breaking older hosts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Capabilities {
    pub status: bool,
    pub start_stop: bool,
    pub deploy: bool,
    /// From v1.49: a program built with `// procerion:debug` can stop at breakpoints and step
    /// (`runtime.debug.*`).
    pub debug: bool,
    /// From v1.50: breakpoints with a condition and a hit count (`Breakpoints.conditions`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub debug_conditions: bool,
    pub variables: VariableAccess,
    #[serde(skip_serializing_if = "Compile::is_empty")]
    pub compile: Compile,
    /// `device.points` lists the readable points of a device's own application (v1.12).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub points: bool,
    /// The protocols the runtime drives from a program package's `fieldbus.json` (v1.14), for
    /// example `["modbus"]`. Empty: it reads only `io.json`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fieldbus: Vec<String>,
    /// `bus.scan` is offered for those protocols (v1.14).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub scan: bool,
    /// The runtime can be updated over its control port with `runtime.update` (v1.16).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub update: bool,
    /// Scope recordings: `runtime.scope.start`, `read` and `stop` (v1.18).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scope: bool,
    /// Scope triggers: `trigger` in `runtime.scope.start` (v1.19).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scope_trigger: bool,
    /// The black box on the PLC: `runtime.blackbox.*` and `blackbox.json` in a package (v1.20).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blackbox: bool,
    /// Writes, forces, releases and overruns in scope and black box recordings (v1.21).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scope_events: bool,
    /// `runtime.scope.note` (alarms from the HMI gateway) and uploads as events (v1.22).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scope_notes: bool,
    /// A note with `raised` saves the black box's window around the alarm when its setup has
    /// `on_alarm` (v1.23).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alarm_saves: bool,
    /// `runtime.scope.note` takes `note` from an IDE, at a sample of a scope recording (v1.24).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub user_notes: bool,
    /// The alarm history on the PLC: `runtime.alarms.history` and `alarms.json` in a package
    /// (v1.25).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alarm_history: bool,
    /// `runtime.alarms.erase` erases the alarm history (v1.26).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alarm_erase: bool,
    /// The runtime notes the alarms of `alarms.json` in the scope recording and the black box
    /// itself (and saves with `on_alarm`), so an HMI gateway or IDE does not send them (v1.27).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alarm_marks: bool,
    /// `runtime.retain.reset` gives the stopped program its initial values again and deletes the
    /// saved RETAIN values (v1.30).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub retain_reset: bool,
    /// Recipes on the PLC: `recipes.json` in a package, loaded and saved by the program,
    /// `runtime.recipes.list` (v1.32).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recipes: bool,
    /// Scope triggers with `auto` and `source: "overrun"`, and `reason` in the data (v1.33).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scope_auto: bool,
    /// `runtime.read` gives `scans`, and `runtime.subscribe` with `heartbeat` sends an update
    /// each time it changes (v1.34): proof that the program runs, for the HMI's life edge.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub life: bool,
    /// Data sources on the PLC: `datasources.json` in a package, `runtime.datasources.status`,
    /// `runtime.secrets.set`/`list` (v1.35).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub data_sources: bool,
    /// MQTT brokers among the data sources (`mqtt` in `datasources.json`, v1.36).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mqtt: bool,
    /// MQTT brokers may publish variables and keep a status topic (v1.37).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mqtt_publish: bool,
    /// Placeholders (`{date:…}`, `{variable}`, `{secret:…}`) in the address of a data source,
    /// `days`, `join` and `time_zone` (v1.51, see [`url_template`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub url_templates: bool,
    /// Logins have roles, and the runtime keeps its own users: `runtime.users.list`/`set`/
    /// `delete`/`password` (v1.38, see [`users`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub users: bool,
    /// The runtime keeps its certificates and trust lists and renews its control port's
    /// certificate itself: `runtime.certificates.*` (v1.39, see [`certificate`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub certificates: bool,
    /// The OPC UA server is installed beside the runtime, so a program package may carry
    /// `opcua.json` (v1.40, see [`opcua`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub opcua: bool,
    /// Services from extensions run on the PLC: `runtime.extensions.*` and `services.json` in a
    /// package (v1.44, see [`extensions`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub extensions: bool,
    /// Users may have a PIN, and `runtime.users.verify` takes one from the HMI gateway (v1.42).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pins: bool,
    /// The runtime keeps the last lines each helper process writes: `runtime.services.log`
    /// (v1.46, see [`ServiceLog`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub service_logs: bool,
    /// An upload can keep the values of every variable with the same path and type, not only the
    /// RETAIN ones: `keep_values` on `runtime.commit` (v1.47, online change).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_values: bool,
    /// A package may carry a copy of the project ([`project_copy::FILE`]), and
    /// `runtime.project.get` gives it back (v1.48, compare with the PLC).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub project_copy: bool,
    /// Updates must be signed by one of [`Capabilities::update_keys`] (v1.41); the package's
    /// `update-signature.json` goes with an update.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub signed_updates: bool,
    /// The ids of the update keys the runtime trusts (v1.41).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub update_keys: Vec<String>,
    /// `bus.configure` names, addresses or signals a device on these buses (v1.28), for
    /// example `["profinet"]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub configure: Vec<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiVersion {
    pub major: u64,
    pub minor: u64,
}
/// Reply to `plugin.initialize`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginInfo {
    pub api: ApiVersion,
    #[serde(default)]
    pub roles: Vec<String>,
    #[serde(default)]
    pub capabilities: Capabilities,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RunState {
    Transitioning,
    Empty,
    Init,
    Running,
    Stopped,
    Error,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub version: String,
    pub state: RunState,
    pub capabilities: Capabilities,
    pub test_server: bool,
    /// The platform the runtime runs on, for example `linux-arm` (v1.7). A host passes it to
    /// `compiler.build` so the program is built for the connected runtime.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Helper processes the runtime runs for the program, such as the KNX gateway (v1.9).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<ServiceStatus>,
    /// The I/O modules on the runtime's own bus, such as the K-bus of a PFC (v1.10).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub io: Option<IoBus>,
    /// The Modbus couplers beside the runtime's own I/O, each in its own part of the image
    /// (v1.11). Only couplers that have answered are listed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remote_io: Vec<IoBus>,
    /// The program's tasks and their figures while it runs (v1.17).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<TaskStatus>,
    /// The bus drivers installed beside the runtime and whether each runs a bus now (v1.29).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drivers: Vec<DriverStatus>,
    /// Who is logged in on this connection and with which role (v1.38).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<users::Login>,
}
impl Snapshot {
    /// A snapshot with only the version, state and capabilities, the rest empty. Adapters that
    /// use it keep building when later minor versions add fields.
    pub fn new(version: impl Into<String>, state: RunState, capabilities: Capabilities) -> Self {
        Self {
            version: version.into(),
            state,
            capabilities,
            test_server: false,
            target: None,
            services: Vec::new(),
            io: None,
            remote_io: Vec::new(),
            tasks: Vec::new(),
            drivers: Vec::new(),
            login: None,
        }
    }
}
/// A bus driver installed beside the runtime (`drivers/<name>/driver.toml`, v1.29).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DriverStatus {
    /// Its folder's name, for example `profinet`.
    pub name: String,
    pub version: String,
    /// The protocols it drives, as the device catalog names them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub protocols: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Whether it runs a bus of the program now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub running: bool,
}
/// One task of the running program and its figures since the start (v1.17).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TaskStatus {
    pub name: String,
    /// PRIORITY: 0 is the most urgent.
    #[serde(default)]
    pub priority: i32,
    /// The interval it actually runs at.
    pub period_ns: u64,
    pub runs: u64,
    /// Runs that ended after the next release.
    #[serde(default)]
    pub overruns: u64,
    pub last_ns: u64,
    pub max_ns: u64,
    /// Largest lateness of a start against its release.
    #[serde(default)]
    pub max_jitter_ns: u64,
    /// True when the task runs on its own thread; false when the tasks take turns.
    #[serde(default)]
    pub thread: bool,
    /// True for the task that exchanges the I/O and the buses.
    #[serde(default)]
    pub bus: bool,
}
/// The modules on a runtime's own I/O bus and where their data lies (v1.10).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct IoBus {
    /// `kbus`, or `modbus` for a coupler (v1.11).
    pub kind: String,
    pub modules: Vec<IoModule>,
    /// A coupler's `host:port` (v1.11).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// A coupler's image sizes in bits, from its registers 0x1022–0x1025 (v1.11). A coupler
    /// only reports each module's article number, so its numbered modules have no offsets
    /// or sizes (all 0); the digital ones do, after the word modules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sizes: Option<IoSizes>,
    /// The device's name in the project, from `fieldbus.json` (v1.14).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// `online`, `lost` (no answer; inputs keep their last values) or `error` (v1.14).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// Why it is not online, if the runtime knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}
/// A coupler's process image in bits (v1.11).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct IoSizes {
    pub input_word_bits: u16,
    pub output_word_bits: u16,
    pub input_digital_bits: u16,
    pub output_digital_bits: u16,
}
/// One module: position 1 is the first module after the controller (v1.10).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct IoModule {
    pub position: u16,
    /// For example `750-459` or `2DI/2DO`.
    pub label: String,
    /// The article number without the series, for example 459; none for a simple digital
    /// module, which only reports its channels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u16>,
    /// Where the module's data starts in the input and output image, in bits.
    pub input_offset_bits: u16,
    pub output_offset_bits: u16,
    pub input_bits: u16,
    pub output_bits: u16,
}
/// The last lines a helper process wrote (v1.46, engineer): `{"name": "extension:org.procerion.ocpp"}`
/// with a name from [`Snapshot::services`] gives [`ServiceLog`]. The runtime keeps
/// [`SERVICE_LOG_LINES`] lines per service, also across its restarts.
pub const SERVICE_LOG_METHOD: &str = "runtime.services.log";
/// Most lines kept per service.
pub const SERVICE_LOG_LINES: usize = 300;
/// Longest line kept; the rest is cut.
pub const SERVICE_LOG_LINE_CHARS: usize = 1000;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ServiceLogRequest {
    pub name: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ServiceLog {
    pub name: String,
    /// Oldest first.
    pub lines: Vec<LogLine>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LogLine {
    /// Unix time in milliseconds when the runtime read it.
    pub time_ms: u64,
    pub text: String,
}
/// The state of a helper process the runtime runs (v1.9).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ServiceStatus {
    /// For example `knx-gateway`.
    pub name: String,
    pub state: ServiceState,
    /// How often it has been started again since the program was deployed.
    pub restarts: u32,
    /// Why it last stopped, if it did.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message: String,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ServiceState {
    Running,
    /// Exited; it is started again after a pause.
    Restarting,
    Stopped,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectOptions {
    pub endpoint: String,
    pub username: String,
    pub password: String,
    pub ca_pem: Option<String>,
    pub allow_loopback_http: bool,
}

pub struct RpcClient {
    child: Child,
    writer: mpsc::SyncSender<Value>,
    receiver: mpsc::Receiver<Result<Value, String>>,
    next_id: u64,
    timeout: Duration,
    plugin: PluginInfo,
    capabilities: Capabilities,
    subscriptions: subscribe::Registry,
}
impl RpcClient {
    pub fn spawn(executable: &Path) -> Result<Self, RpcError> {
        Self::spawn_with_args(executable, &[])
    }

    pub fn spawn_with_args(executable: &Path, args: &[&str]) -> Result<Self, RpcError> {
        let mut command = Command::new(executable);
        command.args(args);
        command.env(LANGUAGE_VARIABLE, procerion_i18n::code());
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command
            .spawn()
            .map_err(|_| RpcError::new(ErrorKind::Lost, procerion_i18n::tr("Could not start the adapter process")))?;
        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sender, receiver) = mpsc::sync_channel(4);
        let (writer, outgoing) = mpsc::sync_channel(1);
        let write_errors = sender.clone();
        let subscriptions = subscribe::Registry::default();
        let registry = subscriptions.clone();
        std::thread::spawn(move || {
            while let Ok(value) = outgoing.recv() {
                if write_frame(&mut stdin, &value).is_err() {
                    let _ = write_errors.send(Err(procerion_i18n::tr("The adapter connection was lost").into()));
                    break;
                }
            }
        });
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let value = match read_frame(&mut reader) {
                    Ok(Some(value)) => match route(value, &registry) {
                        Some(response) => Ok(response),
                        None => continue,
                    },
                    Ok(None) => {
                        let _ = sender.send(Err(procerion_i18n::tr("The adapter process ended").into()));
                        break;
                    }
                    Err(_) => Err(procerion_i18n::tr("Invalid answer from the adapter process").into()),
                };
                let failed = value.is_err();
                if sender.send(value).is_err() || failed {
                    break;
                }
            }
            registry.end_all(&RpcError::new(
                ErrorKind::Lost,
                procerion_i18n::tr("The connection to the adapter was lost"),
            ));
        });
        let mut client = Self {
            child,
            writer,
            receiver,
            next_id: 0,
            timeout: Duration::from_secs(20),
            plugin: PluginInfo {
                api: ApiVersion { major: 0, minor: 0 },
                roles: Vec::new(),
                capabilities: Capabilities::default(),
            },
            capabilities: Capabilities::default(),
            subscriptions,
        };
        let handshake = client.call(
            "plugin.initialize",
            json!({"api":{"major":API_MAJOR,"minor":API_MINOR}}),
        )?;
        if handshake.pointer("/api/major").and_then(Value::as_u64) != Some(API_MAJOR) {
            return Err(RpcError::new(
                ErrorKind::Unsupported,
                procerion_i18n::tr("The adapter uses a different API version"),
            ));
        }
        client.plugin =
            serde_json::from_value(handshake).map_err(|_| procerion_i18n::tr("Invalid answer to plugin.initialize"))?;
        client.capabilities = client.plugin.capabilities.clone();
        Ok(client)
    }
    /// What the plugin announced in `plugin.initialize`.
    pub fn plugin(&self) -> &PluginInfo {
        &self.plugin
    }
    /// Capabilities from the latest runtime status, or from the handshake before that.
    pub fn capabilities(&self) -> &Capabilities {
        &self.capabilities
    }
    fn remember(&mut self, value: Value) -> Result<Snapshot, RpcError> {
        let snapshot: Snapshot =
            serde_json::from_value(value).map_err(|_| procerion_i18n::tr("Invalid runtime status"))?;
        self.capabilities = snapshot.capabilities.clone();
        Ok(snapshot)
    }
    /// Scans a bus with `bus.scan` (v1.14).
    /// Not gated on the plugin's `initialize` capabilities: a runtime announces what it scans
    /// in its status (`Snapshot.capabilities`), and an adapter that forwards to it cannot know
    /// at `initialize`. A runtime that cannot scan answers `Unsupported`.
    pub fn scan(&mut self, request: &bus::ScanRequest) -> Result<bus::ScanResult, RpcError> {
        request.validate()?;
        let params = serde_json::to_value(request).map_err(|_| procerion_i18n::tr("Could not encode the scan request"))?;
        let result: bus::ScanResult = serde_json::from_value(self.call(bus::SCAN_METHOD, params)?)
            .map_err(|error| procerion_i18n::format("Invalid scan result: {}", &[&error.to_string()]))?;
        result.check(request)?;
        Ok(result)
    }
    /// Sets a device up on a bus with `bus.configure` (v1.28): its name, its address, or a
    /// signal. Like a scan, not gated on `initialize`; a runtime without it answers `Unsupported`.
    pub fn configure(&mut self, request: &bus::ConfigureRequest) -> Result<bus::ConfigureResult, RpcError> {
        request.validate()?;
        let params = serde_json::to_value(request).map_err(|_| procerion_i18n::tr("Could not encode the device setting"))?;
        let saved = std::mem::replace(&mut self.timeout, Duration::from_secs(30));
        let result = self.call(bus::CONFIGURE_METHOD, params);
        self.timeout = saved;
        let result: bus::ConfigureResult = serde_json::from_value(result?)
            .map_err(|error| procerion_i18n::format("Invalid answer to the device setting: {}", &[&error.to_string()]))?;
        if result.protocol != request.protocol {
            return Err(procerion_i18n::tr("The answer came for another protocol").into());
        }
        Ok(result)
    }
    /// Updates the connected runtime with the runtime in `dir` (`runtime.update`, v1.16). The
    /// runtime restarts; the connection ends. Returns the new version.
    pub fn update_runtime(&mut self, dir: &std::path::Path) -> Result<String, RpcError> {
        let saved = std::mem::replace(&mut self.timeout, Duration::from_secs(180));
        let result = self.call(UPDATE_METHOD, json!({"dir": dir}));
        self.timeout = saved;
        let reply = result?;
        Ok(reply["version"].as_str().unwrap_or_default().to_owned())
    }
    /// The certificates the runtime at `endpoint` presents (`runtime.certificate`, v1.15),
    /// before anything is trusted or sent.
    pub fn certificate(&mut self, endpoint: &str) -> Result<certificate::CertificateChain, RpcError> {
        let params = serde_json::to_value(certificate::CertificateRequest { endpoint: endpoint.into() })
            .map_err(|_| procerion_i18n::tr("Could not encode the request"))?;
        let chain: certificate::CertificateChain =
            serde_json::from_value(self.call(certificate::CERTIFICATE_METHOD, params)?)
                .map_err(|error| procerion_i18n::format("Invalid certificate chain: {}", &[&error.to_string()]))?;
        chain.check()?;
        Ok(chain)
    }
    /// Lists the points of the connected device with `device.points` (v1.12).
    pub fn points(&mut self) -> Result<Points, RpcError> {
        if !self.capabilities.points {
            return Err(RpcError::new(
                ErrorKind::Unsupported,
                procerion_i18n::tr("The plugin cannot list points on the device"),
            ));
        }
        let points: Points = serde_json::from_value(self.call(POINTS_METHOD, json!({}))?)
            .map_err(|error| procerion_i18n::format("Invalid point list: {}", &[&error.to_string()]))?;
        points.validate()?;
        Ok(points)
    }
    /// Reads `symbols` of `program` with `runtime.read`, in calls of at most the size the
    /// runtime allows, and checks every reply against its request.
    pub fn read(&mut self, program: &str, symbols: &[Symbol]) -> Result<Vec<IecValue>, RpcError> {
        Ok(self.read_readings(program, symbols)?.into_iter().map(|reading| reading.value).collect())
    }
    /// Like [`RpcClient::read`], with the quality a device plugin reports for each value.
    pub fn read_readings(&mut self, program: &str, symbols: &[Symbol]) -> Result<Vec<Reading>, RpcError> {
        let access = &self.capabilities.variables;
        if !access.read || access.max_symbols == 0 {
            return Err(RpcError::new(
                ErrorKind::Unsupported,
                procerion_i18n::tr("The runtime plugin does not support reading variables"),
            ));
        }
        let max = access.max_symbols.min(MAX_SYMBOLS_PER_CALL) as usize;
        validate_symbols(program, symbols, symbols.len().max(1))
            .map_err(|error| RpcError::new(ErrorKind::InvalidRequest, error))?;
        let mut values = Vec::with_capacity(symbols.len());
        for chunk in symbols.chunks(max) {
            let request = ReadRequest {
                program: program.into(),
                symbols: chunk.to_vec(),
            };
            let reply: ReadResult = serde_json::from_value(self.call(
                READ_METHOD,
                serde_json::to_value(&request).map_err(|_| procerion_i18n::tr("Invalid read request"))?,
            )?)
            .map_err(|error| procerion_i18n::format("Invalid read answer: {}", &[&error.to_string()]))?;
            check_reply(&request, &reply)?;
            values.extend(reply.values);
        }
        Ok(values)
    }
    /// Forces, releases or writes `targets` of `program` with `runtime.write`. Success
    /// means the runtime accepted every target; read them to see the values applied.
    /// After an error, any of the targets may have been applied.
    pub fn write(
        &mut self,
        program: &str,
        mode: WriteMode,
        targets: Vec<WriteTarget>,
    ) -> Result<(), RpcError> {
        let access = &self.capabilities.variables;
        if !access.write || !access.write_modes.contains(&mode) {
            return Err(RpcError::new(
                ErrorKind::Unsupported,
                procerion_i18n::format("The runtime plugin does not support runtime.write with mode {}", &[(mode.as_str())]),
            ));
        }
        let request = WriteRequest {
            program: program.into(),
            mode,
            targets,
        };
        request
            .validate()
            .map_err(|error| RpcError::new(ErrorKind::InvalidRequest, error))?;
        let reply: WriteResult = serde_json::from_value(self.call(
            WRITE_METHOD,
            serde_json::to_value(&request).map_err(|_| procerion_i18n::tr("Invalid write request"))?,
        )?)
        .map_err(|error| procerion_i18n::format("Invalid write answer: {}", &[&error.to_string()]))?;
        if reply.program != request.program {
            return Err(RpcError::new(
                ErrorKind::IdentityMismatch,
                procerion_i18n::tr("The runtime runs a different program than the symbols belong to"),
            ));
        }
        Ok(())
    }
    /// Subscribes to `symbols` of `program` with `runtime.subscribe`. The handle is kept up
    /// to date by the reader thread; read it with [`Subscription::state`]. `id` is chosen
    /// by the host and must not be in use. The interval is raised to the plugin's minimum.
    pub fn subscribe(
        &mut self,
        id: &str,
        program: &str,
        symbols: &[Symbol],
        interval_ms: u32,
    ) -> Result<Subscription, RpcError> {
        self.subscribe_with(id, program, symbols, interval_ms, false)
    }

    /// Like [`Self::subscribe`]; with `heartbeat` an update follows each time the program's
    /// scan count changes, also without changed values, when the runtime offers it (v1.34,
    /// `capabilities.life`). See [`SubscriptionState::scans_changed`].
    pub fn subscribe_with(
        &mut self,
        id: &str,
        program: &str,
        symbols: &[Symbol],
        interval_ms: u32,
        heartbeat: bool,
    ) -> Result<Subscription, RpcError> {
        let heartbeat = heartbeat && self.capabilities.life;
        let access = &self.capabilities.variables;
        if !access.subscribe || access.max_symbols == 0 {
            return Err(RpcError::new(
                ErrorKind::Unsupported,
                procerion_i18n::tr("The runtime plugin does not support subscribing to variables"),
            ));
        }
        let request = SubscribeRequest {
            subscription: id.into(),
            program: program.into(),
            symbols: symbols.to_vec(),
            interval_ms: interval_ms.max(access.min_interval_ms),
            heartbeat,
        };
        request
            .validate(access.max_symbols.min(MAX_SYMBOLS_PER_CALL) as usize)
            .map_err(|error| RpcError::new(ErrorKind::InvalidRequest, error))?;
        // Registered before the call: the first update may arrive before the reply.
        let subscription = self.subscriptions.insert(&request)?;
        let reply = self
            .call(
                SUBSCRIBE_METHOD,
                serde_json::to_value(&request).map_err(|_| procerion_i18n::tr("Invalid subscription request"))?,
            )
            .and_then(|value| {
                serde_json::from_value::<SubscribeResult>(value)
                    .map_err(|error| procerion_i18n::format("Invalid subscription answer: {}", &[&error.to_string()]).into())
            })
            .and_then(|reply| {
                if reply.subscription != request.subscription {
                    Err(procerion_i18n::tr("The subscription answer is for another subscription").into())
                } else if reply.program != request.program {
                    Err(RpcError::new(
                        ErrorKind::IdentityMismatch,
                        procerion_i18n::tr("The runtime runs a different program than the symbols belong to"),
                    ))
                } else if reply.interval_ms < request.interval_ms
                    || reply.interval_ms > MAX_INTERVAL_MS
                {
                    Err(procerion_i18n::tr("The subscription answer has an invalid interval").into())
                } else {
                    Ok(reply)
                }
            });
        match reply {
            // If the plugin already ended it, the handle says why.
            Ok(reply) => Ok(self
                .subscriptions
                .confirm(id, reply.interval_ms)
                .unwrap_or(subscription)),
            Err(error) => {
                self.subscriptions.remove(id);
                Err(error)
            }
        }
    }
    /// Ends `subscription` with `runtime.unsubscribe`. The handle keeps its last values.
    pub fn unsubscribe(&mut self, subscription: &Subscription) -> Result<(), RpcError> {
        if self.subscriptions.remove(subscription.id()).is_none() {
            return Ok(());
        }
        subscribe::finish(
            subscription,
            RpcError::new(ErrorKind::Failed, procerion_i18n::tr("The subscription has ended")),
        );
        let request = Unsubscribe {
            subscription: subscription.id().into(),
        };
        self.call(
            UNSUBSCRIBE_METHOD,
            serde_json::to_value(&request).map_err(|_| procerion_i18n::tr("Invalid unsubscribe"))?,
        )?;
        Ok(())
    }
    fn end_subscriptions(&mut self) {
        self.subscriptions.end_all(&RpcError::new(
            ErrorKind::NotConnected,
            procerion_i18n::tr("A new runtime connection ended the subscription"),
        ));
    }
    /// The project copy that went with the running program (v1.48); `progress` gets the bytes
    /// read and the size. Refused when the runtime did not announce `capabilities.project_copy`.
    pub fn project_copy(
        &mut self,
        progress: impl FnMut(u64, u64),
    ) -> Result<project_copy::ProjectCopy, RpcError> {
        if !self.capabilities.project_copy {
            return Err(RpcError::new(
                ErrorKind::Unsupported,
                procerion_i18n::tr("The runtime keeps no project copy (compare with the PLC needs runtime v0.88.0)"),
            ));
        }
        project_copy::fetch(|params| self.call(project_copy::GET_METHOD, params), progress)
    }
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        self.next_id += 1;
        let request = json!({"jsonrpc":"2.0","id":self.next_id,"method":method,"params":params});
        if self.writer.try_send(request).is_err() {
            let _ = self.child.kill();
            return Err(RpcError::new(
                ErrorKind::Lost,
                procerion_i18n::tr("The adapter connection was lost"),
            ));
        }
        let response = match self.receiver.recv_timeout(self.timeout) {
            Ok(Ok(response)) => response,
            _ => {
                let _ = self.child.kill();
                return Err(RpcError::new(ErrorKind::Lost, procerion_i18n::tr("The adapter did not answer. The connection is closed; a write may have been carried out.")));
            }
        };
        if response.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
            || response.get("id").and_then(Value::as_u64) != Some(self.next_id)
        {
            let _ = self.child.kill();
            return Err(RpcError::new(
                ErrorKind::Lost,
                procerion_i18n::tr("The adapter's answer has the wrong message ID"),
            ));
        }
        if let Some(error) = response.get("error") {
            return Err(RpcError::from_json(error));
        }
        response
            .get("result")
            .cloned()
            .ok_or(procerion_i18n::tr("The adapter's answer has no result").into())
    }
    pub fn connect(&mut self, options: ConnectOptions) -> Result<Snapshot, RpcError> {
        self.end_subscriptions();
        let value = self.call(
            "runtime.connect",
            serde_json::to_value(options).map_err(|_| procerion_i18n::tr("Invalid connection options"))?,
        )?;
        self.remember(value)
    }
    pub fn probe(&mut self, options: ConnectOptions) -> Result<Probe, RpcError> {
        serde_json::from_value(self.call(
            "runtime.probe",
            serde_json::to_value(options).map_err(|_| procerion_i18n::tr("Invalid connection options"))?,
        )?)
        .map_err(|_| procerion_i18n::tr("Invalid first-time status").into())
    }
    pub fn create_first_user(&mut self, options: ConnectOptions) -> Result<Snapshot, RpcError> {
        self.end_subscriptions();
        let value = self.call(
            "runtime.createFirstUser",
            serde_json::to_value(options).map_err(|_| procerion_i18n::tr("Invalid connection options"))?,
        )?;
        self.remember(value)
    }
    pub fn status(&mut self) -> Result<Snapshot, RpcError> {
        self.snapshot_call("runtime.status")
    }
    pub fn run_milestone(
        &mut self,
        path: &str,
        sha256: &str,
        md5: &str,
    ) -> Result<MilestoneReport, RpcError> {
        self.deploy(
            &Artifact {
                path: path.into(),
                sha256: sha256.into(),
                program: md5.into(),
            },
            |_| {},
        )?;
        let first: TestValues =
            serde_json::from_value(self.call("openplc.readTest", json!({"md5":md5}))?)
                .map_err(|_| procerion_i18n::tr("Invalid test values"))?;
        std::thread::sleep(Duration::from_millis(650));
        let second: TestValues =
            serde_json::from_value(self.call("openplc.readTest", json!({"md5":md5}))?)
                .map_err(|_| procerion_i18n::tr("Invalid test values"))?;
        if first.expected != 1234
            || second.expected != 1234
            || first.counter == second.counter
            || first.scan == second.scan
        {
            return Err(procerion_i18n::tr("The test values do not confirm the expected program run. The runtime may still be running; check the status.").into());
        }
        Ok(MilestoneReport {
            program_md5: md5.into(),
            first,
            second,
        })
    }
    /// Deploys `artifact` with `runtime.prepare`, `runtime.commit` and `runtime.operation`,
    /// reporting each new stage. A failed or lost call is reported, never retried: the
    /// runtime may have received the program, so the user must check its status.
    pub fn deploy(
        &mut self,
        artifact: &Artifact,
        progress: impl FnMut(&str),
    ) -> Result<Snapshot, RpcError> {
        self.deploy_keeping(artifact, false, progress)
    }

    /// Like [`Self::deploy`]; `keep_values` asks the runtime to carry every value over by path and
    /// type (online change, v1.47). Refused when the plugin did not announce
    /// `capabilities.keep_values`, so the values are never reset by surprise.
    pub fn deploy_keeping(
        &mut self,
        artifact: &Artifact,
        keep_values: bool,
        progress: impl FnMut(&str),
    ) -> Result<Snapshot, RpcError> {
        if keep_values && !self.capabilities.keep_values {
            return Err(RpcError::new(
                ErrorKind::Unsupported,
                procerion_i18n::tr("The runtime cannot keep the values during an upload (online change needs runtime v0.87.0)"),
            ));
        }
        if !self.capabilities.deploy {
            return Err(RpcError::new(
                ErrorKind::Unsupported,
                procerion_i18n::tr("The runtime plugin does not support uploading to this runtime"),
            ));
        }
        let snapshot = deploy::run(
            artifact,
            keep_values,
            progress,
            Duration::from_secs(1),
            |method, params| self.call(method, params),
        )?;
        self.capabilities = snapshot.capabilities.clone();
        Ok(snapshot)
    }
    /// Builds `job` with `compiler.build` and `compiler.operation`. Needs a plugin that
    /// announced `job.toolchain` in `capabilities.compile.toolchains`.
    pub fn build(&mut self, job: &BuildJob, progress: impl FnMut(&str)) -> Result<Build, RpcError> {
        if !self
            .plugin
            .capabilities
            .compile
            .toolchains
            .contains(&job.toolchain)
        {
            return Err(RpcError::new(
                ErrorKind::Unsupported,
                procerion_i18n::format("The plugin does not build for {}", &[&(job.toolchain).to_string()]),
            ));
        }
        let supported = &self.plugin.capabilities.compile.package_files;
        if let Some(file) = job.files.iter().find(|f| !supported.contains(&f.name)) {
            return Err(RpcError::new(
                ErrorKind::Unsupported,
                procerion_i18n::format("The plugin cannot put {} in the program package (update the plugin)", &[&(file.name).to_string()]),
            ));
        }
        compiler::run(job, progress, Duration::from_secs(1), |method, params| {
            self.call(method, params)
        })
    }
    pub fn start(&mut self) -> Result<Snapshot, RpcError> {
        self.snapshot_call("runtime.start")
    }
    pub fn stop(&mut self) -> Result<Snapshot, RpcError> {
        self.snapshot_call("runtime.stop")
    }
    fn snapshot_call(&mut self, method: &str) -> Result<Snapshot, RpcError> {
        let value = self.call(method, json!({}))?;
        self.remember(value)
    }
}
impl Drop for RpcClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CATALOG_UNDER_TEST: &str = CATALOG;

    /// Every text the crate translates has a row in its catalog, and the catalog is valid.
    #[test]
    fn every_translated_text_has_a_catalog_row() {
        procerion_i18n::validate(CATALOG_UNDER_TEST).unwrap();
        let mut missing = Vec::new();
        for source in [include_str!("bus.rs"), include_str!("certificate.rs"), include_str!("compiler.rs"), include_str!("deploy.rs"), include_str!("device.rs"), include_str!("electrical.rs"), include_str!("error.rs"), include_str!("lib.rs"), include_str!("sampler.rs"), include_str!("subscribe.rs"), include_str!("variables.rs"), include_str!("write.rs")] {
            missing.extend(procerion_i18n::missing_rows(CATALOG_UNDER_TEST, source));
        }
        assert!(missing.is_empty(), "texts without a catalog row: {missing:?}");
    }
    #[test]
    fn framing_handles_utf8_and_multiple_messages() {
        let mut bytes = Vec::new();
        let value = json!({"name":"æøå"});
        write_frame(&mut bytes, &value).unwrap();
        write_frame(&mut bytes, &json!({"n":2})).unwrap();
        let mut cursor = io::Cursor::new(bytes);
        assert_eq!(read_frame(&mut cursor).unwrap(), Some(value));
        assert_eq!(read_frame(&mut cursor).unwrap(), Some(json!({"n":2})));
        assert!(read_frame(&mut cursor).unwrap().is_none());
    }
    #[test]
    fn notifications_are_routed_to_subscriptions_and_responses_to_the_caller() {
        let registry = subscribe::Registry::default();
        let subscription = registry
            .insert(&SubscribeRequest {
                subscription: "w".into(),
                program: "p".into(),
                symbols: vec![Symbol {
                    path: "A".into(),
                    kind: "INT".into(),
                    address: json!(1),
                }],
                interval_ms: 100,
                heartbeat: false,
            })
            .unwrap();
        let response = json!({"jsonrpc":"2.0","id":3,"result":{}});
        assert_eq!(route(response.clone(), &registry), Some(response));
        let update = json!({"jsonrpc":"2.0","method":"runtime.update","params":
            {"subscription":"w","seq":1,"program":"p","values":[{"index":0,"type":"INT","value":-4}]}});
        assert_eq!(route(update, &registry), None);
        assert_eq!(subscription.state().values, Some(vec![IecValue::Int(-4)]));
        assert_eq!(
            route(
                json!({"jsonrpc":"2.0","method":"runtime.future"}),
                &registry
            ),
            None
        );
        // A message without id or method is passed on, and the caller rejects it.
        assert!(route(json!({"jsonrpc":"2.0"}), &registry).is_some());
    }
    #[test]
    fn malformed_or_unbounded_frames_are_rejected() {
        for input in [
            b"Content-Length: 99999999\r\n\r\n".as_slice(),
            b"Content-Length: 2\r\nContent-Length: 2\r\n\r\n{}",
            b"Content-Length: 9\r\n\r\n{}",
        ] {
            assert!(read_frame(&mut io::Cursor::new(input)).is_err());
        }
    }
}
