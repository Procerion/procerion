use eframe::egui;
use plc_catalog::RuntimePackage;
use plc_runtime_client::{
    ConnectOptions, ErrorKind, IecValue, MilestoneReport, Probe, RpcClient, RpcError, RunState,
    Snapshot, Subscription, Symbol, WriteMode, WriteTarget,
};
use std::{io::Read, path::PathBuf, sync::mpsc, time::Duration};

/// How long the worker waits before asking for status, to act like a remote controller.
#[cfg(test)]
pub(crate) static STATUS_DELAY_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

enum Action {
    Build(
        String,
        crate::task::Settings,
        Option<crate::runtime_io::Config>,
        /// The compiler plugin executable and the toolchain it builds with.
        PathBuf,
        String,
        /// The connected runtime's platform, if it announced one.
        Option<String>,
        /// Extra files for the program package (name, content), such as the KNX bus setup.
        Vec<(String, String)>,
    ),
    /// The build, and whether the runtime keeps every value (online change).
    Deploy(crate::build::Artifact, bool),
    Watch(crate::build::Artifact),
    /// The project copy that went with the running program (compare with the PLC).
    ProjectCopy,
    RunMilestone(String, String, String),
    Probe(PathBuf, ConnectOptions),
    Setup(PathBuf, ConnectOptions),
    Connect(PathBuf, ConnectOptions),
    /// Connects again with what the last connection used, after the runtime restarted for
    /// an update. The worker keeps those options in memory only; a disconnect forgets them.
    Reconnect,
    Status,
    Start,
    Stop,
    Disconnect,
    Write(String, WriteMode, Vec<WriteTarget>),
    /// Replaces the worker's Watch subscription with one for these variables and interval.
    Subscribe(crate::build::Artifact, u32),
    /// Ends the worker's Watch subscription, if any.
    Unsubscribe,
    /// Lists the connected device's own points (plugin API v1.12, device role).
    Points,
    /// Scans a bus through the runtime (plugin API v1.14).
    Scan(plc_runtime_client::bus::ScanRequest),
    Configure(plc_runtime_client::bus::ConfigureRequest),
    /// Fetches the certificates the runtime at an endpoint presents (plugin API v1.15).
    Certificate(PathBuf, String),
    /// Updates the connected runtime from a folder of the runtime package (plugin API v1.16).
    UpdateRuntime(PathBuf),
    /// Shows (true: renews) the access token of the HMI gateway on the PLC (runtime v0.17.0).
    HmiToken(bool),
    /// A scope request (`runtime.scope.*`, plugin API v1.18).
    Scope(&'static str, serde_json::Value),
    /// Reads a recipe's variables once (Studio 0.999.194).
    RecipeRead(crate::build::Artifact),
    /// Reads the profiler's figures (Studio 0.999.335), in the background as Watch does.
    ProfileRead(crate::build::Artifact),
}
/// A Watch value with the device's quality when it is not good (plugin API v1.12).
fn reading_text(reading: &plc_runtime_client::Reading) -> String {
    match reading.quality {
        Some(quality) if quality != plc_runtime_client::Quality::Good => format!(
            "{} ⚠ {}",
            reading.value.display(),
            reading
                .quality_text
                .as_deref()
                .map(crate::i18n::tr)
                .unwrap_or(crate::i18n::tr(quality.as_str()))
        ),
        _ => reading.value.display(),
    }
}
impl Action {
    /// Watch traffic that runs in the background without blocking user actions.
    fn is_watch(&self) -> bool {
        matches!(self, Self::Watch(_) | Self::Subscribe(..) | Self::Unsubscribe | Self::Scope(..) | Self::ProfileRead(_))
    }
}
enum Response {
    BuildProgress(String),
    DeployProgress(String),
    Built(Result<crate::build::Artifact, String>),
    Watch(String, std::collections::BTreeMap<String, String>),
    Milestone(Snapshot, MilestoneReport),
    Snapshot(Option<Snapshot>),
    Probe(Probe),
    Written(Result<(), RpcError>),
    Subscribed(WatchSubscription),
    Unsubscribed,
    Points(plc_runtime_client::Points),
    Scanned(Result<plc_runtime_client::bus::ScanResult, String>),
    Configured(Result<plc_runtime_client::bus::ConfigureResult, String>),
    Certificate(Result<plc_runtime_client::certificate::CertificateChain, String>),
    Updated(Result<String, String>),
    HmiToken(Result<String, String>),
    Scope(&'static str, Result<serde_json::Value, String>),
    RecipeRead(Result<std::collections::BTreeMap<String, String>, String>),
    ProfileRead(Result<std::collections::BTreeMap<String, String>, String>),
    ProjectCopy(Result<plc_runtime_client::project_copy::ProjectCopy, String>),
}
/// Connecting again after a runtime update restarted the runtime.
#[derive(Clone, Copy, Debug)]
struct Reconnect {
    until: std::time::Instant,
    next: std::time::Instant,
    asking: bool,
}
/// How long Studio tries to reach an updated runtime again, and how often.
const RECONNECT_FOR: Duration = Duration::from_secs(120);
const RECONNECT_EVERY: Duration = Duration::from_secs(3);
/// A recipe on its way to or from the PLC.
enum RecipeJob {
    Write {
        program: String,
        name: String,
        /// Values written in earlier parts.
        sent: usize,
        current: Vec<(Symbol, IecValue)>,
        rest: std::collections::VecDeque<Vec<(Symbol, IecValue)>>,
    },
    Read,
}

/// How a recipe write or read went.
#[derive(Debug, PartialEq)]
pub enum RecipeOutcome {
    Written(Result<String, String>),
    /// Path → value as text.
    Read(Result<std::collections::BTreeMap<String, String>, String>),
}

/// Watch values pushed by `runtime.subscribe`, for the selected variables of one build.
struct WatchSubscription {
    handle: Subscription,
    artifact: crate::build::Artifact,
    /// Interval Watch asked for; the plugin may sample less often.
    interval_ms: u32,
    /// Sequence number already shown.
    seq: u64,
}
impl WatchSubscription {
    fn serves(&self, artifact: &crate::build::Artifact, interval_ms: u32) -> bool {
        self.interval_ms == interval_ms
            && self.artifact.md5 == artifact.md5
            && self.artifact.variables.len() == artifact.variables.len()
            && self
                .artifact
                .variables
                .iter()
                .zip(&artifact.variables)
                .all(|(a, b)| a.path == b.path)
    }
}
/// The variables of one open program, those that must be read first and the rest.
struct OnlineReads {
    at: std::time::Instant,
    program: String,
    first: Vec<String>,
    members: Vec<String>,
}
/// How long something that is no longer shown is still read.
const STILL_SHOWN: Duration = Duration::from_secs(2);

pub struct RuntimePanel {
    pub runtime_io: Option<crate::runtime_io::Config>,
    /// KNX via the signal bus (Procerion runtime); its bus files go into the program package.
    pub knx: Option<crate::knx_setup::Config>,
    /// Runs the HMI gateway on the PLC (Procerion runtime v0.17.0); saved with the project.
    pub plc_hmi: Option<crate::plc_hmi::Settings>,
    /// Runs the OPC UA server on the PLC (runtime v0.73.0); saved with the project.
    pub plc_opcua: Option<crate::plc_opcua::Settings>,
    /// The PLC services set up in Studio (Studio 0.999.126); `None`: the PLC's runtime.json.
    pub plc_services: Option<crate::plc_services::Settings>,
    /// What the HMI gateway on the PLC may reach (Studio 0.999.193); none: everything.
    pub symbols: Option<crate::symbol_config::Settings>,
    /// The recipe definitions kept with the PLC (Studio 0.999.194).
    pub recipes: Vec<crate::recipes::Definition>,
    /// The alarm configuration, evaluated in the PLC program (Studio 0.999.195).
    pub alarms: Option<crate::alarm_config::Settings>,
    /// The web sources the PLC fetches into its variables (Studio 0.999.249, runtime v0.65.0).
    pub data_sources: Option<crate::data_sources::Settings>,
    /// The setups of extensions that run on the PLC (Studio 0.999.294).
    pub extensions: Vec<crate::extension_setup::Use>,
    /// The services the last build got from the extensions' tools, by extension id, so the
    /// symbol configuration knows what they use before a tool window has been open
    /// (Studio 0.999.318).
    pub built_services: std::cell::RefCell<std::collections::BTreeMap<String, plc_runtime_client::extensions::ServiceUse>>,
    /// What the PLC last said about its data sources and secrets.
    pub data_answers: crate::data_sources::Answers,
    /// The PLC's alarm history as last read (Studio 0.999.198, runtime v0.43.0).
    pub alarm_history: crate::alarm_history::HistoryView,
    /// The project's HMIs for it, kept up to date by Studio from the visualizations.
    pub plc_hmi_hmis: Result<Vec<plc_studio::visu_project::Hmi>, String>,
    /// The panels' access token while it is shown, or why it could not be read.
    plc_hmi_token: Option<Result<String, String>>,
    /// "Reset RETAIN…" waits for the user's yes (runtime v0.59.0).
    retain_reset_asked: bool,
    /// The log of a helper process, open in its own window (Studio 0.999.319).
    pub service_log: crate::service_log::LogView,
    /// Users and roles on the connected runtime (runtime v0.70.0).
    users: crate::runtime_users::UsersView,
    /// The runtime's certificate store (runtime v0.71.0).
    certificates: crate::runtime_certificates::CertificatesView,
    /// Asking before a new access token replaces the one the panels use.
    plc_hmi_renew: bool,
    /// The couplers with their own address areas (io.json, runtime v0.6.0), kept up to date by
    /// Studio from the device view; an error stops the build.
    pub remote_io_package: Option<Result<String, String>>,
    /// The same couplers as `fieldbus.json` (runtime v0.10.0), sent instead of `io.json` to a
    /// runtime that announces `capabilities.fieldbus`, and always when `fieldbus_required`
    /// (a coupler `io.json` cannot name).
    pub fieldbus_package: Option<Result<String, String>>,
    pub fieldbus_required: bool,
    /// The last `bus.scan` answer, until the device view takes it.
    scanned: Option<Result<plc_runtime_client::bus::ScanResult, String>>,
    /// The last `bus.configure` answer, until the bus devices window takes it.
    configured: Option<Result<plc_runtime_client::bus::ConfigureResult, String>>,
    /// The certificates the runtime presented, shown to be trusted or not.
    presented: Option<Result<plc_runtime_client::certificate::CertificateChain, String>>,
    /// The user is asked to confirm a runtime update.
    update_confirm: bool,
    /// The platform of the controller in the device tree (for example `linux-arm` for a
    /// PFC200), used for builds when no runtime is connected. Kept up to date by Studio.
    pub device_target: Option<String>,
    /// Where this device's last build is remembered (project file and device), if saved.
    build_memory: Option<String>,
    pub runtime_io_history: crate::runtime_io::History,
    pub task: crate::task::Settings,
    /// The selected call, numbered over every task's calls (`Settings::entries`).
    pub task_call: usize,
    /// The task shown in Task configuration.
    pub task_selected: usize,
    /// Main has a program of its own, so a task can call it.
    pub main_written: bool,
    task_reveal: bool,
    artifact: Option<crate::build::Artifact>,
    build_log: String,
    build_input: String,
    build_filter: String,
    watch_enabled: bool,
    watch_interval_ms: u64,
    watch_format: crate::watch_format::Format,
    watch_filter: String,
    watch_trend: crate::watch_trend::Trend,
    /// The scope (Studio 0.999.134): recordings the runtime takes every cycle.
    pub scope: crate::scope::Scope,
    /// Watch asked for the scope document (its button or «Add to scope»).
    pub scope_requested: bool,
    /// Connecting needs something on the connection page: Studio opens it (0.999.389).
    pub connection_requested: bool,
    /// The field of the connection page that gets the focus when it is shown.
    connection_focus: Option<ConnectionField>,
    /// The password of the connection being made, in memory until the answer is here: given
    /// back to the field when something else than the login was wrong.
    trying: String,
    /// The latest failure, shown in red on the connection page while it is the message.
    failure: String,
    /// An extension's command on a variable in Watch («Show in Home Assistant»).
    pub offer_request: Option<crate::extension_setup::Chosen>,
    watch_previous: std::collections::BTreeMap<String, String>,
    watch_values: std::collections::BTreeMap<String, String>,
    watch_selection: crate::watch_selection::Selection,
    watch_updated: Option<std::time::Instant>,
    /// When a helper process that was not running was last asked about again.
    service_asked: Option<std::time::Instant>,
    /// When the task page last asked for the tasks' figures.
    tasks_asked: Option<std::time::Instant>,
    /// Status checks made while a helper service stays down; each waits twice as long.
    service_checks: u32,
    /// The next status answer is a background check: it keeps the message line.
    quiet_status: bool,
    /// A background status check is on its way: like a Watch read it does not lock the controls.
    status_inflight: bool,
    watch_program: String,
    online_visible: bool,
    pub(crate) online_instance: String,
    profile_name: String,
    remember_password: bool,
    package: Option<RuntimePackage>,
    endpoint: String,
    username: String,
    password: String,
    /// A CA file path that could not be embedded (older project, missing file).
    ca_path: String,
    /// The embedded CA certificate, saved in the project.
    ca_pem: String,
    loopback_http: bool,
    sender: mpsc::SyncSender<Action>,
    receiver: mpsc::Receiver<Result<Response, RpcError>>,
    probe: Option<Probe>,
    password_confirm: String,
    auto_probe: bool,
    milestone: Option<MilestoneReport>,
    pub snapshot: Option<Snapshot>,
    busy: bool,
    watch_inflight: bool,
    watch_subscription: Option<WatchSubscription>,
    /// The worker still holds a subscription Watch no longer shows.
    watch_unsubscribe: bool,
    /// The build the visualization preview last started Watch for.
    visu_live_build: Option<String>,
    /// When the preview last turned Watch back on after it stopped.
    visu_live_retry: Option<std::time::Instant>,
    /// The variables the live preview reads beside the Watch selection, and when it last
    /// asked; they are dropped when the preview stops asking.
    visu_paths: std::collections::BTreeSet<String>,
    visu_paths_at: Option<std::time::Instant>,
    /// What the open programs show online, by instance: read while they are open, beside the
    /// Watch list (0.999.369).
    online_reads: std::collections::BTreeMap<String, OnlineReads>,
    /// The last values of the Watch list's variables, for the small curve on each row.
    watch_history: std::collections::BTreeMap<String, std::collections::VecDeque<f64>>,
    /// The window to choose many variables at once.
    watch_browser: crate::variable_picker::Browser,
    /// The graph beside the list is shown (for a runtime without the scope).
    watch_graph: bool,
    /// The user asked for the open program's variables; Studio knows which program that is.
    pub watch_open_program: bool,
    /// A command from the Visu preview waiting for the runtime's answer.
    visu_write: Option<(String, Symbol, IecValue, bool)>,
    visu_write_result: Option<Result<String, String>>,
    /// Watch was reading when the preview wrote, and reads again after the answer.
    visu_resume_watch: bool,
    /// A recipe being written in parts of at most 64 values, or read (Studio 0.999.194), and
    /// how it went.
    recipe_job: Option<RecipeJob>,
    recipe_result: Option<RecipeOutcome>,
    /// Builds measure the time of each POU (Studio 0.999.335, runtime v0.90.0); saved with the
    /// project.
    pub profile: bool,
    /// The debugger (Studio 0.999.336, runtime v0.91.0): the setting is saved with the project.
    pub debug: crate::debugger::Session,
    /// The profiler's latest figures, once (path → value).
    profile_result: Option<Result<std::collections::BTreeMap<String, String>, String>>,
    /// The recipes as the PLC has them (`runtime.recipes.list`, runtime v0.60.0), once.
    recipe_list: Option<Result<plc_runtime_client::recipes::RecipeList, String>>,
    /// Sampling intervals the plugin missed in the current subscription.
    watch_skipped: u64,
    /// After a subscription ended, Watch subscribes again at this time.
    watch_resubscribe: Option<std::time::Instant>,
    pending_action: Option<Action>,
    /// After a runtime update: until when Studio tries to connect again, when next, and
    /// whether a try is on its way (Studio 0.999.323).
    reconnect: Option<Reconnect>,
    /// «Bygg og last opp»: the build that comes back goes to the PLC (Studio 0.999.323).
    deploy_after_build: bool,
    /// The build that runs on the PLC as far as Studio knows (program id, variables), for the
    /// online change preview; and the one on its way there.
    running_build: Option<(String, Vec<plc_studio::watch_data::Variable>)>,
    deploying: Option<(String, Vec<plc_studio::watch_data::Variable>)>,
    /// An upload to a running program waiting for the user's answer.
    online_change: Option<crate::online_change::Pending>,
    /// The project text that goes into the next build's package (compare with the PLC), set by
    /// Studio; and a build the panel's own button asked for, which Studio gives the text.
    project_copy: Option<String>,
    build_request: Option<String>,
    project_copy_asked: bool,
    project_copy_result: Option<Result<plc_runtime_client::project_copy::ProjectCopy, String>>,
    forces: crate::watch_force::Forces,
    message: String,
    /// The runtime on this PC while simulating (Studio 0.999.124).
    pub simulation: Option<crate::simulation::Simulation>,
    /// How the last build ended, for the simulation to go on.
    last_build_ok: Option<bool>,
    /// How a build ended, for Studio to show its errors once.
    build_finished: Option<bool>,
    /// The errors the last build's log names, with their place.
    build_findings: Vec<crate::semantic::Finding>,
    /// What Studio says in the status bar: a simulation that ended before the program ran.
    notice: Option<String>,
    /// The simulation has just begun to run the program.
    simulation_began: bool,
    /// Show the values beside the variables as soon as they can be read.
    online_wanted: bool,
}
/// A field of the connection page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ConnectionField {
    Address,
    User,
    Password,
}

/// The address as the adapter takes it, when only the PLC's address or name is written: the
/// scheme, and the port when none is given, of the runtime's `usual` address. An address with
/// its own scheme is kept, but `tls://` without a port gets the usual one.
fn full_address(written: &str, usual: &str) -> String {
    let written = written.trim().trim_end_matches('/');
    let Some((scheme, rest)) = usual.split_once("://") else {
        return written.to_owned();
    };
    let host = match written.split_once("://") {
        None => written,
        Some((own, host)) if own == scheme && scheme == "tls" => host,
        Some(_) => return written.to_owned(),
    };
    let bracketed = host.starts_with('[');
    let has_port = if bracketed { host.contains("]:") } else { host.contains(':') };
    // An IPv6 address without brackets, or nothing at all, is left for the adapter to judge.
    if host.is_empty() || host.contains(char::is_whitespace) || (!bracketed && host.matches(':').count() > 1) {
        return written.to_owned();
    }
    match rest.rsplit_once(':') {
        Some((_, port)) if !has_port => format!("{scheme}://{host}:{port}"),
        _ => format!("{scheme}://{host}"),
    }
}

impl Default for RuntimePanel {
    fn default() -> Self {
        let (sender, commands) = mpsc::sync_channel(4);
        let (responses, receiver) = mpsc::sync_channel(4);
        std::thread::spawn(move || {
            let mut client: Option<RpcClient> = None;
            // The worker owns the subscription so it can end it on the same client.
            let mut watch: Option<Subscription> = None;
            let mut watch_count = 0u64;
            // What the last connection used, for `Reconnect` (never written anywhere).
            let mut last_connect: Option<(PathBuf, ConnectOptions)> = None;
            while let Ok(action) = commands.recv() {
                let result = match action {
                    Action::Build(source, task, io, compiler, toolchain, target, package) => Ok(Response::Built(crate::build::compile_with_toolchain(source, task, io, &compiler, &toolchain, target, package, |stage| {
                        let _ = responses.try_send(Ok(Response::BuildProgress(stage.into())));
                    }))),
                    Action::Certificate(path, endpoint) => Ok(Response::Certificate(
                        RpcClient::spawn(&path)
                            .and_then(|mut rpc| rpc.certificate(&endpoint))
                            .map_err(|error| error.message),
                    )),
                    Action::Probe(path, options) => RpcClient::spawn(&path)
                        .and_then(|mut rpc| rpc.probe(options))
                        .map(Response::Probe),
                    Action::Setup(path, options) => {
                        client = None;
                        watch = None;
                        RpcClient::spawn(&path).and_then(|mut rpc| {
                            let snapshot = rpc.create_first_user(options)?;
                            client = Some(rpc);
                            Ok(Response::Snapshot(Some(snapshot)))
                        })
                    }
                    Action::Connect(path, options) => {
                        client = None;
                        watch = None;
                        last_connect = Some((path.clone(), options.clone()));
                        RpcClient::spawn(&path).and_then(|mut rpc| {
                            let snapshot = rpc.connect(options)?;
                            client = Some(rpc);
                            Ok(Response::Snapshot(Some(snapshot)))
                        })
                    }
                    Action::Reconnect => match last_connect.clone() {
                        Some((path, options)) => {
                            client = None;
                            watch = None;
                            RpcClient::spawn(&path).and_then(|mut rpc| {
                                let snapshot = rpc.connect(options)?;
                                client = Some(rpc);
                                Ok(Response::Snapshot(Some(snapshot)))
                            })
                        }
                        None => Err(RpcError::new(ErrorKind::NotConnected, crate::i18n::tr("Ingen runtime er tilkoblet"))),
                    },
                    Action::Disconnect => {
                        client = None;
                        watch = None;
                        last_connect = None;
                        Ok(Response::Snapshot(None))
                    }
                    other => client
                        .as_mut()
                        .ok_or_else(|| RpcError::new(ErrorKind::NotConnected, crate::i18n::tr("Ingen runtime er tilkoblet")))
                        .and_then(|rpc| {
                            match other {
                                Action::Deploy(artifact, keep) => crate::plc_extensions::prepare(
                                    rpc,
                                    &artifact.services,
                                    &artifact.target.clone().unwrap_or_else(crate::plc_extensions::this_platform),
                                    |stage| {
                                        let _ = responses.try_send(Ok(Response::DeployProgress(stage.into())));
                                    },
                                ).and_then(|()| rpc.deploy_keeping(
                                    &plc_runtime_client::Artifact {
                                        path: artifact.zip.clone(),
                                        sha256: artifact.sha256.clone(),
                                        program: artifact.md5.clone(),
                                    },
                                    keep,
                                    |stage| {
                                        let _ = responses.try_send(Ok(Response::DeployProgress(stage.into())));
                                    },
                                )),
                                Action::ProjectCopy => {
                                    return Ok(Response::ProjectCopy(rpc.project_copy(|_, _| {}).map_err(|error| error.message)));
                                }
                                Action::RecipeRead(artifact) => {
                                    let symbols = plc_studio::watch_data::symbols(&artifact.variables);
                                    let values = rpc.read_readings(&artifact.md5, &symbols).map(|values| artifact.variables.iter().zip(values).map(|(variable, reading)| (variable.path.clone(), reading.value.display())).collect()).map_err(|error| error.message);
                                    return Ok(Response::RecipeRead(values));
                                }
                                Action::ProfileRead(artifact) => {
                                    // In parts: the runtime reads at most 512 symbols a call.
                                    let mut values = std::collections::BTreeMap::new();
                                    for part in artifact.variables.chunks(500) {
                                        let symbols = plc_studio::watch_data::symbols(part);
                                        match rpc.read_readings(&artifact.md5, &symbols) {
                                            Ok(readings) => values.extend(part.iter().zip(readings).map(|(variable, reading)| (variable.path.clone(), reading.value.display()))),
                                            Err(error) => return Ok(Response::ProfileRead(Err(error.message))),
                                        }
                                    }
                                    return Ok(Response::ProfileRead(Ok(values)));
                                }
                                Action::Watch(artifact) => {
                                    let symbols = plc_studio::watch_data::symbols(&artifact.variables);
                                    return rpc.read_readings(&artifact.md5, &symbols).map(|values| Response::Watch(artifact.md5.clone(),artifact.variables.iter().zip(values).map(|(variable,reading)| (variable.path.clone(),reading_text(&reading))).collect()));
                                }
                                Action::Points => return rpc.points().map(Response::Points),
                                Action::UpdateRuntime(dir) => {
                                    return Ok(Response::Updated(rpc.update_runtime(&dir).map_err(|error| error.message)));
                                }
                                Action::Scan(request) => {
                                    return Ok(Response::Scanned(rpc.scan(&request).map_err(|error| error.to_string())));
                                }
                                Action::Configure(request) => {
                                    return Ok(Response::Configured(rpc.configure(&request).map_err(|error| error.to_string())));
                                }
                                Action::HmiToken(renew) => {
                                    let reply = rpc.call(crate::plc_hmi::TOKEN_METHOD, serde_json::json!({"renew": renew}));
                                    return Ok(Response::HmiToken(
                                        reply
                                            .map(|value| value["token"].as_str().unwrap_or_default().to_owned())
                                            .map_err(|error| error.to_string()),
                                    ));
                                }
                                Action::Scope(method, params) => {
                                    return Ok(Response::Scope(method, rpc.call(method, params).map_err(|error| error.message)));
                                }
                                Action::Write(program, mode, targets) => {
                                    return Ok(Response::Written(rpc.write(&program, mode, targets)));
                                }
                                Action::Subscribe(artifact, interval_ms) => {
                                    if let Some(previous) = watch.take() {
                                        let _ = rpc.unsubscribe(&previous);
                                    }
                                    watch_count += 1;
                                    let symbols = plc_studio::watch_data::symbols(&artifact.variables);
                                    return rpc
                                        .subscribe(&format!("watch-{watch_count}"), &artifact.md5, &symbols, interval_ms)
                                        .map(|handle| {
                                            watch = Some(handle.clone());
                                            Response::Subscribed(WatchSubscription { handle, artifact, interval_ms, seq: 0 })
                                        });
                                }
                                Action::Unsubscribe => {
                                    if let Some(previous) = watch.take() {
                                        rpc.unsubscribe(&previous)?;
                                    }
                                    return Ok(Response::Unsubscribed);
                                }
                                Action::Status => {
                                    // A remote controller answers slowly; the workflow test sets this.
                                    #[cfg(test)]
                                    std::thread::sleep(Duration::from_millis(STATUS_DELAY_MS.load(std::sync::atomic::Ordering::Relaxed)));
                                    rpc.status()
                                }
                                Action::Start => rpc.start(),
                                Action::Stop => rpc.stop(),
                                Action::RunMilestone(path, sha256, md5) => {
                                    return rpc.run_milestone(&path, &sha256, &md5).and_then(
                                        |report| {
                                            rpc.status().map(|snapshot| {
                                                Response::Milestone(snapshot, report)
                                            })
                                        },
                                    )
                                }
                                _ => unreachable!(),
                            }
                            .map(|snapshot| Response::Snapshot(Some(snapshot)))
                        }),
                };
                let lost = match &result {
                    Err(error) | Ok(Response::Written(Err(error))) => error.ends_session(),
                    _ => false,
                };
                if lost {
                    client = None;
                    watch = None;
                }
                if responses.send(result).is_err() {
                    break;
                }
            }
        });
        let args: Vec<_> = std::env::args().collect();
        let endpoint = args
            .windows(2)
            .find(|a| a[0] == "--runtime-endpoint")
            .map(|a| a[1].clone())
            .unwrap_or("https://localhost:8443".into());
        Self {
            runtime_io: None,
            knx: None,
            plc_hmi: None,
            plc_opcua: None,
            plc_services: None,
            symbols: None,
            recipes: Vec::new(),
            alarms: None,
            data_sources: None,
            extensions: Vec::new(),
            built_services: Default::default(),
            data_answers: Default::default(),
            alarm_history: Default::default(),
            plc_hmi_hmis: Ok(Vec::new()),
            plc_hmi_token: None,
            retain_reset_asked: false,
            service_log: Default::default(),
            users: Default::default(),
            certificates: Default::default(),
            plc_hmi_renew: false,
            remote_io_package: None,
            fieldbus_package: None,
            fieldbus_required: false,
            scanned: None,
            configured: None,
            presented: None,
            update_confirm: false,
            device_target: None,
            build_memory: None,
            runtime_io_history: Default::default(),
            task: crate::task::Settings::default(),
            task_call: 0,
            task_selected: 0,
            main_written: false,
            task_reveal: false,
            artifact: None,
            build_log: crate::i18n::tr("Ingen editorbygg er kjørt.").into(),
            build_input: String::new(),
            build_filter: String::new(),
            watch_enabled: false,
            watch_interval_ms: 100,
            watch_format: crate::watch_format::Format::default(),
            watch_filter: String::new(),
            watch_trend: crate::watch_trend::Trend::default(),
            scope: crate::scope::Scope::default(),
            scope_requested: false,
            connection_requested: false,
            connection_focus: None,
            trying: String::new(),
            failure: String::new(),
            offer_request: None,
            watch_previous: std::collections::BTreeMap::new(),
            watch_values: std::collections::BTreeMap::new(),
            watch_selection: crate::watch_selection::Selection::default(),
            watch_updated: None,
            service_asked: None,
            tasks_asked: None,
            service_checks: 0,
            quiet_status: false,
            status_inflight: false,
            watch_program: String::new(),
            online_visible: false,
            online_instance: String::new(),
            profile_name: "Min PLS".into(),
            remember_password: false,
            package: None,
            endpoint,
            username: args
                .windows(2)
                .find(|a| a[0] == "--runtime-user")
                .map(|a| a[1].clone())
                .unwrap_or_default(),
            password: String::new(),
            ca_path: args
                .windows(2)
                .find(|a| a[0] == "--runtime-ca")
                .map(|a| a[1].clone())
                .unwrap_or_default(),
            ca_pem: String::new(),
            probe: None,
            password_confirm: String::new(),
            auto_probe: args.iter().any(|a| a == "--runtime-probe"),
            milestone: None,
            loopback_http: args.iter().any(|a| a == "--allow-loopback-http"),
            sender,
            receiver,
            snapshot: None,
            busy: false,
            watch_inflight: false,
            watch_subscription: None,
            watch_unsubscribe: false,
            visu_live_build: None,
            visu_live_retry: None,
            visu_paths: Default::default(),
            visu_paths_at: None,
            online_reads: Default::default(),
            watch_history: Default::default(),
            watch_browser: Default::default(),
            watch_graph: false,
            watch_open_program: false,
            visu_write: None,
            visu_write_result: None,
            visu_resume_watch: false,
            recipe_job: None,
            recipe_result: None,
            profile: false,
            debug: Default::default(),
            profile_result: None,
            recipe_list: None,
            watch_skipped: 0,
            watch_resubscribe: None,
            pending_action: None,
            reconnect: None,
            deploy_after_build: false,
            running_build: None,
            deploying: None,
            online_change: None,
            project_copy: None,
            build_request: None,
            project_copy_asked: false,
            project_copy_result: None,
            simulation: None,
            last_build_ok: None,
            build_finished: None,
            build_findings: Vec::new(),
            notice: None,
            simulation_began: false,
            online_wanted: false,
            forces: Default::default(),
            message: String::new(),
        }
    }
}
/// The device shown at the top of the Runtime connection page.
pub struct DeviceHeader {
    /// "name · model".
    pub title: String,
    /// The editor languages and IEC objects the profile declares.
    pub details: String,
    pub development: bool,
}

/// The width of the fields on the Runtime connection page.
const FIELD: f32 = 342.;

/// A titled card on the Runtime connection page.
pub(crate) fn card<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    procerion_ui::card(ui, crate::i18n::tr(title), add)
}

/// Below this width the Watch panel shows its three parts as tabs.
const WATCH_COLUMNS_WIDTH: f32 = 820.;
/// How many readings the small curve on a Watch row shows.
const HISTORY: usize = 120;
/// The widths from which the Watch table shows the type and the curve.
const WATCH_TYPE_WIDTH: f32 = 380.;
const WATCH_CURVE_WIDTH: f32 = 560.;

impl RuntimePanel {
    pub fn reveal_task_call(&mut self, index: usize) {
        self.task_call = index;
        if let Some((task, _)) = self.task.locate(index) {
            self.task_selected = task;
        }
        self.task_reveal = true;
    }
    /// Shows task `index` in Task configuration, with its first call selected.
    pub fn select_task(&mut self, index: usize) {
        self.task_selected = index.min(self.task.task_count() - 1);
        self.task_call = self.task.call_offset(self.task_selected);
    }
    /// The tasks as tabs, with adding and removing a task, and the selected task's live figures.
    fn task_strip(&mut self, ui: &mut egui::Ui, editable: bool) {
        ui.horizontal_wrapped(|ui| {
            let bus = self.task.bus_task_index().filter(|_| self.task.task_count() > 1);
            for (index, task) in self.task.tasks().iter().enumerate() {
                let mut text = format!("{} · {} · P{}", task.name, task_timing_text(task), task.priority);
                if bus == Some(index) {
                    text.push_str(" · I/O");
                }
                if ui.selectable_label(self.task_selected == index, text).clicked() {
                    self.select_task(index);
                }
            }
            ui.separator();
            let add = ui
                .add_enabled(editable && self.task.task_count() < crate::task::MAX_TASKS, egui::Button::new(crate::i18n::tr("+ Task")))
                .on_hover_text(crate::i18n::tr("Adds a cyclic task with its own interval and priority."));
            if add.clicked() {
                if let Some(index) = self.task.add_task() {
                    self.select_task(index);
                }
            }
            let calls = self.task.calls_of(self.task_selected).len();
            let remove = crate::icons::tool(
                ui,
                editable && self.task_selected > 0 && calls == 0,
                "delete",
                "Removes the selected task. The first task stays; remove a task's calls first.",
            );
            if remove.clicked() && self.task.remove_task(self.task_selected) {
                self.select_task(self.task_selected - 1);
            }
        });
        let name = self.task.task(self.task_selected).map(|task| task.name).unwrap_or_default();
        let live = self.live_task(&name);
        ui.add_space(4.);
        ui.horizontal_wrapped(|ui| {
            let threading = crate::i18n::tr("From runtime v0.18 each task runs on its own thread, and a task with a more urgent priority (0 first) interrupts a less urgent one. Older runtimes run the tasks one after another on a base cycle (the shortest interval).");
            match live.as_ref() {
                Some(live) => {
                    ui.label(egui::RichText::new("●").color(crate::theme::success()));
                    ui.label(egui::RichText::new(live_task_text(live)).small()).on_hover_text(threading);
                }
                None => {
                    ui.label(egui::RichText::new("●").color(crate::theme::muted()));
                    ui.label(
                        egui::RichText::new(crate::i18n::tr("Online figures appear while the program runs."))
                            .small()
                            .color(crate::theme::muted()),
                    )
                    .on_hover_text(threading);
                }
            }
        });
        // With a thread per task each task keeps its own interval exactly.
        let threaded = self.snapshot.as_ref().is_some_and(|s| s.tasks.iter().any(|task| task.thread));
        if !threaded {
            for note in self.task.timing_notes() {
                ui.colored_label(crate::theme::warning(), note);
            }
        }
    }
    /// The figures of the task `name` from the running runtime (plugin API v1.17).
    pub fn live_task(&self, name: &str) -> Option<plc_runtime_client::TaskStatus> {
        self.snapshot
            .as_ref()
            .filter(|snapshot| snapshot.state == RunState::Running)?
            .tasks
            .iter()
            .find(|task| task.name.eq_ignore_ascii_case(name))
            .cloned()
    }
    pub fn task_ui(&mut self, ui: &mut egui::Ui) -> crate::task::ViewAction {
        if self.snapshot.as_ref().is_some_and(|s| s.state == RunState::Running && !s.tasks.is_empty()) {
            // The figures change while the page is open: asked for every 2 s, quietly.
            let every = std::time::Duration::from_secs(2);
            ui.ctx().request_repaint_after(every);
            if self.tasks_asked.is_none_or(|at| at.elapsed() >= every) && self.refresh_status_quietly() {
                self.tasks_asked = Some(std::time::Instant::now());
            }
        }
        ui.set_max_width(ui.available_width().min(1000.));
        let supported = self.buildable();
        let editable = supported && !self.busy();
        card(ui, "Tasks", |ui| self.task_strip(ui, editable));
        let selected = self.task_selected.min(self.task.task_count() - 1);
        self.task_selected = selected;
        let Some(mut task) = self.task.task(selected) else {
            return crate::task::ViewAction::None;
        };
        let original_task = task.clone();
        let offset = self.task.call_offset(selected);
        // The page works on the selected task's own call numbers.
        self.task_call = self.task_call.saturating_sub(offset);
        ui.add_space(8.);
        card(ui, "Konfigurasjon", |ui| {
            let caption = |ui: &mut egui::Ui, text: &str| {
                ui.label(egui::RichText::new(crate::i18n::tr(text)).color(crate::theme::muted()));
            };
            egui::Grid::new("task-settings")
                .num_columns(2)
                .spacing([16.0, 10.0])
                .min_col_width(130.)
                .show(ui, |ui| {
                    caption(ui, "Task-navn");
                    ui.horizontal(|ui| {
                        crate::icons::icon(ui, crate::icons::Icon::Task);
                        ui.add_enabled(editable, crate::theme::field(&mut task.name).desired_width(212.))
                            .on_hover_text(crate::i18n::tr("Navnet brukes i generert CONFIGURATION. Krever nytt bygg."));
                    });
                    ui.end_row();

                    caption(ui, "Type");
                    ui.horizontal(|ui| {
                        use crate::task::Kind;
                        ui.add_enabled_ui(editable, |ui| {
                            egui::ComboBox::from_id_salt("task-kind")
                                .selected_text(kind_text(task.kind))
                                .width(140.)
                                .show_ui(ui, |ui| {
                                    for (kind, hover) in [
                                        (Kind::Cyclic, "Runs every interval."),
                                        (Kind::Event, "Runs once on each rising edge of a BOOL variable (SINGLE). Needs runtime v0.20."),
                                        (Kind::Freewheeling, "Runs again as soon as its previous run has ended, after a 1 ms pause. Give it a low priority (a high number) so the other tasks get the processor. Needs runtime v0.20."),
                                    ] {
                                        ui.selectable_value(&mut task.kind, kind, kind_text(kind))
                                            .on_hover_text(crate::i18n::tr(hover));
                                    }
                                    for text in ["External", "Status"] {
                                        ui.add_enabled(false, egui::Button::new(text))
                                            .on_disabled_hover_text(crate::i18n::tr(
                                                "Denne task-typen er ikke implementert i adapteren.",
                                            ));
                                    }
                                });
                        });
                    });
                    ui.end_row();

                    match task.kind {
                        crate::task::Kind::Cyclic => {
                            caption(ui, "Intervall");
                            ui.add_enabled(
                                editable,
                                egui::DragValue::new(&mut task.interval_ms).range(1..=60_000).speed(1.).suffix(" ms"),
                            );
                            ui.end_row();
                        }
                        crate::task::Kind::Event => {
                            caption(ui, "Hendelse");
                            ui.horizontal(|ui| {
                                ui.add_enabled(
                                    editable,
                                    crate::theme::field(&mut task.event).hint_text(crate::theme::hint("Main_1.Start")).desired_width(212.),
                                )
                                .on_hover_text(crate::i18n::tr(
                                    "A BOOL variable: a global variable, or a program instance's variable as Instance.Variable. The build checks it.",
                                ));
                                ui.weak(crate::i18n::tr("stigende flanke"));
                            });
                            ui.end_row();
                        }
                        crate::task::Kind::Freewheeling => {
                            caption(ui, "Intervall");
                            ui.weak(crate::i18n::tr("Ingen syklustid: kjører igjen etter 1 ms pause."));
                            ui.end_row();
                        }
                    }

                    caption(ui, "Prioritet");
                    ui.horizontal(|ui| {
                        ui.add_enabled(editable, egui::DragValue::new(&mut task.priority).range(0..=crate::task::MAX_PRIORITY))
                            .on_hover_text(crate::i18n::tr(
                                "0 is the highest priority (0–31). From runtime v0.18 a more urgent task interrupts a less urgent one; older runtimes run the tasks in this order within a cycle.",
                            ));
                        ui.weak(crate::i18n::tr("0 = most urgent, 31 = least"));
                    });
                    ui.end_row();

                    if self.task.task_count() > 1 {
                        caption(ui, "Busscyklus-task");
                        ui.vertical(|ui| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                            let chosen = self.task.chosen_bus_task();
                            let mut this = chosen == Some(selected);
                            let possible = original_task.kind != crate::task::Kind::Event;
                            let changed = ui
                                .add_enabled(editable && possible, egui::Checkbox::new(&mut this, crate::i18n::tr("Denne tasken utveksler I/O og busser")))
                                .on_hover_text(crate::i18n::tr(
                                    "The bus cycle task reads the inputs, writes the outputs and exchanges the fieldbuses, Watch and HMI values every cycle (runtime v0.19). Without a choice the runtime takes the task with the shortest interval.",
                                ))
                                .changed();
                            if changed {
                                self.task.bus_task = this.then(|| original_task.name.clone());
                            }
                            if chosen.is_none() {
                                let automatic = self.task.automatic_bus_task().and_then(|index| self.task.task(index));
                                ui.label(
                                    egui::RichText::new(match automatic {
                                        Some(task) => crate::i18n::format("Automatisk: {} (korteste intervall)", &[&task.name]),
                                        None => crate::i18n::tr("Automatisk: korteste intervall").to_string(),
                                    })
                                    .small()
                                    .color(crate::theme::muted()),
                                );
                            }
                        });
                        ui.end_row();
                    }

                    caption(ui, "Watchdog");
                    ui.add_enabled_ui(false, |ui| {
                        ui.horizontal(|ui| {
                            let mut enabled = false;
                            ui.checkbox(&mut enabled, crate::i18n::tr("Aktiver"));
                            ui.label(crate::i18n::tr("Tid"));
                            let mut time = 0u32;
                            ui.add(egui::DragValue::new(&mut time).suffix(" ms"));
                            ui.label(crate::i18n::tr("Følsomhet"));
                            let mut sensitivity = 1u32;
                            ui.add(egui::DragValue::new(&mut sensitivity));
                        });
                    })
                    .response
                    .on_disabled_hover_text(crate::i18n::tr("Watchdog er ikke implementert i adapteren."));
                    ui.end_row();
                });
        });
        ui.add_space(8.);
        let mut action = crate::task::ViewAction::None;
        let mut calls = task.calls.clone();
        self.task_call = self.task_call.min(calls.len().saturating_sub(1));
        card(ui, "Programkall", |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(editable && calls.len() < 32, egui::Button::new(crate::i18n::tr("Legg til kall")))
                    .clicked()
                {
                    action = crate::task::ViewAction::Add;
                }
                if ui
                    .add_enabled(editable && !calls.is_empty(), egui::Button::new(crate::i18n::tr("Endre kall")))
                    .clicked()
                {
                    action = crate::task::ViewAction::Change;
                }
                ui.separator();
                if crate::icons::tool(ui, editable && self.task_call > 0, "move-up", "Flytt opp").clicked() {
                    calls.swap(self.task_call, self.task_call - 1);
                    self.task_call -= 1;
                }
                if crate::icons::tool(ui, editable && self.task_call + 1 < calls.len(), "move-down", "Flytt ned").clicked() {
                    calls.swap(self.task_call, self.task_call + 1);
                    self.task_call += 1;
                }
                if crate::icons::tool(ui, editable && !calls.is_empty(), "delete", "Fjern kall").clicked() {
                    calls.remove(self.task_call);
                    self.task_call = self.task_call.min(calls.len().saturating_sub(1));
                }
                ui.separator();
                if crate::icons::tool(ui, true, "open", "Åpne POU").clicked() {
                    action = crate::task::ViewAction::Open;
                }
                if crate::icons::tool(ui, editable && !calls.is_empty(), "build", "Bygg task").clicked() {
                    action = crate::task::ViewAction::Build;
                }
            });
            ui.add_space(4.);
            egui::ScrollArea::vertical()
                .id_salt("task-calls-scroll")
                .max_height(280.)
                .show(ui, |ui| {
                    egui::Grid::new("task-calls")
                        .striped(true)
                        .num_columns(3)
                        .spacing([16.0, 6.0])
                        .min_col_width(40.)
                        .show(ui, |ui| {
                            for title in ["#", "POU", "Instans"] {
                                ui.label(egui::RichText::new(crate::i18n::tr(title)).strong().color(crate::theme::muted()));
                            }
                            ui.end_row();
                            for (index, call) in calls.iter_mut().enumerate() {
                                let number = ui.selectable_label(self.task_call == index, (index + 1).to_string());
                                if number.clicked() {
                                    self.task_call = index;
                                }
                                if self.task_reveal && self.task_call == index {
                                    ui.scroll_to_rect(number.rect, Some(egui::Align::Center));
                                }
                                ui.horizontal(|ui| {
                                    crate::icons::icon(ui, crate::icons::Icon::Program);
                                    let name = if call.program == "@main" { "Main" } else { &call.program };
                                    if ui.selectable_label(self.task_call == index, name).clicked() {
                                        self.task_call = index;
                                    }
                                });
                                if ui
                                    .add_enabled(editable, crate::theme::field(&mut call.instance).desired_width(192.))
                                    .on_hover_text(crate::i18n::tr("Instansnavnet brukes i bygget og som prefiks i Watch."))
                                    .has_focus()
                                {
                                    self.task_call = index;
                                }
                                ui.end_row();
                            }
                        });
                    if calls.is_empty() {
                        ui.weak(crate::i18n::tr("Ingen lagret programbinding."));
                        crate::theme::note(ui, crate::i18n::tr("Bygg bruker valgt program til du legger til et kall."));
                    }
                });
            ui.add_space(4.);
            ui.label(egui::RichText::new(crate::i18n::tr("Kalles i listeorden.")).small().color(crate::theme::muted()));
        });
        self.task_reveal = false;
        task.calls = calls;
        if task != original_task {
            self.task.set_task(selected, task);
        }
        self.task_call += offset;
        ui.add_space(8.);
        let note = |ui: &mut egui::Ui, text: &str| {
            ui.label(egui::RichText::new(crate::i18n::tr(text)).small().color(crate::theme::muted()));
        };
        note(ui, "Endringer gjelder neste bygg. De endrer ikke en PLS som kjører.");
        note(ui, "En eksplisitt CONFIGURATION i ST overstyrer disse labinnstillingene.");
        if !supported {
            note(ui, "Velg en OpenPLC-enhet for å konfigurere lab-tasken.");
        }
        action
    }
    /// Asks the connected runtime for its status (helper processes included), unless an
    /// operation is running. Returns whether it asked.
    pub fn refresh_status(&mut self) -> bool {
        if self.busy() || !self.snapshot.as_ref().is_some_and(|s| s.capabilities.status) {
            return false;
        }
        self.send(Action::Status);
        true
    }
    /// A background status check: it keeps the message line and, like a Watch read, does not
    /// grey out the controls while it is on its way (the task page asks every 2 s).
    fn refresh_status_quietly(&mut self) -> bool {
        let message = self.message.clone();
        if !self.refresh_status() {
            return false;
        }
        if self.busy {
            self.message = message;
            self.quiet_status = true;
            self.status_inflight = true;
        }
        true
    }
    /// The helper processes the connected runtime reported (plugin API v1.9).
    pub fn services(&self) -> &[plc_runtime_client::ServiceStatus] {
        self.snapshot.as_ref().map(|s| s.services.as_slice()).unwrap_or(&[])
    }
    /// The modules on the connected runtime's own I/O bus (plugin API v1.10).
    pub fn io_modules(&self) -> Option<&plc_runtime_client::IoBus> {
        self.snapshot.as_ref().and_then(|s| s.io.as_ref())
    }
    /// The couplers beside the connected runtime's own I/O (plugin API v1.11).
    pub fn remote_io_modules(&self) -> &[plc_runtime_client::IoBus] {
        self.snapshot.as_ref().map(|s| s.remote_io.as_slice()).unwrap_or(&[])
    }
    /// Whether a runtime is connected (a status has been received).
    pub fn connected(&self) -> bool {
        self.snapshot.is_some()
    }
    /// The variables the user watches, as the project keeps them.
    pub fn watch_list(&self) -> Vec<String> {
        self.watch_selection.paths.iter().cloned().collect()
    }
    pub fn set_watch_list(&mut self, paths: Vec<String>) {
        self.watch_selection.paths = paths.into_iter().filter(|p| !p.is_empty() && p.len() <= 512).take(crate::watch_selection::MAX).collect();
    }
    /// Adds variables to Watch. The first ones start the reading when a runtime is connected.
    pub fn watch_add(&mut self, variables: Vec<(String, String)>) -> Result<(), String> {
        let first = self.watch_selection.paths.is_empty();
        self.watch_selection.limit = self.watch_symbol_limit();
        self.watch_selection.add(variables.into_iter().map(|(path, _)| path))?;
        if first && self.can_read_variables() {
            self.watch_enabled = true;
        }
        Ok(())
    }
    /// Adds channels to the scope without opening it; how many it has then.
    pub fn scope_take(&mut self, variables: &[(String, String)]) -> Result<usize, String> {
        if !self.scope.recording() {
            self.scope.configure(self.artifact.as_ref());
        }
        for (path, kind) in variables {
            if let Some(reason) = self.scope.refuses(path, kind) {
                return Err(reason);
            }
            self.scope.add(path, kind);
        }
        Ok(self.scope.channel_count())
    }

    /// How many variables the connected runtime reads at once (64 until it says).
    fn read_limit(&self) -> usize {
        match self.watch_symbol_limit() {
            0 => self.watch_selection.limit(),
            limit => limit,
        }
    }

    /// Whether a variable of `kind` can be sent to the connected runtime: STRING only to one
    /// that announces it (plugin API v1.13), so an older runtime keeps reading the rest.
    fn carries(&self, kind: &str) -> bool {
        self.snapshot
            .as_ref()
            .is_none_or(|snapshot| snapshot.capabilities.variables.carries(kind))
    }

    fn preview_reads(&self) -> bool {
        self.visu_paths_at.is_some_and(|at| at.elapsed() < STILL_SHOWN)
    }
    /// The open programs that show online values.
    fn open_programs(&self) -> impl Iterator<Item = &OnlineReads> {
        let program = self.artifact.as_ref().map(|a| a.md5.as_str()).unwrap_or_default();
        self.online_reads
            .values()
            .filter(move |reads| reads.program == program && reads.at.elapsed() < STILL_SHOWN)
    }
    /// The variables to read now, up to what the runtime reads at once. What is on the screen
    /// comes first: the live preview, the open programs, the curves; then the Watch list, and at
    /// last the members of the blocks in the open programs.
    fn watch_reads(&self) -> std::collections::BTreeSet<&str> {
        fn add<'a>(reads: &mut std::collections::BTreeSet<&'a str>, limit: usize, paths: impl Iterator<Item = &'a str>) {
            for path in paths {
                if reads.len() >= limit {
                    return;
                }
                reads.insert(path);
            }
        }
        let limit = self.read_limit();
        let mut reads = std::collections::BTreeSet::new();
        if self.preview_reads() {
            add(&mut reads, limit, self.visu_paths.iter().map(String::as_str));
        }
        for open in self.open_programs() {
            add(&mut reads, limit, open.first.iter().map(String::as_str));
        }
        add(&mut reads, limit, self.watch_trend.paths());
        add(&mut reads, limit, self.watch_selection.paths.iter().map(String::as_str));
        for open in self.open_programs() {
            add(&mut reads, limit, open.members.iter().map(String::as_str));
        }
        reads
    }

    fn watch_request(&self, artifact: &crate::build::Artifact) -> Option<crate::build::Artifact> {
        let chosen = self.watch_reads();
        let mut request = artifact.clone();
        request
            .variables
            .retain(|v| chosen.contains(v.path.as_str()) && self.carries(&v.kind));
        (!request.variables.is_empty()).then_some(request)
    }

    /// Whether a preview command can be sent now (one at a time).
    pub fn visu_write_ready(&self) -> bool {
        self.connected() && !self.busy() && self.visu_write.is_none()
    }

    /// Writes a Visu preview command once (not a force) through Studio's connection, after
    /// the user switched commands on in the preview. Logged in the project's audit log.
    pub fn visu_write(&mut self, path: &str, value: &str, secret: bool) -> Result<(), String> {
        let can_write = self.snapshot.as_ref().is_some_and(|snapshot| {
            let access = &snapshot.capabilities.variables;
            access.write && access.write_modes.contains(&WriteMode::Write)
        });
        if !can_write {
            return Err(crate::i18n::tr("The connected runtime cannot write variables.").into());
        }
        let artifact = self
            .artifact
            .as_ref()
            .ok_or_else(|| crate::i18n::tr("Build and upload first, so the signals have addresses.").to_owned())?;
        let variable = artifact
            .variables
            .iter()
            .find(|v| v.path.eq_ignore_ascii_case(path.trim()))
            .ok_or_else(|| crate::i18n::format("{} is not a variable of this build.", &[path]))?;
        let symbol = variable.symbol();
        if !self.carries(&symbol.kind) {
            return Err(crate::i18n::tr("The connected runtime cannot write STRING variables; update the runtime.").into());
        }
        let value = plc_studio::iec_text::parse(&symbol.kind, value)?;
        let target = WriteTarget::with_value(symbol.clone(), value.clone())?;
        let program = artifact.md5.clone();
        self.visu_resume_watch = self.watch_enabled;
        self.visu_write = Some((program.clone(), symbol, value, secret));
        self.send(Action::Write(program, WriteMode::Write, vec![target]));
        Ok(())
    }

    /// A recipe can be written or read now: connected, not busy, nothing else on its way.
    pub fn recipe_ready(&self) -> bool {
        self.connected() && !self.busy() && self.recipe_job.is_none() && self.visu_write.is_none()
    }

    /// The build's variable for `path`, for a recipe.
    fn recipe_variable(&self, path: &str) -> Result<&plc_studio::watch_data::Variable, String> {
        let artifact = self.artifact.as_ref().ok_or_else(|| crate::i18n::tr("Build and upload first, so the signals have addresses.").to_owned())?;
        artifact.variables.iter().find(|v| v.path.eq_ignore_ascii_case(path.trim())).ok_or_else(|| crate::i18n::format("{} is not a variable of this build.", &[path]))
    }

    /// Writes recipe `name`'s values (path, text) once, not forced: in parts of at most 64,
    /// each taken between two scans. Every value is checked before anything is written, and
    /// each write goes in the project's audit log. The number of values.
    pub fn recipe_write(&mut self, name: &str, values: &[(String, String)]) -> Result<usize, String> {
        let can_write = self.snapshot.as_ref().is_some_and(|snapshot| {
            let access = &snapshot.capabilities.variables;
            access.write && access.write_modes.contains(&WriteMode::Write)
        });
        if !can_write {
            return Err(crate::i18n::tr("The connected runtime cannot write variables.").into());
        }
        if !self.recipe_ready() {
            return Err(crate::i18n::tr("The connection is busy; try again in a moment.").into());
        }
        let mut checked = Vec::new();
        for (path, text) in values {
            let symbol = self.recipe_variable(path)?.symbol();
            if !self.carries(&symbol.kind) {
                return Err(crate::i18n::tr("The connected runtime cannot write STRING variables; update the runtime.").into());
            }
            let value = plc_studio::iec_text::parse(&symbol.kind, text).map_err(|error| format!("{path}: {error}"))?;
            WriteTarget::with_value(symbol.clone(), value.clone())?;
            checked.push((symbol, value));
        }
        if checked.is_empty() {
            return Err(crate::i18n::tr("The recipe has no values to write.").into());
        }
        let count = checked.len();
        let mut parts: std::collections::VecDeque<Vec<(Symbol, IecValue)>> = checked.chunks(plc_runtime_client::MAX_WRITE_TARGETS).map(<[_]>::to_vec).collect();
        let first = parts.pop_front().unwrap_or_default();
        let targets: Vec<WriteTarget> = first.iter().filter_map(|(symbol, value)| WriteTarget::with_value(symbol.clone(), value.clone()).ok()).collect();
        let program = self.artifact.as_ref().map(|a| a.md5.clone()).unwrap_or_default();
        self.visu_resume_watch = self.watch_enabled;
        self.recipe_job = Some(RecipeJob::Write { program: program.clone(), name: name.to_owned(), sent: 0, current: first, rest: parts });
        self.send(Action::Write(program, WriteMode::Write, targets));
        Ok(count)
    }

    /// Reads `paths` once, for a recipe; the values come with [`Self::take_recipe_result`].
    pub fn recipe_read(&mut self, paths: &[String]) -> Result<(), String> {
        if !self.recipe_ready() {
            return Err(crate::i18n::tr("The connection is busy; try again in a moment.").into());
        }
        let mut variables = Vec::new();
        for path in paths {
            variables.push(self.recipe_variable(path)?.clone());
        }
        let Some(artifact) = self.artifact.as_ref() else { return Err(crate::i18n::tr("Build and upload first, so the signals have addresses.").into()) };
        let mut subset = artifact.clone();
        subset.variables = variables;
        self.visu_resume_watch = self.watch_enabled;
        self.recipe_job = Some(RecipeJob::Read);
        self.send(Action::RecipeRead(subset));
        Ok(())
    }

    /// How the latest recipe write or read went, once.
    pub fn take_recipe_result(&mut self) -> Option<RecipeOutcome> {
        self.recipe_result.take()
    }

    /// The profiler's variables in the latest build (none when it was built without the
    /// profiler), without the reset.
    pub fn profile_variables(&self) -> Vec<plc_studio::watch_data::Variable> {
        self.artifact
            .as_ref()
            .map(|artifact| {
                artifact
                    .variables
                    .iter()
                    .filter(|v| crate::profiler::is_figure(&v.path))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Reads the profiler's figures in the background when the connection is free; they come
    /// with [`Self::take_profile_result`]. False when nothing was asked.
    pub fn profile_read(&mut self) -> bool {
        let variables = self.profile_variables();
        if variables.is_empty() || !self.connected() || self.busy {
            return false;
        }
        let Some(artifact) = self.artifact.as_ref() else { return false };
        let mut subset = artifact.clone();
        subset.variables = variables;
        self.send(Action::ProfileRead(subset));
        true
    }

    /// The profiler's latest figures, once.
    pub fn take_profile_result(&mut self) -> Option<Result<std::collections::BTreeMap<String, String>, String>> {
        self.profile_result.take()
    }

    /// Sets the profiler's counts back to 0 on the PLC.
    pub fn profile_reset(&mut self) -> Result<(), String> {
        self.visu_write(crate::profiler::RESET, "TRUE", false)
    }

    /// Adds a variable of the latest build to the scope and shows the scope.
    pub fn scope_add(&mut self, path: &str, kind: &str) {
        if !self.scope.recording() {
            self.scope.configure(self.artifact.as_ref());
            self.scope.add(path, kind);
        }
        self.scope_requested = true;
    }

    /// A build with the profiler needs a Procerion runtime of v0.90.0 or newer.
    /// The md5 of the latest build (the identity of its program).
    pub fn built_md5(&self) -> Option<&str> {
        self.artifact.as_ref().map(|artifact| artifact.md5.as_str())
    }
    /// The latest build's identity and the origins of its source lines, for the debugger.
    pub fn debug_origins(&mut self) -> Option<(String, std::sync::Arc<Vec<Option<crate::debugger::Origin>>>)> {
        let artifact = self.artifact.as_ref()?;
        let origins = self.debug.origins_of(&artifact.source);
        Some((artifact.md5.clone(), origins))
    }
    /// The connected runtime has the debugger (runtime v0.91.0).
    pub fn debug_supported(&self) -> bool {
        self.snapshot.as_ref().is_some_and(|s| {
            s.capabilities.debug && crate::plc_services::version_at_least(&s.version, &crate::debugger::VERSION)
        })
    }
    /// While debugging is on: breakpoints (`wanted`: the build and its lines), steps and the
    /// state, one request at a time when the connection is free.
    /// The connected runtime takes conditions and hit counts on breakpoints (runtime v0.92.0).
    pub fn debug_conditions_supported(&self) -> bool {
        self.snapshot.as_ref().is_some_and(|s| s.capabilities.debug_conditions)
    }
    pub fn debug_tick(&mut self, ctx: &egui::Context, mut wanted: Option<crate::debugger::Wanted>) {
        if !self.connected() {
            self.debug.forget();
            return;
        }
        if !self.debug.on || !self.debug_supported() || self.busy {
            return;
        }
        if !self.debug_conditions_supported() {
            if let Some(wanted) = wanted.as_mut() {
                wanted.conditions.clear();
            }
        }
        if let Some((method, params)) = self.debug.request(std::time::Instant::now(), wanted) {
            self.send(Action::Scope(method, params));
        }
        ctx.request_repaint_after(crate::debugger::EVERY);
    }

    fn debug_check(&self) -> Result<(), String> {
        if !self.debug.on {
            return Ok(());
        }
        if !self.has_plc_hmi() {
            return Err(crate::i18n::tr("Feilsøking virker bare med Procerion-runtimen; slå den av under Debug → Feilsøker.").into());
        }
        if let Some(snapshot) = self.snapshot.as_ref().filter(|s| !crate::plc_services::version_at_least(&s.version, &crate::debugger::VERSION)) {
            return Err(crate::i18n::format(
                "Den tilkoblede runtimen ({}) kan ikke feilsøke programmet (runtime v0.91.0 eller nyere). Oppdater runtimen, eller slå av feilsøking under Debug → Feilsøker.",
                &[&snapshot.version],
            ));
        }
        Ok(())
    }

    fn profile_check(&self) -> Result<(), String> {
        if !self.profile {
            return Ok(());
        }
        if !self.has_plc_hmi() {
            return Err(crate::i18n::tr("The profiler measures programs on the Procerion runtime only; turn it off under Debug → Profiler.").into());
        }
        if let Some(snapshot) = self.snapshot.as_ref().filter(|s| !crate::plc_services::version_at_least(&s.version, &[0, 90, 0])) {
            return Err(crate::i18n::format(
                "The connected runtime ({}) cannot measure the program (runtime v0.90.0 or newer). Update the runtime, or turn the profiler off under Debug → Profiler.",
                &[&snapshot.version],
            ));
        }
        Ok(())
    }

    /// The outcome of the latest preview command, once.
    pub fn take_visu_write_result(&mut self) -> Option<Result<String, String>> {
        self.visu_write_result.take()
    }

    /// Values for a visualization's live preview, read through Watch: the signals the build
    /// has are added to the Watch selection, and Watch starts reading once per build (so a
    /// failed read is not retried every frame). `paths` pairs each binding with the path it
    /// reads; the values are keyed by binding.
    pub fn visu_live(&mut self, paths: &[(String, String)]) -> crate::visu_designer::LiveData {
        let mut live = crate::visu_designer::LiveData {
            values: Default::default(),
            status: String::new(),
            current: false,
            connected: self.connected(),
            message: String::new(),
            plc_history: None,
        };
        if !self.connected() {
            live.status = crate::i18n::tr("Not connected: Online → Runtime connection…").into();
            live.message = self.message.clone();
            return live;
        }
        let Some(artifact) = &self.artifact else {
            live.status = crate::i18n::tr("Build and upload first, so the signals have addresses.").into();
            return live;
        };
        if paths.is_empty() {
            live.status = crate::i18n::tr("The design has no bound signals.").into();
            return live;
        }
        let found: Vec<(&String, String)> = paths
            .iter()
            .filter_map(|(binding, path)| {
                artifact
                    .variables
                    .iter()
                    .find(|v| v.path.eq_ignore_ascii_case(path.trim()))
                    .map(|v| (binding, v.path.clone()))
            })
            .collect();
        let missing = paths.len() - found.len();
        if found.is_empty() {
            live.status = crate::i18n::format(
                "None of the {} signals is in the build.",
                &[&paths.len().to_string()],
            );
            return live;
        }
        // Read beside the Watch selection, without changing it; they come first if the
        // runtime cannot read everything at once.
        let limit = self.read_limit();
        self.visu_paths = found.iter().map(|(_, path)| path.clone()).collect();
        self.visu_paths_at = Some(std::time::Instant::now());
        let full = self.visu_paths.len() > limit;
        let md5 = artifact.md5.clone();
        if self.visu_live_build.as_deref() != Some(md5.as_str()) && self.can_read_variables() {
            self.visu_live_build = Some(md5.clone());
            self.watch_enabled = true;
        } else if !self.watch_enabled
            && self.can_read_variables()
            && !self.busy()
            && self.visu_live_retry.is_none_or(|at| at.elapsed() >= Duration::from_secs(5))
        {
            // Watch stopped after an error (a subscription that ended, a failed read): the
            // preview tries again every few seconds instead of standing still.
            self.visu_live_retry = Some(std::time::Instant::now());
            self.watch_enabled = true;
        }
        let fresh = self.watch_program == md5
            && self
                .watch_updated
                .is_some_and(|t| t.elapsed() < Duration::from_millis(self.watch_interval_ms.max(500) * 4));
        if self.watch_program == md5 {
            for (binding, path) in &found {
                if let Some(value) = self.watch_values.get(path) {
                    // The value alone, as the gateway sends it (Watch adds a quality note).
                    let value = value.split(" ⚠ ").next().unwrap_or(value);
                    live.values.insert(
                        (*binding).clone(),
                        plc_studio::visu_signals::Signal::Text(value.to_string()),
                    );
                }
            }
        }
        live.current = fresh && !full && missing == 0;
        live.status = if !self.watch_enabled && !fresh {
            crate::i18n::format("Watch is not reading: {}", &[&self.message])
        } else if !fresh {
            crate::i18n::tr("Live · waiting for values from the runtime").into()
        } else {
            crate::i18n::format(
                "Live · {} of {} signals",
                &[&live.values.len().to_string(), &paths.len().to_string()],
            )
        };
        if missing > 0 {
            live.status.push_str(" · ");
            live.status.push_str(&crate::i18n::format("{} not in the build", &[&missing.to_string()]));
        }
        if full {
            live.status.push_str(" · ");
            live.status.push_str(&crate::i18n::format("Watch is full ({})", &[&limit.to_string()]));
        }
        live
    }
    /// Watch as the assistant sees it, read only: the connection, the latest values (only the
    /// variables chosen for Watch) with their age, and the forced variables. `filter` keeps the
    /// paths that contain it (any case).
    pub fn watch_report(&self, filter: &str) -> String {
        if !self.connected() {
            return "Not connected to a runtime. The user connects with Online → Runtime connection …, \
                    then builds, uploads and starts Watch (see the help page WATCH)."
                .into();
        }
        let filter = filter.trim().to_ascii_uppercase();
        let keep = |path: &str| filter.is_empty() || path.to_ascii_uppercase().contains(&filter);
        let mut out = String::new();
        match self.watch_updated {
            Some(read) if !self.watch_values.is_empty() => {
                out.push_str(&format!(
                    "Watch values, read {:.1} s ago{}:\n",
                    read.elapsed().as_secs_f32(),
                    if self.watch_enabled { ", reading continuously" } else { ", one reading" }
                ));
                let mut shown = 0;
                for (path, value) in self.watch_values.iter().filter(|(p, _)| keep(p)) {
                    if shown == 300 {
                        out.push_str("… more values; use a filter.\n");
                        break;
                    }
                    let forced = if self.forces.is_forced(path) { "  [forced]" } else { "" };
                    out.push_str(&format!("{path} = {value}{forced}\n"));
                    shown += 1;
                }
                if shown == 0 {
                    out.push_str("No Watch value matches the filter.\n");
                }
            }
            _ => out.push_str(
                "Connected, but Watch has no values yet. The user builds and uploads the program, \
                 adds variables to Watch (its search field, or Add to Watch when right-clicking a name \
                 in a program) and presses the play button if the reading is paused.\n",
            ),
        }
        let forced: Vec<String> = self
            .forces
            .active()
            .map(|f| format!("{} = {}", f.symbol.path, f.value.display()))
            .collect();
        if forced.is_empty() {
            out.push_str("No variables are forced.\n");
        } else {
            out.push_str(&format!("Forced variables ({}): {}\n", forced.len(), forced.join(", ")));
        }
        out
    }
    /// How the build that has just ended went, once.
    pub fn take_build_finished(&mut self) -> Option<bool> {
        self.build_finished.take()
    }
    /// The errors of the last build; empty when it succeeded.
    pub fn build_findings(&self) -> &[crate::semantic::Finding] {
        &self.build_findings
    }
    /// The source the last build was of.
    pub fn build_input(&self) -> &str {
        &self.build_input
    }
    pub fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }
    /// The simulation runs the program now (told once).
    pub fn take_simulation_began(&mut self) -> bool {
        std::mem::take(&mut self.simulation_began)
    }
    /// What the build log says is wrong, and where.
    fn read_build_findings(&mut self) {
        self.build_finished = Some(false);
        self.build_findings = crate::build_output::rows(&self.build_log, "")
            .into_iter()
            .filter_map(|row| match row {
                crate::build_output::Row::Diagnostic(location) => Some(crate::semantic::Finding {
                    location,
                    severity: "error".into(),
                    suggestion: String::new(),
                }),
                crate::build_output::Row::Text(_) => None,
            })
            .collect();
    }
    pub fn build_error(&mut self, error: String) {
        self.build_findings.clear();
        self.last_build_ok = Some(false);
        self.watch_enabled = false;
        self.artifact = None;
        self.message = error.clone();
        self.build_log = error;
    }
    pub fn quick_connect(&mut self) {
        if self.busy() {
            return;
        }
        if self.snapshot.is_some() {
            self.send(Action::Disconnect);
            return;
        }
        if self.password.is_empty() && self.remember_password {
            match self.project_settings().password() {
                Ok(password) => self.password = password,
                Err(_) => {
                    self.message = crate::i18n::tr("Lagret passord er ikke tilgjengelig. Skriv inn passord i tilkoblingsvinduet.").into();
                    self.connection_requested = true;
                    self.connection_focus = Some(ConnectionField::Password);
                    return;
                }
            }
        }
        if !self.ready_to_connect() {
            return;
        }
        let result = self
            .package
            .as_ref()
            .ok_or_else(|| crate::i18n::tr("Choose a PLC first: Add device in the project tree.").to_string())
            .and_then(|p| p.executable())
            .and_then(|path| {
                let ca_pem = self.project_settings().ca()?;
                self.trying.clone_from(&self.password);
                Ok((
                    path,
                    ConnectOptions {
                        endpoint: self.endpoint.clone(),
                        username: self.username.clone(),
                        password: std::mem::take(&mut self.password),
                        ca_pem,
                        allow_loopback_http: self.loopback_http,
                    },
                ))
            });
        match result {
            Ok((path, options)) => self.send(Action::Connect(path, options)),
            Err(error) => self.message = error,
        }
    }
    /// Connects as the connection dialog does, for the end-to-end workflow test.
    #[cfg(test)]
    pub(crate) fn connect_for_test(&mut self, adapter: PathBuf, options: ConnectOptions) {
        self.forces = crate::watch_force::Forces::with_audit(
            std::env::temp_dir().join(format!("procerion-workflow-audit-{}.jsonl", std::process::id())),
        );
        self.send(Action::Connect(adapter, options));
    }
    /// "Upload build and start", as the toolbar button does, for the workflow test.
    #[cfg(test)]
    pub(crate) fn deploy_for_test(&mut self) {
        self.watch_enabled = false;
        self.watch_values.clear();
        self.watch_trend.clear();
        self.watch_previous.clear();
        self.send(Action::Deploy(self.artifact.clone().expect("build first"), false));
    }
    /// The connected runtime's state, for the workflow test.
    #[cfg(test)]
    pub(crate) fn run_state_for_test(&self) -> Option<RunState> {
        self.snapshot.as_ref().map(|s| s.state.clone())
    }
    /// Force from Watch (after the user confirmed), for the workflow test.
    #[cfg(test)]
    pub(crate) fn force_for_test(&mut self, program: String, symbol: plc_runtime_client::Symbol, value: plc_runtime_client::IecValue) {
        self.send_force(crate::watch_force::Command::Force(program, symbol, value, None));
    }
    /// "Release all" in Watch, for the workflow test.
    #[cfg(test)]
    pub(crate) fn release_all_for_test(&mut self) {
        let forced: Vec<_> = self.forces.active().cloned().collect();
        self.send_force(crate::watch_force::Command::Release(forced));
    }
    #[cfg(test)]
    pub(crate) fn is_forced_for_test(&self, path: &str) -> bool {
        self.forces.is_forced(path)
    }
    /// The last build, if any.
    pub(crate) fn last_artifact(&self) -> Option<&crate::build::Artifact> {
        self.artifact.as_ref()
    }
    /// The user's last build, for the workflow test.
    #[cfg(test)]
    pub(crate) fn artifact_for_test(&self) -> Option<&crate::build::Artifact> {
        self.artifact.as_ref()
    }
    /// Uses a build that is already running on the runtime, for the workflow test.
    #[cfg(test)]
    pub(crate) fn use_build_for_test(&mut self, artifact: crate::build::Artifact) {
        self.artifact = Some(artifact);
    }
    /// The HMI setup in the program package when the HMI gateway runs on the PLC. A connected
    /// runtime before v0.17.0 cannot run it: said before building, not after the upload.
    fn plc_hmi_file(&self) -> Result<Option<(String, String)>, String> {
        let Some(settings) = &self.plc_hmi else {
            return Ok(None);
        };
        if let Some(snapshot) = self.snapshot.as_ref().filter(|s| !crate::plc_hmi::supported(&s.version)) {
            return Err(crate::i18n::format(
                "The connected runtime ({}) cannot run the HMI gateway on the PLC (runtime v0.17.0 or newer). Update the runtime, or turn off HMI on the PLC under Runtime connection.",
                &[&snapshot.version],
            ));
        }
        let hmis = self.plc_hmi_hmis.as_ref().map_err(|error| format!("HMI: {error}"))?;
        let setup = crate::plc_hmi::setup(settings, &self.endpoint, hmis)?;
        Ok(Some((crate::plc_hmi::FILE.into(), setup)))
    }
    /// The PLC services for the package (Studio 0.999.126), when they are set up here.
    /// `blackbox.json` for the program package, when the black box is set up (runtime v0.27.0).
    fn black_box_file(&self) -> Result<Option<(String, String)>, String> {
        let Some(config) = self.scope.black_box.as_ref().filter(|_| self.has_plc_hmi()) else {
            return Ok(None);
        };
        if self.snapshot.as_ref().is_some_and(|s| !s.capabilities.blackbox) {
            return Err(crate::i18n::tr("The connected runtime cannot keep a black box (Procerion runtime v0.27.0 or newer). Update the runtime, or turn off the black box in the scope.").into());
        }
        config.check()?;
        let text = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
        Ok(Some((plc_runtime_client::blackbox::FILE.into(), text)))
    }
    #[cfg(test)]
    pub(crate) fn black_box_file_for_test(&self) -> Result<Option<(String, String)>, String> {
        self.black_box_file()
    }
    /// `symbols.json` for the package (runtime v0.42.0): stops the build when the runtime is too
    /// old, the HMI on the PLC uses a signal the configuration does not give it, or MQTT
    /// publishes a variable it does not give out (Studio 0.999.278).
    /// `symbols.json` for the package: the Symbol Configuration with the VAR_ACCESS paths of
    /// `source` added (Studio 0.999.243).
    fn symbols_file(&self, source: &str, services: &[plc_runtime_client::extensions::ServiceUse]) -> Result<Option<(String, String)>, String> {
        let Some(settings) = self.symbols.as_ref().filter(|_| self.has_plc_hmi()) else {
            return Ok(None);
        };
        let (paths, problems) = crate::var_access::parse(source, &self.task.entries());
        if let Some((line, problem)) = problems.first() {
            return Err(crate::i18n::format("VAR_ACCESS, line {}: {}", &[&line.to_string(), problem]));
        }
        let merged = crate::var_access::merged(settings, &paths);
        let settings = &merged;
        if let Some(snapshot) = self.snapshot.as_ref().filter(|s| !crate::symbol_config::supported(&s.version)) {
            return Err(crate::i18n::format(
                "The connected runtime ({}) cannot take a symbol configuration (runtime v0.42.0 or newer). Update the runtime, or delete the Symbol Configuration under the PLC.",
                &[&snapshot.version],
            ));
        }
        if let (Some(hmi), Ok(hmis)) = (&self.plc_hmi, &self.plc_hmi_hmis) {
            let missing = settings.missing(&crate::symbol_config::hmi_needs(hmis, hmi.writes));
            if !missing.is_empty() {
                let list: Vec<String> = missing.iter().take(8).map(|(path, access)| format!("{path} ({})", access.label())).collect();
                return Err(crate::i18n::format(
                    "The HMI on the PLC uses signals the symbol configuration does not give it: {}. Add them in Symbol Configuration («Add the HMI's signals»).",
                    &[&list.join(", ")],
                ));
            }
        }
        let unpublished = settings.missing(&self.publish_needs_with(services));
        if !unpublished.is_empty() {
            let list: Vec<String> = unpublished.iter().take(8).map(|(path, access)| format!("{path} ({})", access.label())).collect();
            return Err(crate::i18n::format(
                "MQTT or extensions on the PLC use variables the symbol configuration does not give them: {}. Add them in Symbol Configuration («Add what MQTT and extensions use»).",
                &[&list.join(", ")],
            ));
        }
        Ok(Some((crate::symbol_config::FILE.into(), settings.file()?)))
    }
    /// What the MQTT brokers publish, as full paths to be read: these must be in the symbol
    /// configuration when there is one (Studio 0.999.278).
    /// The services of extensions as their tools last built them (Studio 0.999.294).
    pub fn mqtt_publish_needs(&self) -> Vec<(String, crate::symbol_config::Access)> {
        let built = self.built_services.borrow();
        let services: Vec<_> = self
            .extensions
            .iter()
            .filter_map(|u| u.service.clone().or_else(|| built.get(&u.id).cloned()))
            .collect();
        self.publish_needs_with(&services)
    }
    fn publish_needs_with(&self, services: &[plc_runtime_client::extensions::ServiceUse]) -> Vec<(String, crate::symbol_config::Access)> {
        let setup = self.data_sources.as_ref().filter(|s| s.brokers.iter().any(|b| b.publishes())).and_then(|settings| {
            let calls = self.task.entries();
            let instance = if calls.is_empty() { Some(self.task.instance.clone()) } else { settings.instance(&calls) };
            // The draft, so the need shows while the data sources still have other problems.
            instance.map(|instance| settings.draft(&instance))
        });
        let setup = setup.unwrap_or(plc_runtime_client::datasources::DataSetup { format: 1, http: Vec::new(), mqtt: Vec::new() });
        crate::symbol_config::publish_needs(&setup, services)
    }
    /// `recipes.json` for the package (runtime v0.60.0): the recipe definitions kept on the PLC.
    /// Stops the build for another runtime or one too old, since the program would wait for
    /// recipes that never come.
    fn recipes_file(&self) -> Result<Option<(String, String)>, String> {
        if !self.recipes.iter().any(|d| d.on_plc) {
            return Ok(None);
        }
        if !self.has_plc_hmi() {
            return Err(crate::i18n::tr("Recipes on the PLC need the Procerion runtime.").into());
        }
        if self.recipes_supported() == Some(false) {
            let version = self.snapshot.as_ref().map(|s| s.version.clone()).unwrap_or_default();
            return Err(crate::i18n::format(
                "The connected runtime ({}) cannot keep recipes (runtime v0.60.0 or newer). Update the runtime, or turn off «On the PLC» in the recipes.",
                &[&version],
            ));
        }
        let calls = self.task.entries();
        let instance = |definition: &crate::recipes::Definition| {
            if calls.is_empty() {
                return Some(self.task.instance.clone());
            }
            let program = definition.program_among(&calls)?;
            calls.iter().find(|c| c.program.eq_ignore_ascii_case(program)).map(|c| c.instance.clone())
        };
        Ok(crate::recipes::plc_setup(&self.recipes, instance)?
            .map(|text| (plc_runtime_client::recipes::FILE.into(), text)))
    }
    #[cfg(test)]
    pub(crate) fn recipes_file_for_test(&self) -> Result<Option<(String, String)>, String> {
        self.recipes_file()
    }
    /// `datasources.json` for the package (runtime v0.65.0): the web sources the PLC fetches.
    /// Stops the build for another runtime or one too old, since the program would wait for
    /// values that never come.
    fn data_sources_file(&self) -> Result<Option<(String, String)>, String> {
        let Some(settings) = self.data_sources.as_ref().filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        // Home Assistant is a service of its own (Studio 0.999.293): only what the runtime
        // fetches and subscribes to goes into datasources.json.
        let draft = settings.draft("Program");
        if draft.http.is_empty() && draft.mqtt.is_empty() {
            return Ok(None);
        }
        if !self.has_plc_hmi() {
            return Err(crate::i18n::tr("Data sources need the Procerion runtime.").into());
        }
        if self.data_sources_supported() == Some(false) {
            let version = self.snapshot.as_ref().map(|s| s.version.clone()).unwrap_or_default();
            return Err(crate::i18n::format(
                "The connected runtime ({}) cannot fetch data sources (runtime v0.65.0 or newer). Update the runtime, or delete the data sources.",
                &[&version],
            ));
        }
        if !draft.mqtt.is_empty() && self.mqtt_supported() == Some(false) {
            let version = self.snapshot.as_ref().map(|s| s.version.clone()).unwrap_or_default();
            return Err(crate::i18n::format(
                "The connected runtime ({}) cannot subscribe to MQTT brokers (runtime v0.66.0 or newer). Update the runtime, or delete the brokers.",
                &[&version],
            ));
        }
        if settings.brokers.iter().any(|b| b.publishes()) && self.mqtt_publish_supported() == Some(false) {
            let version = self.snapshot.as_ref().map(|s| s.version.clone()).unwrap_or_default();
            return Err(crate::i18n::format(
                "The connected runtime ({}) cannot publish to MQTT brokers (runtime v0.67.0 or newer). Update the runtime, or remove what the brokers publish.",
                &[&version],
            ));
        }
        if settings.sources.iter().any(|s| s.uses_templates()) && self.url_templates_supported() == Some(false) {
            let version = self.snapshot.as_ref().map(|s| s.version.clone()).unwrap_or_default();
            return Err(crate::i18n::format(
                "The connected runtime ({}) cannot fill in {date…}, variables or secrets in an address, or fetch several days (runtime v0.93.0 or newer). Update the runtime.",
                &[&version],
            ));
        }
        let calls = self.task.entries();
        let instance = if calls.is_empty() { Some(self.task.instance.clone()) } else { settings.instance(&calls) };
        let instance = instance.ok_or_else(|| {
            crate::i18n::format("The data sources are declared in the program {}, which no task calls.", &[settings.program.trim()])
        })?;
        Ok(Some((plc_runtime_client::datasources::FILE.into(), settings.setup(&instance)?)))
    }
    #[cfg(test)]
    pub(crate) fn data_sources_file_for_test(&self) -> Result<Option<(String, String)>, String> {
        self.data_sources_file()
    }
    /// The services of the PLC's extensions (plugin API v1.44, runtime v0.79.0), each built by its
    /// setup tool (Studio 0.999.294). Stops the build for a runtime that cannot run them, when
    /// Studio has no package for one, or when a tool says what is wrong.
    fn extension_services(&self, source: &str) -> Result<Vec<plc_runtime_client::extensions::ServiceUse>, String> {
        if self.extensions.is_empty() {
            return Ok(Vec::new());
        }
        if !self.has_plc_hmi() {
            return Err(crate::i18n::tr("Extensions on the PLC need the Procerion runtime.").into());
        }
        if self.extensions_supported() == Some(false) {
            let version = self.snapshot.as_ref().map(|s| s.version.clone()).unwrap_or_default();
            return Err(crate::i18n::format(
                "The connected runtime ({}) cannot run services of extensions such as Home Assistant (runtime v0.79.0 or newer). Update the runtime.",
                &[&version],
            ));
        }
        let services = crate::extension_setup::services(self, "", source)?;
        let mut built = self.built_services.borrow_mut();
        built.clear();
        for (item, service) in self.extensions.iter().zip(&services) {
            built.insert(item.id.clone(), service.clone());
        }
        Ok(services)
    }
    /// `services.json` for the package.
    fn services_file(services: &[plc_runtime_client::extensions::ServiceUse]) -> Result<Option<(String, String)>, String> {
        if services.is_empty() {
            return Ok(None);
        }
        let setup = plc_runtime_client::extensions::ServiceSetup { format: plc_runtime_client::extensions::FORMAT, services: services.to_vec() };
        setup.check()?;
        let text = serde_json::to_string_pretty(&setup).map_err(|e| e.to_string())?;
        Ok(Some((plc_runtime_client::extensions::SETUP_FILE.into(), text)))
    }
    #[cfg(test)]
    pub(crate) fn services_file_for_test(&self, source: &str) -> Result<Option<(String, String)>, String> {
        Self::services_file(&self.extension_services(source)?)
    }
    /// Whether the connected runtime runs services of extensions (none: not connected).
    pub fn extensions_supported(&self) -> Option<bool> {
        self.snapshot.as_ref().map(|s| s.capabilities.extensions)
    }
    /// Whether the connected runtime publishes to MQTT brokers (none: not connected).
    pub fn mqtt_publish_supported(&self) -> Option<bool> {
        self.snapshot.as_ref().map(|s| s.capabilities.mqtt_publish)
    }
    /// Whether the connected runtime fills in placeholders in an address and joins days
    /// (plugin API v1.51, runtime v0.93.0; none: not connected).
    pub fn url_templates_supported(&self) -> Option<bool> {
        self.snapshot.as_ref().map(|s| s.capabilities.url_templates)
    }
    /// Whether the connected runtime subscribes to MQTT brokers (none: not connected).
    pub fn mqtt_supported(&self) -> Option<bool> {
        self.snapshot.as_ref().map(|s| s.capabilities.mqtt)
    }
    /// Whether the connected runtime fetches data sources (none: not connected).
    pub fn data_sources_supported(&self) -> Option<bool> {
        self.snapshot.as_ref().map(|s| s.capabilities.data_sources)
    }
    /// Sends a data source request (status, secrets) when the connection is free; the answer
    /// comes to [`Self::data_answers`].
    pub fn data_request(&mut self, method: &'static str, params: serde_json::Value) -> Result<(), String> {
        if self.data_sources_supported() != Some(true) {
            return Err(crate::i18n::tr("The connected runtime does not fetch data sources (runtime v0.65.0 or newer).").into());
        }
        if !self.connected() || self.busy() {
            return Err(crate::i18n::tr("The connection is busy; try again in a moment.").into());
        }
        self.send(Action::Scope(method, params));
        Ok(())
    }
    /// Whether the connected runtime keeps recipes on the PLC (none: not connected).
    pub fn recipes_supported(&self) -> Option<bool> {
        self.snapshot.as_ref().map(|s| s.capabilities.recipes)
    }
    /// Asks the PLC for its recipes; the answer comes with [`Self::take_recipe_list`].
    pub fn recipe_list_request(&mut self) -> Result<(), String> {
        if self.recipes_supported() != Some(true) {
            return Err(crate::i18n::tr("The connected runtime does not keep recipes (runtime v0.60.0 or newer).").into());
        }
        if !self.recipe_ready() {
            return Err(crate::i18n::tr("The connection is busy; try again in a moment.").into());
        }
        self.send(Action::Scope(plc_runtime_client::recipes::RECIPE_LIST_METHOD, serde_json::json!({})));
        Ok(())
    }
    /// The recipes the PLC sent, once.
    pub fn take_recipe_list(&mut self) -> Option<Result<plc_runtime_client::recipes::RecipeList, String>> {
        self.recipe_list.take()
    }
    /// `alarms.json` for the package (runtime v0.43.0): the alarms whose history the PLC keeps.
    /// Left out for a runtime that keeps none, since the alarms run all the same.
    fn alarms_file(&self) -> Option<(String, String)> {
        let settings = self.alarms.as_ref().filter(|a| !a.alarms.is_empty() && self.has_plc_hmi())?;
        if self.alarm_history_supported() == Some(false) {
            return None;
        }
        let calls = self.task.entries();
        let instance = settings.instance(&calls).or_else(|| calls.is_empty().then(|| self.task.instance.clone()))?;
        Some((plc_runtime_client::alarms::FILE.into(), settings.history_setup(&instance)?))
    }
    #[cfg(test)]
    pub(crate) fn alarms_file_for_test(&self) -> Option<(String, String)> {
        self.alarms_file()
    }
    /// Whether the connected runtime keeps an alarm history (none: not connected).
    pub fn alarm_history_supported(&self) -> Option<bool> {
        self.snapshot.as_ref().map(|s| s.capabilities.alarm_history)
    }
    /// The connected runtime can erase its alarm history (runtime v0.44.0).
    pub fn alarm_erase_supported(&self) -> bool {
        self.snapshot.as_ref().is_some_and(|s| s.capabilities.alarm_erase)
    }
    /// The connected runtime keeps the logs of its helper processes (runtime v0.84.0).
    pub fn service_logs_supported(&self) -> bool {
        self.snapshot.as_ref().is_some_and(|s| s.capabilities.service_logs)
    }
    /// While a service's log is open: its next reading when the connection is free.
    fn service_log_tick(&mut self, ctx: &egui::Context) {
        if !self.service_log.is_open() || !self.service_logs_supported() || self.busy {
            return;
        }
        if let Some((method, params)) = self.service_log.request(std::time::Instant::now()) {
            self.send(Action::Scope(method, params));
        }
        ctx.request_repaint_after(crate::service_log::EVERY);
    }
    /// Erases the alarm history on the PLC (the user confirmed it).
    pub fn alarm_erase(&mut self) {
        if !self.alarm_erase_supported() || self.busy {
            return;
        }
        if let Some((method, params)) = self.alarm_history.erase_request() {
            self.send(Action::Scope(method, params));
        }
    }
    /// While the alarm editor shows the history: its next request when the connection is free.
    pub fn alarm_history_tick(&mut self, ctx: &egui::Context) {
        let endpoint = self.endpoint.clone();
        self.alarm_history.for_endpoint(&endpoint);
        if self.alarm_history_supported() != Some(true) || self.busy {
            return;
        }
        if let Some((method, params)) = self.alarm_history.request(std::time::Instant::now()) {
            self.send(Action::Scope(method, params));
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }
    /// The PLC's alarm history for the Visu preview (Studio 0.999.200): none unless the runtime
    /// keeps one and the design shows PLC alarms (`alarms`, from `visu_alarms::plc_alarms_of`);
    /// read only while `shown`.
    pub fn visu_alarm_history(
        &mut self,
        alarms: &std::collections::BTreeMap<String, String>,
        shown: bool,
        ctx: &egui::Context,
    ) -> Option<plc_studio::visu_alarms::PlcHistory> {
        if !self.connected() || self.alarm_history_supported() != Some(true) {
            return None;
        }
        if alarms.is_empty() {
            return None;
        }
        if shown {
            self.alarm_history_tick(ctx);
        }
        Some(self.alarm_history.plc_history(alarms))
    }
    #[cfg(test)]
    pub(crate) fn symbols_file_for_test(&self, source: &str) -> Result<Option<(String, String)>, String> {
        let services: Vec<_> = self.extensions.iter().filter_map(|u| u.service.clone()).collect();
        self.symbols_file(source, &services)
    }
    fn plc_opcua_file(&self) -> Result<Option<(String, String)>, String> {
        let Some(settings) = self.plc_opcua.as_ref().filter(|_| self.has_plc_hmi()) else {
            return Ok(None);
        };
        if let Some(snapshot) = self.snapshot.as_ref().filter(|s| !crate::plc_opcua::supported(&s.version)) {
            return Err(crate::i18n::format(
                "The connected runtime ({}) cannot run the OPC UA server (runtime v0.73.0 or newer). Update the runtime, or turn off the OPC UA server under Runtime connection.",
                &[&snapshot.version],
            ));
        }
        crate::plc_opcua::file(settings, &self.endpoint).map(Some)
    }

    fn plc_services_file(&self) -> Result<Option<(String, String)>, String> {
        let Some(settings) = self.plc_services.as_ref().filter(|_| self.has_plc_hmi()) else {
            return Ok(None);
        };
        if let Some(snapshot) = self.snapshot.as_ref().filter(|s| !crate::plc_services::supported(&s.version)) {
            return Err(crate::i18n::format(
                "The connected runtime ({}) cannot take PLC services from Studio (runtime v0.24.0 or newer). Update the runtime, or turn off \"Set up the PLC services here\" under Runtime connection.",
                &[&snapshot.version],
            ));
        }
        Ok(Some((crate::plc_services::FILE.into(), settings.file()?)))
    }
    /// HMI on the PLC: the setting, the panels' address, the gateway's state and the token.
    /// Whether the selected runtime can run the HMI gateway (the Procerion runtime).
    pub(crate) fn has_plc_hmi(&self) -> bool {
        self.package.as_ref().is_some_and(|package| package.id == "org.procerion.runtime")
    }

    /// The HMI-on-the-PLC settings; the caller draws the card and its title.
    fn plc_hmi_ui(&mut self, ui: &mut egui::Ui) {
        if !self.has_plc_hmi() {
            return;
        }
        let mut settings = self.plc_hmi.clone();
        let mut enabled = settings.is_some();
        if ui
            .checkbox(&mut enabled, crate::i18n::tr("Run the HMI gateway on the PLC"))
            .on_hover_text(crate::i18n::tr("The next upload sends the project's visualizations, and the runtime (v0.17.0 or newer) starts the HMI gateway beside itself."))
            .changed()
        {
            settings = enabled.then(Default::default);
        }
        let mut action = None;
        if let Some(settings) = &mut settings {
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Port"));
                ui.add(egui::DragValue::new(&mut settings.port).range(1024..=65535));
            });
            ui.checkbox(&mut settings.writes, crate::i18n::tr("The HMIs may write to the program"))
                .on_hover_text(crate::i18n::tr("Buttons and inputs write only what the design declares, within its limits, and the runtime logs every write."));
            let host = crate::plc_hmi::endpoint_host(&self.endpoint).unwrap_or_else(|| "<PLC>".into());
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::i18n::tr("Panels open"));
                let scheme = crate::plc_services::web_scheme(&self.endpoint, self.snapshot.as_ref().map(|s| s.version.as_str()));
                ui.monospace(format!("{scheme}://{host}:{}/", settings.port));
            });
            if let Err(error) = &self.plc_hmi_hmis {
                ui.colored_label(crate::theme::warning(), error);
            }
            let service = self
                .snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.services.iter().find(|service| service.name == crate::plc_hmi::SERVICE));
            if let Some(service) = service {
                let state = match service.state {
                    plc_runtime_client::ServiceState::Running => crate::i18n::tr("running"),
                    _ => crate::i18n::tr("restarting"),
                };
                ui.label(crate::i18n::format("HMI gateway: {} · restarts: {}", &[state, &service.restarts.to_string()]));
                if !service.message.is_empty() {
                    crate::theme::note(ui, &service.message);
                }
            }
            let connected = self.snapshot.as_ref().is_some_and(|snapshot| crate::plc_hmi::supported(&snapshot.version));
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(connected && !self.busy(), egui::Button::new(crate::i18n::tr("Show access token"))).clicked() {
                    action = Some(false);
                }
                if ui.add_enabled(connected && !self.busy(), egui::Button::new(crate::i18n::tr("New access token…"))).clicked() {
                    self.plc_hmi_renew = true;
                }
            });
            if self.plc_hmi_renew {
                ui.colored_label(crate::theme::warning(), crate::i18n::tr("Every panel must then type the new token. Make a new one?"));
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Make a new token")).clicked() {
                        action = Some(true);
                        self.plc_hmi_renew = false;
                    }
                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                        self.plc_hmi_renew = false;
                    }
                });
            }
            let mut hide = false;
            match &self.plc_hmi_token {
                Some(Ok(token)) => {
                    ui.horizontal_wrapped(|ui| {
                        ui.monospace(token);
                        if ui.button(crate::i18n::tr("Copy")).clicked() {
                            ui.ctx().copy_text(token.clone());
                        }
                        hide = ui.button(crate::i18n::tr("Hide")).clicked();
                    });
                }
                Some(Err(error)) => {
                    ui.colored_label(crate::theme::error(), error);
                }
                None => {}
            }
            if hide {
                self.plc_hmi_token = None;
            }
            if !connected {
                crate::theme::note(ui, crate::i18n::tr("Connect to a runtime v0.17.0 or newer to see the panels' access token."));
            }
        }
        self.plc_hmi = settings;
        if let Some(renew) = action {
            self.plc_hmi_token = None;
            self.send(Action::HmiToken(renew));
        }
    }
    /// The couplers' file in the program package: `fieldbus.json` for a runtime that reads it
    /// (or when only it can name the couplers), else `io.json`.
    fn coupler_file(&self) -> Result<Option<(String, String)>, String> {
        let fieldbus = self.fieldbus_required
            || self
                .snapshot
                .as_ref()
                .is_some_and(|s| s.capabilities.fieldbus.iter().any(|p| p == "modbus"));
        // A coupler only fieldbus.json can name, and a connected runtime too old to read it
        // (before v0.10.0): say so before building, not after the upload is refused.
        if self.fieldbus_required && self.fieldbus_package.is_some() {
            if let Some(snapshot) = self.snapshot.as_ref().filter(|s| s.capabilities.fieldbus.is_empty()) {
                return Err(crate::i18n::format(
                    "Den tilkoblede runtimen ({}) kan ikke ta imot koblere fra andre produsenter enn WAGO (fieldbus.json, runtime v0.10.0 eller nyere). Oppdater runtimen, eller sett adresseområdet til slike koblere til 0 i enhetsvisningen.",
                    &[&snapshot.version],
                ));
            }
        }
        // A Modbus field device with points needs runtime v0.52.0.
        if let (Some(Ok(json)), Some(snapshot)) = (&self.fieldbus_package, self.snapshot.as_ref()) {
            if crate::field_points::has_points(json)
                && !crate::plc_services::version_at_least(&snapshot.version, &[0, 52, 0])
            {
                return Err(crate::i18n::format(
                    "Den tilkoblede runtimen ({}) kan ikke lese feltenheter med punkter (runtime v0.52.0 eller nyere). Oppdater runtimen, eller sett adresseområdet til feltenheten til 0 i enhetsvisningen.",
                    &[&snapshot.version],
                ));
            }
            if crate::field_points::has_serial_line(json)
                && !crate::plc_services::version_at_least(&snapshot.version, &[0, 53, 0])
            {
                return Err(crate::i18n::format(
                    "Den tilkoblede runtimen ({}) kan ikke kjøre Modbus RTU-feltenheter (runtime v0.53.0 eller nyere). Oppdater runtimen.",
                    &[&snapshot.version],
                ));
            }
            if crate::field_points::has_identified_coupler(json)
                && !crate::plc_services::version_at_least(&snapshot.version, &[0, 54, 0])
            {
                return Err(crate::i18n::format(
                    "Den tilkoblede runtimen ({}) kan ikke kjøre Weidmüller UR20-koblere (runtime v0.54.0 eller nyere). Oppdater runtimen.",
                    &[&snapshot.version],
                ));
            }
            if crate::field_points::has_bacnet(json)
                && !crate::plc_services::version_at_least(&snapshot.version, &[0, 55, 0])
            {
                return Err(crate::i18n::format(
                    "Den tilkoblede runtimen ({}) kan ikke kjøre BACnet/IP-enheter (runtime v0.55.0 eller nyere). Oppdater runtimen.",
                    &[&snapshot.version],
                ));
            }
            if crate::eip_view::has_eip(json)
                && !crate::plc_services::version_at_least(&snapshot.version, &[0, 57, 0])
            {
                return Err(crate::i18n::format(
                    "Den tilkoblede runtimen ({}) kan ikke kjøre EtherNet/IP-enheter (runtime v0.57.0 eller nyere). Oppdater runtimen.",
                    &[&snapshot.version],
                ));
            }
            if crate::eip_view::has_eip_without_config(json)
                && !crate::plc_services::version_at_least(&snapshot.version, &[0, 58, 0])
            {
                return Err(crate::i18n::format(
                    "Den tilkoblede runtimen ({}) kan ikke åpne en EtherNet/IP-forbindelse uten konfigurasjonsinstans (runtime v0.58.0 eller nyere). Oppdater runtimen, eller skriv en konfigurasjonsinstans.",
                    &[&snapshot.version],
                ));
            }
            if crate::field_points::has_bacnet_cov(json)
                && !crate::plc_services::version_at_least(&snapshot.version, &[0, 56, 0])
            {
                return Err(crate::i18n::format(
                    "Den tilkoblede runtimen ({}) kan ikke abonnere på endringer fra BACnet-enheter (COV, runtime v0.56.0 eller nyere). Oppdater runtimen, eller slå av «Verdier ved endring».",
                    &[&snapshot.version],
                ));
            }
        }
        let (name, package) = if fieldbus {
            ("fieldbus.json", &self.fieldbus_package)
        } else {
            ("io.json", &self.remote_io_package)
        };
        match package {
            Some(Ok(json)) => Ok(Some((name.into(), json.clone()))),
            Some(Err(error)) => Err(error.clone()),
            None => Ok(None),
        }
    }
    /// The protocols of couplers `io.json` cannot name that the connected runtime has no
    /// driver for, if it is connected and some are missing.
    pub fn missing_fieldbus(&self, couplers: &[crate::io_topology::Coupler]) -> Option<String> {
        let snapshot = self.snapshot.as_ref()?;
        let mut missing: Vec<&str> = couplers
            .iter()
            .filter(|c| (c.input_offset != 0 || c.output_offset != 0) && !c.is_wago_750_362())
            .map(|c| c.fieldbus_protocol())
            .filter(|p| !snapshot.capabilities.fieldbus.iter().any(|f| f == p))
            .collect();
        missing.sort_unstable();
        missing.dedup();
        (!missing.is_empty()).then(|| missing.join(", "))
    }
    /// Whether the connected runtime drives `protocol` from fieldbus.json (`capabilities.fieldbus`);
    /// None when no runtime status is known.
    pub fn drives(&self, protocol: &str) -> Option<bool> {
        let snapshot = self.snapshot.as_ref()?;
        Some(snapshot.capabilities.fieldbus.iter().any(|p| p == protocol))
    }
    /// Whether the connected runtime scans `protocol` (`bus.scan`, plugin API v1.14).
    pub fn can_scan(&self, protocol: &str) -> bool {
        self.snapshot.as_ref().is_some_and(|s| {
            s.capabilities.scan && s.capabilities.fieldbus.iter().any(|p| p == protocol)
        })
    }
    /// Asks the runtime to scan; the answer comes with [`Self::take_scan`].
    pub fn scan(&mut self, request: plc_runtime_client::bus::ScanRequest) {
        if self.busy() {
            return;
        }
        self.scanned = None;
        self.send(Action::Scan(request));
    }
    /// Whether the connected runtime sets devices up on `protocol` (`bus.configure`, v1.28).
    pub fn can_configure(&self, protocol: &str) -> bool {
        self.snapshot.as_ref().is_some_and(|s| s.capabilities.configure.iter().any(|p| p == protocol))
    }
    /// Asks the runtime to set a device up; the answer comes with [`Self::take_configured`].
    pub fn configure(&mut self, request: plc_runtime_client::bus::ConfigureRequest) {
        if self.busy() {
            return;
        }
        self.configured = None;
        self.send(Action::Configure(request));
    }
    /// The last device setting's answer, once.
    pub fn take_configured(&mut self) -> Option<Result<plc_runtime_client::bus::ConfigureResult, String>> {
        self.configured.take()
    }
    /// The last scan's answer, once.
    pub fn take_scan(&mut self) -> Option<Result<plc_runtime_client::bus::ScanResult, String>> {
        self.scanned.take()
    }
    /// Lists the connected device's own points for Watch (plugin API v1.12).
    pub fn list_points(&mut self) {
        if self.busy() {
            return;
        }
        self.send(Action::Points);
    }
    /// Whether the connected plugin can list the device's points.
    pub fn can_list_points(&self) -> bool {
        !self.busy() && self.snapshot.as_ref().is_some_and(|s| s.capabilities.points)
    }
    /// The number of points listed from the device, when the Watch symbols come from it.
    pub fn listed_points(&self) -> Option<usize> {
        self.artifact
            .as_ref()
            .filter(|a| a.zip.is_empty() && self.snapshot.as_ref().is_some_and(|s| s.capabilities.points))
            .map(|a| a.variables.len())
    }
    /// The latest status or error text.
    pub fn status_message(&self) -> &str {
        &self.message
    }
    /// The connected device's version text, if connected.
    pub fn connected_version(&self) -> Option<&str> {
        self.snapshot.as_ref().map(|s| s.version.as_str())
    }
    /// The device address as entered (also used by extension tools).
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }
    pub fn set_endpoint(&mut self, endpoint: &str) {
        self.endpoint = endpoint.into();
    }
    pub fn project_settings(&self) -> crate::profiles::Profile {
        crate::profiles::Profile {
            name: self.profile_name.clone(),
            adapter: self
                .package
                .as_ref()
                .map(|p| p.id.clone())
                .unwrap_or_default(),
            endpoint: self.endpoint.clone(),
            username: self.username.clone(),
            ca_path: self.ca_path.clone(),
            ca_pem: self.ca_pem.clone(),
            loopback_http: self.loopback_http,
            remember_password: self.remember_password,
        }
    }
    pub fn restore_settings(&mut self, profile: &crate::profiles::Profile) {
        self.profile_name = profile.name.clone();
        self.endpoint = profile.endpoint.clone();
        self.username = profile.username.clone();
        self.ca_path = profile.ca_path.clone();
        self.ca_pem = profile.ca_pem.clone();
        self.loopback_http = profile.loopback_http;
        self.remember_password = profile.remember_password;
        self.password.clear();
        self.password_confirm.clear();
    }
    pub fn can_build(&self) -> bool {
        !self.busy() && self.buildable()
    }
    /// Whether a build's package carries the project copy: the connected runtime keeps one.
    pub fn takes_project_copy(&self) -> bool {
        self.snapshot.as_ref().is_some_and(|s| s.capabilities.project_copy)
    }
    /// The text of the project for the next build's package (only kept when the runtime takes it).
    pub fn set_project_copy(&mut self, project: Option<String>) {
        self.project_copy = project.filter(|_| self.takes_project_copy());
    }
    /// A build the panel's own Build button asked for.
    pub fn take_build_request(&mut self) -> Option<String> {
        self.build_request.take()
    }
    /// Asks the PLC for the project copy of the running program; the answer comes to
    /// [`Self::take_project_copy`].
    pub fn request_project_copy(&mut self) -> Result<(), String> {
        if !self.takes_project_copy() {
            return Err(crate::i18n::tr("Den tilkoblede runtimen har ingen prosjektkopi (Sammenlign med PLS-en krever runtime v0.88.0).").into());
        }
        if !self.allows(plc_runtime_client::users::Level::Engineer) {
            return Err(crate::i18n::tr("Brukeren din kan ikke hente prosjektkopien (krever rollen ingeniør).").into());
        }
        self.send(Action::ProjectCopy);
        Ok(())
    }
    pub fn take_project_copy(&mut self) -> Option<Result<plc_runtime_client::project_copy::ProjectCopy, String>> {
        self.project_copy_result.take()
    }
    /// The program id of the panel's last build.
    pub fn last_build_program(&self) -> Option<String> {
        self.artifact.as_ref().map(|artifact| artifact.md5.clone())
    }
    pub fn set_message(&mut self, message: String) {
        self.message = message;
    }
    /// Builds and, when the build succeeds, uploads it to the connected PLC.
    pub fn build_and_deploy_source(&mut self, source: String) {
        if let Some(refusal) = self.deploy_refusal() {
            self.message = refusal;
            return;
        }
        self.build_source(source);
        self.deploy_after_build = self.busy;
    }
    /// Why a build cannot go to the PLC now, if it cannot.
    pub fn deploy_refusal(&self) -> Option<String> {
        let Some(snapshot) = &self.snapshot else {
            return Some(crate::i18n::tr("Koble til PLS-en først: «Bygg og last opp» laster opp til den tilkoblede runtimen.").into());
        };
        if !snapshot.capabilities.deploy {
            return Some(crate::i18n::tr("Den tilkoblede runtimen tar ikke imot programmer.").into());
        }
        if !matches!(snapshot.state, RunState::Empty | RunState::Stopped | RunState::Running | RunState::Error) {
            return Some(crate::i18n::tr("Runtimen kan ikke ta imot et program nå.").into());
        }
        if !self.allows(plc_runtime_client::users::Level::Engineer) {
            return Some(crate::i18n::tr("Brukeren din kan ikke laste opp programmer (krever rollen ingeniør).").into());
        }
        None
    }
    pub fn build_source(&mut self, source: String) {
        self.deploy_after_build = false;
        self.watch_enabled = false;
        self.watch_values.clear();
        self.watch_trend.clear();
        self.watch_previous.clear();
        self.watch_updated = None;
        match self.package.as_ref().ok_or_else(|| crate::i18n::tr("Choose a PLC first: Add device in the project tree.").to_string()).and_then(|package| Ok((package.executable()?, package.toolchain().unwrap_or_default().to_owned()))) {
            Ok((compiler, toolchain)) => {
                let target = self.build_target();
                let mut package = match &self.knx {
                    Some(knx) => match knx.package_for(&source, &self.task) {
                        Ok(files) => files,
                        Err(error) => return self.build_error(error),
                    },
                    None => Vec::new(),
                };
                match self.coupler_file() {
                    Ok(Some(file)) => package.push(file),
                    Err(error) => return self.build_error(format!("Kobleroppsett: {error}")),
                    Ok(None) => {}
                }
                match self.plc_hmi_file() {
                    Ok(Some(file)) => package.push(file),
                    Err(error) => return self.build_error(error),
                    Ok(None) => {}
                }
                match self.plc_opcua_file() {
                    Ok(Some(file)) => package.push(file),
                    Err(error) => return self.build_error(error),
                    Ok(None) => {}
                }
                if let Err(error) = self.profile_check().and_then(|_| self.debug_check()) {
                    return self.build_error(error);
                }
                match self.plc_services_file() {
                    Ok(Some(file)) => package.push(file),
                    Err(error) => return self.build_error(error),
                    Ok(None) => {}
                }
                match self.black_box_file() {
                    Ok(Some(file)) => package.push(file),
                    Err(error) => return self.build_error(error),
                    Ok(None) => {}
                }
                let services = match self.extension_services(&source) {
                    Ok(services) => services,
                    Err(error) => return self.build_error(error),
                };
                match self.symbols_file(&source, &services) {
                    Ok(Some(file)) => package.push(file),
                    Err(error) => return self.build_error(error),
                    Ok(None) => {}
                }
                package.extend(self.alarms_file());
                match self.recipes_file() {
                    Ok(Some(file)) => package.push(file),
                    Err(error) => return self.build_error(error),
                    Ok(None) => {}
                }
                match self.data_sources_file() {
                    Ok(Some(file)) => package.push(file),
                    Err(error) => return self.build_error(error),
                    Ok(None) => {}
                }
                match Self::services_file(&services) {
                    Ok(Some(file)) => package.push(file),
                    Err(error) => return self.build_error(error),
                    Ok(None) => {}
                }
                // Last, as in the runtime's list of package files.
                if let Some(project) = self.project_copy.take().filter(|_| self.takes_project_copy()) {
                    package.push((plc_runtime_client::project_copy::FILE.into(), project));
                }
                self.send(Action::Build(source, self.task.clone(), self.runtime_io.clone(), compiler, toolchain, target, package))
            }
            Err(error) => self.message = error,
        }
    }
    /// A build of `source` exactly as Build would run it (compiler, toolchain, target, task, I/O,
    /// KNX), to run on another thread without changing the panel: the assistant's trial build.
    /// The result is not kept, so the user's own last build, Watch and upload stay as they are.
    pub fn trial_build(
        &self,
        source: String,
    ) -> Result<impl FnOnce() -> Result<crate::build::Artifact, String> + Send + 'static, String> {
        let package = self.package.as_ref().ok_or_else(|| crate::i18n::tr("Choose a PLC first: Add device in the project tree.").to_string())?;
        let compiler = package.executable()?;
        let toolchain = package.toolchain().unwrap_or_default().to_owned();
        let target = self.build_target();
        let mut files = match &self.knx {
            Some(knx) => knx.package_for(&source, &self.task)?,
            None => Vec::new(),
        };
        match self.coupler_file() {
            Ok(Some(file)) => files.push(file),
            Err(error) => return Err(format!("Coupler setup: {error}")),
            Ok(None) => {}
        }
        if let Some(file) = self.plc_hmi_file()? {
            files.push(file);
        }
        if let Some(file) = self.plc_opcua_file()? {
            files.push(file);
        }
        self.profile_check()?;
        if let Some(file) = self.plc_services_file()? {
            files.push(file);
        }
        if let Some(file) = self.black_box_file()? {
            files.push(file);
        }
        let services = self.extension_services(&source)?;
        if let Some(file) = self.symbols_file(&source, &services)? {
            files.push(file);
        }
        files.extend(self.alarms_file());
        if let Some(file) = self.recipes_file()? {
            files.push(file);
        }
        if let Some(file) = self.data_sources_file()? {
            files.push(file);
        }
        if let Some(file) = Self::services_file(&services)? {
            files.push(file);
        }
        let task = self.task.clone();
        let runtime_io = self.runtime_io.clone();
        Ok(move || {
            crate::build::compile_with_toolchain(source, task, runtime_io, &compiler, &toolchain, target, files, |_| {})
        })
    }

    /// What a test run needs (Studio 0.999.334): the compiler plugin and its toolchain, to build
    /// for this PC, and the runtime that runs the test.
    pub fn test_tools(&self) -> Result<(std::path::PathBuf, String, std::path::PathBuf), String> {
        let package = self.package.as_ref().ok_or_else(|| crate::i18n::tr("Choose a PLC first: Add device in the project tree.").to_string())?;
        let runtime = crate::simulation::find_runtime(Some(&package.directory)).ok_or_else(|| {
            crate::i18n::tr("Tester kjører på Procerion-runtimen, og den finnes ikke for denne PC-en i pakken.").to_owned()
        })?;
        let compiler = package.executable()?;
        let toolchain = package.toolchain().unwrap_or_default().to_owned();
        Ok((compiler, toolchain, runtime))
    }

    /// The platform to build for: the connected runtime's, else the controller's in the device
    /// tree, else the one the last build was for (none: this PC).
    pub fn build_target(&self) -> Option<String> {
        self.snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.target.clone())
            .or_else(|| self.device_target.clone())
            .or_else(|| self.artifact.as_ref().and_then(|a| a.target.clone()))
    }
    /// Sets where the last build is remembered; when it changes (a project was opened) and
    /// there is no build yet, the remembered one is used, so Watch works without building.
    pub fn set_build_memory(&mut self, key: Option<String>) {
        if self.build_memory == key {
            return;
        }
        self.build_memory = key;
        if let (Some(artifact), Some(key)) = (&self.artifact, &self.build_memory) {
            // Built before the project was saved (or saved under a new name): remember it there.
            let _ = crate::build::remember(key, artifact);
            return;
        }
        if self.busy {
            return;
        }
        if let Some(artifact) = self.build_memory.as_deref().and_then(crate::build::recall) {
            self.build_log = artifact.log.clone();
            self.message = format!("Forrige bygg er hentet ({} variabler i Watch). Bygg på nytt hvis programmet er endret.", artifact.variables.len());
            self.artifact = Some(artifact);
        }
    }
    #[cfg(test)]
    /// A connected runtime with its users and certificates, for previews of those cards.
    pub(crate) fn show_cards_for_test(&mut self, snapshot: plc_runtime_client::Snapshot, users: serde_json::Value, certificates: serde_json::Value) {
        self.users.fill_for_test(users);
        self.certificates.fill_for_test(certificates);
        self.snapshot = Some(snapshot);
    }
    #[cfg(test)]
    pub(crate) fn answer_project_copy_for_test(
        &mut self,
        snapshot: plc_runtime_client::Snapshot,
        copy: Result<plc_runtime_client::project_copy::ProjectCopy, String>,
    ) {
        self.snapshot = Some(snapshot);
        self.project_copy_result = Some(copy);
    }
    #[cfg(test)]
    pub(crate) fn message_for_test(&self) -> &str {
        &self.message
    }
    #[cfg(test)]
    pub(crate) fn project_copy_for_test(&self) -> Option<&str> {
        self.project_copy.as_deref()
    }
    #[cfg(test)]
    pub(crate) fn set_busy_for_test(&mut self, busy: bool) {
        self.busy = busy;
    }
    #[cfg(test)]
    pub(crate) fn set_build_snapshot_for_test(&mut self, source: String) {
        self.build_input = source;
    }
    pub fn invalidate_build_locations(&mut self) {
        self.build_input.clear();
    }
    pub fn build_contains_source(&self, name: &str, object: usize, source: &str) -> bool {
        self.build_contains_entry(name, Some(object), source)
    }
    pub fn build_contains_entry(&self, name: &str, object: Option<usize>, source: &str) -> bool {
        let marker = crate::build_diagnostics::marker(name, object);
        let Some((_, entry)) = self.build_input.split_once(&marker) else {
            return false;
        };
        let Some(remainder) = entry.strip_prefix(source) else {
            return false;
        };
        remainder.starts_with("\n(* @procerion-end-source *)\n")
    }
    pub fn build_output(
        &mut self,
        ui: &mut egui::Ui,
    ) -> Option<crate::build_diagnostics::Diagnostic> {
        let mut selected = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::i18n::tr("S\u{00f8}k i byggelogg"));
            ui.add(crate::theme::field(&mut self.build_filter).desired_width(222.));
            if ui
                .add_enabled(
                    !self.build_log.is_empty(),
                    egui::Button::new(crate::i18n::tr("Kopier hele byggeloggen")),
                )
                .clicked()
            {
                ui.ctx().copy_text(self.build_log.clone());
            }
        });
        let rows = crate::build_output::rows(&self.build_log, &self.build_filter);
        crate::theme::note(ui, crate::i18n::format(
            "Synlige logglinjer: {} / {}",
            &[
                &rows.len().to_string(),
                &self.build_log.lines().count().to_string(),
            ],
        ));
        if rows.is_empty() {
            ui.weak(crate::i18n::tr("Ingen logglinjer samsvarer med filteret."));
        }
        egui::ScrollArea::vertical()
            .id_salt("build-output-lines")
            .show(ui, |ui| {
                for row in rows {
                    match row {
                        crate::build_output::Row::Diagnostic(issue) => {
                            if ui
                                .link(format!(
                                    "{}:{}:{} - {}",
                                    issue.source, issue.line, issue.column, issue.message
                                ))
                                .clicked()
                            {
                                selected = Some(issue);
                            }
                        }
                        crate::build_output::Row::Text(line) => {
                            ui.monospace(line);
                        }
                    }
                }
            });
        selected
    }
    /// The tasks that call `program` (`None` for the Main page: every task with calls).
    pub fn bound_tasks(&self, program: Option<&str>) -> Vec<crate::task::Task> {
        self.task
            .tasks()
            .into_iter()
            .filter(|task| match program {
                Some(program) => task.calls.iter().any(|call| call.program.eq_ignore_ascii_case(program)),
                None => task.calls.iter().any(|call| call.program == "@main"),
            })
            .collect()
    }
    /// `program` is the open program object, `None` on the Main page.
    /// `extra` stands after the task, such as the number of messages.
    pub fn editor_build_ui(
        &mut self,
        ui: &mut egui::Ui,
        source: &str,
        program: Option<&str>,
        extra: impl FnOnce(&mut egui::Ui),
    ) {
        let supported = self.buildable();
        let bound = self.bound_tasks(program);
        let binding = self.task.has_calls().then(|| {
            let calls = self
                .task
                .tasks()
                .iter()
                .filter(|task| !task.calls.is_empty())
                .map(|task| {
                    let mut lines = vec![format!("{} · {} · P{}", task.name, task_timing_text(task), task.priority)];
                    lines.extend(task.calls.iter().map(|call| {
                        format!("    {}: {}", call.instance, if call.program == "@main" { "Main" } else { &call.program })
                    }));
                    lines.join("\n")
                })
                .collect::<Vec<_>>()
                .join("\n");
            let label = if bound.is_empty() {
                crate::i18n::tr("not called by any task").to_string()
            } else {
                bound
                    .iter()
                    .map(|task| format!("{} · {} · P{}", task.name, task_timing_text(task), task.priority))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let calls = format!("{} {}\n{calls}", self.task.entries().len(), crate::i18n::tr("programkall"));
            (label, calls)
        });
        let mut about = match &binding {
            Some((_, calls)) => calls.clone(),
            None => crate::i18n::tr("No task calls a program yet, so a build runs the open program alone, this often. Choose the programs and how often they run under Task configuration.").to_owned(),
        };
        if let Some(config) = self.runtime_io.as_ref().filter(|config| config.enabled) {
            about.push('\n');
            about.push_str(&crate::i18n::format("Runtime I/O included: {}", &[&(config.summary()).to_string()]));
        }
        let ready = supported
            && !self.busy()
            && self.allows(plc_runtime_client::users::Level::Engineer)
            && self.artifact.as_ref().is_some_and(|a| a.source == source && a.task == self.task && a.runtime_io == self.runtime_io)
            // Whether a running program may be replaced is the plugin's decision
            // (OpenPLC refuses with "stop the runtime first").
            && self.snapshot.as_ref().is_some_and(|s| {
                // Also after a fault: the Procerion runtime starts a deployed program again
                // after its watchdog stopped one.
                s.capabilities.deploy && matches!(s.state, RunState::Empty | RunState::Stopped | RunState::Running | RunState::Error)
            });
        let changed = self.artifact.as_ref().is_some_and(|a| a.source != source || a.task != self.task);
        let add_to = binding.as_ref().map(|_| self.task.name.clone());
        let task = binding.map(|(label, _)| label).unwrap_or_else(|| {
            let timing = match (program, bound.first()) {
                (Some(_), Some(task)) => task_timing_text(task),
                _ => format!("{} ms", self.task.base_cycle_ms()),
            };
            crate::i18n::format("Task: {}", &[&timing])
        });
        // One low line: build and upload stand in the ribbon, the name on the tab.
        ui.horizontal(|ui| {
            crate::theme::flat(ui);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(14., 18.), egui::Sense::hover());
            crate::icons::paint(ui, egui::Rect::from_center_size(rect.center(), egui::vec2(13., 13.)), crate::icons::Icon::Task);
            ui.label(egui::RichText::new(task).small().color(crate::theme::muted())).on_hover_text(about);
            if let Some(task) = add_to.filter(|_| bound.is_empty() && (program.is_some() || self.main_written)) {
                let hint = crate::i18n::tr("A program runs only when a task calls it. This adds the call; change it under Task configuration.");
                if ui.link(egui::RichText::new(crate::i18n::format("Run it in {}", &[&task])).small()).on_hover_text(hint).clicked() {
                    self.task.add_call(0, program.unwrap_or("@main"), false);
                }
            }
            extra(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                procerion_ui::menu::button(ui, egui::RichText::new("ST").small(), |ui| {
                    egui::ScrollArea::both().max_height(300.).show(ui, |ui| { ui.monospace(source); });
                })
                .response
                .on_hover_text(crate::i18n::tr("The ST the build is made of"));
                // Built, and not on the PLC yet.
                let runs = self.snapshot.as_ref().is_some_and(|s| s.state == RunState::Running)
                    && self.running_build.as_ref().zip(self.artifact.as_ref()).is_some_and(|((md5, _), built)| *md5 == built.md5);
                if ready
                    && !runs
                    && ui
                        .add(egui::Button::new(egui::RichText::new(crate::i18n::tr("Last opp bygg og start")).small().color(crate::theme::accent())))
                        .clicked()
                {
                    self.watch_enabled = false;
                    self.watch_values.clear();
                    self.watch_trend.clear();
                    self.watch_previous.clear();
                    self.upload(self.artifact.clone().unwrap());
                }
                if changed {
                    crate::theme::pill(ui, crate::i18n::tr("Changed since the build"), crate::theme::warning())
                        .on_hover_text(crate::i18n::tr("Programmet er endret etter bygging. Bygg på nytt før opplasting."));
                }
                if self.busy() {
                    ui.add(egui::Spinner::new().size(12.));
                }
                if !self.message.is_empty() {
                    let message = crate::i18n::tr(&self.message).to_owned();
                    ui.add(egui::Label::new(egui::RichText::new(&message).small().color(crate::theme::muted())).truncate())
                        .on_hover_text(message);
                }
            });
        });
    }
    /// The Watch panel. `pop_out`: offer the button that opens Watch in a window of its own;
    /// returns true when it was pressed.
    pub fn watch_ui(&mut self, ui: &mut egui::Ui, pop_out: bool) -> bool {
        if let Some(artifact)=&self.artifact { self.watch_trend.configure(&artifact.variables,&artifact.md5); }
        use crate::watch_format::Format;
        let beside = self.preview_reads() || self.open_programs().next().is_some();
        if self.watch_selection.paths.is_empty() && !beside {
            self.watch_enabled = false;
        }
        let available = self.can_read_variables()
            && self
                .artifact
                .as_ref()
                .is_some_and(|a| !a.variables.is_empty());
        let force_program = self
            .artifact
            .as_ref()
            .map(|artifact| artifact.md5.clone())
            .filter(|md5| *md5 == self.watch_program && self.can_force());
        let mut popped_out = false;
        // One toolbar: reading, display, export and force on the left, the status on the right.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            let has_paths = !self.watch_selection.paths.is_empty();
            let live = self.watch_enabled;
            if crate::icons::tool_toggle(
                ui,
                available && (has_paths || beside),
                live,
                if live { "pause" } else { "play" },
                if live { "Pause løpende lesing" } else { "Les verdier løpende (bare lesing)" },
            )
            .clicked()
            {
                self.watch_enabled = !live;
            }
            if crate::icons::tool(ui, available && !self.busy() && has_paths, "read-once", "Les én gang").clicked() {
                if let Some(artifact) = self
                    .artifact
                    .as_ref()
                    .and_then(|a| self.watch_selection.request(a))
                {
                    self.watch_enabled = false;
                    self.send(Action::Watch(artifact));
                }
            }
            ui.separator();
            egui::ComboBox::from_id_salt("watch-interval")
                .width(64.)
                .selected_text(format!("{} ms", self.watch_interval_ms))
                .show_ui(ui, |ui| {
                    for ms in [100, 250, 500, 1000, 2000, 5000] {
                        ui.selectable_value(&mut self.watch_interval_ms, ms, crate::i18n::format("{} ms", &[&ms.to_string()]));
                    }
                })
                .response
                .on_hover_text(crate::i18n::tr("Oppdateringsintervall"));
            let formats = [
                (Format::Decimal, "Dec", "Decimal"),
                (Format::Hex, "Hex", "Hex · 16#"),
                (Format::Binary, "Bin", "Binary · 2#"),
            ];
            egui::ComboBox::from_id_salt("watch-format")
                .width(48.)
                .selected_text(
                    formats
                        .iter()
                        .find(|(format, _, _)| *format == self.watch_format)
                        .unwrap()
                        .1,
                )
                .show_ui(ui, |ui| {
                    for (format, _, label) in formats {
                        ui.selectable_value(&mut self.watch_format, format, label);
                    }
                })
                .response
                .on_hover_text(crate::i18n::tr("Tallformat"));
            ui.separator();
            if crate::icons::tool(
                ui,
                self.watch_updated.is_some() && has_paths,
                "export",
                "Eksporter Watch CSV …",
            )
            .clicked()
            {
                if let (Some(artifact), Some(updated)) = (&self.artifact, self.watch_updated) {
                    let text = crate::watch_export::csv(
                        &artifact.md5,
                        updated.elapsed().as_secs_f32(),
                        &artifact.variables,
                        &self.watch_selection.paths,
                        &self.watch_values,
                    );
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("CSV", &["csv"])
                        .set_file_name("watch.csv")
                        .save_file()
                    {
                        self.message = match crate::project_backup::write(&path, &text) {
                            Ok(()) => crate::i18n::tr("Watch-eksport lagret.").into(),
                            Err(error) => format!("CSV: {error}"),
                        };
                    }
                }
            }
            let symbols = self.artifact.as_ref().filter(|a| !a.variables.is_empty());
            let runtime_id = self.package.as_ref().map(|package| package.id.clone());
            if crate::icons::tool(
                ui,
                symbols.is_some() && runtime_id.is_some(),
                "symbols",
                "Export symbol table…",
            )
            .on_hover_text(crate::i18n::tr(
                "Symbols of this build for procerion-hmi-gateway --symbols. \
                 Rebuild and export again after the program changes.",
            ))
            .clicked()
            {
                if let Some(artifact) = symbols {
                    let table = plc_runtime_client::SymbolTable {
                        schema_version: 1,
                        runtime: runtime_id.clone().unwrap_or_default(),
                        program: artifact.md5.clone(),
                        symbols: plc_studio::watch_data::symbols(&artifact.variables),
                        retained: artifact.retained.clone(),
                    };
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Symbol table", &["json"])
                        .set_file_name("symbols.json")
                        .save_file()
                    {
                        self.message = match serde_json::to_string_pretty(&table)
                            .map_err(|error| error.to_string())
                            .and_then(|text| crate::project_backup::write(&path, &text))
                        {
                            Ok(()) => format!("Symbol table saved to {}", path.display()),
                            Err(error) => format!("Symbol table: {error}"),
                        };
                    }
                }
            }
            // The graph is for a runtime without the scope, or while something is drawn in it.
            if self.graph_wanted()
                && crate::icons::tool_toggle(ui, true, self.watch_graph, "graph", "Graph beside the list").clicked()
            {
                self.watch_graph = !self.watch_graph;
            }
            if force_program.is_some() || self.forces.active().next().is_some() {
                ui.separator();
                let warning = crate::i18n::tr(
                    "Force overstyrer programmet til variabelen frigis, også om Studio kobles fra.",
                );
                if crate::icons::tool_toggle(
                    ui,
                    self.allows(plc_runtime_client::users::Level::Engineer),
                    self.forces.enabled,
                    "force",
                    "Tillat force for denne tilkoblingen",
                )
                .on_hover_text(warning)
                .clicked()
                {
                    self.forces.enabled = !self.forces.enabled;
                }
                if self.forces.enabled {
                    ui.colored_label(crate::theme::warning(), crate::i18n::tr("Force på"))
                        .on_hover_text(warning);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button(crate::i18n::tr("Skop"))
                    .on_hover_text(crate::i18n::tr("Every cycle recorded by the runtime on its own clock, with cursors and zoom."))
                    .clicked()
                {
                    self.scope_requested = true;
                }
                if pop_out
                    && crate::icons::tool(
                        ui,
                        true,
                        "pop-out",
                        "Watch in a window of its own, for example on another screen.",
                    )
                    .clicked()
                {
                    popped_out = true;
                }
                if self.watch_skipped > 0 {
                    ui.colored_label(
                        crate::theme::warning(),
                        format!("{} {}", self.watch_skipped, crate::i18n::tr("samplinger tapt")),
                    )
                    .on_hover_text(crate::i18n::tr(
                        "Runtimen rakk ikke alle samplingene. Korte pulser kan mangle i Watch og trend.",
                    ));
                }
                let active = self.watch_enabled && self.snapshot.is_some();
                let mut parts = Vec::new();
                if let Some(updated) = self.watch_updated {
                    parts.push(crate::i18n::format(
                        "Sist lest for {} sekunder siden · {}",
                        &[
                            &format!("{:.1}", updated.elapsed().as_secs_f32()),
                            crate::i18n::tr(if active { "aktiv" } else { "pauset / historiske verdier" }),
                        ],
                    ));
                }
                if let Some(subscription) = &self.watch_subscription {
                    parts.push(crate::i18n::format(
                        "{} · {} ms",
                        &[crate::i18n::tr("Abonnement"), &subscription.handle.interval_ms().to_string()],
                    ));
                }
                if !self.message.is_empty() {
                    parts.push(crate::i18n::tr(&self.message).to_string());
                }
                let status = parts.join(" · ");
                let mut hover = status.clone();
                if self.watch_subscription.is_some() {
                    hover.push('\n');
                    hover.push_str(crate::i18n::tr("Runtimen sender bare verdier som endres. Watch spør ikke selv."));
                }
                let dot = egui::RichText::new("●").color(if active {
                    crate::theme::success()
                } else {
                    crate::theme::muted()
                });
                // A narrow pane keeps the dot, or nothing, instead of drawing over the buttons.
                if ui.available_width() > 90. {
                    ui.add(
                        egui::Label::new(egui::RichText::new(status).small().color(crate::theme::muted()))
                            .truncate(),
                    )
                    .on_hover_text(hover.clone());
                }
                if ui.available_width() > 14. {
                    ui.label(dot).on_hover_text(hover);
                }
            });
        });
        if !available {
            ui.label(crate::i18n::tr("Bygg et ST-, FBD-, Ladder- eller SFC-program og koble til runtime for å bruke Watch. Program-ID må samsvare med bygget."));
        }
        if force_program.is_some() || self.forces.active().next().is_some() {
            let can_send = !self.busy() && self.snapshot.is_some();
            if let Some(command) = self.forces.ui(ui, &self.watch_values, can_send) {
                self.send_force(command);
            }
        }
        let force_program = force_program.filter(|_| self.forces.enabled);
        ui.separator();
        let mut release = None;
        self.watch_add_row(ui);
        let height = ui.available_height().max(150.);
        let graph = self.watch_graph && self.graph_wanted();
        if graph && ui.available_width() >= WATCH_COLUMNS_WIDTH {
            ui.columns(2, |panels| {
                self.watch_table(&mut panels[0], height, &force_program, &mut release);
                self.watch_trend.show(&mut panels[1]);
            });
        } else {
            if graph {
                self.watch_trend.show(ui);
                ui.separator();
            }
            self.watch_table(ui, ui.available_height().max(150.), &force_program, &mut release);
        }
        if let Some(command) = release {
            self.send_force(command);
        }
        popped_out
    }
    /// The graph is offered to a runtime without the scope, and while something is in it.
    fn graph_wanted(&self) -> bool {
        self.watch_trend.active() || self.watch_graph || (self.snapshot.is_some() && !self.scope_available())
    }
    /// The row above the Watch table: finding and adding variables, and the list's menu.
    fn watch_add_row(&mut self, ui: &mut egui::Ui) {
        let empty = Vec::new();
        let (variables, program) = self.artifact.as_ref().map_or((&empty, ""), |a| (&a.variables, a.md5.as_str()));
        let items: Vec<crate::variable_picker::Item> = variables
            .iter()
            .map(|v| crate::variable_picker::Item { path: &v.path, kind: &v.kind, chosen: self.watch_selection.paths.contains(&v.path) })
            .collect();
        let target = self.watch_trend.target();
        let mut picks = Vec::new();
        ui.horizontal_wrapped(|ui| {
            let width = (ui.available_width() - 20.).clamp(120., 380.);
            let hint = if items.is_empty() {
                crate::i18n::tr("Build the program to find its variables").to_owned()
            } else {
                crate::i18n::format("Add a variable: search all {} …", &[&items.len().to_string()])
            };
            picks.extend(crate::variable_picker::field(ui, ui.scope_id().with("watch-picker"), width, &hint, &items, program, target));
            if ui
                .add_enabled(!items.is_empty(), egui::Button::new(crate::i18n::tr("Choose variables…")))
                .on_hover_text(crate::i18n::tr("All of the program's variables in a window, to add many at once"))
                .clicked()
            {
                self.watch_browser.open = true;
            }
            procerion_ui::menu::button(ui, crate::i18n::tr("List"), |ui| {
                if ui
                    .add_enabled(!items.is_empty(), egui::Button::new(crate::i18n::tr("Add the open program's variables")))
                    .clicked()
                {
                    self.watch_open_program = true;
                    procerion_ui::menu::close(ui);
                }
                if ui
                    .add_enabled(self.watch_updated.is_some() && !self.watch_selection.paths.is_empty(), egui::Button::new(crate::i18n::tr("Copy the values (CSV)")))
                    .clicked()
                {
                    if let (Some(artifact), Some(updated)) = (&self.artifact, self.watch_updated) {
                        ui.ctx().copy_text(crate::watch_export::csv(&artifact.md5, updated.elapsed().as_secs_f32(), &artifact.variables, &self.watch_selection.paths, &self.watch_values));
                    }
                    procerion_ui::menu::close(ui);
                }
                ui.separator();
                self.watch_selection.menu(ui);
            });
            if self.watch_selection.paths.len() > 12 {
                ui.separator();
                ui.add(
                    crate::theme::field(&mut self.watch_filter)
                        .id_salt("watch-table-filter")
                        .desired_width(182.)
                        .hint_text(crate::theme::hint(crate::i18n::tr("Filtrer Watch-tabellen …"))),
                );
                if !self.watch_filter.is_empty() && ui.small_button("×").on_hover_text(crate::i18n::tr("Tøm filter")).clicked() {
                    self.watch_filter.clear();
                }
            } else {
                self.watch_filter.clear();
            }
        });
        let room = self.watch_selection.room();
        picks.extend(self.watch_browser.show(ui.ctx(), crate::i18n::tr("Choose variables for Watch"), &items, room, program, target));
        let (gone, new): (Vec<_>, Vec<_>) = picks.into_iter().partition(|p| p.chosen);
        for pick in gone {
            self.watch_selection.paths.remove(&pick.path);
        }
        if !new.is_empty() {
            let added = self.watch_add(new.into_iter().map(|p| (p.path, p.kind)).collect());
            self.watch_selection.say(added.err().unwrap_or_default());
        }
        if !self.watch_selection.message().is_empty() {
            crate::theme::note(ui, self.watch_selection.message());
        }
    }
    /// The Watch table: name, type, value, a small curve, and × to take the variable out.
    fn watch_table(&mut self, ui: &mut egui::Ui, height: f32, force_program: &Option<String>, release: &mut Option<crate::watch_force::Command>) {
        let Some(artifact) = &self.artifact else {
            crate::page::empty(
                ui,
                crate::icons::Icon::Trace,
                crate::i18n::tr("Ingen bygg lastet"),
                crate::i18n::tr("Bygg et ST-, FBD-, Ladder- eller SFC-program for å finne variablene."),
                None,
            );
            return;
        };
        if self.watch_selection.paths.is_empty() {
            if crate::page::empty(
                ui,
                crate::icons::Icon::Trace,
                crate::i18n::tr("Nothing in Watch yet"),
                crate::i18n::tr("Search above, or right-click a variable in a program and choose Add to Watch. Open programs show their values without Watch."),
                Some(crate::i18n::tr("Add the open program's variables")),
            ) {
                self.watch_open_program = true;
            }
            return;
        }
        let filter = self.watch_filter.trim().to_lowercase();
        let shown: Vec<&crate::build::Variable> = artifact
            .variables
            .iter()
            .filter(|v| self.watch_selection.paths.contains(&v.path))
            .filter(|v| filter.is_empty() || v.path.to_lowercase().contains(&filter) || v.kind.to_lowercase().contains(&filter))
            .collect();
        let known: std::collections::HashSet<&str> = artifact.variables.iter().map(|v| v.path.as_str()).collect();
        let missing: Vec<String> = self
            .watch_selection
            .paths
            .iter()
            .filter(|p| !known.contains(p.as_str()) && (filter.is_empty() || p.to_lowercase().contains(&filter)))
            .cloned()
            .collect();
        let reads = self.watch_reads();
        let waiting = shown.iter().filter(|v| !reads.contains(v.path.as_str())).count();
        if waiting > 0 {
            crate::theme::note(ui, crate::i18n::format(
                "{} of these are not read now: the open programs come first, and the runtime reads {} at a time.",
                &[&waiting.to_string(), &self.read_limit().to_string()],
            ));
        }
        let graph_wanted = self.graph_wanted();
        let target = self.watch_trend.target();
        const ROW: f32 = 26.;
        let mut remove = None;
        ui.spacing_mut().item_spacing.y = 0.;
        let bottom = ui.cursor().top() + height;
        // The columns take the table's width: the type and the curve only when there is room.
        let width = ui.available_width().min(ui.clip_rect().width());
        let kind_width = if width >= WATCH_TYPE_WIDTH { 90. } else { 0. };
        let curve_width = if width >= WATCH_CURVE_WIDTH { (width * 0.18).clamp(110., 220.) } else { 0. };
        let rest = (width - kind_width - curve_width - 30.).max(80.);
        let columns = [rest * 0.6, kind_width, rest * 0.4, curve_width, 30.];
        crate::theme::table_row(
            ui,
            &[
                crate::i18n::tr("Variabel"),
                if kind_width > 0. { crate::i18n::tr("Type") } else { "" },
                crate::i18n::tr("Verdi"),
                if curve_width > 0. { crate::i18n::tr("Curve") } else { "" },
                "",
            ],
            &columns,
            0,
            false,
            true,
        );
        let room = (bottom - ui.cursor().top()).max(ROW * 3.);
        egui::ScrollArea::vertical()
            .id_salt("watch-values-scroll")
            .max_height(room)
            .auto_shrink([false, true])
            .show_rows(ui, ROW, shown.len() + missing.len(), |ui, rows| {
                for index in rows {
                    let Some(&variable) = shown.get(index) else {
                        // In the list, but not in this build.
                        let path = &missing[index - shown.len()];
                        let row = crate::theme::table_row(ui, &[&crate::spelling::shown(path), "", crate::i18n::tr("Finnes ikke i dette bygget"), "", ""], &columns, index, false, false)
                            .on_hover_text(crate::i18n::tr("The latest build has no such variable. It stays in the list for a build that has it."));
                        if remove_button(ui, &row, path) {
                            remove = Some(path.clone());
                        }
                        continue;
                    };
                    let current = self.watch_values.get(&variable.path);
                    let previous = self.watch_previous.get(&variable.path);
                    let displayed = self.watch_format.display(&variable.kind, current.map(String::as_str).unwrap_or("—"));
                    let changed = matches!((current, previous), (Some(value), Some(old)) if value != old);
                    let forced = self.forces.is_forced(&variable.path);
                    let mut value = if changed { format!("● {displayed}") } else { displayed.clone() };
                    if forced {
                        value.push_str("  [F]");
                    }
                    let kind = if kind_width > 0. { variable.kind.as_str() } else { "" };
                    let row = crate::theme::table_row(ui, &[&crate::spelling::shown(&variable.path), kind, &value, "", ""], &columns, index, false, false);
                    if curve_width > 0. {
                        if let Some(points) = self.watch_history.get(&variable.path) {
                            let left = row.rect.left() + columns[..3].iter().sum::<f32>();
                            let area = egui::Rect::from_x_y_ranges(left + 6.0..=left + curve_width - 6., row.rect.top() + 5.0..=row.rect.bottom() - 5.);
                            curve(&ui.painter_at(area.expand(2.)), area, points, variable.kind == "BOOL");
                        }
                    }
                    let mut hover = format!("{} · {}", crate::spelling::shown(&variable.path), variable.kind);
                    if let (true, Some(previous)) = (changed, previous) {
                        hover.push_str(&format!("\n{}: {}", crate::i18n::tr("Forrige verdi"), self.watch_format.display(&variable.kind, previous)));
                    }
                    let response = row.interact(egui::Sense::click_and_drag()).on_hover_text(hover);
                    response.dnd_set_drag_payload(crate::watch_trend::Signal { path: variable.path.clone(), kind: variable.kind.clone(), program: artifact.md5.clone(), target });
                    if remove_button(ui, &response, &variable.path) {
                        remove = Some(variable.path.clone());
                    }
                    procerion_ui::menu::context(&response, |ui| {
                        if let Some(program) = &force_program {
                            if ui.button(crate::i18n::tr("Force verdi …")).clicked() {
                                self.forces.begin(program, variable.symbol(), current.cloned());
                                procerion_ui::menu::close(ui);
                            }
                        }
                        if forced && ui.button(crate::i18n::tr("Frigi force")).clicked() {
                            let selected = self.forces.active().filter(|f| f.symbol.path == variable.path).cloned().collect();
                            *release = Some(crate::watch_force::Command::Release(selected));
                            procerion_ui::menu::close(ui);
                        }
                        if ui.button(crate::i18n::tr("Add to scope")).clicked() {
                            if !self.scope.recording() {
                                self.scope.configure(Some(artifact));
                                self.scope.add(&variable.path, &variable.kind);
                            }
                            self.scope_requested = true;
                            procerion_ui::menu::close(ui);
                        }
                        if graph_wanted && ui.button(crate::i18n::tr("Add to graph")).clicked() {
                            self.watch_trend
                                .add(variable.path.clone(), variable.kind.clone());
                            self.watch_graph = true;
                            procerion_ui::menu::close(ui);
                        }
                        if let Some(id) = crate::extension_setup::offer_menu(ui, &variable.kind) {
                            self.offer_request = Some(crate::extension_setup::Chosen {
                                id,
                                name: variable.path.clone(),
                                owner: String::new(),
                                kind: variable.kind.clone(),
                            });
                        }
                        if ui.button(crate::i18n::tr("Kopier variabelnavn")).clicked() {
                            ui.ctx().copy_text(variable.path.clone());
                            procerion_ui::menu::close(ui);
                        }
                        if ui
                            .add_enabled(
                                current.is_some(),
                                egui::Button::new(crate::i18n::tr("Kopier vist verdi")),
                            )
                            .clicked()
                        {
                            ui.ctx().copy_text(displayed.clone());
                            procerion_ui::menu::close(ui);
                        }
                        ui.separator();
                        if ui.button(crate::i18n::tr("Remove from Watch")).clicked() {
                            remove = Some(variable.path.clone());
                            procerion_ui::menu::close(ui);
                        }
                    });
                }
            });
        if shown.is_empty() && missing.is_empty() {
            crate::theme::note(ui, crate::i18n::tr("Ingen Watch-variabler samsvarer med filteret."));
        }
        if let Some(path) = remove {
            self.watch_selection.paths.remove(&path);
        }
    }
    pub fn set_profile_name(&mut self, name: &str) {
        self.profile_name = name.into();
    }
    /// The colour and words of the PLC's state, for the tree's dot and the status bar.
    pub fn connection_mark(&self) -> (egui::Color32, &'static str) {
        match self.snapshot.as_ref().map(|s| &s.state) {
            Some(RunState::Running) => (crate::theme::success(), "▶ Tilkoblet · kjører"),
            Some(RunState::Error) => (crate::theme::error(), "● Tilkoblet · runtime-feil"),
            Some(RunState::Stopped) => (crate::theme::warning(), "■ Tilkoblet · stoppet"),
            Some(RunState::Empty) => (crate::theme::info(), "● Tilkoblet · tom runtime"),
            Some(_) => (crate::theme::info(), "● Tilkoblet · skifter tilstand"),
            None => (crate::theme::muted().gamma_multiply(0.6), "● Frakoblet"),
        }
    }
    pub fn status_badge(&self, ui: &mut egui::Ui) {
        // The connected runtime's version, so a lab test shows which build it runs.
        let version = self
            .snapshot
            .as_ref()
            .map(|s| format!(" · {}", s.version.trim_start_matches("procerion-")))
            .unwrap_or_default();
        let (color, label) = if self.busy() {
            (crate::theme::warning(), "● Arbeider …")
        } else if let Some(snapshot) = &self.snapshot {
            let label = match snapshot.state {
                RunState::Running => "▶ Tilkoblet · kjører",
                RunState::Stopped => "■ Tilkoblet · stoppet",
                RunState::Empty => "● Tilkoblet · tom runtime",
                RunState::Transitioning => "● Tilkoblet · skifter tilstand",
                _ => "● Tilkoblet · runtime-feil",
            };
            let color = if matches!(snapshot.state, RunState::Error) {
                crate::theme::error()
            } else {
                crate::theme::success()
            };
            (color, label)
        } else {
            (crate::theme::muted(), "● Frakoblet")
        };
        if let Some(text) = self.simulation_text() {
            ui.colored_label(crate::theme::info(), format!("◆ {text}"))
                .on_hover_text(crate::i18n::tr("The program runs on this PC with simulated I/O, not on the PLC."));
        }
        ui.colored_label(color, format!("{}{version}", crate::i18n::tr(label)))
            .on_hover_text(crate::i18n::format("{} · {} · sist bekreftede status", &[&self.profile_name.to_string(), &self.endpoint.to_string()]));
        if let Some(service) = self.services().iter().find(|s| s.state != plc_runtime_client::ServiceState::Running) {
            let text = if service.state == plc_runtime_client::ServiceState::Stopped { "· {} er stoppet" } else { "· {} startes på nytt" };
            ui.colored_label(crate::theme::warning(), crate::i18n::format(text, &[&service.name]))
                .on_hover_text(&service.message);
        }
    }
    /// The profile name and the saved profiles to load (one grid row's contents).
    fn profile_picker(&mut self, ui: &mut egui::Ui) {
        let Some(adapter) = self.package.as_ref().map(|p| p.id.clone()) else {
            return;
        };
        ui.horizontal(|ui| {
            ui.add(crate::theme::field(&mut self.profile_name).desired_width(FIELD));
            egui::ComboBox::from_id_salt("saved-plc-profiles").selected_text(crate::i18n::tr("Hent lagret PLS …")).show_ui(ui, |ui| {
                match crate::profiles::load() {
                    Ok(profiles) => for profile in profiles.into_iter().filter(|p| p.adapter == adapter) {
                        if ui.selectable_label(false, &profile.name).clicked() {
                            let mut profile = profile;
                            let embedded = profile.embed_ca(None);
                            self.profile_name = profile.name.clone();
                            self.endpoint = profile.endpoint.clone();
                            self.username = profile.username.clone();
                            self.ca_path = profile.ca_path.clone();
                            self.ca_pem = profile.ca_pem.clone();
                            self.loopback_http = profile.loopback_http;
                            self.remember_password = profile.remember_password;
                            self.password.clear();
                            self.password_confirm.clear();
                            self.probe = None;
                            self.milestone = None;
                            if profile.remember_password {
                                match profile.password() {
                                    Ok(password) => { self.password = password; self.message = crate::i18n::tr("Settings and password loaded.").into(); },
                                    Err(error) => self.message = crate::i18n::format("Settings loaded, but the password store answered: {}", &[&error]),
                                }
                            } else { self.message = crate::i18n::tr("PLC settings loaded.").into(); }
                            if let Err(error) = embedded {
                                self.message = format!("{} · CA: {error}", self.message);
                            }
                        }
                    },
                    Err(error) => { ui.label(error); },
                }
            });
        });
    }

    /// Saves the settings as a PLC profile.
    fn profile_save(&mut self, ui: &mut egui::Ui) {
        let Some(adapter) = self.package.as_ref().map(|p| p.id.clone()) else {
            return;
        };
        if ui.button(crate::i18n::tr("Lagre PLS-innstillinger")).clicked() {
            let profile = crate::profiles::Profile {
                name: self.profile_name.trim().into(), adapter,
                endpoint: self.endpoint.clone(), username: self.username.clone(),
                ca_path: self.ca_path.clone(), ca_pem: self.ca_pem.clone(), loopback_http: self.loopback_http,
                remember_password: self.remember_password,
            };
            self.message = match profile.save(&self.password) {
                Ok(()) => crate::i18n::tr("PLC settings saved. The password is kept only in the operating system's password store, and only when you choose it.").into(),
                Err(error) => crate::i18n::format("Saving failed: {}", &[&error]),
            };
        }
    }
    /// Whether the selected package builds with a toolchain whose source Studio checks.
    fn buildable(&self) -> bool {
        self.package
            .as_ref()
            .and_then(|package| package.toolchain())
            .is_some_and(|toolchain| {
                // The OpenPLC build script is for Windows; the Procerion toolchain is on all three.
                crate::build::TOOLCHAINS.contains(&toolchain) && (cfg!(windows) || toolchain != crate::build::TOOLCHAIN)
            })
    }
    /// Whether the selected package builds with the host's OpenPLC toolchain.
    pub(crate) fn openplc_toolchain(&self) -> bool {
        self.package
            .as_ref()
            .is_some_and(|package| package.toolchain() == Some(crate::build::TOOLCHAIN))
    }
    fn can_subscribe(&self, symbols: usize) -> bool {
        self.snapshot.as_ref().is_some_and(|snapshot| {
            let access = &snapshot.capabilities.variables;
            access.subscribe && symbols <= access.max_symbols as usize
        })
    }
    /// Keeps the Watch subscription in step with the selection and shows its values.
    /// Returns true when Watch is served by a subscription, so it must not poll.
    fn poll_subscription(&mut self) -> bool {
        let interval_ms = self.watch_interval_ms.min(u64::from(plc_runtime_client::MAX_INTERVAL_MS)) as u32;
        let wanted = self
            .artifact
            .as_ref()
            .filter(|_| self.watch_enabled && self.pending_action.is_none())
            .and_then(|artifact| self.watch_request(artifact))
            .filter(|artifact| self.can_subscribe(artifact.variables.len()));
        if self
            .watch_subscription
            .as_ref()
            .is_some_and(|s| !wanted.as_ref().is_some_and(|a| s.serves(a, interval_ms)))
        {
            self.watch_subscription = None;
            self.watch_unsubscribe = true;
        }
        if self.busy {
            // Another request is on its way (a status check can take seconds on a remote
            // controller): the subscription keeps delivering, so its values are still shown.
            if wanted.is_some() && self.watch_subscription.is_some() {
                self.show_subscription();
            }
            return wanted.is_some();
        }
        if self.watch_unsubscribe && self.watch_subscription.is_none() {
            self.watch_unsubscribe = false;
            if self.snapshot.is_some() {
                self.send(Action::Unsubscribe);
                return wanted.is_some();
            }
        }
        let Some(wanted) = wanted else {
            return false;
        };
        if self.watch_subscription.is_none() {
            if self
                .watch_resubscribe
                .is_some_and(|at| std::time::Instant::now() < at)
            {
                return true;
            }
            // Replaces any subscription the worker still holds.
            self.watch_unsubscribe = false;
            self.send(Action::Subscribe(wanted, interval_ms));
            return true;
        }
        self.show_subscription();
        true
    }
    /// Shows the latest values of the Watch subscription, or ends it after an error.
    fn show_subscription(&mut self) {
        let Some(subscription) = &mut self.watch_subscription else {
            return;
        };
        let state = subscription.handle.state();
        self.watch_skipped = state.skipped;
        if let Some(error) = state.ended {
            self.watch_subscription = None;
            if error.kind == Some(ErrorKind::IdentityMismatch) || !self.watch_enabled {
                self.fail(error);
                return;
            }
            // The subscription ended (a gap in its updates, a stopped program, a hiccup on a
            // remote link). Ask for the status, which fails and disconnects if the connection
            // is really gone, and subscribe again shortly instead of stopping Watch.
            self.message = crate::i18n::format(
                "The Watch subscription ended ({}). Subscribing again.",
                &[&error.message],
            );
            self.watch_resubscribe = Some(std::time::Instant::now() + Duration::from_secs(2));
            self.refresh_status();
            return;
        }
        let Some(values) = state.values else {
            return;
        };
        // Updates carry only changes, so unchanged values are shown again each interval to
        // keep the trend and the sample age like polling.
        let due = self
            .watch_updated
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(self.watch_interval_ms));
        if state.seq != subscription.seq || due {
            subscription.seq = state.seq;
            let program = subscription.artifact.md5.clone();
            let values = subscription
                .artifact
                .variables
                .iter()
                .zip(values)
                .map(|(variable, value)| (variable.path.clone(), value.display()))
                .collect();
            self.show_watch(program, values);
        }
    }
    fn show_watch(&mut self, program: String, values: std::collections::BTreeMap<String, String>) {
        if self.pending_action.is_some()
            || !self.artifact.as_ref().is_some_and(|artifact| artifact.md5 == program)
        {
            return;
        }
        self.watch_program = program;
        if let Some(artifact) = &self.artifact {
            if self.running_build.as_ref().is_none_or(|(md5, _)| *md5 != artifact.md5) {
                self.running_build = Some((artifact.md5.clone(), artifact.variables.clone()));
            }
            self.watch_trend
                .sample(std::time::Instant::now(), &values, &artifact.md5);
            // The curve on each row: numbers and BOOL of the list, the last ones.
            let list = &self.watch_selection.paths;
            self.watch_history.retain(|path, _| list.contains(path));
            for variable in artifact.variables.iter().filter(|v| list.contains(&v.path)) {
                let Some(value) = values.get(&variable.path).and_then(|text| crate::watch_trend::number(&variable.kind, text)) else { continue };
                let points = self.watch_history.entry(variable.path.clone()).or_default();
                points.push_back(value);
                if points.len() > HISTORY {
                    points.pop_front();
                }
            }
        }
        self.watch_previous = std::mem::replace(&mut self.watch_values, values);
        self.watch_updated = Some(std::time::Instant::now());
    }
    fn fail(&mut self, error: RpcError) {
        self.watch_enabled = false;
        self.deploying = None;
        // A runtime whose certificate nobody trusts yet: show it, so the user can trust it.
        let untrusted = self.ca_pem.is_empty()
            && self.endpoint.trim().starts_with("tls://")
            && error.message.contains("certificate");
        let trying = std::mem::take(&mut self.trying);
        if !trying.is_empty() {
            self.connection_requested = true;
            if error.kind == Some(ErrorKind::Authentication) {
                self.connection_focus = Some(ConnectionField::Password);
            } else {
                // The password was not what was wrong: it need not be written again.
                self.password = trying;
            }
        }
        if untrusted {
            self.fetch_certificate();
            self.message = crate::i18n::tr("Runtimens sertifikat er ikke betrodd ennå. Se sertifikatet og velg om du stoler på det.").into();
            return;
        }
        if error.ends_session() {
            self.snapshot = None;
        }
        self.message = if error.kind == Some(ErrorKind::IdentityMismatch) && self.snapshot.as_ref().is_some_and(|s| s.capabilities.points) {
            crate::i18n::tr("The device's application has changed. List the points again before Watch.").into()
        } else if error.kind == Some(ErrorKind::IdentityMismatch) {
            crate::i18n::tr("Runtime kjører et annet program enn dette bygget. Last opp bygget eller bygg på nytt før Watch.").into()
        } else {
            error.message
        };
        self.failure.clone_from(&self.message);
    }
    /// The connected runtime's `max_symbols` (at most 512), or 0 when none is connected.
    pub fn watch_symbol_limit(&self) -> usize {
        self.snapshot
            .as_ref()
            .map_or(0, |s| (s.capabilities.variables.max_symbols as usize).min(512))
    }
    fn can_read_variables(&self) -> bool {
        self.snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.capabilities.variables.read)
    }
    pub fn busy(&self) -> bool {
        (self.busy && !self.watch_inflight && !self.status_inflight) || self.pending_action.is_some()
    }
    /// The program id and readable variables of the latest successful build.
    /// The source of the latest build, to tell whether it is still the program's.
    pub fn built_source(&self) -> Option<&str> {
        self.artifact.as_ref().map(|artifact| artifact.source.as_str())
    }
    pub fn built_variables(&self) -> Option<(&str, &[plc_studio::watch_data::Variable])> {
        self.artifact
            .as_ref()
            .filter(|artifact| !artifact.variables.is_empty())
            .map(|artifact| (artifact.md5.as_str(), artifact.variables.as_slice()))
    }
    pub fn select_model(&mut self, entry: &plc_catalog::AvailableModel) {
        self.select(entry.package.clone());
        self.endpoint = entry.model.default_endpoint.clone();
        self.username = entry.model.default_username.clone();
        self.password.clear();
        self.ca_path.clear();
        self.ca_pem.clear();
        self.loopback_http = entry.model.allow_loopback_http;
    }
    pub fn select(&mut self, package: RuntimePackage) {
        if self.busy() || !self.leave_allowed() {
            return;
        }
        self.send(Action::Disconnect);
        self.watch_enabled = false;
        self.watch_values.clear();
        self.watch_trend.clear();
        self.watch_previous.clear();
        self.watch_updated = None;
        self.artifact = None;
        self.package = Some(package);
        self.snapshot = None;
        self.probe = None;
    }
    /// Connection changes and uploads leave Studio's forces in the runtime, so the first
    /// attempt only warns.
    fn leave_allowed(&mut self) -> bool {
        if let Err(warning) = self.forces.allow_leave() {
            self.message = warning;
            return false;
        }
        let context = crate::watch_force::Context {
            endpoint: &self.endpoint,
            runtime: self.package.as_ref().map_or("", |p| p.id.as_str()),
            user: &self.username,
        };
        if let Err(error) = self.forces.reset(&context) {
            self.message = format!("{} {error}", crate::i18n::tr("Revisjonsloggen kunne ikke skrives:"));
        }
        true
    }
    fn can_force(&self) -> bool {
        self.snapshot.as_ref().is_some_and(|snapshot| {
            let access = &snapshot.capabilities.variables;
            access.write
                && access.write_modes.contains(&WriteMode::Force)
                && access.write_modes.contains(&WriteMode::Release)
        })
    }
    fn send_force(&mut self, command: crate::watch_force::Command) {
        if let crate::watch_force::Command::Force(_, symbol, ..) = &command {
            if !self.carries(&symbol.kind) {
                self.message = crate::i18n::tr("The connected runtime cannot force STRING variables; update the runtime.").into();
                return;
            }
        }
        let context = crate::watch_force::Context {
            endpoint: &self.endpoint,
            runtime: self.package.as_ref().map_or("", |p| p.id.as_str()),
            user: &self.username,
        };
        match self.forces.request(command, &context) {
            Ok(requests) => {
                for (program, mode, targets) in requests {
                    self.send(Action::Write(program, mode, targets));
                }
            }
            Err(error) => self.message = error,
        }
    }
    /// Uploads a build the user asked for. To a runtime that can keep the values and runs a
    /// program, the user is asked first what happens with the values (online change).
    fn upload(&mut self, artifact: crate::build::Artifact) {
        let asks = self.snapshot.as_ref().is_some_and(|s| {
            s.capabilities.keep_values && matches!(s.state, RunState::Running | RunState::Stopped | RunState::Error)
        });
        if !asks {
            self.send(Action::Deploy(artifact, false));
            return;
        }
        let preview = self
            .running_build
            .as_ref()
            .map(|(_, running)| crate::online_change::preview(running, &artifact.variables));
        self.online_change = Some(crate::online_change::Pending { artifact, preview });
    }
    /// The question about the values of an upload; drawn every frame by the window owner.
    pub fn online_change_window(&mut self, ctx: &egui::Context) {
        let Some(pending) = &self.online_change else {
            return;
        };
        if let Some(choice) = crate::online_change::window(ctx, pending) {
            self.answer_online_change(choice);
        }
    }
    fn answer_online_change(&mut self, choice: crate::online_change::Choice) {
        let Some(pending) = self.online_change.take() else {
            return;
        };
        let keep = match choice {
            crate::online_change::Choice::Keep => true,
            crate::online_change::Choice::Reset => false,
            crate::online_change::Choice::Cancel => {
                self.message = crate::i18n::tr("Opplastingen ble avbrutt.").into();
                return;
            }
        };
        self.watch_enabled = false;
        self.watch_values.clear();
        self.watch_trend.clear();
        self.watch_previous.clear();
        self.send(Action::Deploy(pending.artifact, keep));
    }
    fn send(&mut self, action: Action) {
        if matches!(
            &action,
            Action::Connect(..) | Action::Setup(..) | Action::Disconnect | Action::Deploy(..)
        ) && !self.leave_allowed()
        {
            return;
        }
        if matches!(
            &action,
            Action::Connect(..) | Action::Setup(..) | Action::Disconnect | Action::Deploy(..)
        ) {
            // The worker ends its subscription with the old client or program; the ended
            // handle must not be mistaken for a failure of the new connection. A deploy
            // keeps the client, so its subscription is ended afterwards.
            let active = self.watch_subscription.take().is_some();
            self.watch_unsubscribe = matches!(&action, Action::Deploy(..))
                && (active || self.watch_unsubscribe);
        }
        if let Action::Deploy(artifact, _) = &action {
            if artifact.runtime_io != self.runtime_io {
                self.message = "Runtime I/O configuration changed; rebuild before upload".into();
                return;
            }
        }
        if self.busy {
            // A request of a card or an editor (users, certificates, data sources …) goes as
            // `Scope` like the scope's own reads; sent while such a read is on its way it waits
            // too, instead of being lost (the certificates card stayed at «Fetching …»).
            let request = matches!(&action, Action::Scope(..));
            if (self.watch_inflight || self.status_inflight) && self.pending_action.is_none() && (!action.is_watch() || request) {
                // Serialize user actions after the current read without flickering controls.
                if self.watch_inflight && !request {
                    self.watch_enabled = false;
                }
                self.pending_action = Some(action);
            }
            return;
        }
        let watch_read = action.is_watch();
        let deploying = match &action {
            Action::Deploy(artifact, _) => Some((artifact.md5.clone(), artifact.variables.clone())),
            _ => None,
        };
        let build_input = match &action {
            Action::Build(source, ..) => Some(source.clone()),
            _ => None,
        };
        match self.sender.try_send(action) {
            Ok(()) => {
                if deploying.is_some() {
                    self.deploying = deploying;
                }
                if let Some(source) = build_input {
                    self.build_input = source;
                    self.build_log = "Building program...".into();
                }
                self.busy = true;
                self.watch_inflight = watch_read;
                // Live sampling must not repeatedly add/remove status-message rows.
                if !watch_read {
                    self.message.clear();
                }
            }
            Err(_) => self.message = crate::i18n::tr("Runtime-tjenesten er utilgjengelig").into(),
        }
    }
    /// A helper process that is not running (for example the KNX gateway while a deploy
    /// restarts it) is asked about again every few seconds, so the status bar does not keep a
    /// state from the moment of the deploy.
    fn recheck_services(&mut self, ctx: &egui::Context) {
        if !self.services().iter().any(|s| s.state != plc_runtime_client::ServiceState::Running) {
            self.service_asked = None;
            self.service_checks = 0;
            return;
        }
        // 3, 6, 12 and then every 24 s: a service that stays down (a KNX gateway without a
        // bus) must not keep the connection busy, which on a remote controller delays Watch.
        let recheck = std::time::Duration::from_secs(3 << self.service_checks.min(3));
        if self.service_asked.is_none_or(|at| at.elapsed() >= recheck) && self.refresh_status_quietly() {
            self.service_asked = Some(std::time::Instant::now());
            self.service_checks += 1;
        }
        ctx.request_repaint_after(recheck);
    }
    /// Tries to connect again while an updated runtime restarts.
    fn reconnect_tick(&mut self, ctx: &egui::Context) {
        let Some(reconnect) = self.reconnect else { return };
        let now = std::time::Instant::now();
        if self.snapshot.is_some() || now >= reconnect.until && !reconnect.asking {
            if self.snapshot.is_none() {
                self.message = crate::i18n::tr("Runtimen svarte ikke etter oppdateringen. Koble til igjen når den er oppe.").into();
            }
            self.reconnect = None;
            return;
        }
        if !reconnect.asking && now >= reconnect.next && !self.busy {
            self.send(Action::Reconnect);
            if self.busy {
                if let Some(r) = &mut self.reconnect {
                    r.asking = true;
                }
            }
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(result) = self.receiver.try_recv() {
            ctx.request_repaint();
            if !matches!(&result, Ok(Response::BuildProgress(_) | Response::DeployProgress(_))) {
                self.busy = false;
                self.watch_inflight = false;
                self.status_inflight = false;
            }
            match result {
                Ok(Response::BuildProgress(stage)) => {
                    self.message = stage.clone();
                    self.build_log.push_str(&format!("\nBuild stage: {stage}"));
                }
                Ok(Response::DeployProgress(stage)) => self.message = stage,
                Ok(Response::Built(result)) => match result {
                    Ok(artifact) => {
                        self.last_build_ok = Some(true);
                        self.build_finished = Some(true);
                        self.build_findings.clear();
                        self.build_log = artifact.log.clone();
                        let platform = artifact.target.clone().unwrap_or_else(|| crate::i18n::tr("denne PC-en").into());
                        self.message = crate::i18n::format("Programbygg fullført for {}. {} variabler tilgjengelige i Watch. Ingen opplasting utført.", &[&platform, &artifact.variables.len().to_string()]);
                        if let Some(key) = &self.build_memory {
                            if let Err(error) = crate::build::remember(key, &artifact) {
                                self.message.push_str(&format!(" {} {error}", crate::i18n::tr("Bygget ble ikke husket:")));
                            }
                        }
                        self.artifact = Some(artifact);
                        if std::mem::take(&mut self.deploy_after_build) {
                            match self.deploy_refusal() {
                                Some(refusal) => self.message = format!("{} {refusal}", crate::i18n::tr("Bygget er klart, men ikke lastet opp:")),
                                None => {
                                    self.watch_values.clear();
                                    self.watch_trend.clear();
                                    self.watch_previous.clear();
                                    self.upload(self.artifact.clone().expect("just built"));
                                }
                            }
                        }
                    }
                    Err(error) => {
                        self.deploy_after_build = false;
                        self.last_build_ok = Some(false);
                        self.build_log = error.clone();
                        self.read_build_findings();
                        self.message = self.build_failure();
                        self.artifact = None;
                    }
                },
                Ok(Response::Watch(program, values)) => self.show_watch(program, values),
                Ok(Response::ProjectCopy(copy)) => {
                    self.project_copy_result = Some(copy);
                }
                Ok(Response::ProfileRead(values)) => {
                    self.profile_result = Some(values);
                }
                Ok(Response::RecipeRead(values)) => {
                    self.recipe_job = None;
                    self.recipe_result = Some(RecipeOutcome::Read(values));
                    if std::mem::take(&mut self.visu_resume_watch) {
                        self.watch_enabled = true;
                    }
                }
                Ok(Response::Subscribed(subscription)) => {
                    let ctx = ctx.clone();
                    subscription.handle.set_waker(move || ctx.request_repaint());
                    self.watch_skipped = 0;
                    self.watch_resubscribe = None;
                    // Checked against the current selection below.
                    self.watch_subscription = Some(subscription);
                }
                Ok(Response::Unsubscribed) => {}
                Ok(Response::Scanned(result)) => {
                    self.scanned = Some(result);
                }
                Ok(Response::Configured(result)) => {
                    self.configured = Some(result);
                }
                Ok(Response::Scope(method, result)) if crate::runtime_users::answers(method) => self.users.receive(method, result),
                Ok(Response::Scope(method, result)) if crate::runtime_certificates::answers(method) => self.certificates.receive(method, result),
                Ok(Response::Scope(plc_runtime_client::alarms::ALARM_HISTORY_METHOD, result)) => self.alarm_history.receive(result),
                Ok(Response::Scope(plc_runtime_client::alarms::ALARM_ERASE_METHOD, result)) => self.alarm_history.erased(result),
                Ok(Response::Scope(method, result)) if crate::data_sources::answers(method) => self.data_answers.receive(method, result),
                Ok(Response::Scope(plc_runtime_client::recipes::RECIPE_LIST_METHOD, result)) => {
                    self.recipe_list = Some(result.and_then(|value| {
                        serde_json::from_value::<plc_runtime_client::recipes::RecipeList>(value).map_err(|e| e.to_string())
                    }));
                }
                Ok(Response::Scope(plc_runtime_client::SERVICE_LOG_METHOD, result)) => self.service_log.receive(result),
                Ok(Response::Scope(method, result)) if crate::debugger::answers(method) => self.debug.receive(method, result),
                Ok(Response::Scope(plc_runtime_client::RETAIN_RESET_METHOD, result)) => {
                    self.message = match result.and_then(|value| {
                        serde_json::from_value::<plc_runtime_client::RetainReset>(value).map_err(|e| e.to_string())
                    }) {
                        Ok(reset) => crate::i18n::format(
                            "Programmet har startverdiene igjen, også {} RETAIN-/PERSISTENT-variabler. De lagrede verdiene er slettet.",
                            &[&reset.retained.to_string()],
                        ),
                        Err(error) => crate::i18n::format("RETAIN ble ikke nullstilt: {}", &[&error]),
                    };
                }
                Ok(Response::Scope(method, result)) => self.scope.receive(method, result),
                Ok(Response::HmiToken(result)) => {
                    self.plc_hmi_token = Some(result);
                }
                Ok(Response::Certificate(result)) => {
                    self.presented = Some(result);
                }
                Ok(Response::Updated(result)) => match result {
                    Ok(version) => {
                        // The runtime restarts: the connection has ended; Studio connects again
                        // when it is back.
                        self.snapshot = None;
                        self.watch_enabled = false;
                        let now = std::time::Instant::now();
                        self.reconnect = Some(Reconnect { until: now + RECONNECT_FOR, next: now + RECONNECT_EVERY, asking: false });
                        self.message = crate::i18n::format("Runtimen oppdateres til v{} og starter på nytt. Studio kobler til igjen når den er oppe.", &[&version]);
                    }
                    Err(error) => {
                        self.message = format!("{} {error}", crate::i18n::tr("Oppdateringen av runtimen feilet:"));
                    }
                },
                Ok(Response::Points(points)) => {
                    let variables: Vec<_> = points
                        .symbols
                        .iter()
                        .filter_map(plc_studio::watch_data::Variable::from_symbol)
                        .collect();
                    self.message = crate::i18n::format("{} points listed from the device. Open Watch to read them.", &[&variables.len().to_string()]);
                    if points.truncated {
                        self.message.push(' ');
                        self.message.push_str(crate::i18n::tr("The device has more points than the list shows."));
                    }
                    // The device's own application stands in for a build: Watch, trend and
                    // symbol-table export use it, and there is nothing to deploy.
                    self.artifact = Some(crate::build::Artifact {
                        runtime_io: None,
                        task: Default::default(),
                        source: String::new(),
                        zip: String::new(),
                        sha256: String::new(),
                        md5: points.program,
                        variables,
                        log: String::new(),
                        target: None,
                        retained: None,
                        services: Vec::new(),
                    });
                }
                Ok(Response::Milestone(snapshot, report)) => {
                    self.snapshot = Some(snapshot);
                    self.milestone = Some(report);
                    self.message = crate::i18n::tr("Milepæltest bekreftet: riktig program og forventede verdier er lest fra runtime. Testprogrammet kjører fortsatt.").into();
                }
                Ok(Response::Probe(probe)) => {
                    self.message = if probe.needs_setup {
                        "Runtime har ingen bruker. Opprett første administrator nedenfor."
                    } else {
                        "Runtime er tilgjengelig og har allerede bruker. Bruk vanlig innlogging."
                    }
                    .into();
                    self.probe = Some(probe);
                }
                Ok(Response::Written(result)) => {
                    if result.as_ref().is_err_and(RpcError::ends_session) {
                        self.snapshot = None;
                    }
                    let context = crate::watch_force::Context {
                        endpoint: &self.endpoint,
                        runtime: self.package.as_ref().map_or("", |p| p.id.as_str()),
                        user: &self.username,
                    };
                    let outcome = result.as_ref().map(|_| ()).map_err(|e| e.message.as_str());
                    if let Some(RecipeJob::Write { program, name, mut sent, current, mut rest }) = self.recipe_job.take() {
                        let mut logged = Ok(());
                        for (symbol, value) in &current {
                            if let Err(error) = self.forces.log_write(&context, &program, symbol, &value.display(), outcome) {
                                logged = Err(error);
                            }
                        }
                        match outcome {
                            Ok(()) => {
                                sent += current.len();
                                if let Some(next) = rest.pop_front() {
                                    let targets: Vec<WriteTarget> = next.iter().filter_map(|(symbol, value)| WriteTarget::with_value(symbol.clone(), value.clone()).ok()).collect();
                                    self.recipe_job = Some(RecipeJob::Write { program: program.clone(), name, sent, current: next, rest });
                                    self.send(Action::Write(program, WriteMode::Write, targets));
                                } else {
                                    self.recipe_result = Some(RecipeOutcome::Written(match logged {
                                        Ok(()) => Ok(crate::i18n::format("Wrote the recipe {} ({} values).", &[&name, &sent.to_string()])),
                                        Err(error) => Err(crate::i18n::format("Written, but the audit log failed: {}", &[&error])),
                                    }));
                                    if std::mem::take(&mut self.visu_resume_watch) {
                                        self.watch_enabled = true;
                                    }
                                }
                            }
                            Err(error) => {
                                self.recipe_result = Some(RecipeOutcome::Written(Err(if sent > 0 {
                                    crate::i18n::format("The recipe {} stopped after {} values: {}", &[&name, &sent.to_string(), error])
                                } else {
                                    error.to_owned()
                                })));
                                if std::mem::take(&mut self.visu_resume_watch) {
                                    self.watch_enabled = true;
                                }
                            }
                        }
                    } else if let Some((program, symbol, value, secret)) = self.visu_write.take() {
                        let shown = if secret { plc_studio::visu_design::MASK.to_owned() } else { value.display() };
                        let logged = self.forces.log_write(&context, &program, &symbol, &shown, outcome);
                        self.visu_write_result = Some(match (outcome, logged) {
                            (Ok(()), Ok(())) => Ok(format!("{} := {shown}", symbol.path)),
                            (Ok(()), Err(error)) => Err(crate::i18n::format("Written, but the audit log failed: {}", &[&error])),
                            (Err(error), _) => Err(error.to_owned()),
                        });
                        if std::mem::take(&mut self.visu_resume_watch) {
                            self.watch_enabled = true;
                        }
                    } else {
                        self.message = self.forces.finish(outcome, &context);
                    }
                }
                Ok(Response::Snapshot(mut snapshot)) => {
                    // An upload's answer does not tell who is logged in; it is the same session.
                    if let (Some(new), Some(old)) = (&mut snapshot, &self.snapshot) {
                        if new.login.is_none() {
                            new.login.clone_from(&old.login);
                        }
                    }
                    if let Some(sent) = self.deploying.take() {
                        if snapshot.is_some() {
                            self.running_build = Some(sent);
                        }
                    }
                    if snapshot.as_ref().is_some_and(|s| s.state == RunState::Empty) {
                        self.running_build = None;
                    }
                    let reconnected = snapshot.is_some() && self.reconnect.is_some_and(|r| r.asking);
                    if reconnected || snapshot.is_none() {
                        self.reconnect = None;
                    }
                    self.trying.clear();
                    if snapshot.is_some() {
                        if let Some(probe) = &mut self.probe {
                            probe.needs_setup = false;
                        }
                        self.password_confirm.clear();
                    }
                    // Disconnected (also when a project is opened): the toolbar says so.
                    let quiet = std::mem::take(&mut self.quiet_status) && snapshot.is_some();
                    if !quiet {
                        self.message = if snapshot.is_some() { "Status oppdatert".into() } else { String::new() };
                    }
                    self.snapshot = snapshot;
                    if !quiet {
                        if let Some(offer) = self.runtime_update() {
                            self.message.push_str(&format!(" · {}", offer.text()));
                        }
                    }
                    if reconnected {
                        let version = self.snapshot.as_ref().map(|s| s.version.clone()).unwrap_or_default();
                        self.message = crate::i18n::format("Koblet til igjen etter oppdateringen: {}", &[&version]);
                    }
                }
                Err(error) => match &mut self.reconnect {
                    // The runtime is not back yet: try again shortly.
                    Some(reconnect) if reconnect.asking && std::time::Instant::now() < reconnect.until => {
                        reconnect.asking = false;
                        reconnect.next = std::time::Instant::now() + RECONNECT_EVERY;
                        self.message = crate::i18n::tr("Venter på at runtimen starter igjen …").into();
                    }
                    _ => {
                        self.reconnect = None;
                        self.fail(error);
                    }
                },
            }
        }
        self.reconnect_tick(ctx);
        self.recheck_services(ctx);
        if self.simulation.is_some() {
            self.simulation_tick();
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if !self.busy {
            if let Some(action) = self.pending_action.take() {
                self.send(action);
            }
        }
        if self.busy {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        let subscribed = self.poll_subscription();
        if self.watch_subscription.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        if self.watch_enabled && !subscribed && !self.busy && self.can_read_variables() {
            ctx.request_repaint_after(Duration::from_millis(50));
            if self
                .watch_updated
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(self.watch_interval_ms))
            {
                if let Some(artifact) = self
                    .artifact
                    .as_ref()
                    .and_then(|a| self.watch_request(a))
                {
                    self.send(Action::Watch(artifact));
                } else if self.watch_selection.paths.is_empty() {
                    self.watch_enabled = false;
                }
            }
        }
        if self.auto_probe && !self.busy && self.package.is_some() {
            self.auto_probe = false;
            match self
                .package
                .as_ref()
                .unwrap()
                .executable()
                .and_then(|path| self.options(false).map(|options| (path, options)))
            {
                Ok((path, options)) => self.send(Action::Probe(path, options)),
                Err(error) => self.message = error,
            }
        }
    }
    /// Starts the program on the connected runtime.
    pub fn start(&mut self) {
        self.send(Action::Start);
    }
    /// Stops the program on the connected runtime.
    pub fn stop(&mut self) {
        self.send(Action::Stop);
    }
    /// Whether the selected runtime can be simulated on this PC (the Procerion runtime).
    pub fn has_simulation_support(&self) -> bool {
        self.has_plc_hmi()
    }

    /// Whether a simulation can start now.
    pub fn can_simulate(&self) -> bool {
        self.has_simulation_support() && !self.busy()
    }

    /// Starts the runtime on this PC, connects to it, and has Studio build and upload (see
    /// [`crate::simulation`]). A connection to the PLC ends first. `project` names its folder.
    pub fn start_simulation(&mut self, project: &str) {
        if self.simulation.is_some() || !self.can_simulate() {
            return;
        }
        let Some(package) = self.package.clone() else {
            return;
        };
        let Some(runtime) = crate::simulation::find_runtime(Some(&package.directory)) else {
            self.message = crate::i18n::tr("No procerion-runtime for this PC was found. Put procerion-runtime.exe beside Studio, or set PROCERION_SIMULATION_RUNTIME.").into();
            return;
        };
        let connected = self.snapshot.is_some();
        if connected && !self.leave_allowed() {
            return;
        }
        match crate::simulation::Simulation::start(&runtime, &crate::simulation::folder(project)) {
            Ok(mut simulation) => {
                if connected {
                    self.snapshot = None;
                    self.send(Action::Disconnect);
                    simulation.phase = crate::simulation::Phase::Disconnecting;
                }
                self.message = crate::i18n::tr("Starting the simulation on this PC…").into();
                self.simulation = Some(simulation);
            }
            Err(error) => self.message = format!("{} {error}", crate::i18n::tr("The simulation could not start:")),
        }
    }

    /// Disconnects from the simulation and ends its runtime. The PLC's settings are as before.
    pub fn stop_simulation(&mut self) {
        let Some(simulation) = self.simulation.take() else {
            return;
        };
        if self.snapshot.is_some() {
            self.snapshot = None;
            self.watch_enabled = false;
            self.send(Action::Disconnect);
        }
        drop(simulation);
        self.message = crate::i18n::tr("The simulation has stopped.").into();
    }

    /// One line for a failed build: how many errors, or what stopped it.
    fn build_failure(&self) -> String {
        match self.build_findings.len() {
            0 => {
                // The line before the closing «Last build stage», where the adapter puts the cause.
                let cause = self
                    .build_log
                    .lines()
                    .rev()
                    .map(str::trim)
                    .find(|line| !line.is_empty() && !line.starts_with("Last build stage") && !line.starts_with("Build stage"))
                    .unwrap_or_default();
                crate::i18n::format("The build failed: {}", &[cause])
            }
            1 => crate::i18n::tr("The program has an error; see Messages.").into(),
            count => crate::i18n::format("The program has {} errors; see Messages.", &[&count.to_string()]),
        }
    }

    /// The simulation is connected and waits for Studio to build.
    pub fn simulation_wants_build(&self) -> bool {
        self.simulation.as_ref().is_some_and(|s| s.phase == crate::simulation::Phase::Build) && !self.busy()
    }

    /// Studio asked for the build (or found nothing to build).
    pub fn simulation_building(&mut self) {
        if let Some(simulation) = &mut self.simulation {
            simulation.phase = crate::simulation::Phase::Building;
        }
    }

    /// A short description of the simulation for the toolbar and the page.
    pub fn simulation_text(&self) -> Option<String> {
        use crate::simulation::Phase;
        let simulation = self.simulation.as_ref()?;
        Some(match &simulation.phase {
            Phase::Disconnecting | Phase::Starting(_) => crate::i18n::tr("Simulation: starting").to_string(),
            Phase::Connecting => crate::i18n::tr("Simulation: connecting").to_string(),
            Phase::Build | Phase::Building => crate::i18n::tr("Simulation: building").to_string(),
            Phase::Uploading => crate::i18n::tr("Simulation: uploading").to_string(),
            Phase::Running => crate::i18n::format("Simulation on this PC · {}", &[&simulation.endpoint()]),
            Phase::Failed(_) => crate::i18n::tr("Simulation: stopped by an error").to_string(),
        })
    }

    /// Moves the simulation on: runtime up → connect → (Studio builds) → upload → running.
    fn simulation_tick(&mut self) {
        use crate::simulation::Phase;
        let Some(simulation) = self.simulation.as_mut() else {
            return;
        };
        let busy = self.busy || self.pending_action.is_some();
        let mut connect = None;
        let mut deploy = false;
        let mut failed: Option<String> = None;
        match simulation.phase.clone() {
            Phase::Disconnecting if !busy => simulation.phase = Phase::Starting(std::time::Instant::now()),
            Phase::Starting(_) => match simulation.ready() {
                Ok(true) => {
                    connect = Some(ConnectOptions {
                        endpoint: simulation.endpoint(),
                        username: crate::simulation::USER.into(),
                        password: simulation.password().into(),
                        ca_pem: None,
                        allow_loopback_http: true,
                    });
                    simulation.phase = Phase::Connecting;
                }
                Ok(false) => {}
                Err(error) => failed = Some(error),
            },
            Phase::Connecting if !busy => {
                if self.snapshot.is_some() {
                    simulation.phase = Phase::Build;
                    self.last_build_ok = None;
                } else {
                    failed = Some(self.message.clone());
                }
            }
            Phase::Building if !busy => match self.last_build_ok.take() {
                Some(true) if self.artifact.is_some() => {
                    simulation.phase = Phase::Uploading;
                    deploy = true;
                }
                Some(_) => {
                    // Ended, so Simulate is there to press again when the program is corrected.
                    let message = if self.build_log == self.message { self.message.clone() } else { self.build_failure() };
                    self.stop_simulation();
                    self.notice = Some(if self.build_findings.is_empty() {
                        message
                    } else {
                        format!("{message} {}", crate::i18n::tr("Correct it and press Simulate again."))
                    });
                    return;
                }
                None => failed = Some(crate::i18n::tr("Nothing to build: open a program or add a call in Task configuration.").into()),
            },
            Phase::Uploading if !busy => {
                if self.snapshot.as_ref().is_some_and(|s| s.state == RunState::Running) {
                    simulation.phase = Phase::Running;
                    self.message = crate::i18n::format("The program runs in the simulation on this PC ({}).", &[&simulation.endpoint()]);
                    // Watch reads at once when variables are chosen, and the editor shows values.
                    self.watch_enabled = !self.watch_selection.paths.is_empty();
                    self.online_wanted = true;
                    self.simulation_began = true;
                } else {
                    failed = Some(self.message.clone());
                }
            }
            Phase::Running if !busy && self.snapshot.is_none() => {
                // Disconnected (the button on the page) or the runtime ended: the simulation ends.
                let log = simulation.last_log_lines();
                self.simulation = None;
                self.message = format!("{} {log}", crate::i18n::tr("The simulation has stopped."));
                return;
            }
            _ => {}
        }
        if let Some(error) = failed {
            simulation.phase = Phase::Failed(error.clone());
            self.message = format!("{} {error}", crate::i18n::tr("Simulation:"));
        }
        if let Some(options) = connect {
            match self.package.as_ref().map(|p| p.executable()) {
                Some(Ok(executable)) => self.send(Action::Connect(executable, options)),
                Some(Err(error)) => self.message = error,
                None => {}
            }
        }
        if deploy {
            if let Some(artifact) = self.artifact.clone() {
                self.watch_values.clear();
                self.watch_trend.clear();
                self.watch_previous.clear();
                self.send(Action::Deploy(artifact, false));
            }
        }
    }

    /// What the package for the connected runtime's platform has that the runtime lacks: a newer
    /// runtime, or bus drivers of other versions beside the same runtime (which a runtime from
    /// v0.51.0 takes as an update of the same version).
    pub fn runtime_update(&self) -> Option<RuntimeOffer> {
        let snapshot = self.snapshot.as_ref()?;
        let target = snapshot.target.as_deref()?;
        let have = snapshot.version.rsplit(' ').next()?.to_owned();
        // Built runtimes per platform, beside the adapter (scripts/build-pfc200-runtime.ps1 -Package).
        let dir = self.package.as_ref()?.directory.join("bin").join("runtime").join(target);
        let available = toml_version(&std::fs::read_to_string(dir.join("runtime.toml")).ok()?)?;
        let mut package_drivers = Vec::new();
        if let Ok(entries) = std::fs::read_dir(dir.join("drivers")) {
            for entry in entries.flatten() {
                if let Some(version) = std::fs::read_to_string(entry.path().join("driver.toml")).ok().as_deref().and_then(toml_version) {
                    package_drivers.push((entry.file_name().to_string_lossy().into_owned(), version));
                }
            }
        }
        // The OPC UA server came with runtime v0.73.0; an update from an older runtime leaves it
        // out, so the same runtime is offered again with it.
        let opcua = !snapshot.capabilities.opcua
            && crate::plc_opcua::supported(&have)
            && ["procerion-opcua", "procerion-opcua.exe"].iter().any(|name| dir.join(name).is_file());
        let mut offer = update_offer(have, available, &snapshot.drivers, package_drivers, dir, opcua)?;
        offer.signer = update_signer(&offer.dir);
        Some(offer)
    }

    /// Why the connected runtime would refuse the offered package's signature (runtime v0.74.0
    /// takes only updates signed with a key it trusts), or `None`.
    fn signature_problem(&self, offer: &RuntimeOffer) -> Option<String> {
        let capabilities = &self.snapshot.as_ref()?.capabilities;
        if !capabilities.signed_updates {
            return None;
        }
        match &offer.signer {
            None => Some(crate::i18n::tr("The runtime takes only signed updates, and this package is not signed. Build it with scripts/build-pfc200-runtime.ps1 -Package and the update key.").to_string()),
            Some(key) if !capabilities.update_keys.contains(key) => Some(crate::i18n::format(
                "The package is signed with the key {}, which the runtime does not trust.",
                &[key],
            )),
            Some(_) => None,
        }
    }

    /// The notice of a newer runtime or newer bus drivers, and the update after the user confirms it.
    fn update_controls(&mut self, ui: &mut egui::Ui) {
        let Some(offer) = self.runtime_update() else {
            return;
        };
        let RuntimeOffer { have, available, dir, .. } = offer.clone();
        let can = self.snapshot.as_ref().is_some_and(|s| s.capabilities.update)
            && self.allows(plc_runtime_client::users::Level::Admin);
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(crate::theme::info(), offer.text());
            let refused = self.signature_problem(&offer);
            if let Some(problem) = &refused {
                ui.colored_label(crate::theme::warning(), problem);
            }
            if can {
                if ui.add_enabled(!self.busy() && refused.is_none(), egui::Button::new(crate::i18n::tr("Oppdater runtimen …"))).clicked() {
                    self.update_confirm = true;
                }
            } else {
                ui.weak(crate::i18n::tr("Denne runtimen kan ikke oppdateres fra Studio ennå; kjør deploy-skriptet én gang (scripts/procerion-pfc200-deploy.ps1)."));
            }
        });
        if self.update_confirm {
            let mut open = true;
            let mut go = false;
            egui::Window::new(crate::i18n::tr("Oppdater runtimen")).pivot(egui::Align2::CENTER_CENTER).default_pos(ui.ctx().content_rect().center())
                .id(egui::Id::unique("runtime-update-confirm"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    if offer.newer {
                        ui.label(crate::i18n::format("Runtimen på {} oppdateres fra v{} til v{}, med bussdrivere og KNX-gateway.", &[self.endpoint.trim(), &have, &available]));
                    } else {
                        ui.label(crate::i18n::format("Bussdriverne ved runtimen på {} oppdateres: {}.", &[self.endpoint.trim(), &offer.driver_text()]));
                    }
                    ui.colored_label(crate::theme::warning(), crate::i18n::tr("PLS-programmet stopper i noen sekunder, med utgangene av. Runtimen starter på nytt og laster programmet igjen. De gamle filene beholdes som .old."));
                    crate::page::dialog_buttons(ui, |ui| {
                        if crate::page::primary(ui, true, crate::i18n::tr("Oppdater og start på nytt")).clicked() {
                            go = true;
                        }
                        if ui.button(crate::i18n::tr("Avbryt")).clicked() {
                            self.update_confirm = false;
                        }
                    });
                });
            if go {
                self.update_confirm = false;
                self.message = crate::i18n::tr("Overfører den nye runtimen …").into();
                self.send(Action::UpdateRuntime(dir));
            } else if !open {
                self.update_confirm = false;
            }
        }
    }

    /// The Runtime connection page, in cards: the device with its status and actions, the
    /// connection, the runtime, the HMI on the PLC and (OpenPLC) the first program test.
    pub fn show_page(&mut self, ui: &mut egui::Ui, device: Option<DeviceHeader>) {
        egui::ScrollArea::vertical()
            .id_salt("runtime-connection-page")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(1000.));
                self.page_contents(ui, device);
            });
    }

    fn page_contents(&mut self, ui: &mut egui::Ui, device: Option<DeviceHeader>) {
        let Some(package) = self.package.clone() else {
            card(ui, "Runtime-tilkobling", |ui| {
                ui.label(crate::i18n::tr("Velg en adapter under Utvidelser."));
            });
            return;
        };
        let executable = package.executable();
        let connected = self.snapshot.is_some();
        let locked = self.busy() || connected;
        let title = device
            .as_ref()
            .map(|d| d.title.clone())
            .unwrap_or_else(|| package.name_in(crate::i18n::code()).to_string());
        let mut help = crate::i18n::tr("HTTPS verifiserer sertifikat og vertsnavn. Passord kan huskes i OS-passordlageret; sesjonstoken lagres ikke.").to_owned();
        if let Some(device) = &device {
            help = format!("{}\n{help}", device.details);
        }
        crate::page::header(ui, crate::icons::Icon::Link, crate::i18n::tr("Runtime-tilkobling"), &title, &help, |ui| {
            if device.as_ref().is_some_and(|d| d.development) {
                crate::theme::pill(ui, crate::i18n::tr("Development profile"), crate::theme::warning());
            }
        });
        card(ui, "", |ui| {
            // Status at the left, what can be done with it after; both wrap in a narrow pane.
            ui.horizontal_wrapped(|ui| {
                self.status_badge(ui);
                if self.busy() {
                    ui.spinner();
                }
                let can_refresh = !self.busy() && self.snapshot.as_ref().is_some_and(|s| s.capabilities.status);
                if crate::icons::tool(ui, can_refresh, "refresh", "Oppdater status").clicked() {
                    self.send(Action::Status);
                }
                ui.separator();
                let (can_start, can_stop) = self.start_stop();
                let hint = crate::i18n::tr("Start/stopp gjelder programmet som allerede finnes på den valgte runtime-instansen.");
                if crate::icons::command(ui, can_start, "play", crate::i18n::tr("Start")).on_hover_text(hint).clicked() {
                    self.send(Action::Start);
                }
                if crate::icons::command(ui, can_stop, "stop", crate::i18n::tr("Stopp")).on_hover_text(hint).clicked() {
                    self.send(Action::Stop);
                }
                if self.simulation.is_some() {
                    if ui.button(crate::i18n::tr("Stop simulation")).clicked() {
                        self.stop_simulation();
                    }
                } else if connected
                    && ui.add_enabled(!self.busy(), egui::Button::new(crate::i18n::tr("Koble fra"))).clicked()
                    && self.leave_allowed()
                {
                    self.snapshot = None;
                    self.send(Action::Disconnect);
                }
            });
            // A missing adapter is said once, in red below.
            if !self.message.is_empty() && executable.as_ref().err() != Some(&self.message) {
                let color = if self.message == self.failure { crate::theme::error() } else { crate::theme::muted() };
                ui.label(egui::RichText::new(crate::i18n::tr(&self.message)).color(color));
            }
            if let Err(error) = &executable {
                ui.colored_label(crate::theme::error(), error);
            }
            self.update_controls(ui);
        });
        ui.add_space(8.);
        card(ui, "Tilkobling", |ui| {
            if connected {
                let ca = if self.ca_pem.is_empty() {
                    crate::i18n::tr("Ingen (systemets rotsertifikater)").to_string()
                } else {
                    let fingerprint = crate::profiles::ca_fingerprint(&self.ca_pem).unwrap_or_default();
                    format!("CA SHA-256 {}…", fingerprint.get(..11).unwrap_or(&fingerprint))
                };
                let who = match self.snapshot.as_ref().and_then(|s| s.login.as_ref()) {
                    Some(login) => crate::runtime_users::login_text(login),
                    None => self.username.trim().to_owned(),
                };
                ui.label(format!("{who} @ {} · {ca}", self.endpoint.trim()));
                if let Some(warning) = self.certificates.list().and_then(crate::runtime_certificates::expiry_warning) {
                    ui.colored_label(crate::theme::warning(), warning);
                }
                egui::CollapsingHeader::new(crate::i18n::tr("Innstillinger"))
                    .id_salt("connection-settings-connected")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.add_enabled_ui(false, |ui| self.connection_fields(ui));
                    });
                return;
            }
            ui.add_enabled_ui(!locked, |ui| self.connection_fields(ui));
            if self.has_simulation_support() && ["//localhost", "//127.0.0.1"].iter().any(|own| self.endpoint.contains(own)) {
                crate::theme::note(ui, crate::i18n::tr("localhost is this computer. To run the program here without a PLC, press Simulate: Studio then builds, starts a runtime and connects by itself."));
            }
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                if crate::page::primary(ui, !locked && executable.is_ok(), crate::i18n::tr("Koble til")).clicked() {
                    self.connect();
                }
                if ui
                    .add_enabled(
                        !locked && executable.is_ok(),
                        egui::Button::new(crate::i18n::tr("Sjekk runtime / førstegangsoppsett")),
                    )
                    .clicked()
                {
                    match self.options(false) {
                        Ok(options) => {
                            self.probe = None;
                            self.send(Action::Probe(executable.as_ref().unwrap().clone(), options));
                        }
                        Err(error) => self.message = error,
                    }
                }
                if self.probe.as_ref().is_some_and(|p| p.needs_setup)
                    && ui
                        .add_enabled(
                            !locked
                                && executable.is_ok()
                                && !self.username.trim().is_empty()
                                && !self.password.is_empty()
                                && self.password == self.password_confirm,
                            egui::Button::new(crate::i18n::tr("Opprett første administrator og koble til")),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "Oppretter første brukerkonto i OpenPLC. Starter ikke PLC-programmet.",
                        ))
                        .clicked()
                {
                    match self.options(true) {
                        Ok(options) => {
                            self.password_confirm.clear();
                            self.send(Action::Setup(executable.as_ref().unwrap().clone(), options));
                        }
                        Err(error) => self.message = error,
                    }
                }
                ui.add_enabled_ui(!locked, |ui| self.profile_save(ui));
            });
            if let Some(probe) = &self.probe {
                crate::theme::note(ui, crate::i18n::format("Kontrollert API-versjon: {} · {}", &[&probe.version.to_string(), (if probe.test_server {
                        "API-fixture"
                    } else {
                        "runtime"
                    })]));
            }
            egui::CollapsingHeader::new(crate::i18n::tr("Avansert"))
                .id_salt("connection-advanced")
                .default_open(self.loopback_http)
                .show(ui, |ui| {
                    ui.add_enabled_ui(!locked, |ui| {
                        ui.checkbox(
                            &mut self.loopback_http,
                            crate::i18n::tr("Tillat HTTP til localhost for API-testserver"),
                        );
                    });
                });
        });
        let engineer = self.allows(plc_runtime_client::users::Level::Engineer);
        if let Some(snapshot) = &self.snapshot {
            ui.add_space(8.);
            card(ui, "Runtime", |ui| {
                if snapshot.test_server {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        crate::i18n::tr("API-TESTSERVER · kjører ingen PLC- eller ST-kode"),
                    );
                }
                egui::Grid::new("runtime-facts").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
                    ui.label(egui::RichText::new(crate::i18n::tr("Versjon")).color(crate::theme::muted()));
                    ui.label(snapshot.version.trim_start_matches("procerion-"));
                    ui.end_row();
                    ui.label(egui::RichText::new(crate::i18n::tr("Tilstand")).color(crate::theme::muted()));
                    let (color, state) = match snapshot.state {
                        RunState::Running => (crate::theme::success(), "kjører"),
                        RunState::Stopped => (crate::theme::muted(), "stoppet"),
                        RunState::Empty => (crate::theme::muted(), "tom runtime"),
                        RunState::Transitioning => (crate::theme::warning(), "skifter tilstand"),
                        _ => (crate::theme::error(), "runtime-feil"),
                    };
                    ui.colored_label(color, crate::i18n::tr(state));
                    ui.end_row();
                    if let Some(target) = &snapshot.target {
                        ui.label(egui::RichText::new(crate::i18n::tr("Plattform")).color(crate::theme::muted()));
                        ui.label(target);
                        ui.end_row();
                    }
                    // What runs beside the runtime, as on its status page.
                    if !snapshot.drivers.is_empty() {
                        ui.label(egui::RichText::new(crate::i18n::tr("Bussdrivere")).color(crate::theme::muted()));
                        ui.vertical(|ui| {
                            for driver in &snapshot.drivers {
                                ui.horizontal(|ui| {
                                    ui.label(format!("{} {}", driver.name, driver.version));
                                    if driver.running {
                                        ui.colored_label(crate::theme::success(), crate::i18n::tr("kjører"));
                                    } else {
                                        ui.weak(crate::i18n::tr("installert"));
                                    }
                                })
                                .response
                                .on_hover_text(if driver.description.is_empty() { driver.protocols.join(", ") } else { driver.description.clone() });
                            }
                        });
                        ui.end_row();
                    }
                    if !snapshot.services.is_empty() {
                        ui.label(egui::RichText::new(crate::i18n::tr("Hjelpeprosesser")).color(crate::theme::muted()));
                        ui.vertical(|ui| {
                            for service in &snapshot.services {
                                ui.horizontal(|ui| {
                                    ui.label(&service.name);
                                    let (color, state) = match service.state {
                                        plc_runtime_client::ServiceState::Running => (crate::theme::success(), "kjører"),
                                        plc_runtime_client::ServiceState::Restarting => (crate::theme::warning(), "startes på nytt"),
                                        plc_runtime_client::ServiceState::Stopped => (crate::theme::error(), "stoppet"),
                                    };
                                    ui.colored_label(color, crate::i18n::tr(state));
                                    if service.restarts > 0 {
                                        ui.weak(crate::i18n::format("({} omstarter)", &[&service.restarts.to_string()]));
                                    }
                                    if snapshot.capabilities.service_logs
                                        && ui
                                            .add_enabled(engineer, egui::Button::new(crate::i18n::tr("Logg …")).small())
                                            .on_hover_text(crate::i18n::tr("Viser det tjenesten har skrevet på PLS-en."))
                                            .on_disabled_hover_text(crate::i18n::tr("Krever rollen Ingeniør."))
                                            .clicked()
                                    {
                                        self.service_log.open(&service.name);
                                    }
                                })
                                .response
                                .on_hover_text(&service.message);
                            }
                        });
                        ui.end_row();
                    }
                });
                if snapshot.state == RunState::Empty {
                    ui.label(crate::i18n::tr("The PLC is connected and has no program yet. Open your program and press Build and upload."));
                }
                if snapshot.capabilities.project_copy && snapshot.state != RunState::Empty {
                    ui.add_space(4.);
                    if ui
                        .add_enabled(!self.busy && engineer, egui::Button::new(crate::i18n::tr("Sammenlign med PLS-en")))
                        .on_hover_text(crate::i18n::tr("Viser forskjellene mellom prosjektet programmet på PLS-en ble bygget fra og prosjektet i Studio nå."))
                        .clicked()
                    {
                        self.project_copy_asked = true;
                    }
                }
                if snapshot.capabilities.retain_reset && snapshot.state != RunState::Empty {
                    ui.add_space(4.);
                    let stopped = snapshot.state == RunState::Stopped;
                    if ui
                        .add_enabled(stopped && !self.busy && engineer, egui::Button::new(crate::i18n::tr("Nullstill RETAIN …")))
                        .on_hover_text(crate::i18n::tr("Gir programmet startverdiene igjen, også RETAIN- og PERSISTENT-variablene (som en kaldstart), og sletter verdiene runtimen har lagret. Programmet blir stående stoppet."))
                        .on_disabled_hover_text(crate::i18n::tr("Stopp programmet først."))
                        .clicked()
                    {
                        self.retain_reset_asked = true;
                    }
                }
            });
        }
        self.retain_reset_window(ui.ctx());
        if std::mem::take(&mut self.project_copy_asked) {
            if let Err(error) = self.request_project_copy() {
                self.message = error;
            }
        }
        if let Some(snapshot) = self.snapshot.as_ref().filter(|s| s.capabilities.users) {
            let login = snapshot.login.clone();
            ui.add_space(8.);
            self.users.pins = snapshot.capabilities.pins;
            card(ui, "Brukere og roller", |ui| self.users.show(ui, login.as_ref()));
            if !self.busy() {
                if let Some(request) = self.users.take_request() {
                    self.send(Action::Scope(request.0, request.1));
                }
            }
        } else {
            self.users.clear();
        }
        if let Some(snapshot) = self.snapshot.as_ref().filter(|s| s.capabilities.certificates) {
            let level = snapshot.login.as_ref().map(|login| login.level);
            ui.add_space(8.);
            card(ui, "Sertifikater", |ui| self.certificates.show(ui, level));
            if let Some(authority) = self.certificates.take_new_authority() {
                // Came over the connection Studio already trusts, from an administrator's
                // renewal: the new CA replaces the old one in the project.
                self.ca_pem = authority;
                self.ca_path.clear();
            }
            if !self.busy() {
                if let Some(request) = self.certificates.take_request() {
                    self.send(Action::Scope(request.0, request.1));
                }
            }
        } else {
            self.certificates.clear();
        }
        if self.has_plc_hmi() {
            ui.add_space(8.);
            card(ui, "HMI on the PLC", |ui| self.plc_hmi_ui(ui));
            ui.add_space(8.);
            let endpoint = self.endpoint.clone();
            let snapshot = self.snapshot.clone();
            let connected = snapshot.as_ref().map(|snapshot| crate::plc_opcua::Connected {
                version: &snapshot.version,
                installed: snapshot.capabilities.opcua,
                status: snapshot.services.iter().find(|service| service.name == crate::plc_opcua::SERVICE),
            });
            card(ui, "OPC UA on the PLC", |ui| crate::plc_opcua::show(ui, &mut self.plc_opcua, &endpoint, connected));
            ui.add_space(8.);
            let host = crate::plc_hmi::endpoint_host(&self.endpoint).unwrap_or_else(|| "<PLC>".into());
            let scheme = crate::plc_services::web_scheme(&self.endpoint, self.snapshot.as_ref().map(|s| s.version.as_str()));
            card(ui, "PLC services", |ui| crate::plc_services::show(ui, &mut self.plc_services, &host, scheme));
        }
        if self.openplc_toolchain() {
            ui.add_space(8.);
            card(ui, "OpenPLC · første programtest", |ui| self.milestone_ui(ui));
        }
    }

    /// Asks before RETAIN is reset on the PLC.
    fn retain_reset_window(&mut self, ctx: &egui::Context) {
        if !self.retain_reset_asked {
            return;
        }
        let mut open = true;
        let mut answer: Option<bool> = None;
        egui::Window::new(crate::i18n::tr("Nullstill RETAIN"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(crate::i18n::tr("Alle variabler i programmet får startverdiene igjen, også RETAIN og PERSISTENT (tellere, driftstimer, settpunkt). Verdiene runtimen har lagret, slettes og kan ikke hentes tilbake."));
                if let Some(count) = self.artifact.as_ref().and_then(|a| a.retained.as_ref()).map(Vec::len) {
                    ui.label(crate::i18n::format(
                        "Det siste bygget har {} RETAIN- og PERSISTENT-variabler.",
                        &[&count.to_string()],
                    ));
                }
                ui.add_space(8.);
                crate::page::dialog_buttons(ui, |ui| {
                    if crate::page::danger(ui, true, crate::i18n::tr("Nullstill"))
                        .clicked()
                    {
                        answer = Some(true);
                    }
                    if ui.button(crate::i18n::tr("Avbryt")).clicked() {
                        answer = Some(false);
                    }
                });
            });
        if answer.is_some() || !open {
            self.retain_reset_asked = false;
        }
        if answer == Some(true) && !self.busy {
            self.send(Action::Scope(plc_runtime_client::RETAIN_RESET_METHOD, serde_json::json!({})));
        }
    }

    /// Profile, address, user, password and CA certificate, in a grid.
    fn connection_fields(&mut self, ui: &mut egui::Ui) {
        let needs_setup = self.probe.as_ref().is_some_and(|p| p.needs_setup);
        let mut enter = false;
        egui::Grid::new("connection-fields")
            .num_columns(2)
            .spacing([16.0, 8.0])
            .show(ui, |ui| {
                let caption = |ui: &mut egui::Ui, text: &str| {
                    ui.label(egui::RichText::new(crate::i18n::tr(text)).color(crate::theme::muted()));
                };
                caption(ui, "PLS-profil");
                self.profile_picker(ui);
                ui.end_row();
                caption(ui, "Adresse");
                let address = ui.add(crate::theme::field(&mut self.endpoint).desired_width(FIELD).hint_text(crate::theme::hint("192.168.1.10")));
                ui.end_row();
                caption(ui, "Brukernavn");
                let user = ui.add(crate::theme::field(&mut self.username).desired_width(FIELD));
                ui.end_row();
                caption(ui, "Passord");
                let password = ui.add(crate::theme::field(&mut self.password).password(true).desired_width(FIELD));
                enter = password.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                match self.connection_focus.take() {
                    Some(ConnectionField::Address) => address.request_focus(),
                    Some(ConnectionField::User) => user.request_focus(),
                    Some(ConnectionField::Password) => password.request_focus(),
                    None => {}
                }
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut self.remember_password, crate::i18n::tr("Husk passord i operativsystemets passordlager"));
                ui.end_row();
                if needs_setup {
                    caption(ui, "Gjenta passord (ny bruker)");
                    ui.add(crate::theme::field(&mut self.password_confirm).password(true).desired_width(FIELD));
                    ui.end_row();
                }
                caption(ui, "CA-sertifikat");
                self.ca_controls(ui);
                ui.end_row();
            });
        // Enter in the password field connects, as the button does.
        if enter && !needs_setup && !self.busy() && self.snapshot.is_none() {
            self.connect();
        }
    }

    /// Whether the login on the connection may do what `level` may (runtime v0.70.0). True for
    /// runtimes that do not tell, which decide themselves.
    pub(crate) fn allows(&self, level: plc_runtime_client::users::Level) -> bool {
        self.snapshot
            .as_ref()
            .and_then(|s| s.login.as_ref())
            .is_none_or(|login| login.level >= level)
    }

    /// Whether the program can be started and stopped now.
    pub fn start_stop(&self) -> (bool, bool) {
        let engineer = self.allows(plc_runtime_client::users::Level::Engineer);
        let can_start = engineer && !self.busy()
            && self.snapshot.as_ref().is_some_and(|s| {
                // After a fault the runtime decides; a hanging scan refuses with a reason.
                s.capabilities.start_stop && matches!(s.state, RunState::Stopped | RunState::Error)
            });
        let can_stop = engineer && !self.busy()
            && self
                .snapshot
                .as_ref()
                .is_some_and(|s| s.capabilities.start_stop && s.state == RunState::Running);
        (can_start, can_stop)
    }

    /// Completes the address, and says what the connection to one of Studio's own runtimes still
    /// needs: the connection page opens with the cursor in that field.
    fn ready_to_connect(&mut self) -> bool {
        let Some(package) = self.package.as_ref().filter(|p| crate::packages::OWN.contains(&p.id.as_str())) else {
            return true;
        };
        let usual = package.devices.first().map(|m| m.default_endpoint.clone()).unwrap_or_default();
        self.endpoint = full_address(&self.endpoint, &usual);
        // The address a new PLC starts with is this PC's; without a user, nothing is filled in yet.
        let untouched = self.endpoint == usual && self.username.trim().is_empty();
        let (field, text) = if self.endpoint.is_empty() || untouched {
            (ConnectionField::Address, crate::i18n::tr("Write the address of the PLC, for example 192.168.1.10."))
        } else if self.username.trim().is_empty() {
            (ConnectionField::User, crate::i18n::tr("Write the user name for the PLC."))
        } else if self.password.is_empty() {
            (ConnectionField::Password, crate::i18n::tr("Write the password for the PLC."))
        } else {
            return true;
        };
        self.message = text.into();
        self.connection_requested = true;
        self.connection_focus = Some(field);
        false
    }

    /// Connects with the fields; the password is not kept.
    fn connect(&mut self) {
        if !self.ready_to_connect() {
            return;
        }
        let executable = match self.package.as_ref().map(|p| p.executable()) {
            Some(Ok(executable)) => executable,
            Some(Err(error)) => {
                self.message = error;
                return;
            }
            None => return,
        };
        match self.project_settings().ca() {
            Ok(ca_pem) => {
                self.trying.clone_from(&self.password);
                let options = ConnectOptions {
                    endpoint: self.endpoint.clone(),
                    username: self.username.clone(),
                    password: std::mem::take(&mut self.password),
                    ca_pem,
                    allow_loopback_http: self.loopback_http,
                };
                self.send(Action::Connect(executable, options));
            }
            Err(e) => self.message = e,
        }
    }

    /// OpenPLC's first program test: upload the prebuilt test program, run it and read it.
    fn milestone_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(crate::i18n::tr("Laster opp det ferdigbygde interne testprogrammet, bygger på runtime, starter det og leser verdier to ganger. Ingen fysiske I/O-adresser er brukt."));
        crate::theme::note(ui, crate::i18n::tr("Testen krever ekte v4.3.1 på localhost og tom/stoppet runtime. Opplasting erstatter applikasjonen og runtime-ens protokollkonfigurasjon med testoppsettet. Kan ta opptil fem minutter."));
        let available = !self.busy()
            && self.openplc_toolchain()
            && self.snapshot.as_ref().is_some_and(|s| {
                s.capabilities.deploy && matches!(s.state, RunState::Empty | RunState::Stopped)
            });
        if ui
            .add_enabled(
                available,
                egui::Button::new(crate::i18n::tr("Last opp, kjør og verifiser testprogram")),
            )
            .clicked()
        {
            match read_test_artifact() {
                Ok((path, sha256, md5)) => {
                    self.milestone = None;
                    self.send(Action::RunMilestone(path, sha256, md5));
                }
                Err(error) => self.message = error,
            }
        }
        if let Some(report) = &self.milestone {
            ui.colored_label(
                crate::theme::success(),
                crate::i18n::tr("BEKREFTET · ekte programkjøring"),
            );
            ui.label(crate::i18n::format("Program-ID: {}", &[&report.program_md5.to_string()]));
            ui.label(crate::i18n::format("Expected: {} → {} (expected 1234)", &[&report.first.expected.to_string(), &report.second.expected.to_string()]));
            ui.label(crate::i18n::format("Counter: {} → {} · Scan: {} → {}", &[&report.first.counter.to_string(), &report.second.counter.to_string(), &report.first.scan.to_string(), &report.second.scan.to_string()]));
            ui.label(crate::i18n::format("Pulse: {} → {}", &[&report.first.pulse.to_string(), &report.second.pulse.to_string()]));
        }
    }
    /// Asks the adapter for the certificates the runtime presents.
    fn fetch_certificate(&mut self) {
        match self.package.as_ref().map(|p| p.executable()) {
            Some(Ok(executable)) if !self.busy() => {
                self.send(Action::Certificate(executable, self.endpoint.trim().to_owned()));
            }
            Some(Err(error)) => self.message = error,
            _ => {}
        }
    }

    /// The certificates the runtime presented, to compare and trust its CA.
    fn certificate_window(&mut self, ctx: &egui::Context) {
        let Some(presented) = self.presented.clone() else {
            return;
        };
        let mut open = true;
        let mut cancel = false;
        let mut trust = None;
        let connects = !self.password.is_empty() && !self.username.trim().is_empty();
        egui::Window::new(crate::i18n::tr("Sertifikat fra runtimen"))
            .id(egui::Id::unique("runtime-certificate"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(600.)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| match &presented {
                Err(error) => {
                    ui.colored_label(crate::theme::error(), error);
                }
                Ok(chain) => {
                    ui.label(crate::i18n::format("Studio has not met the runtime at {} before. This is the certificate it shows:", &[self.endpoint.trim()]));
                    for (i, certificate) in chain.certificates.iter().enumerate() {
                        ui.separator();
                        ui.strong(format!(
                            "{} {}{}",
                            i + 1,
                            certificate.subject,
                            if certificate.ca { " · CA" } else { "" }
                        ));
                        ui.label(format!("{} {}", crate::i18n::tr("Utstedt av"), certificate.issuer));
                        ui.label(format!("{} {} – {}", crate::i18n::tr("Gyldig"), certificate.not_before, certificate.not_after));
                        ui.monospace(format!("SHA-256 {}", certificate.sha256));
                    }
                    ui.separator();
                    match chain.authority() {
                        Some(authority) => {
                            ui.label(crate::i18n::tr("Sammenlign fingeravtrykket til CA-en med det runtimen skriver i loggen («control: TLS CA SHA-256 …») før du stoler på den. Da lagres CA-en i prosjektet, og Studio sjekker runtimen mot den hver gang."));
                            crate::page::dialog_buttons(ui, |ui| {
                                let text = if connects { crate::i18n::tr("Trust the CA and connect") } else { crate::i18n::tr("Stol på CA-en") };
                                if crate::page::primary(ui, true, text).clicked() {
                                    trust = Some(authority.pem.clone());
                                }
                                cancel = ui.button(crate::i18n::tr("Avbryt")).clicked();
                            });
                        }
                        None => {
                            ui.colored_label(crate::theme::warning(), crate::i18n::tr("Runtimen sendte ikke CA-sertifikatet sitt (eldre runtime). Hent ca.pem fra PLS-en og velg filen, eller oppdater runtimen."));
                        }
                    }
                }
            });
        if let Some(pem) = trust {
            self.ca_pem = pem;
            self.ca_path.clear();
            self.presented = None;
            if connects {
                self.connect();
            } else {
                self.message = crate::i18n::tr("CA-en er lagret i prosjektet. Skriv passordet og koble til på nytt.").into();
                self.connection_focus = Some(ConnectionField::Password);
            }
        } else if !open || cancel {
            self.presented = None;
        }
    }

    /// The CA certificate row: the embedded certificate, or a path that still has to be read.
    fn ca_controls(&mut self, ui: &mut egui::Ui) {
        self.certificate_window(ui.ctx());
        ui.horizontal_wrapped(|ui| {
            if !self.ca_pem.is_empty() {
                let fingerprint = crate::profiles::ca_fingerprint(&self.ca_pem).unwrap_or_default();
                ui.label(format!(
                    "{} · SHA-256 {}…",
                    crate::i18n::tr("Innebygd i prosjektet"),
                    fingerprint.get(..23).unwrap_or(&fingerprint)
                ))
                .on_hover_text(format!("SHA-256 {fingerprint}"));
            } else if !self.ca_path.trim().is_empty() {
                ui.colored_label(
                    egui::Color32::from_rgb(220, 140, 40),
                    format!("{} {}", crate::i18n::tr("Ikke innebygd:"), self.ca_path.trim()),
                )
                .on_hover_text(crate::i18n::tr(
                    "Prosjektet peker til en fil som ikke ble funnet. Velg sertifikatet på nytt, så lagres det i prosjektet.",
                ));
            } else {
                ui.weak(crate::i18n::tr("Ingen (systemets rotsertifikater)"));
            }
            if self.ca_pem.is_empty()
                && self.endpoint.trim().starts_with("tls://")
                && ui
                    .add_enabled(!self.busy(), egui::Button::new(crate::i18n::tr("Hent fra runtimen …")))
                    .on_hover_text(crate::i18n::tr("Viser sertifikatet runtimen presenterer, uten å stole på det eller sende noe, så du kan sjekke det og stole på CA-en."))
                    .clicked()
            {
                self.fetch_certificate();
            }
            if ui.button(crate::i18n::tr("Velg fil …")).clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title(crate::i18n::tr("Velg betrodd CA-sertifikat"))
                    .add_filter(crate::i18n::tr("PEM-sertifikat"), &["pem", "crt"])
                    .pick_file()
                {
                    match crate::profiles::read_ca_file(&path) {
                        Ok(pem) => {
                            self.ca_pem = pem;
                            self.ca_path.clear();
                            self.message =
                                crate::i18n::tr("CA-sertifikatet er lagt inn i prosjektet.").into();
                        }
                        Err(error) => self.message = error,
                    }
                }
            }
            if !self.ca_pem.is_empty() && ui.button(crate::i18n::tr("Eksporter …")).clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter(crate::i18n::tr("PEM-sertifikat"), &["pem", "crt"])
                    .set_file_name("ca.pem")
                    .save_file()
                {
                    self.message = match std::fs::write(&path, &self.ca_pem) {
                        Ok(()) => format!("{} {}", crate::i18n::tr("Lagret:"), path.display()),
                        Err(error) => error.to_string(),
                    };
                }
            }
            if (!self.ca_pem.is_empty() || !self.ca_path.is_empty())
                && ui.button(crate::i18n::tr("Fjern")).clicked()
            {
                self.ca_pem.clear();
                self.ca_path.clear();
            }
        });
    }
    fn options(&mut self, credentials: bool) -> Result<ConnectOptions, String> {
        let ca_pem = self.project_settings().ca()?;
        Ok(ConnectOptions {
            endpoint: self.endpoint.clone(),
            username: if credentials {
                self.username.clone()
            } else {
                String::new()
            },
            password: if credentials {
                std::mem::take(&mut self.password)
            } else {
                String::new()
            },
            ca_pem,
            allow_loopback_http: self.loopback_http,
        })
    }
}
fn read_test_artifact() -> Result<(String, String, String), String> {
    #[derive(serde::Deserialize)]
    struct Artifact {
        sha256: String,
        md5: String,
    }
    let root = PathBuf::from(".studio/openplc-milestone");
    let mut text = String::new();
    std::fs::File::open(root.join("artifact.toml"))
        .map_err(|_| crate::i18n::tr("Testpakken mangler. Kjør scripts/build-openplc-test.ps1 først."))?
        .take(65537)
        .read_to_string(&mut text)
        .map_err(|_| crate::i18n::tr("Kunne ikke lese artefaktmanifestet"))?;
    if text.len() > 65536 {
        return Err(crate::i18n::tr("Artefaktmanifestet er for stort").into());
    }
    let artifact: Artifact = toml::from_str(&text).map_err(|_| crate::i18n::tr("Ugyldig artefaktmanifest"))?;
    let path = root
        .join("program.zip")
        .canonicalize()
        .map_err(|_| crate::i18n::tr("program.zip mangler"))?;
    Ok((
        path.to_string_lossy().into_owned(),
        artifact.sha256,
        artifact.md5,
    ))
}
impl RuntimePanel {
    /// `extra`: members of FB instances the editor shows, relative to the program instance.
    pub fn online_controls(&mut self,ui:&mut egui::Ui,source:&str,scopes:&[String],extra:&[String])->Option<crate::online_values::Data> {
        let artifact=self.artifact.as_ref()?;
        let matches=artifact.source==source&&artifact.task==self.task&&artifact.runtime_io==self.runtime_io;
        let has_globals=artifact.variables.iter().any(|variable|artifact.is_global(&variable.path));
        let instances:Vec<_>=scopes.iter().filter(|scope|has_globals||artifact.variables.iter().any(|variable|variable.path.to_ascii_uppercase().starts_with(&format!("{}.",scope.to_ascii_uppercase())))).cloned().collect();
        if instances.is_empty(){return None;}
        // A global variable list shows the globals only, with no instance to choose.
        let globals=instances==[crate::online_values::GLOBALS];
        if !globals&&!instances.contains(&self.online_instance){self.online_instance=instances[0].clone();}
        let available=matches&&self.snapshot.as_ref().is_some_and(|snapshot|matches!(snapshot.state,RunState::Running|RunState::Stopped));
        if available&&std::mem::take(&mut self.online_wanted){self.online_visible=true;self.watch_enabled=true;}
        ui.horizontal_wrapped(|ui|{
            if ui.add_enabled(available,egui::Checkbox::new(&mut self.online_visible,crate::i18n::tr("Vis online-verdier (bare lesing)"))).on_hover_text(crate::i18n::tr("Uses Watch samples from the matching build. Enabling this also enables read-only Watch polling; hiding values keeps Watch running.")).changed()&&self.online_visible {
                self.watch_enabled=true;
            }
            if !globals{egui::ComboBox::from_id_salt("online-program-instance").selected_text(&self.online_instance).show_ui(ui,|ui|{for instance in &instances{ui.selectable_value(&mut self.online_instance,instance.clone(),instance);}});}
            if !matches{ui.colored_label(crate::theme::warning(),crate::i18n::tr("Source or task differs from the build; values hidden."));}
        });
        if !self.online_visible||!available{return None;}
        let instance=if globals{crate::i18n::tr("Globale variabler").to_owned()}else{self.online_instance.clone()};
        let prefix=format!("{}.",if globals{crate::online_values::GLOBALS.to_ascii_uppercase()}else{self.online_instance.to_ascii_uppercase()});
        let (first,members)=crate::watch_selection::online_reads(&artifact.variables,&prefix,extra,&|path|artifact.is_global(path));
        self.online_reads.retain(|_,reads|reads.at.elapsed()<STILL_SHOWN);
        self.online_reads.insert(prefix.clone(),OnlineReads{at:std::time::Instant::now(),program:artifact.md5.clone(),first,members});
        let read=self.watch_updated?;let max_age=Duration::from_millis((self.watch_interval_ms*3).max(2000));
        if self.watch_program!=artifact.md5||read.elapsed()>max_age {
            crate::theme::note(ui, crate::i18n::tr("Waiting for fresh Watch samples. No values are inferred."));return None;
        }
        let mut values:std::collections::BTreeMap<_,_>=artifact.variables.iter().filter_map(|variable|{
            let relative=variable.path.to_ascii_uppercase().strip_prefix(&prefix)?.to_owned();
            let raw=self.watch_values.get(&variable.path)?.clone();
            Some((relative,crate::online_values::Value{path:variable.path.clone(),kind:variable.kind.clone(),raw}))
        }).collect();
        // Exact global debug paths are shared by all configured instances. A local
        // symbol with the same relative name always takes precedence.
        for variable in artifact.variables.iter().filter(|variable|artifact.is_global(&variable.path)) {
            if let Some(raw)=self.watch_values.get(&variable.path) {
                values.entry(variable.path.to_ascii_uppercase()).or_insert_with(||crate::online_values::Value{path:variable.path.clone(),kind:variable.kind.clone(),raw:raw.clone()});
            }
        }
        let data=crate::online_values::Data{source:String::new(),instance,unit:String::new(),values,read,max_age};
        crate::theme::note(ui, crate::i18n::format("{} · sampled {} s ago · {} values", &[&data.instance.to_string(), &format!("{:.1}", read.elapsed().as_secs_f64()), &(data.values.len()).to_string()]));
        Some(data)
    }
}
#[cfg(debug_assertions)]
impl RuntimePanel {
    pub fn watch_preview_full(&mut self,ui:&mut egui::Ui){ui.heading(crate::i18n::tr("OFFLINE PREVIEW DATA · no runtime connection"));self.watch_trend.preview_full(ui);}
    pub fn watch_preview(&mut self,popout:bool) {
        let variables=vec![crate::build::Variable{address:None,array:0,element:0,path:"PREVIEW.SINE".into(),kind:"REAL".into(),size:4},crate::build::Variable{address:None,array:0,element:1,path:"PREVIEW.PULSE".into(),kind:"BOOL".into(),size:1}];
        self.profile_name="OFFLINE PREVIEW DATA".into();
        self.artifact=Some(crate::build::Artifact{runtime_io:None,task:self.task.clone(),source:String::new(),zip:String::new(),sha256:String::new(),md5:"offline-preview-data".into(),variables: variables.clone(),log:"Offline graph preview; no runtime contacted.".into(),target:None,retained:None,services:Vec::new()});
        self.watch_selection.paths=variables.iter().map(|v|v.path.clone()).collect();self.watch_trend.configure(&variables,"offline-preview-data");self.watch_graph=true;
        for variable in &variables{self.watch_trend.add(variable.path.clone(),variable.kind.clone());}
        let start=std::time::Instant::now()-Duration::from_secs(30);
        for index in 0..300 {
            let values=std::collections::BTreeMap::from([("PREVIEW.SINE".into(),format!("{:.3}",(index as f64/18.).sin()*20.+50.)),("PREVIEW.PULSE".into(),if index%40<20{"TRUE".into()}else{"FALSE".into()})]);
            self.watch_trend.sample(start+Duration::from_millis(index*100),&values,"offline-preview-data");self.watch_values=values;
        }
        self.message="OFFLINE PREVIEW DATA · no runtime connection or real measurements".into();
        if popout{self.watch_trend.preview_window();}
    }
}
impl RuntimePanel {
    /// The runtime records for the scope (runtime v0.25.0).
    pub fn scope_available(&self) -> bool {
        self.snapshot.as_ref().is_some_and(|s| s.capabilities.scope)
    }
    /// The running program's tasks, to record after.
    pub fn task_names(&self) -> Vec<String> {
        self.snapshot.as_ref().map(|s| s.tasks.iter().map(|t| t.name.clone()).collect()).unwrap_or_default()
    }
    /// The scope as a document.
    pub fn scope_ui(&mut self, ui: &mut egui::Ui) {
        let (tasks, available) = (self.task_names(), self.scope_available());
        if self.snapshot.is_some() && !available {
            ui.colored_label(crate::theme::warning(), crate::i18n::tr("This runtime cannot record for the scope; update it to Procerion runtime v0.25.0 or newer."));
        }
        self.scope.configure(self.artifact.as_ref());
        self.scope.trigger_supported = self.snapshot.as_ref().is_some_and(|s| s.capabilities.scope_trigger);
        self.scope.auto_supported = self.snapshot.as_ref().is_some_and(|s| s.capabilities.scope_auto);
        self.scope.blackbox_supported = self.snapshot.as_ref().is_some_and(|s| s.capabilities.blackbox);
        self.scope.notes_supported = self.snapshot.as_ref().is_some_and(|s| s.capabilities.user_notes);
        self.scope.show(ui, &tasks, available, false);
        self.scope_trace_request();
    }
    /// A trace chosen in the scope's bar, opened with the build (Studio 0.999.192).
    fn scope_trace_request(&mut self) {
        if let Some(index) = self.scope.take_trace_request() {
            self.scope.open_trace(index, self.artifact.as_ref());
        }
    }
    /// Opens trace `index` of this PLC in the scope.
    pub fn open_trace(&mut self, index: usize) -> bool {
        self.scope.open_trace(index, self.artifact.as_ref())
    }
    /// Whether the connected runtime notes the alarms of its alarm configuration in its
    /// recordings itself (runtime v0.45.0), so Studio leaves those out.
    pub fn marks_plc_alarms(&self) -> bool {
        self.snapshot.as_ref().is_some_and(|s| s.capabilities.alarm_marks)
    }
    /// Alarm changes from the visu designer's live preview (text, whether it came), noted in the
    /// PLC's scope recording and black box (Studio 0.999.144): only by a runtime that takes
    /// notes, and not while the PLC's own HMI gateway runs, since it notes its alarms itself.
    pub fn note_alarms(&mut self, notes: Vec<(String, bool)>) {
        let Some(snapshot) = &self.snapshot else { return };
        let gateway = snapshot.services.iter().any(|s| s.name == "hmi-gateway" && s.state == plc_runtime_client::ServiceState::Running);
        if !snapshot.capabilities.scope_notes || gateway {
            return;
        }
        let saves = snapshot.capabilities.alarm_saves;
        for (text, raised) in notes {
            self.scope.queue_alarm_note(&text, raised && saves);
        }
    }
    /// Each frame: the scope's next request when the connection is free, and its window.
    fn scope_tick(&mut self, ctx: &egui::Context) {
        self.scope.configure(self.artifact.as_ref());
        self.scope.instruments_tick(ctx);
        self.scope.trigger_supported = self.snapshot.as_ref().is_some_and(|s| s.capabilities.scope_trigger);
        self.scope.auto_supported = self.snapshot.as_ref().is_some_and(|s| s.capabilities.scope_auto);
        self.scope.blackbox_supported = self.snapshot.as_ref().is_some_and(|s| s.capabilities.blackbox);
        self.scope.notes_supported = self.snapshot.as_ref().is_some_and(|s| s.capabilities.user_notes);
        if self.scope_available() && !self.busy {
            if let Some((method, params)) = self.scope.request(self.artifact.as_ref(), std::time::Instant::now()) {
                self.send(Action::Scope(method, params));
            }
        }
        if self.scope.recording() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let (tasks, available) = (self.task_names(), self.scope_available());
        let label = format!("{} · {}", self.profile_name, self.endpoint);
        self.scope.window(ctx, &label, &tasks, available);
        self.scope_trace_request();
    }
    pub fn trend_window(&mut self,ctx:&egui::Context) {
        self.watch_selection.limit=self.watch_symbol_limit();
        self.scope_tick(ctx);
        self.service_log_tick(ctx);
        self.service_log.window(ctx);
        self.online_change_window(ctx);
        if !self.watch_trend.active(){return;}
        if let Some(artifact)=&self.artifact {self.watch_trend.configure(&artifact.variables,&artifact.md5);}
        else {self.watch_trend.configure(&[],"");}
        self.watch_trend.window(ctx,&format!("{} · {}",self.profile_name,self.endpoint));
    }
}
/// The × at the end of a Watch row.
fn remove_button(ui: &egui::Ui, row: &egui::Response, path: &str) -> bool {
    let rect = egui::Rect::from_min_max(egui::pos2(row.rect.right() - 30., row.rect.top()), row.rect.max);
    let response = ui
        .interact(rect, ui.scope_id().with(("watch-remove", path)), egui::Sense::click())
        .on_hover_text(crate::i18n::tr("Remove from Watch"));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "×"));
    let color = if response.hovered() { crate::theme::text() } else { crate::theme::muted().gamma_multiply(0.7) };
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "×", egui::FontId::proportional(15.), color);
    response.clicked()
}
/// The last readings as a small curve between their own lowest and highest value.
fn curve(painter: &egui::Painter, area: egui::Rect, points: &std::collections::VecDeque<f64>, steps: bool) {
    if points.len() < 2 {
        return;
    }
    let (low, high) = points.iter().fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
    let (low, high) = if steps { (0., 1.) } else { (low, high) };
    let at = |index: usize, value: f64| {
        let y = if high > low { ((value - low) / (high - low)) as f32 } else { 0.5 };
        egui::pos2(area.left() + area.width() * index as f32 / (HISTORY - 1) as f32, area.bottom() - area.height() * y)
    };
    let mut line: Vec<egui::Pos2> = Vec::with_capacity(points.len() * 2);
    for (index, value) in points.iter().enumerate() {
        let point = at(index, *value);
        if let (true, Some(last)) = (steps, line.last().copied()) {
            line.push(egui::pos2(point.x, last.y));
        }
        line.push(point);
    }
    painter.add(egui::Shape::line(line, egui::Stroke::new(1.4_f32, crate::theme::accent())));
}
/// One line with a running task's figures.
/// A task type's name on the task page.
pub fn kind_text(kind: crate::task::Kind) -> &'static str {
    match kind {
        crate::task::Kind::Cyclic => crate::i18n::tr("Syklisk"),
        crate::task::Kind::Event => crate::i18n::tr("Event"),
        crate::task::Kind::Freewheeling => crate::i18n::tr("Freewheeling"),
    }
}

/// When a task runs, short: "100 ms", "Event Main_1.Start" or "Freewheeling".
pub fn task_timing_text(task: &crate::task::Task) -> String {
    match task.kind {
        crate::task::Kind::Cyclic => format!("{} ms", task.interval_ms),
        crate::task::Kind::Event => format!("{} {}", kind_text(task.kind), task.event),
        crate::task::Kind::Freewheeling => kind_text(task.kind).to_string(),
    }
}

pub fn live_task_text(task: &plc_runtime_client::TaskStatus) -> String {
    let ms = |ns: u64| format!("{:.3}", ns as f64 / 1e6);
    // Event and freewheeling tasks have no interval (period 0, runtime v0.20).
    let mut line = if task.period_ns == 0 {
        crate::i18n::format(
            "Online: {} runs · last {} ms · longest {} ms",
            &[&task.runs.to_string(), &ms(task.last_ns), &ms(task.max_ns)],
        )
    } else {
        crate::i18n::format(
            "Online: every {} ms · {} runs · last {} ms · longest {} ms · started up to {} ms late · {} overruns",
            &[&ms(task.period_ns), &task.runs.to_string(), &ms(task.last_ns), &ms(task.max_ns), &ms(task.max_jitter_ns), &task.overruns.to_string()],
        )
    };
    if task.thread {
        line.push_str(" · ");
        line.push_str(crate::i18n::tr("own thread"));
    }
    if task.bus {
        line.push_str(" · ");
        line.push_str(crate::i18n::tr("bus cycle task"));
    }
    line
}

/// The `version = "…"` of a runtime.toml or driver.toml.
fn toml_version(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "version").then(|| value.trim().trim_matches('"').to_owned())
    })
}

/// What the runtime package offers the connected runtime ([`RuntimePanel::runtime_update`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeOffer {
    pub have: String,
    pub available: String,
    pub dir: PathBuf,
    /// Whether the runtime itself is newer.
    pub newer: bool,
    /// Bus drivers of another version than the runtime has: (name, installed version, the package's).
    pub drivers: Vec<(String, Option<String>, String)>,
    /// The runtime lacks the OPC UA server the package has.
    pub opcua: bool,
    /// The key the package's `update-signature.json` names (not checked here; the runtime does).
    pub signer: Option<String>,
}

impl RuntimeOffer {
    pub fn driver_text(&self) -> String {
        self.drivers
            .iter()
            .map(|(name, have, available)| match have {
                Some(have) => format!("{name} {have} → {available}"),
                None => format!("{name} {available} ({})", crate::i18n::tr("ny")),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn text(&self) -> String {
        if self.newer {
            crate::i18n::format("Ny runtime tilgjengelig: v{} (runtimen har {}).", &[&self.available, &self.have])
        } else if self.drivers.is_empty() {
            crate::i18n::tr("The runtime lacks the OPC UA server: an update brings it.").to_string()
        } else {
            crate::i18n::format("Nye bussdrivere tilgjengelig: {}.", &[&self.driver_text()])
        }
    }
}

/// The key id in an update folder's `update-signature.json`.
fn update_signer(dir: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("update-signature.json")).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value.get("key")?.as_str().map(str::to_owned)
}

fn version_number(v: &str) -> Vec<u64> {
    v.trim_start_matches('v').split('.').map(|p| p.split(|c: char| !c.is_ascii_digit()).next().unwrap_or("").parse().unwrap_or(0)).collect()
}

/// The offer from the runtime's version and drivers and the package's: a newer runtime always;
/// drivers that differ beside the same runtime only when it takes an update of its own version
/// (v0.51.0), and drivers it reports (an older runtime reports none).
fn update_offer(
    have: String,
    available: String,
    installed: &[plc_runtime_client::DriverStatus],
    mut package: Vec<(String, String)>,
    dir: PathBuf,
    opcua: bool,
) -> Option<RuntimeOffer> {
    package.sort();
    let drivers: Vec<(String, Option<String>, String)> = package
        .into_iter()
        .filter_map(|(name, version)| {
            let current = installed.iter().find(|d| d.name == name).map(|d| d.version.clone());
            (current.as_deref() != Some(version.as_str())).then_some((name, current, version))
        })
        .collect();
    let newer = version_number(&available) > version_number(&have);
    let same = version_number(&available) == version_number(&have);
    let takes_same = version_number(&have) >= vec![0, 51, 0];
    if newer || (same && takes_same && ((!installed.is_empty() && !drivers.is_empty()) || opcua)) {
        Some(RuntimeOffer { have, available, dir, newer, drivers, opcua, signer: None })
    } else {
        None
    }
}

#[cfg(test)]
pub(crate) mod tests {

    #[test]
    fn the_address_of_a_plc_is_enough() {
        let usual = "tls://localhost:7400";
        assert_eq!(super::full_address(" 192.168.1.10 ", usual), "tls://192.168.1.10:7400");
        assert_eq!(super::full_address("plc-1:7500", usual), "tls://plc-1:7500");
        assert_eq!(super::full_address("tls://plc-1", usual), "tls://plc-1:7400");
        assert_eq!(super::full_address("tls://plc-1:7400", usual), "tls://plc-1:7400");
        assert_eq!(super::full_address("tcp://127.0.0.1:1", usual), "tcp://127.0.0.1:1");
        assert_eq!(super::full_address("[fe80::1]", usual), "tls://[fe80::1]:7400");
        assert_eq!(super::full_address("fe80::1", usual), "fe80::1");
        assert_eq!(super::full_address("", usual), "");
        assert_eq!(super::full_address("plc-1", ""), "plc-1");
    }

    #[test]
    fn connecting_without_a_login_opens_the_page_at_the_missing_field() {
        let package = RuntimePackage::parse(include_str!("../../../packages/org.procerion.runtime/package.toml")).unwrap();
        let mut panel = RuntimePanel { endpoint: "192.168.1.10".into(), ..Default::default() };
        panel.package = Some(package);
        panel.quick_connect();
        assert!(std::mem::take(&mut panel.connection_requested) && !panel.busy());
        assert_eq!(panel.connection_focus.take(), Some(super::ConnectionField::User));
        assert_eq!(panel.endpoint, "tls://192.168.1.10:7400");
        panel.username = "operator".into();
        panel.quick_connect();
        assert!(panel.connection_requested && !panel.busy());
        assert_eq!(panel.connection_focus, Some(super::ConnectionField::Password));
    }

    #[test]
    fn a_password_that_was_not_the_problem_is_given_back() {
        let mut panel = RuntimePanel { trying: "made-up".into(), ..Default::default() };
        panel.fail(RpcError::new(ErrorKind::Unavailable, "no answer"));
        assert_eq!(panel.password, "made-up");
        panel.password.clear();
        panel.trying = "made-up".into();
        panel.fail(RpcError::new(ErrorKind::Authentication, "wrong"));
        assert!(panel.password.is_empty() && panel.trying.is_empty());
        assert_eq!(panel.connection_focus, Some(super::ConnectionField::Password));
    }
    #[test]
    fn new_bus_drivers_are_offered_beside_the_same_runtime_when_it_takes_them() {
        let driver = |name: &str, version: &str| plc_runtime_client::DriverStatus { name: name.into(), version: version.into(), ..Default::default() };
        let package = || vec![("profinet".to_owned(), "0.9.0".to_owned()), ("ethercat".to_owned(), "0.1.0".to_owned())];
        let dir = std::path::PathBuf::from("pkg");
        let installed = [driver("ethercat", "0.1.0"), driver("profinet", "0.8.0")];
        // The same runtime with a newer PROFINET driver.
        let offer = super::update_offer("0.51.0".into(), "0.51.0".into(), &installed, package(), dir.clone(), false).unwrap();
        assert!(!offer.newer);
        assert_eq!(offer.drivers, vec![("profinet".to_owned(), Some("0.8.0".to_owned()), "0.9.0".to_owned())]);
        assert!(offer.driver_text().contains("profinet 0.8.0 → 0.9.0"));
        // Everything the same: nothing to offer.
        let same = [driver("ethercat", "0.1.0"), driver("profinet", "0.9.0")];
        assert!(super::update_offer("0.51.0".into(), "0.51.0".into(), &same, package(), dir.clone(), false).is_none());
        // A runtime before v0.51.0 refuses its own version, and reports no drivers.
        assert!(super::update_offer("0.50.0".into(), "0.50.0".into(), &installed, package(), dir.clone(), false).is_none());
        // A newer runtime is offered with what changes among the drivers.
        let offer = super::update_offer("0.48.0".into(), "0.51.0".into(), &[], package(), dir.clone(), false).unwrap();
        assert!(offer.newer);
        assert_eq!(offer.drivers.len(), 2);
        // The same runtime without the OPC UA server the package has: offered for it alone.
        let offer = super::update_offer("0.73.0".into(), "0.73.0".into(), &same, package(), dir, true).unwrap();
        assert!(!offer.newer && offer.opcua && offer.drivers.is_empty());
        assert!(offer.text().contains("OPC UA"));
        // The package's signer is read from its signature file.
        let folder = std::env::temp_dir().join(format!("procerion-signer-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let _ = std::fs::remove_file(folder.join("update-signature.json"));
        assert_eq!(super::update_signer(&folder), None);
        std::fs::write(folder.join("update-signature.json"), r#"{"format":1,"key":"0123456789abcdef","manifest":"","signature":""}"#).unwrap();
        assert_eq!(super::update_signer(&folder).as_deref(), Some("0123456789abcdef"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// The texts of Watch drawn `width` wide, after clicking at `click` if given.
    fn watch_texts(ctx: &egui::Context, panel: &mut super::RuntimePanel, width: f32, click: Option<egui::Pos2>) -> Vec<(String, egui::Pos2)> {
        fn collect(shape: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
            match shape {
                egui::Shape::Text(t) => out.push((t.galley.job.text.clone(), t.pos + t.galley.size() / 2.)),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }
        let mut texts = Vec::new();
        let mut events = click.map(|pos| {
            let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            vec![vec![egui::Event::PointerMoved(pos)], vec![button(true)], vec![button(false)]]
        }).unwrap_or_default();
        events.extend([vec![], vec![]]);
        for events in events {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 700.))), events, ..Default::default() };
            let output = procerion_ui::preview::run(ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| panel.watch_ui(ui, true));
            });
            texts.clear();
            output.shapes.iter().for_each(|s| collect(&s.shape, &mut texts));
        }
        texts
    }

    /// A panel with a build of three variables, for the Watch tests and the previews.
    pub(crate) fn watch_panel(list: &[&str]) -> super::RuntimePanel {
        let variables = [("MAIN_1.SPEED", "REAL"), ("MAIN_1.RUN", "BOOL"), ("MAIN_1.LEVEL", "INT"), ("MAIN_1.PUMP.TOTAL", "DINT"), ("GRIDPOWER", "REAL")]
            .iter()
            .enumerate()
            .map(|(i, (path, kind))| crate::build::Variable { address: None, array: 0, element: i as u16 as _, path: path.to_string(), kind: kind.to_string(), size: 4 })
            .collect();
        let artifact = Some(crate::build::Artifact { runtime_io: None, task: Default::default(), source: String::new(), zip: String::new(), sha256: String::new(), md5: "build".into(), variables, log: String::new(), target: None, retained: None, services: Vec::new() });
        let mut panel = super::RuntimePanel { artifact, ..Default::default() };
        panel.set_watch_list(list.iter().map(|p| p.to_string()).collect());
        for i in 0..90 {
            let value = |v: f64| format!("{v:.2}");
            panel.show_watch("build".into(), [
                ("MAIN_1.SPEED".to_string(), value(50. + 20. * (i as f64 / 9.).sin())),
                ("MAIN_1.RUN".to_string(), if i % 30 < 18 { "TRUE".into() } else { "FALSE".into() }),
                ("MAIN_1.LEVEL".to_string(), (i / 3).to_string()),
                ("GRIDPOWER".to_string(), value(3.2)),
            ].into());
        }
        panel
    }

    #[test]
    fn watch_starts_empty_and_shows_what_the_user_adds_with_a_button_to_remove_it() {
        let has = |texts: &[(String, egui::Pos2)], text: &str| texts.iter().any(|(t, _)| t == text);
        let at = |texts: &[(String, egui::Pos2)], text: &str| texts.iter().find(|(t, _)| t == text).unwrap().1;
        let ctx = egui::Context::default();
        let mut panel = watch_panel(&[]);
        let texts = watch_texts(&ctx, &mut panel, 1400., None);
        assert!(has(&texts, crate::i18n::tr("Nothing in Watch yet")), "{texts:?}");
        assert!(!has(&texts, crate::i18n::tr("Clear samples")), "no graph until it is wanted");
        // The button asks Studio, which knows the open program.
        let add = at(&texts, crate::i18n::tr("Add the open program's variables"));
        watch_texts(&ctx, &mut panel, 1400., Some(add));
        assert!(std::mem::take(&mut panel.watch_open_program));
        // The rows, one that this build does not have, and × to take one out.
        let mut panel = watch_panel(&["MAIN_1.SPEED", "MAIN_1.RUN", "MAIN_1.GONE"]);
        let ctx = egui::Context::default();
        let texts = watch_texts(&ctx, &mut panel, 1000., None);
        assert!(has(&texts, "MAIN_1.SPEED") && has(&texts, "MAIN_1.RUN") && has(&texts, "MAIN_1.GONE"));
        assert!(has(&texts, crate::i18n::tr("Finnes ikke i dette bygget")) && !has(&texts, "MAIN_1.LEVEL"));
        assert_eq!(panel.watch_history["MAIN_1.SPEED"].len(), 90);
        let row = at(&texts, "MAIN_1.SPEED").y;
        let remove = texts.iter().find(|(t, p)| t == "×" && (p.y - row).abs() < 4.).unwrap().1;
        watch_texts(&ctx, &mut panel, 1000., Some(remove));
        assert_eq!(panel.watch_list(), ["MAIN_1.GONE", "MAIN_1.RUN"]);
        // A narrow pane keeps the name and the value.
        let texts = watch_texts(&egui::Context::default(), &mut panel, 340., None);
        assert!(has(&texts, "MAIN_1.RUN") && !has(&texts, "BOOL"), "{texts:?}");
    }

    #[test]
    fn the_task_page_shows_the_running_task_figures() {
        use plc_runtime_client::{RunState, Snapshot, TaskStatus};
        let mut panel = super::RuntimePanel::default();
        let fast = TaskStatus {
            name: "FAST".into(),
            period_ns: 10_000_000,
            runs: 600,
            last_ns: 41_000,
            max_ns: 180_000,
            max_jitter_ns: 95_000,
            thread: true,
            bus: true,
            ..Default::default()
        };
        let snapshot = |state| Snapshot { login: None, drivers: Vec::new(),
            version: "procerion-runtime 0.18.0".into(),
            state,
            capabilities: Default::default(),
            test_server: false,
            target: None,
            services: Vec::new(),
            io: None,
            remote_io: Vec::new(),
            tasks: vec![fast.clone()],
        };
        panel.snapshot = Some(snapshot(RunState::Running));
        assert_eq!(panel.live_task("Fast"), Some(fast.clone()), "names compare without case");
        assert_eq!(panel.live_task("Slow"), None);
        let text = super::live_task_text(&fast);
        assert!(text.contains("every 10.000 ms") && text.contains("600 runs"), "{text}");
        assert!(text.contains("longest 0.180 ms") && text.contains("own thread") && text.contains("bus cycle task"), "{text}");
        panel.snapshot = Some(snapshot(RunState::Stopped));
        assert_eq!(panel.live_task("Fast"), None, "only while the program runs");
    }
    #[test]
    fn a_program_page_names_the_task_that_calls_it() {
        use crate::task::Call;
        let call = |program: &str| Call { program: program.into(), instance: format!("{program}_1") };
        let mut panel = super::RuntimePanel::default();
        panel.task.set_calls_of(0, vec![call("Main"), call("POU_LD")]);
        let fast = panel.task.add_task().unwrap();
        let mut task = panel.task.task(fast).unwrap();
        task.name = "Fast".into();
        task.interval_ms = 10;
        task.calls = vec![call("POU_MPBUS")];
        panel.task.set_task(fast, task);
        let names = |panel: &super::RuntimePanel, program| panel.bound_tasks(program).into_iter().map(|t| t.name).collect::<Vec<_>>();
        assert_eq!(names(&panel, Some("pou_mpbus")), vec!["Fast"]);
        assert_eq!(names(&panel, Some("POU_LD")), vec![panel.task.name.clone()]);
        assert!(names(&panel, Some("Unused")).is_empty());
        // The Main page: the task that calls Main, and none when it is not called.
        assert!(names(&panel, None).is_empty());
        panel.task.add_call(fast, "@main", true);
        assert_eq!(names(&panel, None), vec!["Fast"]);
    }
    #[test]
    fn changed_runtime_io_blocks_upload_before_worker_dispatch() {
        let mut panel = RuntimePanel {
            runtime_io: Some(crate::runtime_io::tests::config()),
            ..Default::default()
        };
        let artifact = crate::build::Artifact {
            runtime_io: None,
            task: Default::default(),
            source: String::new(),
            zip: "unused.zip".into(),
            sha256: String::new(),
            md5: String::new(),
            variables: Vec::new(),
            log: String::new(),
            target: None,
            retained: None,
            services: Vec::new(),
        };
        panel.send(Action::Deploy(artifact, false));
        assert!(!panel.busy());
        assert!(panel.message.contains("rebuild before upload"));
    }
    #[test]
    fn build_progress_keeps_worker_busy_until_terminal_result() {
        let mut panel = super::RuntimePanel::default();
        let (responses, receiver) = std::sync::mpsc::sync_channel(4);
        panel.receiver = receiver;
        panel.busy = true;
        responses
            .send(Ok(super::Response::BuildProgress("Compiling ST".into())))
            .unwrap();
        panel.poll(&eframe::egui::Context::default());
        assert!(panel.busy());
        assert!(panel.build_log.contains("Build stage: Compiling ST"));
        responses
            .send(Ok(super::Response::Built(Err("compiler failed".into()))))
            .unwrap();
        panel.poll(&eframe::egui::Context::default());
        assert!(!panel.busy());
        assert_eq!(panel.build_log, "compiler failed");
        assert!(panel.artifact.is_none());
    }
    #[test]
    fn the_watch_report_for_the_assistant_shows_connection_values_and_filter() {
        let mut panel = super::RuntimePanel::default();
        assert!(panel.watch_report("").starts_with("Not connected"));
        panel.snapshot = Some(super::Snapshot { login: None, drivers: Vec::new(),
            version: "test".into(),
            state: super::RunState::Running,
            capabilities: Default::default(),
            test_server: false,
            target: None,
            services: Vec::new(),
            io: None,
            remote_io: Vec::new(),
            tasks: Vec::new(),
        });
        assert!(panel.watch_report("").contains("Watch has no values yet"));
        panel.watch_values = [("MAININSTANCE.LAMP", "TRUE"), ("MAININSTANCE.COUNT", "7")]
            .into_iter()
            .map(|(p, v)| (p.to_string(), v.to_string()))
            .collect();
        panel.watch_updated = Some(std::time::Instant::now());
        let report = panel.watch_report("");
        assert!(report.contains("MAININSTANCE.LAMP = TRUE\n"), "{report}");
        assert!(report.contains("MAININSTANCE.COUNT = 7\n"), "{report}");
        assert!(report.contains("No variables are forced."), "{report}");
        let filtered = panel.watch_report("lamp");
        assert!(filtered.contains("LAMP") && !filtered.contains("COUNT"), "{filtered}");
        assert!(panel.watch_report("nothing").contains("No Watch value matches"));
    }
    /// Studio 0.999.144: alarms from the visu preview go to a runtime that takes notes, with
    /// `raised` only when it saves at alarms, and not while the PLC's HMI gateway runs.
    #[test]
    fn alarms_from_the_visu_preview_are_noted_on_the_plc() {
        let mut panel = super::RuntimePanel::default();
        let notes = || vec![("raised: Tank high (Tank.High)".to_owned(), true), ("cleared: Tank high (Tank.High)".to_owned(), false)];
        panel.note_alarms(notes());
        assert!(panel.scope.queued_for_test().is_empty(), "not connected");
        let snapshot = |capabilities: plc_runtime_client::Capabilities, services: Vec<plc_runtime_client::ServiceStatus>| super::Snapshot { login: None, drivers: Vec::new(),
            version: "test".into(),
            state: super::RunState::Running,
            capabilities,
            test_server: false,
            target: None,
            services,
            io: None,
            remote_io: Vec::new(),
            tasks: Vec::new(),
        };
        panel.snapshot = Some(snapshot(Default::default(), Vec::new()));
        panel.note_alarms(notes());
        assert!(panel.scope.queued_for_test().is_empty(), "a runtime without notes");
        let notes_only = plc_runtime_client::Capabilities { scope_notes: true, ..Default::default() };
        panel.snapshot = Some(snapshot(notes_only.clone(), Vec::new()));
        panel.note_alarms(notes());
        let queued = panel.scope.queued_for_test();
        assert_eq!(queued.len(), 2);
        assert_eq!(queued[0], (plc_runtime_client::scope::SCOPE_NOTE_METHOD, serde_json::json!({"kind": "alarm", "text": "raised: Tank high (Tank.High)"})), "no raised before v1.23");
        let mut panel = super::RuntimePanel { snapshot: Some(snapshot(plc_runtime_client::Capabilities { alarm_saves: true, ..notes_only.clone() }, Vec::new())), ..Default::default() };
        panel.note_alarms(notes());
        assert_eq!(panel.scope.queued_for_test()[0].1["raised"], true);
        assert!(panel.scope.queued_for_test()[1].1.get("raised").is_none());
        // The PLC's gateway notes its alarms itself.
        let gateway = plc_runtime_client::ServiceStatus { name: "hmi-gateway".into(), state: plc_runtime_client::ServiceState::Running, restarts: 0, message: String::new() };
        let mut panel = super::RuntimePanel { snapshot: Some(snapshot(notes_only, vec![gateway])), ..Default::default() };
        panel.note_alarms(notes());
        assert!(panel.scope.queued_for_test().is_empty());
    }

    #[test]
    fn the_visu_preview_reads_its_signals_through_watch() {
        use plc_studio::visu_signals::Signal;
        let mut panel = super::RuntimePanel::default();
        let paths = vec![
            ("Main.Lamp".to_string(), "Main.Lamp".to_string()),
            ("{zone}.Temp".to_string(), "ZONE1.TEMP".to_string()),
            ("Main.Missing".to_string(), "Main.Missing".to_string()),
        ];
        let live = panel.visu_live(&paths);
        assert!(live.status.starts_with("Not connected") && !live.connected);
        panel.snapshot = Some(super::Snapshot { login: None, drivers: Vec::new(),
            version: "test".into(),
            state: super::RunState::Running,
            capabilities: plc_runtime_client::Capabilities {
                variables: plc_runtime_client::VariableAccess { read: true, max_symbols: 32, ..Default::default() },
                ..Default::default()
            },
            test_server: false,
            target: None,
            services: Vec::new(),
            io: None,
            remote_io: Vec::new(),
            tasks: Vec::new(),
        });
        assert!(panel.visu_live(&paths).status.starts_with("Build and upload"));
        let variable = |path: &str| -> plc_studio::watch_data::Variable {
            serde_json::from_value(serde_json::json!({"arrayIdx":0,"elemIdx":0,"path":path,"type":"BOOL","size":1})).unwrap()
        };
        panel.artifact = Some(crate::build::Artifact {
            runtime_io: None,
            task: Default::default(),
            source: String::new(),
            zip: String::new(),
            sha256: String::new(),
            md5: "program-1".into(),
            variables: vec![variable("MAIN.LAMP"), variable("ZONE1.TEMP"), variable("MAIN.OTHER")],
            log: String::new(),
            target: None,
            retained: None,
            services: Vec::new(),
        });
        let live = panel.visu_live(&paths);
        assert!(panel.watch_enabled);
        // Read beside Watch without changing its list, and first when Watch is full.
        assert!(!panel.watch_selection.paths.contains("MAIN.LAMP"));
        panel.snapshot.as_mut().unwrap().capabilities.variables.max_symbols = 2;
        panel.watch_selection.paths = ["MAIN.OTHER".to_string()].into();
        let request = panel.watch_request(panel.artifact.as_ref().unwrap()).unwrap();
        let read: Vec<_> = request.variables.iter().map(|v| v.path.as_str()).collect();
        assert_eq!(read, ["MAIN.LAMP", "ZONE1.TEMP"], "the preview's signals take the two places");
        panel.visu_paths_at = Some(std::time::Instant::now() - Duration::from_secs(3));
        let request = panel.watch_request(panel.artifact.as_ref().unwrap()).unwrap();
        let read: Vec<_> = request.variables.iter().map(|v| v.path.as_str()).collect();
        assert_eq!(read, ["MAIN.OTHER"], "a preview that stopped asking is dropped");
        // STRING only to a runtime that announces it (plugin API v1.13): an older runtime keeps
        // reading the rest, and a write or force of a STRING is refused with a reason.
        let text: plc_studio::watch_data::Variable = serde_json::from_value(serde_json::json!({"arrayIdx":0,"elemIdx":5,"path":"MAIN.NAME","type":"STRING","size":127})).unwrap();
        panel.artifact.as_mut().unwrap().variables.push(text);
        panel.watch_selection.paths = ["MAIN.OTHER".to_string(), "MAIN.NAME".to_string()].into();
        panel.snapshot.as_mut().unwrap().capabilities.variables.max_symbols = 64;
        let request = panel.watch_request(panel.artifact.as_ref().unwrap()).unwrap();
        assert!(request.variables.iter().all(|v| v.kind != "STRING"), "an older runtime gets no STRING");
        panel.snapshot.as_mut().unwrap().capabilities.variables.write = true;
        panel.snapshot.as_mut().unwrap().capabilities.variables.write_modes = vec![WriteMode::Write];
        let refused = panel.visu_write("main.name", "Hei", false).unwrap_err();
        assert!(refused.contains("STRING"), "{refused}");
        panel.snapshot.as_mut().unwrap().capabilities.variables.strings = true;
        let request = panel.watch_request(panel.artifact.as_ref().unwrap()).unwrap();
        assert!(request.variables.iter().any(|v| v.kind == "STRING"));
        panel.artifact.as_mut().unwrap().variables.retain(|v| v.kind != "STRING");
        panel.visu_live(&paths);
        assert!(!live.current);
        assert!(live.status.contains("waiting") && live.status.contains("1 not in the build"), "{}", live.status);
        // A failed read turns Watch off; the preview turns it on again, at most every 5 s,
        // and says why it stopped in between.
        panel.watch_enabled = false;
        panel.message = "different program".into();
        panel.visu_live(&paths);
        assert!(panel.watch_enabled, "the preview tries again");
        panel.watch_enabled = false;
        assert!(panel.visu_live(&paths).status.contains("different program"));
        assert!(!panel.watch_enabled, "not again within 5 s");
        panel.visu_live_retry = Some(std::time::Instant::now() - Duration::from_secs(6));
        panel.visu_live(&paths);
        assert!(panel.watch_enabled, "again after 5 s");
        panel.watch_program = "program-1".into();
        panel.watch_values = [("MAIN.LAMP", "TRUE"), ("ZONE1.TEMP", "FALSE ⚠ Uncertain")]
            .into_iter()
            .map(|(p, v)| (p.to_string(), v.to_string()))
            .collect();
        panel.watch_updated = Some(std::time::Instant::now());
        let live = panel.visu_live(&paths[..2]);
        assert!(live.current, "{}", live.status);
        assert_eq!(live.values["Main.Lamp"], Signal::Text("TRUE".into()));
        assert_eq!(live.values["{zone}.Temp"], Signal::Text("FALSE".into()));
        assert!(live.status.contains("2 of 2"), "{}", live.status);
    }
    #[test]
    fn forces_are_sent_tracked_and_guard_disconnecting() {
        let dir = std::env::temp_dir().join(format!("procerion-panel-force-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut panel = super::RuntimePanel::default();
        let (sender, commands) = std::sync::mpsc::sync_channel(4);
        let (responses, receiver) = std::sync::mpsc::sync_channel(4);
        panel.sender = sender;
        panel.receiver = receiver;
        panel.forces = crate::watch_force::Forces::with_audit(dir.join("writes.jsonl"));
        panel.snapshot = Some(super::Snapshot { login: None, drivers: Vec::new(),
            version: "test".into(),
            state: super::RunState::Running,
            capabilities: Default::default(),
            test_server: false,
            target: None,
            services: Vec::new(),
            io: None,
            remote_io: Vec::new(),
            tasks: Vec::new(),
        });
        let symbol = plc_runtime_client::Symbol {
            path: "MAIN.LAMP".into(),
            kind: "BOOL".into(),
            address: serde_json::json!({"array": 0, "element": 2}),
        };
        panel.send_force(crate::watch_force::Command::Force(
            "p1".into(),
            symbol,
            plc_runtime_client::IecValue::Bool(true),
            Some("FALSE".into()),
        ));
        assert!(matches!(
            commands.try_recv().unwrap(),
            super::Action::Write(program, super::WriteMode::Force, targets)
                if program == "p1" && targets.len() == 1
        ));
        responses
            .send(Ok(super::Response::Written(Ok(()))))
            .unwrap();
        panel.poll(&eframe::egui::Context::default());
        assert!(panel.forces.is_forced("MAIN.LAMP"));
        panel.send(super::Action::Disconnect);
        assert!(commands.try_recv().is_err());
        assert!(panel.message.contains("forced"));
        panel.send(super::Action::Disconnect);
        assert!(matches!(commands.try_recv().unwrap(), super::Action::Disconnect));
        assert!(!panel.forces.is_forced("MAIN.LAMP"));
        let log = std::fs::read_to_string(dir.join("writes.jsonl")).unwrap();
        assert_eq!(log.lines().count(), 3);
        assert!(log.contains("left_forced"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn a_recipe_is_checked_first_then_written_in_parts_of_64_and_logged() {
        let dir = std::env::temp_dir().join(format!("procerion-panel-recipe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut panel = super::RuntimePanel::default();
        let (sender, commands) = std::sync::mpsc::sync_channel(4);
        let (responses, receiver) = std::sync::mpsc::sync_channel(4);
        panel.sender = sender;
        panel.receiver = receiver;
        panel.forces = crate::watch_force::Forces::with_audit(dir.join("writes.jsonl"));
        let values: Vec<(String, String)> = (0..70).map(|i| (format!("MAIN.V[{i}]"), i.to_string())).collect();
        assert!(panel.recipe_write("A", &values).is_err(), "not connected");
        panel.snapshot = Some(super::Snapshot { login: None, drivers: Vec::new(),
            version: "test".into(),
            state: super::RunState::Running,
            capabilities: plc_runtime_client::Capabilities {
                variables: plc_runtime_client::VariableAccess { read: true, write: true, write_modes: vec![WriteMode::Write], max_symbols: 64, ..Default::default() },
                ..Default::default()
            },
            test_server: false,
            target: None,
            services: Vec::new(),
            io: None,
            remote_io: Vec::new(),
            tasks: Vec::new(),
        });
        assert!(panel.recipe_write("A", &values).unwrap_err().contains("Build"), "no build yet");
        let variable = |i: usize| -> plc_studio::watch_data::Variable {
            serde_json::from_value(serde_json::json!({"arrayIdx":0,"elemIdx":i,"path":format!("MAIN.V[{i}]"),"type":"INT","size":2})).unwrap()
        };
        panel.artifact = Some(crate::build::Artifact {
            runtime_io: None,
            task: Default::default(),
            source: String::new(),
            zip: String::new(),
            sha256: String::new(),
            md5: "program-1".into(),
            variables: (0..70).map(variable).collect(),
            log: String::new(),
            target: None,
            retained: None,
            services: Vec::new(),
        });
        // A bad value or an unknown variable stops it before anything is sent.
        let mut bad = values.clone();
        bad[69].1 = "many".into();
        assert!(panel.recipe_write("A", &bad).unwrap_err().contains("MAIN.V[69]"));
        bad[69] = ("MAIN.GONE".into(), "1".into());
        assert!(panel.recipe_write("A", &bad).unwrap_err().contains("MAIN.GONE"));
        assert!(commands.try_recv().is_err());
        // 70 values: 64, then 6, each a plain write, each value in the audit log.
        assert_eq!(panel.recipe_write("A", &values), Ok(70));
        assert!(!panel.recipe_ready());
        assert!(matches!(commands.try_recv().unwrap(), super::Action::Write(p, WriteMode::Write, t) if p == "program-1" && t.len() == 64));
        responses.send(Ok(super::Response::Written(Ok(())))).unwrap();
        panel.poll(&eframe::egui::Context::default());
        assert!(matches!(commands.try_recv().unwrap(), super::Action::Write(_, WriteMode::Write, t) if t.len() == 6));
        assert_eq!(panel.take_recipe_result(), None);
        responses.send(Ok(super::Response::Written(Ok(())))).unwrap();
        panel.poll(&eframe::egui::Context::default());
        assert_eq!(panel.take_recipe_result(), Some(super::RecipeOutcome::Written(Ok(crate::i18n::format("Wrote the recipe {} ({} values).", &["A", "70"])))));
        assert_eq!(std::fs::read_to_string(dir.join("writes.jsonl")).unwrap().lines().count(), 70);
        assert!(panel.recipe_ready());
        // A refused part says how far it got.
        panel.recipe_write("A", &values).unwrap();
        commands.try_recv().unwrap();
        responses.send(Ok(super::Response::Written(Ok(())))).unwrap();
        panel.poll(&eframe::egui::Context::default());
        commands.try_recv().unwrap();
        responses.send(Ok(super::Response::Written(Err(super::RpcError::new(super::ErrorKind::Busy, "refused"))))).unwrap();
        panel.poll(&eframe::egui::Context::default());
        match panel.take_recipe_result() {
            Some(super::RecipeOutcome::Written(Err(text))) => assert!(text.contains("64") && text.contains("refused"), "{text}"),
            other => panic!("{other:?}"),
        }
        // Reading asks for the recipe's variables only.
        panel.recipe_read(&["main.v[3]".into(), "MAIN.V[5]".into()]).unwrap();
        assert!(matches!(commands.try_recv().unwrap(), super::Action::RecipeRead(a) if a.variables.len() == 2));
        responses.send(Ok(super::Response::RecipeRead(Ok([("MAIN.V[3]".to_string(), "3".to_string())].into())))).unwrap();
        panel.poll(&eframe::egui::Context::default());
        assert!(matches!(panel.take_recipe_result(), Some(super::RecipeOutcome::Read(Ok(v))) if v["MAIN.V[3]"] == "3"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn domain_errors_keep_the_session_and_unclassified_errors_end_it() {
        let mut panel = super::RuntimePanel::default();
        let (responses, receiver) = std::sync::mpsc::sync_channel(4);
        panel.receiver = receiver;
        panel.snapshot = Some(super::Snapshot { login: None, drivers: Vec::new(),
            version: "test".into(),
            state: super::RunState::Running,
            capabilities: Default::default(),
            test_server: false,
            target: None,
            services: Vec::new(),
            io: None,
            remote_io: Vec::new(),
            tasks: Vec::new(),
        });
        panel.watch_enabled = true;
        responses
            .send(Err(super::RpcError::new(
                super::ErrorKind::IdentityMismatch,
                "md5 differs",
            )))
            .unwrap();
        panel.poll(&eframe::egui::Context::default());
        assert!(panel.snapshot.is_some());
        assert!(!panel.watch_enabled);
        assert!(panel.message.contains("different program"));
        responses
            .send(Err(super::RpcError::new(super::ErrorKind::Busy, "busy")))
            .unwrap();
        panel.poll(&eframe::egui::Context::default());
        assert!(panel.snapshot.is_some());
        assert_eq!(panel.message, "busy");
        responses.send(Err("plugin crashed".into())).unwrap();
        panel.poll(&eframe::egui::Context::default());
        assert!(panel.snapshot.is_none());
        assert_eq!(panel.message, "plugin crashed");
    }
    #[test]
    fn build_source_identity_rejects_changed_diagram_and_wrong_object() {
        let mut panel = super::RuntimePanel::default();
        let source = "PROGRAM Diagram\nEND_PROGRAM\n";
        panel.build_input = format!(
            "{}{}\n(* @procerion-end-source *)\n",
            crate::build_diagnostics::marker("Diagram", Some(2)),
            source
        );
        assert!(panel.build_contains_source("Diagram", 2, source));
        assert!(!panel.build_contains_source("Diagram", 3, source));
        assert!(!panel.build_contains_source("Renamed", 2, source));
        assert!(!panel.build_contains_source(
            "Diagram",
            2,
            "PROGRAM Diagram\n// changed\nEND_PROGRAM\n"
        ));
    }
    #[test]
    fn build_snapshot_rejects_truncated_sources_and_distinguishes_main() {
        let panel = super::RuntimePanel {
            build_input: format!(
                "{}PROGRAM Main\nEND_PROGRAM\n(* @procerion-end-source *)\n",
                crate::build_diagnostics::marker("Entry program", None)
            ),
            ..Default::default()
        };
        assert!(panel.build_contains_entry("Entry program", None, "PROGRAM Main\nEND_PROGRAM"));
        assert!(!panel.build_contains_entry("Entry program", None, "PROGRAM Main"));
        assert!(!panel.build_contains_entry("Entry program", Some(0), "PROGRAM Main\nEND_PROGRAM"));
    }

    #[test]
    fn explicit_configuration_cannot_be_mistaken_for_generated_suffix() {
        let source = "PROGRAM Main\nEND_PROGRAM\nCONFIGURATION Custom\nEND_CONFIGURATION";
        let panel = super::RuntimePanel {
            build_input: crate::source_bundle::assemble_entries(
                &[("Entry program".into(), None, source.into())],
                None,
                &[],
            ),
            ..Default::default()
        };
        assert!(panel.build_contains_entry("Entry program", None, source));
        assert!(!panel.build_contains_entry("Entry program", None, "PROGRAM Main\nEND_PROGRAM\n"));
        assert!(!panel.build_contains_entry("Entry program", None, &format!("{source}\n")));
    }

    #[test]
    fn rejected_build_does_not_replace_diagnostic_snapshot() {
        let mut panel = super::RuntimePanel {
            busy: true,
            build_input: "old source".into(),
            build_log: "old errors".into(),
            ..Default::default()
        };
        panel.send(super::Action::Build(
            "new source".into(),
            Default::default(),
            None,
            Default::default(),
            String::new(),
            None,
            Vec::new(),
        ));
        assert_eq!(panel.build_input, "old source");
        assert_eq!(panel.build_log, "old errors");
    }
    #[test]
    fn background_watch_keeps_controls_stable_and_serializes_user_actions() {
        let mut panel = super::RuntimePanel::default();
        let (sender, commands) = std::sync::mpsc::sync_channel(4);
        let (responses, receiver) = std::sync::mpsc::sync_channel(4);
        panel.sender = sender;
        panel.receiver = receiver;
        panel.busy = true;
        panel.watch_inflight = true;
        panel.message = "Existing status".into();
        assert!(!panel.busy());
        panel.send(super::Action::Stop);
        assert!(panel.busy());
        assert!(commands.try_recv().is_err());
        responses
            .send(Ok(super::Response::Watch(String::new(), Default::default())))
            .unwrap();
        panel.poll(&eframe::egui::Context::default());
        assert!(matches!(commands.try_recv().unwrap(), super::Action::Stop));
        assert!(!panel.watch_inflight);
        assert!(panel.busy());
        assert!(panel.watch_updated.is_none());
        responses.send(Ok(super::Response::Snapshot(None))).unwrap();
        panel.poll(&eframe::egui::Context::default());
        assert!(!panel.busy());
    }
    /// The users card and the certificates card ask in the same frame; the second request
    /// came while the first was on its way and was lost (Studio 0.999.320).
    #[test]
    fn a_cards_request_waits_for_the_one_on_its_way() {
        let mut panel = super::RuntimePanel::default();
        let (sender, commands) = std::sync::mpsc::sync_channel(4);
        let (responses, receiver) = std::sync::mpsc::sync_channel(4);
        panel.sender = sender;
        panel.receiver = receiver;
        let users = plc_runtime_client::users::USERS_LIST_METHOD;
        let certificates = plc_runtime_client::certificate::CERTIFICATES_LIST_METHOD;
        panel.send(super::Action::Scope(users, serde_json::json!({})));
        assert!(!panel.busy(), "a card's request does not grey out the controls");
        panel.watch_enabled = true;
        panel.send(super::Action::Scope(certificates, serde_json::json!({})));
        assert!(panel.busy(), "the second request waits");
        assert!(panel.watch_enabled, "it does not turn Watch off");
        assert!(matches!(commands.try_recv().unwrap(), super::Action::Scope(m, _) if m == users));
        assert!(commands.try_recv().is_err());
        responses.send(Ok(super::Response::Scope(users, Ok(serde_json::json!({}))))).unwrap();
        panel.poll(&eframe::egui::Context::default());
        assert!(matches!(commands.try_recv().unwrap(), super::Action::Scope(m, _) if m == certificates));
        let list = serde_json::json!({"trusted": [], "rejected": [], "issuers": []});
        responses.send(Ok(super::Response::Scope(certificates, Ok(list)))).unwrap();
        panel.poll(&eframe::egui::Context::default());
        assert!(panel.certificates.listed_for_test());
    }
    #[test]
    fn a_background_status_check_does_not_grey_out_the_controls() {
        let mut panel = super::RuntimePanel::default();
        let (sender, commands) = std::sync::mpsc::sync_channel(4);
        let (_responses, receiver) = std::sync::mpsc::sync_channel::<Result<super::Response, super::RpcError>>(4);
        panel.sender = sender;
        panel.receiver = receiver;
        panel.snapshot = Some(plc_runtime_client::Snapshot { login: None, drivers: Vec::new(),
            version: "test".into(),
            state: plc_runtime_client::RunState::Running,
            capabilities: plc_runtime_client::Capabilities { status: true, ..Default::default() },
            test_server: false,
            target: None,
            services: Vec::new(),
            io: None,
            remote_io: Vec::new(),
            tasks: Vec::new(),
        });
        panel.message = "Lastet opp".into();
        assert!(panel.refresh_status_quietly());
        assert!(matches!(commands.try_recv().unwrap(), super::Action::Status));
        assert!(!panel.busy(), "the task page asks every 2 s; the controls must not flicker");
        assert_eq!(panel.message, "Lastet opp");
        // A user action waits for the check instead of being dropped.
        panel.send(super::Action::Stop);
        assert!(panel.busy());
        assert!(commands.try_recv().is_err());
    }
    use super::*;
    #[test]
    fn first_user_form_is_visible_before_any_credentials_are_entered() {
        let mut panel = RuntimePanel {
            package: Some(
                RuntimePackage::parse(include_str!(
                    "../../../packages/org.procerion.openplc/package.toml"
                ))
                .unwrap(),
            ),
            probe: Some(Probe {
                version: "v4.3.1".into(),
                test_server: false,
                needs_setup: true,
            }),
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let mut rendered = String::new();
        fn extract(shape: &egui::Shape, text: &mut String) {
            match shape {
                egui::Shape::Text(t) => text.push_str(&t.galley.job.text),
                egui::Shape::Vec(shapes) => {
                    for s in shapes {
                        extract(s, text);
                    }
                }
                _ => {}
            }
        }
        for _ in 0..3 {
            let output = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400., 900.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| panel.show_page(ui, None));
                },
            );
            rendered.clear();
            for shape in output.shapes {
                extract(&shape.shape, &mut rendered);
            }
        }
        assert!(rendered.contains(crate::i18n::tr("Gjenta passord (ny bruker)")));
        assert!(rendered.contains(crate::i18n::tr("Opprett første administrator og koble til")));
        assert!(!panel.busy);
    }

    fn connected_snapshot() -> Snapshot {
        Snapshot::new(
            "procerion-runtime 0.85.0",
            RunState::Running,
            plc_runtime_client::Capabilities { status: true, deploy: true, ..Default::default() },
        )
    }

    /// After a runtime update Studio tries to connect again with the last connection's
    /// options until the runtime answers, without the user (Studio 0.999.323).
    #[test]
    fn after_an_update_studio_connects_again_by_itself() {
        let mut panel = RuntimePanel::default();
        let (sender, commands) = std::sync::mpsc::sync_channel(4);
        let (responses, receiver) = std::sync::mpsc::sync_channel(4);
        panel.sender = sender;
        panel.receiver = receiver;
        panel.snapshot = Some(connected_snapshot());
        let ctx = eframe::egui::Context::default();
        responses.send(Ok(Response::Updated(Ok("0.86.0".into())))).unwrap();
        panel.poll(&ctx);
        assert!(panel.snapshot.is_none());
        assert!(commands.try_recv().is_err(), "not at once: the runtime restarts first");
        // Due: a try, which fails while the runtime is down.
        panel.reconnect.as_mut().unwrap().next = std::time::Instant::now();
        panel.poll(&ctx);
        assert!(matches!(commands.try_recv().unwrap(), Action::Reconnect));
        responses.send(Err(RpcError::new(ErrorKind::NotConnected, "connection refused"))).unwrap();
        panel.poll(&ctx);
        assert_eq!(panel.message, crate::i18n::tr("Venter på at runtimen starter igjen …"));
        assert!(commands.try_recv().is_err(), "the next try waits a while");
        panel.reconnect.as_mut().unwrap().next = std::time::Instant::now();
        panel.poll(&ctx);
        assert!(matches!(commands.try_recv().unwrap(), Action::Reconnect));
        responses.send(Ok(Response::Snapshot(Some(connected_snapshot())))).unwrap();
        panel.poll(&ctx);
        assert!(panel.snapshot.is_some() && panel.reconnect.is_none());
        assert!(panel.message.contains("0.85.0"), "{}", panel.message);
        // A user who disconnects ends the tries.
        responses.send(Ok(Response::Updated(Ok("0.86.0".into())))).unwrap();
        panel.poll(&ctx);
        responses.send(Ok(Response::Snapshot(None))).unwrap();
        panel.poll(&ctx);
        assert!(panel.reconnect.is_none());
    }

    /// Online change: an upload to a running program asks first, with what the new build does
    /// with the values of the one Studio uploaded before; «Behold verdiene» asks the runtime to
    /// keep them, «Start med startverdiene» does not, and a runtime without the capability is
    /// never asked (Studio 0.999.330).
    #[test]
    fn an_upload_to_a_running_program_asks_what_happens_with_the_values() {
        use crate::online_change::Choice;
        let mut panel = RuntimePanel::default();
        let (sender, commands) = std::sync::mpsc::sync_channel(4);
        let (responses, receiver) = std::sync::mpsc::sync_channel(4);
        panel.sender = sender;
        panel.receiver = receiver;
        let ctx = eframe::egui::Context::default();
        let variable = |path: &str, kind: &str| plc_studio::watch_data::Variable {
            array: 0,
            element: 0,
            path: path.into(),
            kind: kind.into(),
            size: 0,
            address: None,
        };
        let build = |md5: &str, variables| crate::build::Artifact {
            runtime_io: None,
            task: panel.task.clone(),
            source: String::new(),
            zip: String::new(),
            sha256: String::new(),
            md5: md5.into(),
            variables,
            log: String::new(),
            target: None,
            retained: None,
            services: Vec::new(),
        };
        let first = build("first", vec![variable("MAININSTANCE.COUNT", "DINT")]);
        let second = build("second", vec![variable("MAININSTANCE.COUNT", "DINT"), variable("MAININSTANCE.EXTRA", "BOOL")]);
        // Without the capability: straight up, nothing kept.
        panel.snapshot = Some(connected_snapshot());
        panel.upload(first.clone());
        assert!(panel.online_change.is_none());
        assert!(matches!(commands.try_recv().unwrap(), Action::Deploy(a, false) if a.md5 == "first"));
        // The deploy came through: Studio knows what runs.
        let mut snapshot = connected_snapshot();
        snapshot.capabilities.keep_values = true;
        responses.send(Ok(Response::Snapshot(Some(snapshot)))).unwrap();
        panel.poll(&ctx);
        assert_eq!(panel.running_build.as_ref().map(|(md5, _)| md5.as_str()), Some("first"));
        // Now the runtime can keep them: the user is asked, with the preview.
        panel.busy = false;
        panel.upload(second.clone());
        assert!(commands.try_recv().is_err());
        let preview = panel.online_change.as_ref().unwrap().preview.clone().unwrap();
        assert_eq!(preview.kept, 1);
        assert_eq!(preview.new, ["MAININSTANCE.EXTRA"]);
        panel.answer_online_change(Choice::Keep);
        assert!(matches!(commands.try_recv().unwrap(), Action::Deploy(a, true) if a.md5 == "second"));
        panel.busy = false;
        panel.upload(second.clone());
        panel.answer_online_change(Choice::Reset);
        assert!(matches!(commands.try_recv().unwrap(), Action::Deploy(a, false) if a.md5 == "second"));
        panel.busy = false;
        panel.upload(second);
        panel.answer_online_change(Choice::Cancel);
        assert!(commands.try_recv().is_err());
        assert!(panel.online_change.is_none());
    }

    /// «Bygg og last opp»: the build that comes back goes to the PLC; without a PLC that
    /// takes it, nothing is sent and the message says why (Studio 0.999.323).
    #[test]
    fn a_build_and_upload_uploads_the_build_when_it_is_ready() {
        let mut panel = RuntimePanel::default();
        let (sender, commands) = std::sync::mpsc::sync_channel(4);
        let (responses, receiver) = std::sync::mpsc::sync_channel(4);
        panel.sender = sender;
        panel.receiver = receiver;
        let ctx = eframe::egui::Context::default();
        let artifact = crate::build::Artifact {
            runtime_io: None,
            task: panel.task.clone(),
            source: "PROGRAM Main END_PROGRAM".into(),
            zip: String::new(),
            sha256: String::new(),
            md5: "built".into(),
            variables: Vec::new(),
            log: String::new(),
            target: None,
            retained: None,
            services: Vec::new(),
        };
        assert!(panel.deploy_refusal().is_some(), "not connected");
        panel.snapshot = Some(connected_snapshot());
        assert!(panel.deploy_refusal().is_none());
        panel.deploy_after_build = true;
        responses.send(Ok(Response::Built(Ok(artifact.clone())))).unwrap();
        panel.poll(&ctx);
        assert!(matches!(commands.try_recv().unwrap(), Action::Deploy(a, false) if a.md5 == "built"));
        assert!(!panel.deploy_after_build);
        // An ordinary build stays here.
        panel.busy = false;
        responses.send(Ok(Response::Built(Ok(artifact.clone())))).unwrap();
        panel.poll(&ctx);
        assert!(commands.try_recv().is_err());
        // An operator may not upload.
        panel.snapshot.as_mut().unwrap().login = Some(plc_runtime_client::users::Login {
            name: "op".into(),
            level: plc_runtime_client::users::Level::Operator,
            source: plc_runtime_client::users::Source::Runtime,
        });
        panel.deploy_after_build = true;
        responses.send(Ok(Response::Built(Ok(artifact)))).unwrap();
        panel.poll(&ctx);
        assert!(commands.try_recv().is_err());
        assert!(panel.message.contains(crate::i18n::tr("Bygget er klart, men ikke lastet opp:")), "{}", panel.message);
    }

    #[test]
    fn a_restarting_service_is_asked_about_again_without_replacing_the_message() {
        let mut panel = RuntimePanel::default();
        let (sender, commands) = std::sync::mpsc::sync_channel(4);
        let (responses, receiver) = std::sync::mpsc::sync_channel(4);
        panel.sender = sender;
        panel.receiver = receiver;
        let snapshot = |state| Snapshot { login: None, drivers: Vec::new(),
            version: "test".into(),
            state: RunState::Running,
            capabilities: plc_runtime_client::Capabilities { status: true, ..Default::default() },
            test_server: false,
            target: None,
            services: vec![plc_runtime_client::ServiceStatus {
                name: "knx-gateway".into(),
                state,
                restarts: 1,
                message: String::new(),
            }],
            io: None,
            remote_io: Vec::new(),
            tasks: Vec::new(),
        };
        panel.snapshot = Some(snapshot(plc_runtime_client::ServiceState::Restarting));
        panel.message = "Program lastet opp".into();
        let ctx = eframe::egui::Context::default();
        panel.poll(&ctx);
        assert!(matches!(commands.try_recv().unwrap(), Action::Status));
        // Not again before the interval.
        responses.send(Ok(Response::Snapshot(Some(snapshot(plc_runtime_client::ServiceState::Restarting))))).unwrap();
        panel.poll(&ctx);
        assert!(commands.try_recv().is_err());
        assert_eq!(panel.message, "Program lastet opp");
        // Due again: asked, and once it runs, no more checks.
        panel.service_asked = Some(std::time::Instant::now() - Duration::from_secs(10));
        panel.poll(&ctx);
        assert!(matches!(commands.try_recv().unwrap(), Action::Status));
        // A service that stays down is asked about less and less often (now every 12 s).
        responses.send(Ok(Response::Snapshot(Some(snapshot(plc_runtime_client::ServiceState::Restarting))))).unwrap();
        panel.poll(&ctx);
        assert_eq!(panel.service_checks, 2);
        panel.service_asked = Some(std::time::Instant::now() - Duration::from_secs(10));
        panel.poll(&ctx);
        assert!(commands.try_recv().is_err(), "10 s is not yet due");
        panel.service_asked = Some(std::time::Instant::now() - Duration::from_secs(13));
        panel.poll(&ctx);
        assert!(matches!(commands.try_recv().unwrap(), Action::Status));
        responses.send(Ok(Response::Snapshot(Some(snapshot(plc_runtime_client::ServiceState::Running))))).unwrap();
        panel.poll(&ctx);
        assert!(commands.try_recv().is_err());
        assert!(panel.service_asked.is_none());
        assert_eq!(panel.service_checks, 0);
        assert_eq!(panel.message, "Program lastet opp");
    }

    #[test]
    fn listed_device_points_stand_in_for_a_build_and_reads_show_bad_quality() {
        let mut panel = RuntimePanel::default();
        let (sender, commands) = std::sync::mpsc::sync_channel(4);
        let (responses, receiver) = std::sync::mpsc::sync_channel(4);
        panel.sender = sender;
        panel.receiver = receiver;
        panel.snapshot = Some(Snapshot { login: None, drivers: Vec::new(),
            version: "Device adapter test".into(),
            state: RunState::Running,
            capabilities: plc_runtime_client::Capabilities {
                variables: plc_runtime_client::VariableAccess { read: true, max_symbols: 32, ..Default::default() },
                points: true,
                ..Default::default()
            },
            test_server: false,
            target: None,
            services: Vec::new(),
            io: None,
            remote_io: Vec::new(),
            tasks: Vec::new(),
        });
        assert!(panel.can_list_points());
        panel.list_points();
        assert!(matches!(commands.try_recv().unwrap(), Action::Points));
        let symbol = plc_runtime_client::Symbol {
            path: "Ahu1.SupplyTemp".into(),
            kind: "LREAL".into(),
            address: serde_json::json!({"object": 8388609}),
        };
        responses
            .send(Ok(Response::Points(plc_runtime_client::Points {
                program: "device:abc".into(),
                symbols: vec![symbol.clone()],
                truncated: false,
            })))
            .unwrap();
        panel.poll(&eframe::egui::Context::default());
        assert_eq!(panel.listed_points(), Some(1));
        let artifact = panel.artifact.as_ref().unwrap();
        assert_eq!(artifact.md5, "device:abc");
        assert!(artifact.zip.is_empty());
        // The plugin's own address goes back unchanged.
        assert_eq!(plc_studio::watch_data::symbols(&artifact.variables), vec![symbol]);
        let reading = |quality, text: Option<&str>| plc_runtime_client::Reading {
            path: "Ahu1.SupplyTemp".into(),
            value: plc_runtime_client::IecValue::Lreal(-15.5),
            quality,
            quality_text: text.map(str::to_owned),
        };
        assert_eq!(reading_text(&reading(None, None)), "-15.5");
        assert_eq!(reading_text(&reading(Some(plc_runtime_client::Quality::Good), None)), "-15.5");
        assert!(reading_text(&reading(Some(plc_runtime_client::Quality::Bad), Some("No sensor"))).contains("⚠"));
        assert!(reading_text(&reading(Some(plc_runtime_client::Quality::Uncertain), None)).ends_with(crate::i18n::tr("uncertain")));
    }

    #[test]
    fn watch_subscribes_when_the_runtime_offers_it_and_polls_otherwise() {
        let mut panel = RuntimePanel::default();
        let (sender, commands) = std::sync::mpsc::sync_channel(4);
        let (responses, receiver) = std::sync::mpsc::sync_channel(4);
        panel.sender = sender;
        panel.receiver = receiver;
        panel.artifact = Some(crate::build::Artifact {
            runtime_io: None,
            task: panel.task.clone(),
            source: "source".into(),
            zip: String::new(),
            sha256: String::new(),
            md5: "current".into(),
            variables: vec![plc_studio::watch_data::Variable {
                address: None,
                array: 0,
                element: 1,
                path: "MAIN.RUN".into(),
                kind: "BOOL".into(),
                size: 1,
            }],
            log: String::new(),
            target: None,
            retained: None,
            services: Vec::new(),
        });
        panel.watch_selection.paths.insert("MAIN.RUN".into());
        let snapshot = |subscribe: bool| Snapshot { login: None, drivers: Vec::new(),
            version: "test".into(),
            state: RunState::Running,
            capabilities: plc_runtime_client::Capabilities {
                variables: plc_runtime_client::VariableAccess {
                    read: true,
                    subscribe,
                    max_symbols: 512,
                    ..Default::default()
                },
                ..Default::default()
            },
            test_server: false,
            target: None,
            services: Vec::new(),
            io: None,
            remote_io: Vec::new(),
            tasks: Vec::new(),
        };
        let ctx = eframe::egui::Context::default();
        panel.snapshot = Some(snapshot(false));
        panel.watch_enabled = true;
        panel.poll(&ctx);
        assert!(matches!(commands.try_recv().unwrap(), Action::Watch(_)));
        responses
            .send(Ok(Response::Watch("current".into(), Default::default())))
            .unwrap();
        panel.poll(&ctx);
        while commands.try_recv().is_ok() {}

        panel.snapshot = Some(snapshot(true));
        panel.watch_updated = None;
        panel.poll(&ctx);
        assert!(matches!(
            commands.try_recv().unwrap(),
            Action::Subscribe(artifact, 100) if artifact.variables.len() == 1
        ));
        // In flight: no polling and no second subscription, and controls stay enabled.
        panel.poll(&ctx);
        assert!(commands.try_recv().is_err());
        assert!(!panel.busy());
        // A failed subscription stops Watch instead of retrying.
        responses
            .send(Err(RpcError::new(ErrorKind::Busy, "for mange abonnementer")))
            .unwrap();
        panel.poll(&ctx);
        assert!(!panel.watch_enabled);
        assert!(panel.message.contains("abonnementer"));
        assert!(commands.try_recv().is_err());
    }

    #[test]
    fn an_open_program_is_read_whole_whatever_was_open_before() {
        let mut panel=RuntimePanel {online_visible:true,..Default::default()};
        panel.snapshot=Some(Snapshot{ login: None, drivers: Vec::new(),version:"test".into(),state:RunState::Running,capabilities:plc_runtime_client::Capabilities{variables:plc_runtime_client::VariableAccess{read:true,max_symbols:512,..Default::default()},..Default::default()},test_server:true,target:None,services:Vec::new(),io:None,remote_io:Vec::new(),tasks:Vec::new()});
        // Eight programs with 200 variables each: far more than the runtime reads at once.
        panel.task.set_calls((0..8).map(|p|crate::task::Call{program:format!("Program{p}"),instance:format!("P{p}")}).collect());
        let variables:Vec<_>=(0..8).flat_map(|p|(0..200).map(move |v|crate::build::Variable{address:None,array:0,element:p*200+v,path:format!("P{p}.V{v:03}"),kind:"BOOL".into(),size:1})).collect();
        panel.artifact=Some(crate::build::Artifact{runtime_io:None,task:panel.task.clone(),source:"source".into(),zip:String::new(),sha256:String::new(),md5:"current".into(),variables:variables.clone(),log:String::new(),target:None,retained:None,services:Vec::new()});
        let count=|panel:&RuntimePanel,p:usize|panel.watch_request(panel.artifact.as_ref().unwrap()).map_or(0,|r|r.variables.iter().filter(|v|v.path.starts_with(&format!("P{p}."))).count());
        // Nothing on the screen: nothing to read, and Watch is not switched off by it.
        assert!(panel.watch_request(panel.artifact.as_ref().unwrap()).is_none());
        let ctx=egui::Context::default();
        let open=|panel:&mut RuntimePanel,p:usize| {let _=procerion_ui::preview::run(&ctx, egui::RawInput::default(),|ctx|{egui::CentralPanel::default().show(ctx,|ui|{let _=panel.online_controls(ui,"source",&[format!("P{p}")],&[]);});});};
        for p in 0..8 {
            open(&mut panel,p);
            assert_eq!(count(&panel,p),200,"program {p}");
            // The tab is left: two seconds later its variables are no longer read.
            for reads in panel.online_reads.values_mut(){reads.at-=Duration::from_secs(3);}
            assert_eq!(count(&panel,p),0,"program {p}");
        }
        assert!(panel.watch_selection.paths.is_empty(),"opening programs does not change the Watch list");
        // What the user watches is read after the open program, and the first one starts the reading.
        open(&mut panel,7);
        panel.watch_enabled=false;
        panel.watch_add(vec![("P0.V001".into(),"BOOL".into()),("P1.V001".into(),"BOOL".into())]).unwrap();
        assert!(panel.watch_enabled);
        assert_eq!((count(&panel,7),count(&panel,0),count(&panel,1)),(200,1,1));
        // Programs of an older build are not read.
        panel.artifact.as_mut().unwrap().md5="next".into();
        assert_eq!(panel.watch_reads().len(),2);
    }

    #[test]
    fn online_values_require_fresh_matching_build_and_explicit_instance() {
        let mut panel=RuntimePanel {online_visible:true,online_instance:"One".into(),watch_program:"current".into(),watch_updated:Some(std::time::Instant::now()),..Default::default()};
        panel.snapshot=Some(Snapshot{ login: None, drivers: Vec::new(),version:"test".into(),state:RunState::Running,capabilities:Default::default(),test_server:true,target:None,services:Vec::new(),io:None,remote_io:Vec::new(),tasks:Vec::new()});
        panel.artifact=Some(crate::build::Artifact{runtime_io:None,task:panel.task.clone(),source:"source".into(),zip:String::new(),sha256:String::new(),md5:"current".into(),variables:vec![
            crate::build::Variable{address:None,array:0,element:0,path:"ONE.LAMP".into(),kind:"BOOL".into(),size:1},
            crate::build::Variable{address:None,array:0,element:1,path:"TWO.LAMP".into(),kind:"BOOL".into(),size:1}],log:String::new(),target:None,retained:None,services:Vec::new()});
        panel.watch_values=std::collections::BTreeMap::from([("ONE.LAMP".into(),"TRUE".into()),("TWO.LAMP".into(),"FALSE".into())]);
        let ctx=egui::Context::default();let scopes=vec!["One".into(),"Two".into()];
        let read=|panel:&mut RuntimePanel,source:&str| {let mut result=None;let _=procerion_ui::preview::run(&ctx, egui::RawInput::default(),|ctx|{egui::CentralPanel::default().show(ctx,|ui|{result=panel.online_controls(ui,source,&scopes,&[]);});});result};
        assert_eq!(read(&mut panel,"source").unwrap().values["LAMP"].raw,"TRUE");
        panel.online_instance="Two".into();assert_eq!(read(&mut panel,"source").unwrap().values["LAMP"].raw,"FALSE");
        panel.artifact.as_mut().unwrap().variables.extend([
            crate::build::Variable{address:None,array:0,element:2,path:"SHARED".into(),kind:"BOOL".into(),size:1},
            crate::build::Variable{address:None,array:0,element:3,path:"LAMP".into(),kind:"BOOL".into(),size:1}]);
        panel.watch_values.insert("SHARED".into(),"TRUE".into());panel.watch_values.insert("LAMP".into(),"TRUE".into());
        let data=read(&mut panel,"source").unwrap();assert_eq!(data.values["SHARED"].raw,"TRUE");assert_eq!(data.values["LAMP"].raw,"FALSE");
        assert_eq!(data.values["SHARED"].path,"SHARED");
        panel.artifact.as_mut().unwrap().variables.retain(|v|!v.path.contains('.'));
        assert_eq!(read(&mut panel,"source").unwrap().values["SHARED"].raw,"TRUE");
        assert!(read(&mut panel,"changed").is_none());
        panel.watch_program="old".into();assert!(read(&mut panel,"source").is_none());panel.watch_program="current".into();
        panel.watch_updated=Some(std::time::Instant::now()-Duration::from_secs(20));assert!(read(&mut panel,"source").is_none());
        panel.watch_updated=Some(std::time::Instant::now());panel.task.interval_ms+=1;assert!(read(&mut panel,"source").is_none());
    }

}
