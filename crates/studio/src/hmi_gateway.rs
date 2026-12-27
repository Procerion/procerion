//! HMI gateway: reads a PLC source, owns alarm state for every connected HMI and serves
//! protocol v1 (see `hmi_link`) over WebSocket. A runtime that offers `runtime.subscribe`
//! pushes changes and wakes the gateway; other sources are polled at the interval.

use crate::hmi_link::{
    config, design_messages, encode, timed_out, AlarmState, ClientMessage, CommandAction,
    Password, ServerMessage, MIN_TOKEN_CHARS, PROTOCOL,
};
use crate::visu_alarms::{key, AlarmTracker};
use crate::visu_alarms::{local_clock, local_timestamp, AlarmEntry, AlarmKey, AlarmStatus};
use crate::visu_alarms::{HistoryEvent, PlcHistory};
use plc_runtime_client::alarms::{AlarmEvent, AlarmHistory};
use crate::visu_design::{role_label, Command, CommandKind, Design, Input, Kind, LoginPolicy, Role, Severity};
use crate::visu_project::{valid_id, Hmi, LEGACY_ID, LEGACY_NAME};
use crate::visu_signals::{LiveSignals, Signal, Signals};
use plc_runtime_client::{
    ConnectOptions, ErrorKind, RpcClient, RpcError, Subscription, Symbol, SymbolTable,
    WriteMode, WriteTarget, MAX_INTERVAL_MS,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::Write;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use tungstenite::Message;

pub const MAX_CLIENTS: usize = 64;
/// Commands waiting for the source; more are refused until it catches up.
const MAX_PENDING_COMMANDS: usize = 32;
const MAX_JOURNAL_BYTES: u64 = 10 * 1024 * 1024;
/// The PLC's alarm history: events the gateway holds, how often it asks the PLC for new ones
/// while an HMI shows it, and how soon after an alarm changed.
const HISTORY_HELD: usize = 2000;
const HISTORY_REFRESH: Duration = Duration::from_secs(5);
const HISTORY_SOON: Duration = Duration::from_millis(400);
/// Operator logins (Studio 0.999.273): wrong ones in a row on one connection before it waits
/// `LOGIN_PAUSE`, and wrong ones on the whole gateway within a minute before every connection
/// waits.
const LOGIN_TRIES: u32 = 5;
const LOGIN_PAUSE: Duration = Duration::from_secs(30);
const GATEWAY_LOGIN_TRIES: usize = 20;

/// Wakes the gateway's read loop before the interval has passed.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// Where the gateway reads PLC values from.
pub trait Source: Send {
    fn name(&self) -> String;
    fn read(&mut self) -> Result<Signals, String>;
    /// Called once before the first read. A source that is told about changes calls
    /// `wake` so the gateway reads at once instead of at the next interval.
    fn start(&mut self, _interval: Duration, _wake: Wake) {}
    /// Status text while the source is reachable.
    fn status(&self) -> String {
        "Connected".into()
    }
    /// Writes `value` (as typed, for example TRUE or 21.5) to `path` once.
    fn write(&mut self, _path: &str, _value: &str) -> Result<(), String> {
        Err("This source is read-only.".into())
    }
    /// An alarm raised, cleared or acknowledged, for the PLC's scope recording and black box
    /// (Studio 0.999.138, runtime v0.29.0); `raised` when it came, so a black box that asks
    /// saves the window around it (Studio 0.999.139, runtime v0.30.0). A source without them
    /// lets it go.
    fn note(&mut self, _text: &str, _raised: bool) {}
    /// Whether the source notes the alarms of the PLC's alarm configuration (rows marked `plc`)
    /// itself (runtime v0.45.0, `capabilities.alarm_marks`), so the gateway leaves them out.
    fn marks_plc_alarms(&self) -> bool {
        false
    }
    /// The PLC's alarm history after `after` (Studio 0.999.199, runtime v0.43.0); none: the
    /// source keeps no history.
    fn alarm_history(&mut self, _after: u64) -> Option<Result<AlarmHistory, String>> {
        None
    }
    /// The program's sign of life for the HMI's edge (LifeEdge, Studio 0.999.248): its scan
    /// count and when that last changed. A source without a program never proves it runs.
    fn life(&self) -> SourceLife {
        SourceLife::without("This source has no program that could prove it runs.")
    }
    /// Checks an operator's name and password (Studio 0.999.273): the user's name and role, or
    /// none when they do not belong to a user who may log in.
    fn verify(&mut self, _name: &str, _password: &str) -> Result<Option<(String, Role)>, String> {
        Err("This gateway's source has no users to log in with.".into())
    }
    /// Checks a PIN (Studio 0.999.274): the name and role of the user it belongs to.
    fn verify_pin(&mut self, _pin: &str) -> Result<Option<(String, Role)>, String> {
        Err("This gateway's source has no users to log in with.".into())
    }
}

/// A source's sign of life ([`Source::life`]).
#[derive(Clone, Debug, PartialEq)]
pub struct SourceLife {
    pub scans: Option<u64>,
    /// When `scans` last changed.
    pub changed: Option<Instant>,
    pub limit_ms: u64,
    /// Why there is no count.
    pub message: String,
}

impl SourceLife {
    pub fn without(message: &str) -> Self {
        Self { scans: None, changed: None, limit_ms: crate::visu_life::MIN_LIMIT_MS, message: message.into() }
    }

    /// The `life` message number `seq` for a client, at `now`.
    fn message(&self, seq: u64, now: Instant) -> String {
        let age_ms = self.changed.map_or(0, |changed| now.saturating_duration_since(changed).as_millis() as u64);
        encode(&ServerMessage::Life {
            seq,
            scans: self.scans,
            age_ms,
            limit_ms: self.limit_ms,
            message: self.message.clone(),
        })
    }
}

/// Reads a signal snapshot file, for commissioning and tests without a PLC.
pub struct SnapshotSource(pub PathBuf);

impl Source for SnapshotSource {
    fn name(&self) -> String {
        format!("snapshot {}", self.0.display())
    }

    fn read(&mut self) -> Result<Signals, String> {
        crate::visu_signals::read_signals(&self.0)
    }
}

/// Reads symbols through a runtime plugin and reconnects after failures. It subscribes
/// with `runtime.subscribe` when the runtime offers it and reads with `runtime.read`
/// otherwise. The plugin runs as its own process, as the gateway does.
pub struct RuntimeSource {
    pub adapter: PathBuf,
    pub options: ConnectOptions,
    pub runtime: String,
    pub program: String,
    pub symbols: Vec<Symbol>,
    client: Option<RpcClient>,
    retry_at: Option<Instant>,
    interval_ms: u32,
    wake: Option<Wake>,
    subscription: Option<Subscription>,
    subscriptions: u64,
    /// Sampling intervals the plugin missed in the current subscription.
    skipped: u64,
    /// After a subscription ends with an error, the gateway waits before subscribing
    /// again and keeps reporting that error.
    resubscribe: Option<(Instant, RpcError)>,
    /// Symbols the connected runtime cannot carry (STRING to a runtime before plugin API
    /// v1.13): left out of reads so the rest keeps working, and back after a reconnect.
    unsupported: Vec<Symbol>,
}

impl RuntimeSource {
    pub fn new(
        adapter: PathBuf,
        options: ConnectOptions,
        table: &SymbolTable,
        symbols: Vec<Symbol>,
    ) -> Self {
        Self {
            adapter,
            options,
            runtime: table.runtime.clone(),
            program: table.program.clone(),
            symbols,
            client: None,
            retry_at: None,
            interval_ms: 500,
            wake: None,
            subscription: None,
            subscriptions: 0,
            skipped: 0,
            resubscribe: None,
            unsupported: Vec::new(),
        }
    }

    /// `runtime.users.verify` with a name and password or a PIN.
    fn check_login(&mut self, request: plc_runtime_client::users::VerifyUser) -> Result<Option<(String, Role)>, String> {
        use plc_runtime_client::users::{Verified, USERS_VERIFY_METHOD};
        let Some(client) = self.client.as_mut() else {
            return Err("The runtime is not connected.".into());
        };
        if !client.capabilities().users {
            return Err("The runtime keeps no users (runtime v0.70.0 or later does).".into());
        }
        if request.pin.is_some() && !client.capabilities().pins {
            return Err("The runtime does not know PINs (runtime v0.76.0 or later does).".into());
        }
        let params = serde_json::to_value(request).unwrap_or_default();
        match client.call(USERS_VERIFY_METHOD, params) {
            Ok(value) => serde_json::from_value::<Verified>(value)
                .map(|verified| verified.login.map(|login| (login.name, login.level)))
                .map_err(|error| error.to_string()),
            Err(error) => {
                if error.ends_session() {
                    self.client = None;
                    self.subscription = None;
                }
                Err(match error.kind {
                    Some(ErrorKind::Authentication | ErrorKind::Forbidden) => format!(
                        "The runtime does not let this gateway check logins (runtime v0.75.0 or later does, or log the gateway in as an administrator): {}",
                        error.message
                    ),
                    _ => error.message,
                })
            }
        }
    }

    /// Whether the connected runtime can serve these symbols with a subscription.
    fn can_subscribe(&self) -> bool {
        self.client.as_ref().is_some_and(|client| {
            let access = &client.capabilities().variables;
            access.subscribe && self.symbols.len() <= access.max_symbols as usize
        })
    }

    /// Values from the subscription, subscribing first if needed. `Ok(None)` until the
    /// first update has arrived.
    fn subscribed(&mut self) -> Result<Option<Signals>, RpcError> {
        if self.subscription.is_none() {
            match self.resubscribe.take() {
                Some((at, error)) if Instant::now() < at => {
                    self.resubscribe = Some((at, error.clone()));
                    return Err(error);
                }
                _ => {}
            }
            self.subscriptions += 1;
            let id = format!("hmi-{}", self.subscriptions);
            let (program, symbols, interval) =
                (self.program.clone(), self.symbols.clone(), self.interval_ms);
            let client = self
                .client
                .as_mut()
                .ok_or("The runtime is not connected.")?;
            // With a heartbeat the HMI's edge sees the program run, not only values change.
            let subscription = client.subscribe_with(&id, &program, &symbols, interval, true)?;
            if let Some(wake) = &self.wake {
                let wake = wake.clone();
                subscription.set_waker(move || wake());
            }
            self.skipped = 0;
            self.subscription = Some(subscription);
        }
        let state = self.subscription.as_ref().map(Subscription::state);
        let Some(state) = state else {
            return Ok(None);
        };
        if let Some(error) = state.ended {
            self.subscription = None;
            let wait =
                Duration::from_millis(u64::from(self.interval_ms)).max(Duration::from_secs(1));
            self.resubscribe = Some((Instant::now() + wait, error.clone()));
            return Err(error);
        }
        self.skipped = state.skipped;
        Ok(state.values.map(|values| {
            self.symbols
                .iter()
                .zip(values)
                .map(|(symbol, value)| (symbol.path.clone(), Signal::Text(value.display())))
                .collect()
        }))
    }

    fn connected(&mut self) -> Result<&mut RpcClient, RpcError> {
        if self.client.is_none() {
            if self.retry_at.is_some_and(|at| Instant::now() < at) {
                return Err("Waiting to reconnect to the runtime.".into());
            }
            self.retry_at = Some(Instant::now() + Duration::from_secs(5));
            let mut client = RpcClient::spawn(&self.adapter)?;
            client.connect(self.options.clone())?;
            if !client.capabilities().variables.read {
                return Err("The runtime plugin cannot read variables.".into());
            }
            let access = client.capabilities().variables.clone();
            let mut all = std::mem::take(&mut self.symbols);
            all.append(&mut self.unsupported);
            (self.symbols, self.unsupported) = all.into_iter().partition(|s| access.carries(&s.kind));
            self.client = Some(client);
        }
        self.client
            .as_mut()
            .ok_or_else(|| "The runtime is not connected.".into())
    }
}

impl Source for RuntimeSource {
    fn verify(&mut self, name: &str, password: &str) -> Result<Option<(String, Role)>, String> {
        let request = plc_runtime_client::users::VerifyUser { name: name.to_owned(), password: password.to_owned(), pin: None };
        self.check_login(request)
    }

    fn verify_pin(&mut self, pin: &str) -> Result<Option<(String, Role)>, String> {
        let request = plc_runtime_client::users::VerifyUser { pin: Some(pin.to_owned()), ..Default::default() };
        self.check_login(request)
    }

    fn name(&self) -> String {
        format!("{} {}", self.runtime, self.options.endpoint)
    }

    fn read(&mut self) -> Result<Signals, String> {
        let result = self.connected().map(|_| ()).and_then(|()| {
            if self.symbols.is_empty() {
                return Ok(Signals::new());
            }
            if self.can_subscribe() {
                // Waiting is not a lost session: an unclassified error would drop the
                // client and the subscription before its first update ever arrived.
                return self.subscribed().and_then(|values| {
                    values.ok_or_else(|| {
                        RpcError::new(
                            ErrorKind::Busy,
                            "Waiting for the first values from the runtime.",
                        )
                    })
                });
            }
            self.subscription = None;
            let (program, symbols) = (self.program.clone(), std::mem::take(&mut self.symbols));
            let result = self
                .client
                .as_mut()
                .ok_or_else(|| "The runtime is not connected.".into())
                .and_then(|client| client.read(&program, &symbols));
            let signals = result.map(|values| {
                symbols
                    .iter()
                    .zip(values)
                    .map(|(symbol, value)| (symbol.path.clone(), Signal::Text(value.display())))
                    .collect()
            });
            self.symbols = symbols;
            signals
        });
        result.map_err(|error| {
            if error.ends_session() {
                self.client = None;
                self.subscription = None;
            }
            error.message
        })
    }

    fn start(&mut self, interval: Duration, wake: Wake) {
        self.interval_ms = interval.as_millis().clamp(1, u128::from(MAX_INTERVAL_MS)) as u32;
        self.wake = Some(wake);
    }

    fn write(&mut self, path: &str, value: &str) -> Result<(), String> {
        let symbol = self
            .symbols
            .iter()
            .find(|symbol| symbol.path.eq_ignore_ascii_case(path.trim()))
            .cloned()
            .ok_or_else(|| {
                if self.unsupported.iter().any(|s| s.path.eq_ignore_ascii_case(path.trim())) {
                    format!("The runtime cannot write {path} (STRING needs a newer runtime).")
                } else {
                    format!("{path} is not a symbol of this build.")
                }
            })?;
        let target = WriteTarget::with_value(
            symbol.clone(),
            crate::iec_text::parse(&symbol.kind, value)?,
        )?;
        let program = self.program.clone();
        let client = self.connected().map_err(|error| error.message)?;
        if !client.capabilities().variables.write {
            return Err("The runtime plugin cannot write variables.".into());
        }
        match client.write(&program, WriteMode::Write, vec![target]) {
            Ok(_) => Ok(()),
            Err(error) => {
                if error.ends_session() {
                    self.client = None;
                    self.subscription = None;
                }
                Err(error.message)
            }
        }
    }

    fn note(&mut self, text: &str, raised: bool) {
        use plc_runtime_client::scope::{EVENT_ALARM, MAX_NOTE_CHARS, SCOPE_NOTE_METHOD};
        let Some(client) = self.client.as_mut() else { return };
        if !client.capabilities().scope_notes {
            return;
        }
        let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(MAX_NOTE_CHARS).collect();
        // Only a mark in a recording: a failure is not worth more than a lost connection.
        let mut params = serde_json::json!({"kind": EVENT_ALARM, "text": text});
        // Runtimes before v0.30.0 take no `raised`.
        if raised && client.capabilities().alarm_saves {
            params["raised"] = true.into();
        }
        if let Err(error) = client.call(SCOPE_NOTE_METHOD, params) {
            if error.ends_session() {
                self.client = None;
                self.subscription = None;
            }
        }
    }

    fn marks_plc_alarms(&self) -> bool {
        self.client.as_ref().is_some_and(|client| client.capabilities().alarm_marks)
    }

    fn life(&self) -> SourceLife {
        let limit_ms = crate::visu_life::limit_ms(u64::from(self.interval_ms));
        let without = |message: &str| SourceLife { limit_ms, ..SourceLife::without(message) };
        let Some(client) = &self.client else {
            return without("The gateway does not reach the runtime.");
        };
        if !client.capabilities().life {
            return without("The runtime does not report its scans (runtime v0.64.0 or later).");
        }
        let Some(subscription) = &self.subscription else {
            return without("The gateway has no subscription with the runtime.");
        };
        let state = subscription.state();
        if state.ended.is_some() {
            return without("The subscription with the runtime ended.");
        }
        match (state.scans, state.scans_changed) {
            (Some(scans), Some(changed)) => SourceLife { scans: Some(scans), changed: Some(changed), limit_ms, message: String::new() },
            _ => without("Waiting for the first scans from the runtime."),
        }
    }

    fn alarm_history(&mut self, after: u64) -> Option<Result<AlarmHistory, String>> {
        use plc_runtime_client::alarms::{AlarmHistoryRequest, ALARM_HISTORY_METHOD, MAX_READ};
        let Some(client) = self.client.as_mut() else {
            return Some(Err("The runtime is not connected.".into()));
        };
        if !client.capabilities().alarm_history {
            return Some(Err(
                "The runtime keeps no alarm history (runtime v0.43.0 or later does).".into(),
            ));
        }
        let request = AlarmHistoryRequest { after, max: Some(MAX_READ) };
        let params = serde_json::to_value(request).unwrap_or_default();
        Some(match client.call(ALARM_HISTORY_METHOD, params) {
            Ok(value) => serde_json::from_value(value).map_err(|error| error.to_string()),
            Err(error) => {
                if error.ends_session() {
                    self.client = None;
                    self.subscription = None;
                }
                Err(error.message)
            }
        })
    }

    fn status(&self) -> String {
        match &self.subscription {
            Some(subscription) if self.skipped > 0 => format!(
                "Connected (subscription, {} ms; {} samples missed)",
                subscription.interval_ms(),
                self.skipped
            ),
            Some(subscription) => {
                format!(
                    "Connected (subscription, {} ms)",
                    subscription.interval_ms()
                )
            }
            None => "Connected".into(),
        }
    }
}

pub struct Config {
    pub listen: SocketAddr,
    pub token: Option<String>,
    pub interval: Duration,
    pub journal: Option<PathBuf>,
    /// The HMIs served; a client picks one by id. A single HMI may be picked without an id.
    pub hmis: Vec<Hmi>,
    /// Runs the designs' command buttons. Needs an access token.
    pub writes: bool,
    /// Serves HTTPS and WSS with this certificate (on the PLC: the control port's).
    pub tls: Option<Arc<crate::hmi_tls::ServerTls>>,
}

/// One design served as the HMI `visu`, as from `--design`.
pub fn single_hmi(design: Design) -> Vec<Hmi> {
    vec![Hmi {
        id: LEGACY_ID.into(),
        name: LEGACY_NAME.into(),
        design,
    }]
}

/// Every path that one of the HMIs binds: the runtime is read for these.
pub fn all_bound_paths(hmis: &[Hmi]) -> BTreeSet<String> {
    hmis.iter()
        .flat_map(|hmi| bound_paths(&hmi.design))
        .collect()
}

/// Paths the design binds or its buttons write: the gateway publishes only these.
pub fn bound_paths(design: &Design) -> BTreeSet<String> {
    let commands = design.commands();
    design
        .widgets
        .iter()
        .flat_map(|widget| {
            std::iter::once(widget.preset.binding.as_str())
                .chain(widget.preset.rows.iter().map(|row| row.binding.as_str()))
        })
        .chain(commands.iter().map(|command| command.path.as_str()))
        .chain(design.widgets.iter().map(|widget| widget.visible_when.as_str()))
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        // A PLC alarm is also read for whether it is acknowledged.
        .chain(plc_alarm_rows(design).filter_map(|row| crate::visu_alarms::plc_paths(&row.binding).map(|(unacked, _)| unacked)))
        .collect()
}

/// The rows of the design's alarm lists that are PLC alarms.
pub fn plc_alarm_rows(design: &Design) -> impl Iterator<Item = &crate::visu_design::DataRow> {
    design
        .widgets
        .iter()
        .filter(|widget| widget.preset.kind == Kind::AlarmList)
        .flat_map(|widget| &widget.preset.rows)
        .filter(|row| row.plc)
}

/// The `_Ack` paths of the design's PLC alarms: written when an operator acknowledges.
pub fn plc_acknowledge_paths(design: &Design) -> BTreeSet<String> {
    plc_alarm_rows(design)
        .filter_map(|row| crate::visu_alarms::plc_paths(&row.binding).map(|(_, ack)| ack))
        .collect()
}

/// What only a login with a role sees (Studio 0.999.274): the paths and alarms that only
/// widgets on pages with a role show, with the lowest of those pages' roles. A path or alarm
/// that an open page or a widget on every page also shows is open.
pub fn restricted(design: &Design) -> (BTreeMap<String, Role>, BTreeMap<AlarmKey, Role>) {
    let mut open = BTreeSet::new();
    let mut paths: BTreeMap<String, Role> = BTreeMap::new();
    let mut open_alarms = BTreeSet::new();
    let mut alarms: BTreeMap<AlarmKey, Role> = BTreeMap::new();
    for widget in &design.widgets {
        let role = design.widget_role(widget);
        let alone = Design { widgets: vec![widget.clone()], ..Default::default() };
        for path in bound_paths(&alone) {
            match role {
                None => {
                    open.insert(path);
                }
                Some(role) => {
                    let entry = paths.entry(path).or_insert(role);
                    *entry = (*entry).min(role);
                }
            }
        }
        if widget.preset.kind == Kind::AlarmList {
            for alarm in widget.preset.rows.iter().map(key) {
                match role {
                    None => {
                        open_alarms.insert(alarm);
                    }
                    Some(role) => {
                        let entry = alarms.entry(alarm).or_insert(role);
                        *entry = (*entry).min(role);
                    }
                }
            }
        }
    }
    paths.retain(|path, _| !open.contains(path));
    alarms.retain(|alarm, _| !open_alarms.contains(alarm));
    (paths, alarms)
}

/// Whether a login with `role` (none: logged out) sees `item` of a restricted map.
fn sees<K: Ord + ?Sized, Q: Ord>(restricted: &BTreeMap<Q, Role>, item: &K, role: Option<Role>) -> bool
where
    Q: std::borrow::Borrow<K>,
{
    restricted.get(item).is_none_or(|needed| role.is_some_and(|role| role >= *needed))
}

/// An index per role (none first), for messages made once per HMI and role.
fn view_index(role: Option<Role>) -> usize {
    role.map_or(0, |role| 1 + Role::ALL.iter().position(|r| *r == role).unwrap_or(0))
}

/// The path and value a command button or operator input writes, checked against what the
/// design declares. `current` is the latest value of the path, for a toggle.
pub fn resolve_command(
    declared: (&[Command], &[(String, Input)]),
    path: &str,
    action: CommandAction,
    value: &str,
    current: Option<&Signal>,
) -> Result<(String, String), String> {
    resolve_with_role(declared, path, action, value, current).map(|(path, value, _)| (path, value))
}

/// Like [`resolve_command`], with the role the command or input names (Studio 0.999.273).
pub fn resolve_with_role(
    (commands, inputs): (&[Command], &[(String, Input)]),
    path: &str,
    action: CommandAction,
    value: &str,
    current: Option<&Signal>,
) -> Result<(String, String, Option<Role>), String> {
    let path = path.trim();
    if action == CommandAction::Input {
        let (declared, input) = inputs
            .iter()
            .find(|(declared, _)| declared.eq_ignore_ascii_case(path))
            .ok_or_else(|| format!("The HMI does not let the operator set {path}."))?;
        return Ok((declared.clone(), input.check(value)?, input.level));
    }
    let kind = match action {
        CommandAction::Set => CommandKind::Set,
        CommandAction::Reset => CommandKind::Reset,
        CommandAction::Toggle => CommandKind::Toggle,
        CommandAction::Press | CommandAction::Release => CommandKind::Momentary,
        CommandAction::Value | CommandAction::Input => CommandKind::Value,
    };
    let command = commands
        .iter()
        .filter(|command| command.kind == kind && command.path.trim().eq_ignore_ascii_case(path))
        .find(|command| kind != CommandKind::Value || command.value.trim() == value.trim())
        .ok_or_else(|| format!("The HMI has no such command for {path}."))?;
    let value = match action {
        CommandAction::Set | CommandAction::Press => "TRUE".to_owned(),
        CommandAction::Reset | CommandAction::Release => "FALSE".to_owned(),
        CommandAction::Toggle => {
            let on = match current {
                Some(Signal::Text(text)) => crate::visu_widgets::state_on(text),
                _ => None,
            }
            .ok_or_else(|| format!("The value of {path} is not known yet, so it cannot be toggled."))?;
            if on { "FALSE" } else { "TRUE" }.to_owned()
        }
        CommandAction::Value | CommandAction::Input => command.value.trim().to_owned(),
    };
    Ok((command.path.trim().to_owned(), value, command.level))
}

/// Why a client may not write or acknowledge when `needed` is the role it takes: none when
/// its session has that role or more.
pub fn login_refusal(needed: Option<Role>, session: Option<(&str, Role)>, what: &str) -> Option<String> {
    let needed = needed?;
    match session {
        Some((_, role)) if role >= needed => None,
        Some((user, role)) => Some(procerion_i18n::format(
            "{} is logged in as {}; {} needs {} or higher.",
            &[user, &role_name(role), what, &role_name(needed)],
        )),
        None => Some(procerion_i18n::format("Log in as {} or higher to {}.", &[&role_name(needed), what])),
    }
}

/// A role inside a sentence.
fn role_name(role: Role) -> String {
    let name = procerion_i18n::tr(role_label(role));
    // German nouns keep their capital.
    match procerion_i18n::code() {
        "de" => name.to_owned(),
        _ => name.to_lowercase(),
    }
}

/// The role a panel's write to `path` needs under the design's operator login, for a client
/// that asks the operator to log in before it sends: none when no login is needed. The
/// gateway checks it again.
pub fn needed_role(design: &Design, path: &str, action: CommandAction) -> Option<Role> {
    let path = path.trim();
    let own = match action {
        CommandAction::Release => return None,
        CommandAction::Input => design
            .inputs()
            .find(|(declared, _)| declared.eq_ignore_ascii_case(path))
            .and_then(|(_, input)| input.level),
        _ => design
            .commands()
            .into_iter()
            .find(|command| command.path.trim().eq_ignore_ascii_case(path))
            .and_then(|command| command.level),
    };
    design.required(own)
}

/// A login waiting for the source.
struct PendingLogin {
    client: u64,
    /// Empty for a PIN, which is then the password.
    name: String,
    password: Password,
    pin: bool,
    reply: mpsc::SyncSender<String>,
}

/// An operator logged in on one connection.
#[derive(Clone, Debug)]
struct Session {
    user: String,
    role: Role,
    /// The latest write or acknowledgement, for the automatic logout.
    used: Instant,
}

/// A command waiting for the source, with where its result goes.
struct Pending {
    id: u32,
    path: String,
    value: String,
    /// A secret (PIN): masked in the journal and the reply.
    secret: bool,
    by: String,
    reply: mpsc::SyncSender<String>,
    /// An alarm's acknowledgement (`_Ack := TRUE`): the panel hears only when it fails
    /// (Studio 0.999.203).
    acknowledgement: bool,
}

/// Why the PLC's alarms of an HMI were not acknowledged, for the panel that tried (Studio
/// 0.999.203). Sent as a failed `command_result` with id 0, which every client shows.
pub fn acknowledge_refusal(writes: bool, online: bool, status: &str) -> Option<String> {
    if !writes {
        Some("The PLC's alarms were not acknowledged: this gateway only reads. Acknowledge them on the PLC, or start the gateway with --allow-writes (in Studio: HMI on the PLC → «The HMIs may write to the program»).".into())
    } else if !online {
        Some(format!("The PLC's alarms were not acknowledged: the gateway does not reach the PLC: {status}"))
    } else {
        None
    }
}

struct Journal(PathBuf);

impl Journal {
    fn write(&self, event: &str, key: &AlarmKey, severity: Severity, by: Option<&str>) {
        let mut line = serde_json::json!({
            "time": local_timestamp(),
            "event": event,
            "binding": key.0,
            "label": key.1,
            "severity": severity,
        });
        if let Some(by) = by {
            line["by"] = by.into();
        }
        self.append(line);
    }

    /// Logs a command button's write and its outcome.
    /// Logs an operator's login, logout or failed login: the name only, never the password.
    fn session(&self, event: &str, client: &str, user: &str, detail: &str) {
        let mut line = serde_json::json!({
            "time": local_timestamp(),
            "event": event,
            "by": client,
            "user": user,
        });
        if !detail.is_empty() {
            line["detail"] = detail.into();
        }
        self.append(line);
    }

    fn command(&self, by: &str, path: &str, value: &str, result: &Result<(), String>) {
        let mut line = serde_json::json!({
            "time": local_timestamp(),
            "event": "command",
            "by": by,
            "path": path,
            "value": value,
            "ok": result.is_ok(),
        });
        if let Err(error) = result {
            line["error"] = error.as_str().into();
        }
        self.append(line);
    }

    fn append(&self, line: serde_json::Value) {
        if std::fs::metadata(&self.0).is_ok_and(|meta| meta.len() > MAX_JOURNAL_BYTES) {
            let mut rotated = self.0.clone().into_os_string();
            rotated.push(".1");
            let _ = std::fs::rename(&self.0, rotated);
        }
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.0)
        {
            let _ = writeln!(file, "{line}");
        }
    }
}

pub use crate::visu_alarms::{note_text, transitions};

/// What one HMI is sent: the signals and alarms its design shows.
struct Served {
    id: String,
    name: String,
    paths: BTreeSet<String>,
    alarms: BTreeSet<AlarmKey>,
    /// The writes the HMI's buttons may make.
    commands: Vec<Command>,
    /// The variables the operator may type a value for.
    inputs: Vec<(String, Input)>,
    /// Variables bound to a secret input: never published to this HMI.
    secrets: BTreeSet<String>,
    /// The `design` messages for clients that ask for the design.
    design: Arc<Vec<String>>,
    /// The web page a browser gets at /<id>.
    page: Arc<String>,
    /// The PLC alarms the HMI shows, by their name in the alarm history (upper case), with the
    /// row's binding.
    plc_alarms: BTreeMap<String, String>,
    /// Operator login on the HMI; none: writes need no login.
    login: Option<LoginPolicy>,
    /// The paths and alarms only a login with a role sees ([`restricted`]).
    roles: BTreeMap<String, Role>,
    alarm_roles: BTreeMap<AlarmKey, Role>,
}

impl Served {
    /// Whether the HMI has pages that only some logins see.
    fn has_roles(&self) -> bool {
        !self.roles.is_empty() || !self.alarm_roles.is_empty()
    }

    /// Whether a login with `role` gets the value of `path`.
    fn shows(&self, path: &str, role: Option<Role>) -> bool {
        self.paths.contains(path) && !self.secrets.contains(path) && sees(&self.roles, path, role)
    }
}

struct Client {
    id: u64,
    sender: mpsc::SyncSender<String>,
    hmi: usize,
    /// Asked for the alarm history: gets each new event.
    history: bool,
    /// What the client calls itself and where it is, for the journal.
    name: String,
    session: Option<Session>,
    /// Wrong logins in a row, and until when the connection waits after too many.
    failures: u32,
    paused: Option<Instant>,
}

impl Client {
    fn role(&self) -> Option<Role> {
        self.session.as_ref().map(|session| session.role)
    }

    /// Who did something, for the journal: the operator and the panel.
    fn by(&self) -> String {
        match &self.session {
            Some(session) => format!("{} · {}", session.user, self.name),
            None => self.name.clone(),
        }
    }
}

/// An event of the PLC's alarm history as HMI `served` gets it: only its own alarms, and the
/// note that changes were left out when it shows any.
fn history_event(served: &Served, role: Option<Role>, event: &AlarmEvent) -> Option<HistoryEvent> {
    let shown = HistoryEvent::for_alarms(event, &served.plc_alarms)?;
    sees(&served.roles, shown.binding.as_str(), role).then_some(shown)
}

/// The PLC's alarm history as the gateway holds it.
#[derive(Default)]
struct GatewayHistory {
    events: VecDeque<AlarmEvent>,
    /// The newest `seq` read.
    after: u64,
    /// None: not read yet; Ok: read, with the PLC's word when it watches no alarms; Err: why
    /// there is none.
    state: Option<Result<Option<String>, String>>,
    /// When to ask the PLC next.
    due: Option<Instant>,
    /// The history started anew: the clients get all of it once it is read.
    renewed: bool,
}

struct Shared {
    /// The alarm lists of every HMI; an alarm shown on several HMIs has one state.
    alarm_design: Design,
    severities: BTreeMap<AlarmKey, Severity>,
    hmis: Vec<Served>,
    paths: BTreeSet<String>,
    values: Signals,
    online: bool,
    status: String,
    alarms: AlarmTracker,
    clients: Vec<Client>,
    journal: Option<Journal>,
    /// Alarm changes for the source to note in the PLC's recordings, whether they came, and
    /// whether the alarm is one of the PLC's alarm configuration.
    notes: Vec<(String, bool, bool)>,
    writes: bool,
    pending: Vec<Pending>,
    /// Wakes the read loop so a command is written at once.
    wake: Option<mpsc::SyncSender<()>>,
    history: GatewayHistory,
    next_client: u64,
    /// The source's sign of life after the latest read.
    life: SourceLife,
    /// Logins waiting for the source, and the gateway's recent wrong ones.
    logins: Vec<PendingLogin>,
    wrong_logins: VecDeque<Instant>,
}

impl Shared {
    fn broadcast(&mut self, text: String) {
        self.clients
            .retain(|client| client.sender.try_send(text.clone()).is_ok());
    }

    /// Sends each client (of those that `only` lets through) the message `message(hmi, role)`
    /// makes for its HMI and the role it is logged in with, if any; each message is made once.
    fn broadcast_to(&mut self, only: impl Fn(&Client) -> bool, message: impl Fn(&Self, usize, Option<Role>) -> Option<String>) {
        let mut texts: BTreeMap<(usize, usize), Option<String>> = BTreeMap::new();
        for client in self.clients.iter().filter(|client| only(client)) {
            let role = client.role();
            texts.entry((client.hmi, view_index(role))).or_insert_with(|| message(self, client.hmi, role));
        }
        self.clients.retain(|client| match texts.get(&(client.hmi, view_index(client.role()))) {
            Some(Some(text)) if only(client) => client.sender.try_send(text.clone()).is_ok(),
            _ => true,
        });
    }

    /// Sends each client the message `message(hmi, role)` makes for its HMI and role, if any.
    fn broadcast_per_view(&mut self, message: impl Fn(&Self, usize, Option<Role>) -> Option<String>) {
        self.broadcast_to(|_| true, message);
    }

    fn values_message(&self, hmi: usize, role: Option<Role>) -> String {
        let served = &self.hmis[hmi];
        encode(&ServerMessage::Values {
            full: true,
            values: self
                .values
                .iter()
                .filter(|(path, _)| served.shows(path, role))
                .map(|(path, signal)| (path.clone(), signal.to_json()))
                .collect(),
        })
    }

    fn alarms_message(&self, hmi: usize, role: Option<Role>) -> String {
        let served = &self.hmis[hmi];
        let mut alarms: Vec<_> = self
            .alarms
            .entries()
            .iter()
            .filter(|(key, _)| served.alarms.contains(*key) && sees(&served.alarm_roles, *key, role))
            .map(|((binding, label), entry)| AlarmState {
                binding: binding.clone(),
                label: label.clone(),
                severity: self
                    .severities
                    .get(&(binding.clone(), label.clone()))
                    .copied()
                    .unwrap_or_default(),
                since: entry.since.clone(),
                status: entry.status,
            })
            .collect();
        alarms.sort_by_key(|alarm| (alarm.status == AlarmStatus::Acknowledged, alarm.severity));
        encode(&ServerMessage::Alarms { alarms })
    }

    /// The `history` message for HMI `hmi`: everything held (`after` none) or what is newer.
    fn history_message(&self, hmi: usize, role: Option<Role>, after: Option<u64>) -> String {
        let served = &self.hmis[hmi];
        let (available, message) = if served.plc_alarms.is_empty() {
            (false, Some("This HMI shows no alarms of the PLC.".to_owned()))
        } else {
            match &self.history.state {
                None => (false, Some("Reading the alarm history from the PLC…".to_owned())),
                Some(Ok(message)) => (true, message.clone()),
                Some(Err(error)) => (false, Some(error.clone())),
            }
        };
        let mut events: Vec<HistoryEvent> = if available {
            self.history
                .events
                .iter()
                .rev()
                .filter(|event| after.is_none_or(|after| event.seq > after))
                .filter_map(|event| history_event(served, role, event))
                .take(PlcHistory::KEPT)
                .collect()
        } else {
            Vec::new()
        };
        events.reverse();
        encode(&ServerMessage::History { available, full: after.is_none(), events, message })
    }

    /// Sends each client that asked for the history the message `message(hmi, role)` makes.
    fn broadcast_history(&mut self, message: impl Fn(&Self, usize, Option<Role>) -> Option<String>) {
        self.broadcast_to(|client| client.history, message);
    }

    /// What a client gets anew when its role changed on an HMI with pages for some logins
    /// only: the values, alarms and history it may see now.
    fn view_messages(&self, client: u64, before: Option<Role>) -> Vec<String> {
        let Some(client) = self.clients.iter().find(|c| c.id == client) else {
            return Vec::new();
        };
        let role = client.role();
        if role == before || !self.hmis[client.hmi].has_roles() {
            return Vec::new();
        }
        let mut messages = vec![self.values_message(client.hmi, role), self.alarms_message(client.hmi, role)];
        if client.history {
            messages.push(self.history_message(client.hmi, role, None));
        }
        messages
    }

    /// The `after` of the next history request, when one is due and an HMI shows it.
    fn history_request(&mut self, now: Instant) -> Option<u64> {
        if !self.clients.iter().any(|client| client.history) {
            return None;
        }
        if self.history.due.is_some_and(|due| now < due) {
            return None;
        }
        self.history.due = Some(now + HISTORY_REFRESH);
        Some(self.history.after)
    }

    /// Takes the PLC's answer and tells the clients; returns whether to ask again at once.
    fn add_history(&mut self, result: Option<Result<AlarmHistory, String>>) -> bool {
        let before = self.history.state.clone();
        let mut again = false;
        let mut added = 0;
        match result {
            None => self.history.state = Some(Err("This source keeps no alarm history.".into())),
            Some(Err(error)) => self.history.state = Some(Err(error)),
            Some(Ok(history)) => {
                let message = (!history.configured).then(|| {
                    history.message.clone().unwrap_or_else(|| {
                        "The program on the PLC has no alarm configuration.".into()
                    })
                });
                self.history.state = Some(Ok(message));
                if history.last < self.history.after {
                    // Another history (another PLC, or its file was removed): read it anew.
                    self.history.events.clear();
                    self.history.after = 0;
                    self.history.renewed = true;
                    again = true;
                } else {
                    for event in history.events {
                        if event.seq > self.history.after {
                            self.history.after = event.seq;
                            self.history.events.push_back(event);
                            added += 1;
                        }
                    }
                    // Erased on the PLC: the clients drop what came before when they get it.
                    if let Some(erased) = self.history.events.iter().rposition(|e| e.event == plc_runtime_client::alarms::EVENT_ERASED) {
                        self.history.events.drain(..erased);
                        added = added.min(self.history.events.len());
                    }
                    while self.history.events.len() > HISTORY_HELD {
                        self.history.events.pop_front();
                    }
                    again = history.more;
                }
            }
        }
        if again {
            self.history.due = None;
        }
        if again && self.history.renewed {
            return true;
        }
        if before != self.history.state || std::mem::take(&mut self.history.renewed) {
            self.broadcast_history(|shared, hmi, role| Some(shared.history_message(hmi, role, None)));
        } else if added > 0 {
            let first = self.history.events.len() - added;
            let fresh: Vec<AlarmEvent> = self.history.events.range(first..).cloned().collect();
            self.broadcast_history(|shared, hmi, role| {
                let served = &shared.hmis[hmi];
                let events: Vec<_> = fresh.iter().filter_map(|event| history_event(served, role, event)).collect();
                (!events.is_empty()).then(|| {
                    encode(&ServerMessage::History { available: true, full: false, events, message: None })
                })
            });
        }
        again
    }

    /// A client of HMI `hmi` asks for the history after `after`: from now on it gets each new
    /// event. Returns the answer.
    fn ask_history(&mut self, client: u64, hmi: usize, after: u64) -> String {
        let mut role = None;
        if let Some(client) = self.clients.iter_mut().find(|c| c.id == client) {
            client.history = true;
            role = client.role();
        }
        if self.history.state.is_none() || self.history.due.is_none() {
            self.history.due = Some(Instant::now());
            if let Some(wake) = &self.wake {
                let _ = wake.try_send(());
            }
        }
        let known = after > 0 && after <= self.history.after;
        self.history_message(hmi, role, known.then_some(after))
    }

    fn status_message(&self) -> String {
        encode(&ServerMessage::Status {
            online: self.online,
            message: self.status.clone(),
        })
    }

    fn journal(&mut self, before: &BTreeMap<AlarmKey, AlarmEntry>, by: Option<&str>) {
        for (event, key) in transitions(before, self.alarms.entries()) {
            if let Some(journal) = &self.journal {
                let severity = self.severities.get(&key).copied().unwrap_or_default();
                journal.write(event, &key, severity, by);
            }
            // "normal" only tidies the list after an acknowledged alarm cleared.
            if event != "normal" && self.notes.len() < MAX_PENDING_COMMANDS {
                let plc = self.alarms.is_plc(&key);
                self.notes.push((note_text(event, &key, by), event == "raised", plc));
            }
        }
    }

    /// Applies one read. `status` is the source's status text, shown while it is online.
    fn apply(&mut self, result: Result<Signals, String>, status: String) {
        match result {
            Ok(mut values) => {
                values.retain(|path, _| self.paths.contains(path));
                let mut changed: BTreeMap<_, _> = values
                    .iter()
                    .filter(|(path, value)| self.values.get(*path) != Some(value))
                    .map(|(path, value)| (path.clone(), value.to_json()))
                    .collect();
                changed.extend(
                    self.values
                        .keys()
                        .filter(|path| !values.contains_key(*path))
                        .map(|path| (path.clone(), serde_json::Value::Null)),
                );
                self.values = values;
                if !changed.is_empty() {
                    self.broadcast_per_view(|shared, hmi, role| {
                        let served = &shared.hmis[hmi];
                        let values: BTreeMap<_, _> = changed
                            .iter()
                            .filter(|(path, _)| served.shows(path, role))
                            .map(|(path, value)| (path.clone(), value.clone()))
                            .collect();
                        (!values.is_empty()).then(|| {
                            encode(&ServerMessage::Values {
                                full: false,
                                values,
                            })
                        })
                    });
                }
                let before = self.alarms.entries().clone();
                let mut alarms = std::mem::take(&mut self.alarms);
                alarms.update(
                    &self.alarm_design,
                    &LiveSignals(&self.values),
                    &local_clock(),
                );
                self.alarms = alarms;
                if &before != self.alarms.entries() {
                    self.journal(&before, None);
                    self.broadcast_alarms(&before);
                    // The PLC's history has the change soon: ask for it rather than in a while.
                    let soon = Instant::now() + HISTORY_SOON;
                    if self.history.due.is_none_or(|due| due > soon) {
                        self.history.due = Some(soon);
                    }
                }
                if !self.online || self.status != status {
                    self.online = true;
                    self.status = status;
                    let message = self.status_message();
                    self.broadcast(message);
                }
            }
            Err(error) => {
                if self.online || self.status != error {
                    self.online = false;
                    self.status = error;
                    let message = self.status_message();
                    self.broadcast(message);
                }
            }
        }
    }

    /// Sends the alarm list to the HMIs whose alarms changed since `before`.
    fn broadcast_alarms(&mut self, before: &BTreeMap<AlarmKey, AlarmEntry>) {
        let after = self.alarms.entries().clone();
        self.broadcast_per_view(|shared, hmi, role| {
            let served = &shared.hmis[hmi];
            served
                .alarms
                .iter()
                .filter(|key| sees(&served.alarm_roles, *key, role))
                .any(|key| before.get(key) != after.get(key))
                .then(|| shared.alarms_message(hmi, role))
        });
    }

    /// Checks a command from a client of HMI `hmi` and queues it for the source.
    fn queue_command(
        &mut self,
        client: u64,
        hmi: usize,
        id: u32,
        (path, action, value): (&str, CommandAction, &str),
        reply: mpsc::SyncSender<String>,
    ) -> Result<(), String> {
        if !self.writes {
            return Err(
                "This gateway is read-only. Start it with --allow-writes to use command buttons."
                    .into(),
            );
        }
        let current = self
            .values
            .iter()
            .find(|(bound, _)| bound.eq_ignore_ascii_case(path.trim()))
            .map(|(_, signal)| signal);
        let served = &self.hmis[hmi];
        let secret = action == CommandAction::Input
            && served.secrets.iter().any(|s| s.eq_ignore_ascii_case(path.trim()));
        let (path, value, role) =
            resolve_with_role((&served.commands, &served.inputs), path, action, value, current)?;
        let mut needed = served.login.as_ref().map(|login| role.unwrap_or(login.level));
        // A variable on a page for some logins only needs that page's role too.
        if let Some(page) = served.roles.get(&path) {
            needed = Some(needed.map_or(*page, |needed| needed.max(*page)));
        }
        let index = self.clients.iter().position(|c| c.id == client).ok_or("The connection is closing.")?;
        let session = self.clients[index].session.as_ref().map(|s| (s.user.as_str(), s.role));
        if let Some(refusal) = login_refusal(needed, session, &format!("write {path}")) {
            return Err(refusal);
        }
        let by = self.clients[index].by();
        if !self.online {
            return Err(format!("The gateway does not reach the PLC: {}", self.status));
        }
        if self.pending.len() >= MAX_PENDING_COMMANDS {
            return Err("Too many commands at once. Try again.".into());
        }
        if let Some(session) = &mut self.clients[index].session {
            session.used = Instant::now();
        }
        self.pending.push(Pending {
            id,
            path,
            value,
            secret,
            by,
            reply,
            acknowledgement: false,
        });
        if let Some(wake) = &self.wake {
            let _ = wake.try_send(());
        }
        Ok(())
    }

    /// Acknowledges the alarms that HMI `hmi` shows. The PLC's own alarms are acknowledged
    /// in the PLC: the gateway writes TRUE to their `_Ack` (Studio 0.999.196), which needs
    /// writes switched on; their new state comes with the next read.
    /// Acknowledges the HMI's alarms; the PLC's own alarms through a write of their `_Ack`.
    /// Gives why the PLC's alarms were not acknowledged, for the panel (Studio 0.999.203).
    fn acknowledge(&mut self, client: u64, hmi: usize, reply: &mpsc::SyncSender<String>) -> Option<String> {
        let index = self.clients.iter().position(|c| c.id == client)?;
        let needed = self.hmis[hmi].login.as_ref().filter(|login| login.acknowledge).map(|login| login.level);
        let session = self.clients[index].session.as_ref().map(|s| (s.user.as_str(), s.role));
        if let Some(refusal) = login_refusal(needed, session, "acknowledge alarms") {
            return Some(refusal);
        }
        if let Some(session) = &mut self.clients[index].session {
            session.used = Instant::now();
        }
        let by = self.clients[index].by();
        let by = by.as_str();
        let before = self.alarms.entries().clone();
        let role = self.clients[index].role();
        let served = &self.hmis[hmi];
        let keys: BTreeSet<AlarmKey> =
            served.alarms.iter().filter(|key| sees(&served.alarm_roles, *key, role)).cloned().collect();
        let writes = self.alarms.plc_acknowledgements(&keys);
        let mut refusal = None;
        if !writes.is_empty() {
            refusal = acknowledge_refusal(self.writes, self.online, &self.status);
        }
        if !writes.is_empty() && refusal.is_none() {
            let room = MAX_PENDING_COMMANDS.saturating_sub(self.pending.len());
            if room < writes.len() {
                refusal = Some("Some of the PLC's alarms were not acknowledged: too many commands at once. Try again.".into());
            }
            for path in writes.into_iter().take(room) {
                // The alarm list shows the PLC's state; the panel hears only of a failure.
                self.pending.push(Pending { id: 0, path, value: "TRUE".into(), secret: false, by: by.to_owned(), reply: reply.clone(), acknowledgement: true });
            }
            if let Some(wake) = &self.wake {
                let _ = wake.try_send(());
            }
        }
        self.alarms.acknowledge(&keys);
        if &before != self.alarms.entries() {
            self.journal(&before, Some(by));
            self.broadcast_alarms(&before);
            // The read loop notes it now rather than at the next interval.
            if let Some(wake) = &self.wake {
                let _ = wake.try_send(());
            }
        }
        refusal
    }
}

impl Shared {
    /// Queues a client's login for the source. Gives the `session` answer when it cannot.
    /// An empty `name` is a login with a PIN (Studio 0.999.274), which is then `password`.
    fn queue_login(&mut self, client: u64, hmi: usize, name: &str, password: Password, reply: mpsc::SyncSender<String>) -> Result<(), String> {
        let now = Instant::now();
        let Some(login) = &self.hmis[hmi].login else {
            return Err("This HMI has no operator login.".into());
        };
        let name = name.trim();
        let pin = name.is_empty();
        if pin {
            if !login.pin {
                return Err("This HMI takes no PIN. Log in with your name and password.".into());
            }
            if plc_runtime_client::users::check_pin(&password.0).is_err() {
                return Err("Wrong PIN.".into());
            }
        } else if name.chars().count() > plc_runtime_client::users::MAX_NAME || password.0.len() > plc_runtime_client::users::MAX_PASSWORD {
            return Err("Wrong name or password.".into());
        }
        let Some(index) = self.clients.iter().position(|c| c.id == client) else {
            return Err("The connection is closing.".into());
        };
        if let Some(until) = self.clients[index].paused.filter(|until| *until > now) {
            return Err(format!("Too many wrong logins. Try again in {} s.", (until - now).as_secs().max(1)));
        }
        while self.wrong_logins.front().is_some_and(|at| now.duration_since(*at) > Duration::from_secs(60)) {
            self.wrong_logins.pop_front();
        }
        if self.wrong_logins.len() >= GATEWAY_LOGIN_TRIES {
            return Err("Too many wrong logins on this gateway. Try again in a minute.".into());
        }
        if self.logins.iter().any(|login| login.client == client) {
            return Err("A login is being checked already.".into());
        }
        self.logins.push(PendingLogin { client, name: name.to_owned(), password, pin, reply });
        if let Some(wake) = &self.wake {
            let _ = wake.try_send(());
        }
        Ok(())
    }

    /// The source's answer to a login: the session it gives the client, logged in the journal,
    /// then what the client may see now.
    fn finish_login(&mut self, login: &PendingLogin, result: Result<Option<(String, Role)>, String>) -> Vec<String> {
        let now = Instant::now();
        let Some(client) = self.clients.iter_mut().find(|c| c.id == login.client) else {
            return Vec::new();
        };
        let before = client.role();
        let mut user_name = login.name.clone();
        let (message, event, detail) = match result {
            Ok(Some((user, role))) => {
                client.failures = 0;
                client.paused = None;
                client.session = Some(Session { user: user.clone(), role, used: now });
                user_name = user;
                let detail = if login.pin { format!("{} · PIN", role.key()) } else { role.key().to_owned() };
                (session_message(client.session.as_ref(), ""), "login", detail)
            }
            Ok(None) => {
                client.session = None;
                client.failures += 1;
                if client.failures >= LOGIN_TRIES {
                    client.failures = 0;
                    client.paused = Some(now + LOGIN_PAUSE);
                }
                self.wrong_logins.push_back(now);
                let wrong = if login.pin { "Wrong PIN." } else { "Wrong name or password." };
                (session_message(None, wrong), "login_failed", if login.pin { "PIN".to_owned() } else { String::new() })
            }
            Err(error) => {
                let text = format!("The login could not be checked: {error}");
                (session_message(client.session.as_ref(), &text), "login_failed", error)
            }
        };
        let by = client.name.clone();
        let id = client.id;
        if let Some(journal) = &self.journal {
            journal.session(event, &by, &user_name, &detail);
        }
        let mut messages = vec![message];
        messages.extend(self.view_messages(id, before));
        messages
    }

    /// Logs out the operator of a client. Gives the answer, then what the client may see now.
    fn logout(&mut self, client: u64, why: &str) -> Vec<String> {
        let Some(found) = self.clients.iter_mut().find(|c| c.id == client) else {
            return Vec::new();
        };
        let before = found.role();
        if let Some(session) = found.session.take() {
            if let Some(journal) = &self.journal {
                journal.session("logout", &found.name, &session.user, why);
            }
        }
        let mut messages = vec![session_message(None, why)];
        messages.extend(self.view_messages(client, before));
        messages
    }

    /// The operator touched the panel: the login lasts from now (Studio 0.999.274).
    fn active(&mut self, client: u64) {
        if let Some(session) = self.clients.iter_mut().find(|c| c.id == client).and_then(|c| c.session.as_mut()) {
            session.used = Instant::now();
        }
    }

    /// Logs out the operators who have done nothing for longer than their HMI allows.
    fn expire_sessions(&mut self, now: Instant) {
        let mut expired = Vec::new();
        for client in &self.clients {
            let limit = self.hmis[client.hmi].login.as_ref().map_or(0, |login| login.logout_after_s);
            if limit > 0 && client.session.as_ref().is_some_and(|s| now.duration_since(s.used) >= Duration::from_secs(limit.into())) {
                expired.push((client.id, limit));
            }
        }
        for (id, limit) in expired {
            let why = if limit % 60 == 0 {
                format!("Logged out after {} min without use.", limit / 60)
            } else {
                format!("Logged out after {limit} s without use.")
            };
            let texts = self.logout(id, &why);
            if let Some(client) = self.clients.iter().find(|c| c.id == id) {
                for text in texts {
                    let _ = client.sender.try_send(text);
                }
            }
        }
    }
}

/// The `session` message for a session (none: logged out), with why.
fn session_message(session: Option<&Session>, message: &str) -> String {
    encode(&ServerMessage::Session {
        user: session.map(|s| s.user.clone()),
        role: session.map(|s| s.role),
        message: message.to_owned(),
    })
}

pub struct Gateway {
    local_addr: SocketAddr,
    stop: Arc<AtomicBool>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Gateway {
    pub fn start(config: Config, mut source: Box<dyn Source>) -> Result<Self, String> {
        if !config.listen.ip().is_loopback() && config.token.is_none() {
            return Err("Listening beyond this computer requires an access token.".into());
        }
        if config
            .token
            .as_ref()
            .is_some_and(|token| token.chars().count() < MIN_TOKEN_CHARS)
        {
            return Err(format!(
                "Use an access token of at least {MIN_TOKEN_CHARS} characters."
            ));
        }
        if config.hmis.is_empty() {
            return Err("The gateway has no HMI to serve.".into());
        }
        if config.writes && config.token.is_none() {
            return Err("Command buttons (--allow-writes) require an access token.".into());
        }
        let mut ids = BTreeSet::new();
        for hmi in &config.hmis {
            if !valid_id(&hmi.id) || !ids.insert(hmi.id.as_str()) {
                return Err(format!("HMI id «{}» is invalid or used twice.", hmi.id));
            }
            hmi.design
                .validate()
                .map_err(|error| format!("{}: {error}", hmi.name))?;
        }
        let listener = TcpListener::bind(config.listen)
            .map_err(|error| format!("Could not listen on {}: {error}", config.listen))?;
        listener
            .set_nonblocking(true)
            .map_err(|error| error.to_string())?;
        let local_addr = listener.local_addr().map_err(|error| error.to_string())?;
        let alarm_lists = |design: &Design| {
            design
                .widgets
                .iter()
                .filter(|widget| widget.preset.kind == Kind::AlarmList)
                .cloned()
                .collect::<Vec<_>>()
        };
        let alarm_design = Design {
            widgets: config
                .hmis
                .iter()
                .flat_map(|hmi| alarm_lists(&hmi.design))
                .collect(),
            ..Default::default()
        };
        let mut severities = BTreeMap::new();
        for row in alarm_design
            .widgets
            .iter()
            .flat_map(|widget| &widget.preset.rows)
        {
            severities.entry(key(row)).or_insert(row.severity);
        }
        let hmis = config
            .hmis
            .iter()
            .map(|hmi| {
                Ok(Served {
                    id: hmi.id.clone(),
                    name: hmi.name.clone(),
                    paths: bound_paths(&hmi.design),
                    alarms: alarm_lists(&hmi.design)
                        .iter()
                        .flat_map(|widget| &widget.preset.rows)
                        .map(key)
                        .filter(|key| !key.0.is_empty())
                        .collect(),
                    commands: hmi.design.commands().into_iter().filter(|c| c.complete()).collect(),
                    inputs: hmi
                        .design
                        .inputs()
                        .map(|(path, input)| (path.to_owned(), input.clone()))
                        .collect(),
                    secrets: hmi.design.secrets(),
                    design: Arc::new(
                        design_messages(&hmi.design)
                            .map_err(|error| format!("{}: {error}", hmi.name))?,
                    ),
                    page: Arc::new(
                        hmi.design
                            .export_served(&hmi.id, &hmi.name, config.token.is_some())
                            .map_err(|error| format!("{}: {error}", hmi.name))?,
                    ),
                    plc_alarms: crate::visu_alarms::plc_alarms_of(&hmi.design),
                    login: hmi.design.login.clone(),
                    roles: restricted(&hmi.design).0,
                    alarm_roles: restricted(&hmi.design).1,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let shared = Arc::new(Mutex::new(Shared {
            paths: all_bound_paths(&config.hmis),
            alarm_design,
            hmis,
            severities,
            values: Signals::new(),
            online: false,
            status: "Starting".into(),
            alarms: AlarmTracker::default(),
            clients: Vec::new(),
            journal: config.journal.map(Journal),
            notes: Vec::new(),
            writes: config.writes,
            pending: Vec::new(),
            wake: None,
            history: GatewayHistory::default(),
            next_client: 0,
            life: SourceLife::without("The gateway has not read its source yet."),
            logins: Vec::new(),
            wrong_logins: VecDeque::new(),
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let source_name = source.name();
        // One pending wake is enough: the next read sees every change so far.
        let (wake, woken) = mpsc::sync_channel::<()>(1);
        if let Ok(mut shared) = shared.lock() {
            shared.wake = Some(wake.clone());
        }
        source.start(
            config.interval,
            Arc::new(move || {
                let _ = wake.try_send(());
            }),
        );
        let poll = {
            let (shared, stop) = (shared.clone(), stop.clone());
            let interval = config.interval;
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let started = Instant::now();
                    // Logins first: an operator waits for them.
                    let logins = shared.lock().map(|mut shared| std::mem::take(&mut shared.logins)).unwrap_or_default();
                    for login in logins {
                        let result = if login.pin {
                            source.verify_pin(&login.password.0)
                        } else {
                            source.verify(&login.name, &login.password.0)
                        };
                        let texts = shared.lock().map(|mut shared| shared.finish_login(&login, result)).unwrap_or_default();
                        for text in texts {
                            let _ = login.reply.try_send(text);
                        }
                    }
                    if let Ok(mut shared) = shared.lock() {
                        shared.expire_sessions(Instant::now());
                    }
                    let pending = shared
                        .lock()
                        .map(|mut shared| std::mem::take(&mut shared.pending))
                        .unwrap_or_default();
                    for command in pending {
                        let result = source.write(&command.path, &command.value);
                        let shown = if command.secret { crate::visu_design::MASK } else { command.value.as_str() };
                        if let Ok(shared) = shared.lock() {
                            if let Some(journal) = &shared.journal {
                                journal.command(&command.by, &command.path, shown, &result);
                            }
                        }
                        let message = match &result {
                            Ok(()) if command.acknowledgement => continue,
                            Ok(()) => format!("{} := {shown}", command.path),
                            Err(error) if command.acknowledgement => {
                                format!("The PLC did not take the acknowledgement {}: {error}", command.path)
                            }
                            Err(error) => error.clone(),
                        };
                        let _ = command.reply.try_send(encode(&ServerMessage::CommandResult {
                            id: command.id,
                            ok: result.is_ok(),
                            message,
                        }));
                    }
                    let result = source.read();
                    let status = source.status();
                    let life = source.life();
                    let notes = match shared.lock() {
                        Ok(mut shared) => {
                            shared.apply(result, status);
                            shared.life = life;
                            std::mem::take(&mut shared.notes)
                        }
                        Err(_) => Vec::new(),
                    };
                    let leave_plc = source.marks_plc_alarms();
                    for (note, raised, plc) in notes {
                        if !(leave_plc && plc) {
                            source.note(&note, raised);
                        }
                    }
                    // The PLC's alarm history, while an HMI shows it; in parts when it is long.
                    for _ in 0..8 {
                        let after = shared.lock().ok().and_then(|mut shared| shared.history_request(Instant::now()));
                        let Some(after) = after else { break };
                        let result = source.alarm_history(after);
                        let again = shared.lock().map(|mut shared| shared.add_history(result)).unwrap_or(false);
                        if !again {
                            break;
                        }
                    }
                    while started.elapsed() < interval && !stop.load(Ordering::Relaxed) {
                        if woken.recv_timeout(Duration::from_millis(20)).is_ok() {
                            break;
                        }
                    }
                }
            })
        };
        let accept = {
            let (shared, stop) = (shared.clone(), stop.clone());
            let serving = Arc::new(Serving { token: config.token, source: source_name, writes: config.writes, tls: config.tls });
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, peer)) => {
                            let (shared, stop) = (shared.clone(), stop.clone());
                            let serving = serving.clone();
                            std::thread::spawn(move || serve(stream, peer, &shared, &stop, &serving));
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(20));
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(200)),
                    }
                }
            })
        };
        Ok(Self {
            local_addr,
            stop,
            threads: vec![poll, accept],
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn stop(self) {
        self.stop.store(true, Ordering::Relaxed);
        for thread in self.threads {
            let _ = thread.join();
        }
    }

    pub fn wait(self) {
        for thread in self.threads {
            let _ = thread.join();
        }
    }
}

/// What the first request on a connection asks for.
#[derive(Debug, PartialEq)]
enum Request {
    WebSocket,
    /// GET (or HEAD) of a path, with the Host header for the page's security policy.
    Get { path: String, head: bool, host: String },
    /// Another method, or a request that is too large or malformed.
    Other,
}

/// The largest request head the gateway reads.
const MAX_REQUEST_HEAD: usize = 8192;

/// A connection after its request head was read: the WebSocket handshake reads the head again.
type Stream = crate::hmi_tls::Replay<crate::hmi_tls::Connection>;

fn parse_request(head: &str) -> Request {
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or_default().split(' ');
    let (method, target) = (first.next().unwrap_or_default(), first.next().unwrap_or_default());
    let mut host = String::new();
    for line in lines {
        let Some((name, value)) = line.split_once(':') else { continue };
        let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
        if name == "upgrade" && value.to_ascii_lowercase().contains("websocket") {
            return Request::WebSocket;
        }
        if name == "host" {
            host = value.to_owned();
        }
    }
    match method {
        "GET" | "HEAD" if target.starts_with('/') => Request::Get {
            path: target.split(['?', '#']).next().unwrap_or("/").to_owned(),
            head: method == "HEAD",
            host,
        },
        _ => Request::Other,
    }
}

/// Text for HTML, with the characters that matter escaped.
fn html_text(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Serves the web page of an HMI: / lists the HMIs (or opens the only one), /<id> is the page.
/// The page holds the layout and variable names but no values: those come over the WebSocket,
/// with the access token.
fn answer_http(mut stream: crate::hmi_tls::Connection, request: Request, shared: &Mutex<Shared>) {
    let Request::Get { path, head, host } = request else {
        return respond(&mut stream, "405 Method Not Allowed", "text/plain", b"Only GET.", false, "", &[]);
    };
    let hmis: Vec<(String, String, Arc<String>)> = match shared.lock() {
        Ok(shared) => shared.hmis.iter().map(|hmi| (hmi.id.clone(), hmi.name.clone(), hmi.page.clone())).collect(),
        Err(_) => return,
    };
    let id = path.trim_matches('/');
    if id.is_empty() {
        if let [(only, _, _)] = &hmis[..] {
            let location = format!("/{only}");
            return respond(&mut stream, "302 Found", "text/plain", b"", head, &host, &[("Location", &location)]);
        }
        let links: String = hmis
            .iter()
            .map(|(id, name, _)| format!("<li><a href=\"/{}\">{}</a></li>", html_text(id), html_text(name)))
            .collect();
        let page = format!(
            "<!doctype html><html><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>Procerion HMI</title><style>body{{margin:0;padding:24px;background:#101820;color:#e8edf3;font:18px system-ui,sans-serif}}a{{color:#f7ab38}}li{{margin:12px 0}}</style><h1>Procerion HMI</h1><ul>{links}</ul></html>"
        );
        return respond(&mut stream, "200 OK", "text/html; charset=utf-8", page.as_bytes(), head, &host, &[]);
    }
    match hmis.iter().find(|(served, _, _)| served == id) {
        Some((_, _, page)) => respond(&mut stream, "200 OK", "text/html; charset=utf-8", page.as_bytes(), head, &host, &[]),
        None => respond(&mut stream, "404 Not Found", "text/plain", b"No such HMI.", head, &host, &[]),
    }
}

fn respond(
    stream: &mut crate::hmi_tls::Connection,
    status: &str,
    kind: &str,
    body: &[u8],
    head: bool,
    host: &str,
    extra: &[(&str, &str)],
) {
    // The page may talk only to the gateway it came from: its own WebSocket.
    let host: String = host.chars().filter(|c| c.is_ascii_alphanumeric() || ".-:[]".contains(*c)).take(255).collect();
    let connect = if host.is_empty() { "'self'".to_owned() } else { format!("'self' ws://{host} wss://{host}") };
    let mut response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; connect-src {connect}; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\nConnection: close\r\n",
        body.len()
    );
    for (name, value) in extra {
        response.push_str(&format!("{name}: {value}\r\n"));
    }
    response.push_str("\r\n");
    let _ = stream.write_all(response.as_bytes());
    if !head {
        let _ = stream.write_all(body);
    }
    stream.finish();
}

/// What every connection of a gateway is served with.
struct Serving {
    token: Option<String>,
    source: String,
    writes: bool,
    tls: Option<Arc<crate::hmi_tls::ServerTls>>,
}

fn serve(stream: TcpStream, peer: SocketAddr, shared: &Mutex<Shared>, stop: &AtomicBool, serving: &Serving) {
    let (token, source, writes) = (serving.token.as_deref(), serving.source.as_str(), serving.writes);
    let tls = serving.tls.as_deref();
    let timeout = Some(Duration::from_secs(5));
    if stream.set_nonblocking(false).is_err()
        || stream.set_read_timeout(timeout).is_err()
        || stream.set_write_timeout(timeout).is_err()
    {
        return;
    }
    let Ok(mut connection) = crate::hmi_tls::Connection::accept(stream, tls) else {
        return;
    };
    // A browser asking for a page gets it over HTTP(S); a WebSocket upgrade goes on below.
    let Some((read, end)) = crate::hmi_tls::read_head(&mut connection, MAX_REQUEST_HEAD) else {
        return;
    };
    let request = match end < MAX_REQUEST_HEAD {
        true => parse_request(&String::from_utf8_lossy(&read[..end])),
        false => Request::Other,
    };
    if request != Request::WebSocket {
        return answer_http(connection, request, shared);
    }
    let stream = crate::hmi_tls::Replay::new(read, connection);
    let Ok(mut socket) = tungstenite::accept_with_config(stream, Some(config())) else {
        return;
    };
    fn reject(socket: &mut tungstenite::WebSocket<Stream>, message: &str) {
        let _ = socket.send(Message::text(encode(&ServerMessage::Error {
            message: message.into(),
        })));
        let _ = socket.close(None);
    }
    let (client, requested, wants_design) = match socket.read().map(|message| {
        message
            .into_text()
            .ok()
            .and_then(|text| serde_json::from_str::<ClientMessage>(text.as_str()).ok())
    }) {
        Ok(Some(ClientMessage::Hello {
            protocol,
            client,
            token: offered,
            hmi,
            design,
        })) => {
            if protocol != PROTOCOL {
                return reject(
                    &mut socket,
                    &format!("This gateway speaks protocol {PROTOCOL}."),
                );
            }
            if token.is_some_and(|token| offered.as_deref() != Some(token)) {
                return reject(&mut socket, "Access token rejected.");
            }
            let client = format!(
                "{} ({peer})",
                client
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(64)
                    .collect::<String>()
            );
            (client, hmi, design)
        }
        _ => return reject(&mut socket, "Expected a hello message."),
    };
    let (sender, outgoing) = mpsc::sync_channel(64);
    let reply = sender.clone();
    let (hmi, id, greeting) = {
        let Ok(mut shared) = shared.lock() else {
            return;
        };
        let served = || {
            shared
                .hmis
                .iter()
                .map(|hmi| hmi.id.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let hmi = match &requested {
            Some(id) => shared.hmis.iter().position(|hmi| &hmi.id == id),
            None => (shared.hmis.len() == 1).then_some(0),
        };
        let Some(hmi) = hmi else {
            let message = match &requested {
                Some(id) => format!("This gateway has no HMI «{id}». It serves: {}.", served()),
                None => format!(
                    "This gateway serves several HMIs. Add one to the address, for example ws://host:port/{}. HMIs: {}.",
                    shared.hmis[0].id,
                    served()
                ),
            };
            drop(shared);
            return reject(&mut socket, &message);
        };
        if shared.clients.len() >= MAX_CLIENTS {
            drop(shared);
            return reject(&mut socket, "Too many HMI connections.");
        }
        shared.next_client += 1;
        let id = shared.next_client;
        shared.clients.push(Client { id, sender, hmi, history: false, name: client.clone(), session: None, failures: 0, paused: None });
        let source = if shared.hmis.len() > 1 {
            format!("{source} · {}", shared.hmis[hmi].name)
        } else {
            source.to_owned()
        };
        let mut greeting = vec![encode(&ServerMessage::Welcome {
            protocol: PROTOCOL,
            server: format!("procerion-hmi-gateway {}", env!("CARGO_PKG_VERSION")),
            source,
            writes,
        })];
        if wants_design {
            greeting.extend(shared.hmis[hmi].design.iter().cloned());
        }
        greeting.extend([
            shared.status_message(),
            shared.values_message(hmi, None),
            shared.alarms_message(hmi, None),
        ]);
        (hmi, id, greeting)
    };
    for text in greeting {
        if socket.send(Message::text(text)).is_err() {
            return;
        }
    }
    if socket
        .get_ref()
        .inner
        .tcp()
        .set_read_timeout(Some(Duration::from_millis(50)))
        .is_err()
    {
        return;
    }
    // The signs of life this client asked for: the next number and when it is due.
    let mut life: Option<(u64, Instant)> = None;
    while !stop.load(Ordering::Relaxed) {
        if let Some((seq, due)) = life {
            let now = Instant::now();
            if now >= due {
                let Ok(text) = shared.lock().map(|shared| shared.life.message(seq, now)) else {
                    return;
                };
                if socket.send(Message::text(text)).is_err() {
                    return;
                }
                life = Some((seq + 1, due.max(now - crate::visu_life::LIFE_PERIOD) + crate::visu_life::LIFE_PERIOD));
            }
        }
        loop {
            match outgoing.try_recv() {
                Ok(text) => {
                    if socket.send(Message::text(text)).is_err() {
                        return;
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                // Dropped by the gateway because the client fell behind.
                Err(mpsc::TryRecvError::Disconnected) => {
                    let _ = socket.close(None);
                    return;
                }
            }
        }
        match socket.read() {
            Ok(Message::Text(text)) => match serde_json::from_str::<ClientMessage>(text.as_str()) {
                Ok(ClientMessage::Acknowledge {}) => {
                    let refusal = shared.lock().ok().and_then(|mut shared| shared.acknowledge(id, hmi, &reply));
                    if let Some(message) = refusal {
                        let text = encode(&ServerMessage::CommandResult { id: 0, ok: false, message });
                        if socket.send(Message::text(text)).is_err() {
                            return;
                        }
                    }
                }
                Ok(ClientMessage::Life {}) => {
                    life.get_or_insert((1, Instant::now()));
                }
                Ok(ClientMessage::History { after }) => {
                    let Ok(text) = shared.lock().map(|mut shared| shared.ask_history(id, hmi, after)) else {
                        return;
                    };
                    if socket.send(Message::text(text)).is_err() {
                        return;
                    }
                }
                Ok(ClientMessage::Login { name, password }) => {
                    let queued = shared
                        .lock()
                        .map_err(|_| "The gateway is stopping.".to_owned())
                        .and_then(|mut shared| {
                            // An empty name is not a PIN: a PIN comes as its own message.
                            if name.trim().is_empty() {
                                return Err("Wrong name or password.".to_owned());
                            }
                            shared.queue_login(id, hmi, &name, password, reply.clone())
                        });
                    if let Err(message) = queued {
                        let session = shared.lock().ok().and_then(|shared| {
                            shared.clients.iter().find(|c| c.id == id).and_then(|c| c.session.clone())
                        });
                        if socket.send(Message::text(session_message(session.as_ref(), &message))).is_err() {
                            return;
                        }
                    }
                }
                Ok(ClientMessage::Pin { pin }) => {
                    let queued = shared
                        .lock()
                        .map_err(|_| "The gateway is stopping.".to_owned())
                        .and_then(|mut shared| shared.queue_login(id, hmi, "", pin, reply.clone()));
                    if let Err(message) = queued {
                        let session = shared.lock().ok().and_then(|shared| {
                            shared.clients.iter().find(|c| c.id == id).and_then(|c| c.session.clone())
                        });
                        if socket.send(Message::text(session_message(session.as_ref(), &message))).is_err() {
                            return;
                        }
                    }
                }
                Ok(ClientMessage::Active {}) => {
                    if let Ok(mut shared) = shared.lock() {
                        shared.active(id);
                    }
                }
                Ok(ClientMessage::Logout {}) => {
                    let Ok(texts) = shared.lock().map(|mut shared| shared.logout(id, "")) else {
                        return;
                    };
                    for text in texts {
                        if socket.send(Message::text(text)).is_err() {
                            return;
                        }
                    }
                }
                Ok(ClientMessage::Command {
                    id: command,
                    path,
                    action,
                    value,
                }) => {
                    let queued = shared
                        .lock()
                        .map_err(|_| "The gateway is stopping.".to_owned())
                        .and_then(|mut shared| {
                            shared.queue_command(id, hmi, command, (&path, action, &value), reply.clone())
                        });
                    let id = command;
                    if let Err(message) = queued {
                        let text = encode(&ServerMessage::CommandResult { id, ok: false, message });
                        if socket.send(Message::text(text)).is_err() {
                            return;
                        }
                    }
                }
                _ => return reject(&mut socket, "Unsupported message."),
            },
            Ok(Message::Close(_)) => return,
            Ok(_) => {}
            Err(error) if timed_out(&error) => {}
            Err(_) => return,
        }
    }
    let _ = socket.close(None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hmi_link::{GatewayLink, LinkEvent};
    use crate::visu_design::{DataRow, Preset, Widget};

    #[test]
    fn journal_transitions_follow_the_alarm_lifecycle() {
        let entry = |status| AlarmEntry {
            since: "10:00:00".into(),
            status,
        };
        let key = ("A".to_owned(), "Alarm".to_owned());
        let state = |status: Option<AlarmStatus>| -> BTreeMap<_, _> {
            status
                .map(|s| (key.clone(), entry(s)))
                .into_iter()
                .collect()
        };
        use AlarmStatus::*;
        for (before, after, event) in [
            (None, Some(Active), Some("raised")),
            (Some(Cleared), Some(Active), Some("raised")),
            (Some(Active), Some(Cleared), Some("cleared")),
            (Some(Active), Some(Acknowledged), Some("acknowledged")),
            (Some(Cleared), None, Some("acknowledged")),
            (Some(Acknowledged), None, Some("normal")),
            (Some(Active), Some(Active), None),
        ] {
            let events = transitions(&state(before), &state(after));
            assert_eq!(events.first().map(|(event, _)| *event), event);
        }
    }

    struct Scripted(Arc<Mutex<Result<Signals, String>>>);

    /// Scripted values, and the notes the gateway hands it.
    struct Noting(Arc<Mutex<Result<Signals, String>>>, Arc<Mutex<Vec<(String, bool)>>>, bool);

    impl Source for Noting {
        fn name(&self) -> String {
            "noting".into()
        }

        fn read(&mut self) -> Result<Signals, String> {
            self.0.lock().unwrap().clone()
        }

        fn note(&mut self, text: &str, raised: bool) {
            self.1.lock().unwrap().push((text.to_owned(), raised));
        }

        fn marks_plc_alarms(&self) -> bool {
            self.2
        }
    }

    /// Studio 0.999.202: a runtime that marks the alarms of its alarm configuration itself
    /// (`alarm_marks`) gets no notes for the rows marked `plc`, only for the HMI's own alarms.
    #[test]
    fn the_plcs_own_alarms_are_left_to_a_runtime_that_marks_them() {
        let mut design = Design::default();
        let mut list = Widget::new(Preset::builtin(Kind::AlarmList), 0, design.canvas);
        list.preset.rows = vec![
            DataRow { label: "Tank high".into(), binding: "Main.Alarm_Tank_Active".into(), plc: true, ..Default::default() },
            DataRow { label: "Pump fault".into(), binding: "Pump.Fault".into(), ..Default::default() },
        ];
        design.widgets.push(list);
        let on = |pump: &str| {
            Ok(Signals::from([
                ("Main.Alarm_Tank_Active".into(), Signal::Text("TRUE".into())),
                ("Main.Alarm_Tank_Unacked".into(), Signal::Text("TRUE".into())),
                ("Pump.Fault".into(), Signal::Text(pump.into())),
            ]))
        };
        for marks in [true, false] {
            let values = Arc::new(Mutex::new(on("FALSE")));
            let notes = Arc::new(Mutex::new(Vec::new()));
            let config = Config { tls: None, listen: "127.0.0.1:0".parse().unwrap(), token: None, interval: Duration::from_millis(30), journal: None, writes: false, hmis: single_hmi(design.clone()) };
            let gateway = Gateway::start(config, Box::new(Noting(values.clone(), notes.clone(), marks))).unwrap();
            std::thread::sleep(Duration::from_millis(150));
            *values.lock().unwrap() = on("TRUE");
            let deadline = Instant::now() + Duration::from_secs(5);
            while !notes.lock().unwrap().iter().any(|(text, _): &(String, bool)| text.contains("Pump")) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            gateway.stop();
            let notes = notes.lock().unwrap().clone();
            assert!(notes.iter().any(|(text, raised)| text == "raised: Pump fault (Pump.Fault)" && *raised), "{notes:?}");
            assert_eq!(notes.iter().any(|(text, _)| text.contains("Tank high")), !marks, "{notes:?}");
        }
    }

    /// Studio 0.999.138: alarms raised, acknowledged and cleared go to the source as notes for
    /// the PLC's recordings, with or without a journal file.
    #[test]
    fn alarm_changes_are_noted_in_the_plcs_recordings() {
        let mut design = Design::default();
        let mut list = Widget::new(Preset::builtin(Kind::AlarmList), 0, design.canvas);
        list.preset.rows = vec![DataRow { label: "Tank high".into(), binding: "Tank.High".into(), severity: Severity::High, ..Default::default() }];
        design.widgets.push(list);
        let high = |on: &str| Ok(Signals::from([("Tank.High".into(), Signal::Text(on.into()))]));
        let values = Arc::new(Mutex::new(high("TRUE")));
        let notes = Arc::new(Mutex::new(Vec::new()));
        let token = "0123456789abcdef".to_owned();
        let config = Config { tls: None, listen: "127.0.0.1:0".parse().unwrap(), token: Some(token.clone()), interval: Duration::from_millis(30), journal: None, writes: false, hmis: single_hmi(design) };
        let gateway = Gateway::start(config, Box::new(Noting(values.clone(), notes.clone(), false))).unwrap();
        let link = GatewayLink::connect(&format!("ws://{}", gateway.local_addr()), Some(token), "panel A", || {});
        wait_for(&link, |event| alarm_status(event, AlarmStatus::Active));
        link.acknowledge();
        wait_for(&link, |event| alarm_status(event, AlarmStatus::Acknowledged));
        *values.lock().unwrap() = high("FALSE");
        wait_for(&link, |event| matches!(event, LinkEvent::Alarms(entries, _) if entries.is_empty()));
        let deadline = Instant::now() + Duration::from_secs(5);
        while notes.lock().unwrap().len() < 2 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(link);
        gateway.stop();
        let notes = notes.lock().unwrap().clone();
        assert_eq!(notes.first(), Some(&("raised: Tank high (Tank.High)".to_owned(), true)), "came: the black box may save");
        let (acknowledged, raised) = &notes[1];
        assert!(acknowledged.starts_with("acknowledged by ") && acknowledged.ends_with(": Tank high (Tank.High)") && !raised, "{notes:?}");
        assert_eq!(notes.len(), 2, "normal is left out: {notes:?}");
    }

    impl Source for Scripted {
        fn name(&self) -> String {
            "scripted".into()
        }

        fn read(&mut self) -> Result<Signals, String> {
            self.0.lock().unwrap().clone()
        }
    }

    fn wait_for(link: &GatewayLink, mut done: impl FnMut(&LinkEvent) -> bool) -> Vec<LinkEvent> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut seen = Vec::new();
        while Instant::now() < deadline {
            for event in link.poll() {
                let finished = done(&event);
                seen.push(event);
                if finished {
                    return seen;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("Timed out; saw {seen:?}");
    }

    /// Like wait_for, keeping the events that came with the one it waited for.
    fn wait_all(link: &GatewayLink, mut done: impl FnMut(&LinkEvent) -> bool) -> Vec<LinkEvent> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut seen = Vec::new();
        while Instant::now() < deadline {
            let events = link.poll();
            let finished = events.iter().any(&mut done);
            seen.extend(events);
            if finished {
                return seen;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("Timed out; saw {seen:?}");
    }

    fn alarm_status(event: &LinkEvent, status: AlarmStatus) -> bool {
        matches!(event, LinkEvent::Alarms(entries, _)
            if entries.values().any(|entry| entry.status == status))
    }

    #[test]
    fn each_hmi_gets_its_own_signals_and_alarms_and_acknowledges_only_those() {
        let hmi = |id: &str, name: &str, value: &str, alarms: &[&str]| {
            let mut design = Design::default();
            let mut gauge = Widget::new(Preset::builtin(Kind::Gauge), 0, design.canvas);
            gauge.preset.binding = value.into();
            let mut list = Widget::new(Preset::builtin(Kind::AlarmList), 1, design.canvas);
            list.preset.rows = alarms
                .iter()
                .map(|binding| DataRow {
                    label: "High".into(),
                    binding: (*binding).into(),
                    ..Default::default()
                })
                .collect();
            design.widgets = vec![gauge, list];
            Hmi {
                id: id.into(),
                name: name.into(),
                design,
            }
        };
        let values = Arc::new(Mutex::new(Ok(Signals::from([
            ("Zone1.Temp".into(), Signal::Text("21".into())),
            ("Zone2.Temp".into(), Signal::Text("23".into())),
            ("Zone1.High".into(), Signal::Text("TRUE".into())),
            ("Zone2.High".into(), Signal::Text("TRUE".into())),
        ]))));
        let gateway = Gateway::start(
            Config {
                tls: None,
                listen: "127.0.0.1:0".parse().unwrap(),
                token: None,
                interval: Duration::from_millis(30),
                journal: None,
                writes: false,
                hmis: vec![
                    hmi(
                        "resepsjon",
                        "Resepsjon",
                        "Zone1.Temp",
                        &["Zone1.High", "Zone2.High"],
                    ),
                    hmi("sone-2", "Sone 2", "Zone2.Temp", &["Zone2.High"]),
                ],
            },
            Box::new(Scripted(values)),
        )
        .unwrap();
        let base = format!("ws://{}", gateway.local_addr());
        let refused = |url: &str| {
            let link = GatewayLink::connect(url, None, "test", || {});
            match wait_for(&link, |event| matches!(event, LinkEvent::Disconnected(_))).pop() {
                Some(LinkEvent::Disconnected(error)) => error,
                other => panic!("{other:?}"),
            }
        };
        assert!(refused(&base).contains("several HMIs"));
        assert!(refused(&format!("{base}/sone-9")).contains("no HMI «sone-9»"));

        let high = |zone: &str| (format!("{zone}.High"), "High".to_owned());
        let zone =
            GatewayLink::connect_for_design(&format!("{base}/sone-2"), None, "zone panel", || {});
        let events = wait_for(&zone, |event| alarm_status(event, AlarmStatus::Active));
        let designs: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                LinkEvent::Design(design) => Some(design.widgets[0].preset.binding.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            designs,
            ["Zone2.Temp"],
            "the zone panel gets its own design once"
        );
        assert!(events.iter().any(|event| matches!(event,
            LinkEvent::Connected { source, .. } if source.ends_with("· Sone 2"))));
        let received: BTreeSet<_> = events
            .iter()
            .filter_map(|event| match event {
                LinkEvent::Values { values, .. } => {
                    Some(values.iter().map(|(path, _)| path.clone()))
                }
                _ => None,
            })
            .flatten()
            .collect();
        assert_eq!(
            received,
            BTreeSet::from(["Zone2.High".to_owned(), "Zone2.Temp".to_owned()])
        );
        match events.last() {
            Some(LinkEvent::Alarms(entries, _)) => {
                assert_eq!(entries.keys().cloned().collect::<Vec<_>>(), [high("Zone2")]);
            }
            other => panic!("{other:?}"),
        }

        let reception =
            GatewayLink::connect(&format!("{base}/resepsjon/"), None, "reception", || {});
        let events = wait_for(&reception, |event| {
            matches!(event,
            LinkEvent::Alarms(entries, _) if entries.len() == 2)
        });
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, LinkEvent::Design(_))),
            "a client that did not ask gets no design"
        );
        zone.acknowledge();
        wait_for(&reception, |event| {
            matches!(event,
            LinkEvent::Alarms(entries, _)
                if entries[&high("Zone2")].status == AlarmStatus::Acknowledged
                    && entries[&high("Zone1")].status == AlarmStatus::Active)
        });
        gateway.stop();
    }

    #[test]
    fn a_design_of_several_megabytes_reaches_the_client_within_the_message_limit() {
        let mut design = Design::default();
        for index in 0..8 {
            let mut preset = Preset::builtin(Kind::Image);
            let data = format!(
                "data:image/png;base64,{}",
                "QUJD".repeat((crate::visu_image::MAX_IMAGE_CHARS - 32) / 4)
            );
            preset.image = serde_json::from_value(serde_json::Value::String(data)).unwrap();
            design
                .widgets
                .push(Widget::new(preset, index, design.canvas));
        }
        design.validate().unwrap();
        let gateway = Gateway::start(
            Config {
                tls: None,
                listen: "127.0.0.1:0".parse().unwrap(),
                token: None,
                interval: Duration::from_millis(30),
                journal: None,
                writes: false,
                hmis: single_hmi(design.clone()),
            },
            Box::new(Scripted(Arc::new(Mutex::new(Ok(Signals::new()))))),
        )
        .unwrap();
        let link = GatewayLink::connect_for_design(
            &format!("ws://{}", gateway.local_addr()),
            None,
            "panel",
            || {},
        );
        match wait_for(&link, |event| matches!(event, LinkEvent::Design(_))).pop() {
            Some(LinkEvent::Design(received)) => assert!(*received == design),
            other => panic!("{other:?}"),
        }
        gateway.stop();
    }

    #[test]
    fn gateway_shares_values_and_alarm_acknowledgement_between_hmis() {
        let mut design = Design::default();
        let mut list = Widget::new(Preset::builtin(Kind::AlarmList), 0, design.canvas);
        list.preset.rows = vec![DataRow {
            label: "Tank high".into(),
            binding: "Tank.High".into(),
            severity: Severity::Medium,
            ..Default::default()
        }];
        list.preset.binding = "Tank.Level".into();
        design.widgets.push(list);
        let values = Arc::new(Mutex::new(Ok(Signals::from([
            ("Tank.High".into(), Signal::Text("TRUE".into())),
            ("Tank.Level".into(), Signal::Text("91".into())),
            ("Unbound".into(), Signal::Text("secret".into())),
        ]))));
        let journal = std::env::temp_dir().join(format!(
            "procerion-gateway-journal-{}.jsonl",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&journal);
        let token = "0123456789abcdef".to_owned();
        let gateway = Gateway::start(
            Config {
                tls: None,
                listen: "127.0.0.1:0".parse().unwrap(),
                token: Some(token.clone()),
                interval: Duration::from_millis(30),
                journal: Some(journal.clone()),
                writes: false,
                hmis: single_hmi(design),
            },
            Box::new(Scripted(values.clone())),
        )
        .unwrap();
        let url = format!("ws://{}", gateway.local_addr());

        let rejected = GatewayLink::connect(&url, Some("wrong-token-0000".into()), "test", || {});
        let events = wait_for(&rejected, |event| {
            matches!(event, LinkEvent::Disconnected(_))
        });
        assert!(
            matches!(events.last(), Some(LinkEvent::Disconnected(error)) if error.contains("token"))
        );

        let first = GatewayLink::connect(&url, Some(token.clone()), "panel A", || {});
        let second = GatewayLink::connect(&url, Some(token), "panel B", || {});
        let events = wait_for(&first, |event| alarm_status(event, AlarmStatus::Active));
        let received: BTreeMap<_, _> = events
            .iter()
            .filter_map(|event| match event {
                LinkEvent::Values { values, .. } => Some(values.clone()),
                _ => None,
            })
            .flatten()
            .collect();
        assert_eq!(received["Tank.Level"], Some(Signal::Text("91".into())));
        assert!(!received.contains_key("Unbound"));
        match events.last() {
            Some(LinkEvent::Alarms(entries, severities)) => {
                let key = ("Tank.High".to_owned(), "Tank high".to_owned());
                assert_eq!(entries[&key].since.len(), 8);
                assert_eq!(severities[&key], Severity::Medium);
            }
            other => panic!("{other:?}"),
        }
        wait_for(&second, |event| alarm_status(event, AlarmStatus::Active));

        first.acknowledge();
        wait_for(&second, |event| {
            alarm_status(event, AlarmStatus::Acknowledged)
        });

        *values.lock().unwrap() = Err("PLC offline".into());
        wait_for(
            &second,
            |event| matches!(event, LinkEvent::Status { online: false, message } if message == "PLC offline"),
        );
        *values.lock().unwrap() = Ok(Signals::from([(
            "Tank.High".into(),
            Signal::Text("FALSE".into()),
        )]));
        let events = wait_for(
            &second,
            |event| matches!(event, LinkEvent::Alarms(entries, _) if entries.is_empty()),
        );
        assert!(events.iter().any(|event| matches!(event,
            LinkEvent::Values { full: false, values }
                if values.contains(&("Tank.Level".into(), None)))));

        drop((first, second));
        gateway.stop();
        let lines = std::fs::read_to_string(&journal).unwrap();
        std::fs::remove_file(&journal).unwrap();
        let events: Vec<serde_json::Value> = lines
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let names: Vec<_> = events
            .iter()
            .map(|e| e["event"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["raised", "acknowledged", "normal"]);
        assert_eq!(events[0]["severity"], "medium");
        assert!(events[1]["by"]
            .as_str()
            .unwrap()
            .starts_with("panel A (127.0.0.1:"));
    }

    /// A source that is told about changes, as a subscription is.
    struct Pushing {
        values: Arc<Mutex<Signals>>,
        wake: Arc<Mutex<Option<Wake>>>,
    }

    impl Source for Pushing {
        fn name(&self) -> String {
            "pushing".into()
        }

        fn read(&mut self) -> Result<Signals, String> {
            Ok(self.values.lock().unwrap().clone())
        }

        fn start(&mut self, _interval: Duration, wake: Wake) {
            *self.wake.lock().unwrap() = Some(wake);
        }

        fn status(&self) -> String {
            "Connected (subscription, 50 ms)".into()
        }
    }

    #[test]
    fn a_waking_source_is_read_at_once_instead_of_at_the_interval() {
        let mut design = Design::default();
        let mut lamp = Widget::new(Preset::builtin(Kind::AlarmList), 0, design.canvas);
        lamp.preset.binding = "Pump.Run".into();
        design.widgets.push(lamp);
        let values = Arc::new(Mutex::new(Signals::from([(
            "Pump.Run".into(),
            Signal::Text("FALSE".into()),
        )])));
        let wake = Arc::new(Mutex::new(None));
        let gateway = Gateway::start(
            Config {
                tls: None,
                listen: "127.0.0.1:0".parse().unwrap(),
                token: None,
                // Far longer than the test may take: only a wake can deliver the change.
                interval: Duration::from_secs(60),
                journal: None,
                writes: false,
                hmis: single_hmi(design),
            },
            Box::new(Pushing {
                values: values.clone(),
                wake: wake.clone(),
            }),
        )
        .unwrap();
        let link =
            GatewayLink::connect(&format!("ws://{}", gateway.local_addr()), None, "t", || {});
        wait_for(&link, |event| {
            matches!(event, LinkEvent::Status { online: true, message }
                if message == "Connected (subscription, 50 ms)")
        });
        let started = Instant::now();
        *values.lock().unwrap() = Signals::from([("Pump.Run".into(), Signal::Text("TRUE".into()))]);
        (wake.lock().unwrap().as_ref().unwrap())();
        wait_for(&link, |event| {
            matches!(event, LinkEvent::Values { full: false, values }
                if values.contains(&("Pump.Run".into(), Some(Signal::Text("TRUE".into())))))
        });
        assert!(started.elapsed() < Duration::from_secs(5));
        drop(link);
        gateway.stop();
    }

    #[test]
    fn remote_listening_requires_a_long_token() {
        let start = |listen: &str, token: Option<&str>| {
            Gateway::start(
                Config {
                    tls: None,
                    listen: listen.parse().unwrap(),
                    token: token.map(str::to_owned),
                    interval: Duration::from_secs(1),
                    journal: None,
                    writes: false,
                    hmis: single_hmi(Design::default()),
                },
                Box::new(Scripted(Arc::new(Mutex::new(Ok(Signals::new()))))),
            )
        };
        assert!(start("0.0.0.0:0", None).is_err());
        assert!(start("127.0.0.1:0", Some("short")).is_err());
        start("127.0.0.1:0", None).unwrap().stop();
    }
    #[test]
    fn commands_write_only_what_the_design_declares() {
        use crate::visu_design::Command;
        let command = |path: &str, kind, value: &str| Command {
            path: path.into(),
            kind,
            value: value.into(),
            confirm: false,
            level: None,
        };
        let commands = [
            command("Main.Start", CommandKind::Set, ""),
            command("Main.Stop", CommandKind::Reset, ""),
            command("Main.Pump", CommandKind::Toggle, ""),
            command("Main.Jog", CommandKind::Momentary, ""),
            command("Main.Setpoint", CommandKind::Value, "21.5"),
        ];
        let on = Signal::Text("TRUE".into());
        let inputs = [(
            "Main.Limit".to_owned(),
            crate::visu_design::Input { min: "10".into(), max: "30".into(), ..Default::default() },
        )];
        let resolve = |path, action, value, current| {
            resolve_command((&commands, &inputs), path, action, value, current)
        };
        let pair = |path: &str, value: &str| Ok((path.to_owned(), value.to_owned()));
        assert_eq!(resolve(" main.start ", CommandAction::Set, "", None), pair("Main.Start", "TRUE"));
        assert_eq!(resolve("Main.Stop", CommandAction::Reset, "", None), pair("Main.Stop", "FALSE"));
        assert_eq!(resolve("Main.Pump", CommandAction::Toggle, "", Some(&on)), pair("Main.Pump", "FALSE"));
        assert!(resolve("Main.Pump", CommandAction::Toggle, "", None).is_err(), "unknown value");
        assert_eq!(resolve("Main.Jog", CommandAction::Press, "", None), pair("Main.Jog", "TRUE"));
        assert_eq!(resolve("Main.Jog", CommandAction::Release, "", None), pair("Main.Jog", "FALSE"));
        assert_eq!(resolve("Main.Setpoint", CommandAction::Value, "21.5", None), pair("Main.Setpoint", "21.5"));
        // Only declared writes: another value, another action or another path is refused.
        assert!(resolve("Main.Setpoint", CommandAction::Value, "99", None).is_err());
        assert!(resolve("Main.Start", CommandAction::Reset, "", None).is_err());
        assert!(resolve("Main.Secret", CommandAction::Set, "", None).is_err());
        // Operator input: a number within the design's limits, for that variable only.
        assert_eq!(resolve("main.limit", CommandAction::Input, " 22.5 ", None), pair("Main.Limit", "22.5"));
        for refused in ["9.9", "30.1", "abc", ""] {
            assert!(resolve("Main.Limit", CommandAction::Input, refused, None).is_err(), "{refused}");
        }
        assert!(resolve("Main.Setpoint", CommandAction::Input, "21", None).is_err());
    }

    /// A source that records what it is asked to write.
    struct Writable(Arc<Mutex<Vec<(String, String)>>>);

    impl Source for Writable {
        fn name(&self) -> String {
            "writable".into()
        }

        fn read(&mut self) -> Result<Signals, String> {
            Ok(Signals::from([("Main.Pump".into(), Signal::Text("FALSE".into()))]))
        }

        fn write(&mut self, path: &str, value: &str) -> Result<(), String> {
            self.0.lock().unwrap().push((path.into(), value.into()));
            Ok(())
        }
    }

    /// A PLC with one alarm of its alarm configuration: TRUE to `_Ack` acknowledges it.
    /// (active, unacknowledged, writes, refuses writes)
    type PlcState = (bool, bool, Vec<String>, bool);
    struct AlarmPlc(Arc<Mutex<PlcState>>);

    impl Source for AlarmPlc {
        fn name(&self) -> String {
            "alarm plc".into()
        }

        fn read(&mut self) -> Result<Signals, String> {
            let (active, unacked, ..) = &*self.0.lock().unwrap();
            let text = |on: bool| Signal::Text(if on { "TRUE" } else { "FALSE" }.into());
            Ok(Signals::from([
                ("MainInstance.Alarm_TankHigh_Active".into(), text(*active)),
                ("MainInstance.Alarm_TankHigh_Unacked".into(), text(*unacked)),
            ]))
        }

        fn write(&mut self, path: &str, value: &str) -> Result<(), String> {
            let mut plc = self.0.lock().unwrap();
            if plc.3 {
                return Err("The symbol configuration allows no writing here.".into());
            }
            plc.2.push(format!("{path} := {value}"));
            if path == "MainInstance.Alarm_TankHigh_Ack" && value == "TRUE" {
                plc.1 = false;
            }
            Ok(())
        }
    }

    /// Studio 0.999.196: an alarm list showing the PLC's alarm configuration mirrors the
    /// PLC's state, and acknowledging writes the alarm's `_Ack` in the PLC.
    #[test]
    fn a_plc_alarm_is_mirrored_and_acknowledged_in_the_plc() {
        let mut design = Design::default();
        let mut list = Widget::new(Preset::builtin(Kind::AlarmList), 0, design.canvas);
        list.preset.plc_alarms = true;
        list.preset.rows = vec![
            DataRow { label: "Tank high".into(), binding: "MainInstance.Alarm_TankHigh_Active".into(), severity: Severity::High, plc: true, ..Default::default() },
        ];
        design.widgets.push(list);
        assert!(design.validate().is_ok());
        let paths = bound_paths(&design);
        assert!(paths.contains("MainInstance.Alarm_TankHigh_Unacked"), "{paths:?}");
        assert_eq!(plc_acknowledge_paths(&design).into_iter().collect::<Vec<_>>(), ["MainInstance.Alarm_TankHigh_Ack"]);
        let plc = Arc::new(Mutex::new((true, true, Vec::new(), false)));
        let token = "0123456789abcdef".to_owned();
        let start = |writes: bool| {
            let config = Config { tls: None, listen: "127.0.0.1:0".parse().unwrap(), token: Some(token.clone()), interval: Duration::from_millis(30), journal: None, writes, hmis: single_hmi(design.clone()) };
            Gateway::start(config, Box::new(AlarmPlc(plc.clone()))).unwrap()
        };
        // Read-only: listed as the PLC has it, acknowledging leaves the PLC alone, and the panel
        // hears why (Studio 0.999.203).
        let gateway = start(false);
        let link = GatewayLink::connect(&format!("ws://{}", gateway.local_addr()), Some(token.clone()), "panel", || {});
        wait_for(&link, |event| alarm_status(event, AlarmStatus::Active));
        link.acknowledge();
        wait_for(&link, |event| matches!(event, LinkEvent::CommandResult { id: 0, ok: false, message } if message.contains("only reads")));
        assert!(plc.lock().unwrap().2.is_empty());
        drop(link);
        gateway.stop();
        // Writes on, but the PLC refuses the write: the panel hears that too, and the alarm stays.
        plc.lock().unwrap().3 = true;
        let gateway = start(true);
        let link = GatewayLink::connect(&format!("ws://{}", gateway.local_addr()), Some(token.clone()), "panel", || {});
        wait_for(&link, |event| alarm_status(event, AlarmStatus::Active));
        link.acknowledge();
        wait_for(&link, |event| {
            matches!(event, LinkEvent::CommandResult { id: 0, ok: false, message }
                if message.contains("MainInstance.Alarm_TankHigh_Ack") && message.contains("allows no writing"))
        });
        drop(link);
        gateway.stop();
        plc.lock().unwrap().3 = false;
        // With writes: the gateway writes _Ack and the PLC's answer acknowledges it.
        let gateway = start(true);
        let link = GatewayLink::connect(&format!("ws://{}", gateway.local_addr()), Some(token.clone()), "panel", || {});
        wait_for(&link, |event| alarm_status(event, AlarmStatus::Active));
        link.acknowledge();
        wait_for(&link, |event| alarm_status(event, AlarmStatus::Acknowledged));
        assert_eq!(plc.lock().unwrap().2, ["MainInstance.Alarm_TankHigh_Ack := TRUE"]);
        // The condition goes: the alarm leaves the list.
        plc.lock().unwrap().0 = false;
        wait_for(&link, |event| matches!(event, LinkEvent::Alarms(entries, _) if entries.is_empty()));
        drop(link);
        gateway.stop();
    }

    /// A PLC that keeps an alarm history: events are added by the test, `restart` begins anew.
    struct HistoryPlc(Arc<Mutex<Vec<AlarmEvent>>>);

    impl Source for HistoryPlc {
        fn name(&self) -> String {
            "history plc".into()
        }

        fn read(&mut self) -> Result<Signals, String> {
            // Active after its last event was "raised": a change makes the gateway ask soon.
            let events = self.0.lock().unwrap();
            let active = events.iter().rev().find(|e| e.alarm.eq_ignore_ascii_case("TankHigh")).is_some_and(|e| e.event == "raised");
            let text = |on: bool| Signal::Text(if on { "TRUE" } else { "FALSE" }.into());
            Ok(Signals::from([
                ("MainInstance.Alarm_TankHigh_Active".into(), text(active)),
                ("MainInstance.Alarm_TankHigh_Unacked".into(), text(false)),
            ]))
        }

        fn alarm_history(&mut self, after: u64) -> Option<Result<AlarmHistory, String>> {
            let events = self.0.lock().unwrap();
            let last = events.last().map_or(0, |event| event.seq);
            // Two at a time, so the gateway reads a long history in parts.
            let newer: Vec<_> = events.iter().filter(|event| event.seq > after).cloned().collect();
            Some(Ok(AlarmHistory {
                configured: true,
                alarms: 2,
                last,
                more: newer.len() > 2,
                events: newer.into_iter().take(2).collect(),
                message: None,
            }))
        }
    }

    fn plc_event(seq: u64, alarm: &str, event: &str) -> AlarmEvent {
        AlarmEvent { seq, time_ms: 1_765_101_600_000 + seq * 1000, alarm: alarm.into(), event: event.into(), severity: 4, message: format!("{alarm} message") }
    }

    /// Studio 0.999.199: an HMI gets the PLC's alarm history of its own alarms when it asks,
    /// and each new event after that; another history is sent anew.
    #[test]
    fn an_hmi_gets_the_alarm_history_of_its_own_alarms() {
        let mut design = Design::default();
        let mut list = Widget::new(Preset::builtin(Kind::AlarmList), 0, design.canvas);
        list.preset.plc_alarms = true;
        list.preset.rows = vec![DataRow { label: "Tank high".into(), binding: "MainInstance.Alarm_TankHigh_Active".into(), plc: true, ..Default::default() }];
        design.widgets.push(list);
        let plc = Arc::new(Mutex::new(vec![
            plc_event(1, "TankHigh", "raised"),
            plc_event(2, "Other", "raised"),
            plc_event(3, "", "suppressed"),
            plc_event(4, "TANKHIGH", "cleared"),
        ]));
        let token = "0123456789abcdef".to_owned();
        let config = Config { tls: None, listen: "127.0.0.1:0".parse().unwrap(), token: Some(token.clone()), interval: Duration::from_millis(30), journal: None, writes: false, hmis: single_hmi(design) };
        let gateway = Gateway::start(config, Box::new(HistoryPlc(plc.clone()))).unwrap();
        let link = GatewayLink::connect(&format!("ws://{}", gateway.local_addr()), Some(token), "panel", || {});
        let events = wait_for(&link, |event| matches!(event, LinkEvent::Connected { .. }));
        let server = events.iter().find_map(|event| match event {
            LinkEvent::Connected { server, .. } => Some(server.clone()),
            _ => None,
        });
        assert!(crate::hmi_link::gateway_has_history(&server.unwrap()));
        link.history(0);
        let mut history = PlcHistory::default();
        let take = |link: &GatewayLink, history: &mut PlcHistory, done: &dyn Fn(&PlcHistory) -> bool| {
            wait_for(link, |event| {
                if let LinkEvent::History { available, full, events, message } = event {
                    history.apply(*available, *full, events.clone(), message.clone());
                }
                done(history)
            });
        };
        // First "reading", then all four read in parts: the other HMI's alarm is left out.
        take(&link, &mut history, &|h| h.available && h.events.len() == 3);
        let seqs: Vec<_> = history.events.iter().map(|e| e.seq).collect();
        assert_eq!(seqs, [1, 3, 4]);
        assert_eq!(history.events[0].binding, "MainInstance.Alarm_TankHigh_Active");
        assert_eq!(history.events[2].binding, "MainInstance.Alarm_TankHigh_Active", "names match in any case");
        assert_eq!(history.events[1].binding, "", "the note of left-out changes");
        assert_eq!(history.events[0].severity, Some(Severity::High));
        // A new event arrives by itself.
        plc.lock().unwrap().push(plc_event(5, "TankHigh", "raised"));
        take(&link, &mut history, &|h| h.after() == 5);
        assert_eq!(history.events.len(), 4);
        // Erased on the PLC (runtime v0.44.0): the erased event comes, and what was before goes.
        plc.lock().unwrap().extend([plc_event(6, "", "erased"), plc_event(7, "TankHigh", "acknowledged")]);
        take(&link, &mut history, &|h| h.after() == 7);
        let seqs: Vec<_> = history.events.iter().map(|e| e.seq).collect();
        assert_eq!(seqs, [6, 7]);
        // The PLC begins a new history: the HMI gets all of it again.
        *plc.lock().unwrap() = vec![plc_event(1, "TankHigh", "raised")];
        take(&link, &mut history, &|h| h.events.len() == 1);
        assert_eq!(history.events[0].event, "raised");
        drop(link);
        gateway.stop();
    }

    /// A PLC whose scan count the test moves; `None` = the source cannot tell.
    struct LifePlc(Arc<Mutex<(Option<u64>, Instant)>>);

    impl Source for LifePlc {
        fn name(&self) -> String {
            "life plc".into()
        }

        fn read(&mut self) -> Result<Signals, String> {
            Ok(Signals::new())
        }

        fn life(&self) -> SourceLife {
            let (scans, changed) = *self.0.lock().unwrap();
            match scans {
                Some(scans) => SourceLife { scans: Some(scans), changed: Some(changed), limit_ms: 2000, message: String::new() },
                None => SourceLife::without("no count here"),
            }
        }
    }

    /// Studio 0.999.248 (LifeEdge L1/L2): a client that asks gets one `life` message per
    /// period, numbered from 1, with the scan count and its age; the edge breathes while
    /// the count moves and goes still when the source has no count.
    #[test]
    fn a_client_that_asks_gets_numbered_signs_of_life_with_the_scan_count() {
        let plc = Arc::new(Mutex::new((Some(10), Instant::now())));
        let token = "0123456789abcdef".to_owned();
        let config = Config { tls: None, listen: "127.0.0.1:0".parse().unwrap(), token: Some(token.clone()), interval: Duration::from_millis(30), journal: None, writes: false, hmis: single_hmi(Design::default()) };
        let gateway = Gateway::start(config, Box::new(LifePlc(plc.clone()))).unwrap();
        let link = GatewayLink::connect(&format!("ws://{}", gateway.local_addr()), Some(token), "panel", || {});
        let events = wait_for(&link, |event| matches!(event, LinkEvent::Connected { .. }));
        let server = events.iter().find_map(|event| match event {
            LinkEvent::Connected { server, .. } => Some(server.clone()),
            _ => None,
        });
        assert!(crate::visu_life::gateway_has_life(&server.unwrap()));
        // Nothing comes before the client asks: an old client never sees the message.
        std::thread::sleep(Duration::from_millis(400));
        assert!(!link.poll().iter().any(|event| matches!(event, LinkEvent::Life { .. })));
        link.life();
        let mut watch = crate::visu_life::LifeWatch::default();
        let mut seqs = Vec::new();
        let mut take = |link: &GatewayLink, watch: &mut crate::visu_life::LifeWatch, until: &dyn Fn(&LinkEvent) -> bool| {
            wait_for(link, |event| {
                if let LinkEvent::Life { seq, scans, age_ms, limit_ms, message } = event {
                    seqs.push(*seq);
                    watch.receive(Instant::now(), *seq, *scans, *age_ms, *limit_ms, message);
                }
                until(event)
            });
        };
        take(&link, &mut watch, &|event| matches!(event, LinkEvent::Life { scans: Some(10), .. }));
        assert!(watch.state(Instant::now()).is_alive());
        *plc.lock().unwrap() = (Some(11), Instant::now());
        take(&link, &mut watch, &|event| matches!(event, LinkEvent::Life { scans: Some(11), .. }));
        assert_eq!(watch.state(Instant::now()), crate::visu_life::LifeState::Breathe { beats: 1 });
        *plc.lock().unwrap() = (None, Instant::now());
        take(&link, &mut watch, &|event| matches!(event, LinkEvent::Life { scans: None, .. }));
        assert_eq!(watch.state(Instant::now()), crate::visu_life::LifeState::Still { reason: "no count here".into() });
        assert_eq!(seqs[0], 1);
        assert!(seqs.windows(2).all(|pair| pair[1] == pair[0] + 1), "{seqs:?}");
        drop(link);
        gateway.stop();
    }

    #[test]
    fn a_command_button_writes_through_the_gateway_and_is_journalled() {
        use crate::visu_design::{Command, PanelAction};
        let mut design = Design::default();
        let mut button = Widget::new(Preset::builtin(Kind::Button), 0, design.canvas);
        button.preset.actions = vec![PanelAction {
            label: "Pump".into(),
            command: Some(Command {
                path: "Main.Pump".into(),
                kind: CommandKind::Toggle,
                ..Default::default()
            }),
            ..Default::default()
        }];
        design.widgets.push(button);
        assert!(bound_paths(&design).contains("Main.Pump"), "command paths are read");
        let token = "0123456789abcdef".to_owned();
        let journal = std::env::temp_dir().join(format!("procerion-command-journal-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&journal);
        let start = |writes: bool, token: Option<String>, journal: Option<PathBuf>, written| {
            Gateway::start(
                Config {
                    tls: None,
                    listen: "127.0.0.1:0".parse().unwrap(),
                    token,
                    interval: Duration::from_millis(30),
                    journal,
                    writes,
                    hmis: single_hmi(design.clone()),
                },
                Box::new(Writable(written)),
            )
        };
        let written = Arc::new(Mutex::new(Vec::new()));
        assert!(start(true, None, None, written.clone()).is_err(), "writes need a token");
        let gateway = start(true, Some(token.clone()), Some(journal.clone()), written.clone()).unwrap();
        let link = GatewayLink::connect(&format!("ws://{}", gateway.local_addr()), Some(token.clone()), "panel", || {});
        let events = wait_for(&link, |event| matches!(event, LinkEvent::Status { online: true, .. }));
        assert!(events.iter().any(|event| matches!(event, LinkEvent::Connected { writes: true, .. })), "{events:?}");
        link.command(7, "Main.Pump", CommandAction::Toggle, "");
        let events = wait_for(&link, |event| matches!(event, LinkEvent::CommandResult { .. }));
        assert!(
            matches!(events.last(), Some(LinkEvent::CommandResult { id: 7, ok: true, .. })),
            "{events:?}"
        );
        assert_eq!(*written.lock().unwrap(), [("Main.Pump".to_owned(), "TRUE".to_owned())]);
        link.command(8, "Main.Other", CommandAction::Set, "");
        let events = wait_for(&link, |event| matches!(event, LinkEvent::CommandResult { .. }));
        assert!(
            matches!(events.last(), Some(LinkEvent::CommandResult { id: 8, ok: false, .. })),
            "{events:?}"
        );
        gateway.stop();
        let lines = std::fs::read_to_string(&journal).unwrap();
        assert!(lines.contains("\"event\":\"command\"") && lines.contains("\"path\":\"Main.Pump\""), "{lines}");
        let _ = std::fs::remove_file(&journal);
        // A gateway without --allow-writes refuses the same command.
        let read_only = start(false, None, None, written.clone()).unwrap();
        let link = GatewayLink::connect(&format!("ws://{}", read_only.local_addr()), None, "panel", || {});
        let events = wait_for(&link, |event| matches!(event, LinkEvent::Status { online: true, .. }));
        assert!(events.iter().any(|event| matches!(event, LinkEvent::Connected { writes: false, .. })), "{events:?}");
        link.command(9, "Main.Pump", CommandAction::Toggle, "");
        let events = wait_for(&link, |event| matches!(event, LinkEvent::CommandResult { .. }));
        assert!(
            matches!(events.last(), Some(LinkEvent::CommandResult { ok: false, message, .. }) if message.contains("read-only")),
            "{events:?}"
        );
        read_only.stop();
        assert_eq!(written.lock().unwrap().len(), 1);
    }
    /// Operator login (Studio 0.999.273): with `login` in the design a write needs a logged-in
    /// user with the role, checked by the source; wrong logins pause the connection, the
    /// operator is logged out after the time without use, and the journal names the user.
    #[test]
    fn operators_log_in_with_the_runtimes_users_and_write_by_their_role() {
        use crate::visu_design::{Command, LoginPolicy, PanelAction, Role};
        struct Users(Arc<Mutex<Vec<(String, String)>>>);
        impl Source for Users {
            fn name(&self) -> String {
                "users".into()
            }
            fn read(&mut self) -> Result<Signals, String> {
                Ok(Signals::from([("Main.Pump".into(), Signal::Text("FALSE".into()))]))
            }
            fn write(&mut self, path: &str, value: &str) -> Result<(), String> {
                self.0.lock().unwrap().push((path.into(), value.into()));
                Ok(())
            }
            fn verify(&mut self, name: &str, password: &str) -> Result<Option<(String, Role)>, String> {
                Ok(match (name, password) {
                    ("ola", "passord-1") => Some(("ola".into(), Role::Operator)),
                    ("kari", "passord-2") => Some(("kari".into(), Role::Engineer)),
                    _ => None,
                })
            }
        }
        let mut design = Design::default();
        let mut button = Widget::new(Preset::builtin(Kind::ButtonRail), 0, design.canvas);
        let command = |path: &str, level| PanelAction {
            label: path.trim_start_matches("Main.").into(),
            command: Some(Command { path: path.into(), kind: CommandKind::Set, level, ..Default::default() }),
            ..Default::default()
        };
        button.preset.actions = vec![command("Main.Pump", None), command("Main.Reset", Some(Role::Engineer))];
        design.widgets.push(button);
        design.login = Some(LoginPolicy::default());
        let token = "0123456789abcdef".to_owned();
        let journal = std::env::temp_dir().join(format!("procerion-login-journal-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&journal);
        let written = Arc::new(Mutex::new(Vec::new()));
        let gateway = Gateway::start(
            Config {
                tls: None,
                listen: "127.0.0.1:0".parse().unwrap(),
                token: Some(token.clone()),
                interval: Duration::from_millis(30),
                journal: Some(journal.clone()),
                writes: true,
                hmis: single_hmi(design.clone()),
            },
            Box::new(Users(written.clone())),
        )
        .unwrap();
        let link = GatewayLink::connect(&format!("ws://{}", gateway.local_addr()), Some(token.clone()), "panel", || {});
        let events = wait_for(&link, |event| matches!(event, LinkEvent::Status { online: true, .. }));
        assert!(
            events.iter().any(|event| matches!(event, LinkEvent::Connected { server, .. } if crate::hmi_link::gateway_has_login(server))),
            "{events:?}"
        );
        let result = |link: &GatewayLink, id| {
            let events = wait_for(link, |event| matches!(event, LinkEvent::CommandResult { .. }));
            match events.last() {
                Some(LinkEvent::CommandResult { id: got, ok, message }) if *got == id => (*ok, message.clone()),
                other => panic!("{other:?}"),
            }
        };
        let session = |link: &GatewayLink| {
            let events = wait_for(link, |event| matches!(event, LinkEvent::Session { .. }));
            match events.last() {
                Some(LinkEvent::Session { user, role, message }) => (user.clone(), *role, message.clone()),
                other => panic!("{other:?}"),
            }
        };
        // Nobody logged in: refused before it reaches the PLC.
        link.command(1, "Main.Pump", CommandAction::Set, "");
        let (ok, message) = result(&link, 1);
        assert!(!ok && message.contains("Log in as operator"), "{message}");
        link.acknowledge();
        // A wrong password, then the operator.
        link.login("ola", "feil");
        assert_eq!(session(&link), (None, None, "Wrong name or password.".into()));
        link.login("ola", "passord-1");
        assert_eq!(session(&link), (Some("ola".into()), Some(Role::Operator), String::new()));
        link.command(2, "Main.Pump", CommandAction::Set, "");
        assert!(result(&link, 2).0);
        // The engineer's button refuses the operator.
        link.command(3, "Main.Reset", CommandAction::Set, "");
        let (ok, message) = result(&link, 3);
        assert!(!ok && message.contains("ola is logged in as operator") && message.contains("engineer"), "{message}");
        link.login("kari", "passord-2");
        assert_eq!(session(&link).1, Some(Role::Engineer));
        link.command(4, "Main.Reset", CommandAction::Set, "");
        assert!(result(&link, 4).0);
        link.logout();
        assert_eq!(session(&link).0, None);
        link.command(5, "Main.Pump", CommandAction::Set, "");
        assert!(!result(&link, 5).0);
        assert_eq!(
            *written.lock().unwrap(),
            [("Main.Pump".to_owned(), "TRUE".to_owned()), ("Main.Reset".to_owned(), "TRUE".to_owned())]
        );
        // Five wrong logins in a row pause the connection.
        for _ in 0..LOGIN_TRIES {
            link.login("ola", "feil");
            assert_eq!(session(&link).2, "Wrong name or password.");
        }
        link.login("ola", "passord-1");
        let (user, _, message) = session(&link);
        assert!(user.is_none() && message.contains("Too many wrong logins"), "{message}");
        gateway.stop();
        let lines = std::fs::read_to_string(&journal).unwrap();
        assert!(lines.contains("\"event\":\"login\"") && lines.contains("\"user\":\"ola\""), "{lines}");
        assert!(lines.contains("\"event\":\"login_failed\"") && lines.contains("\"event\":\"logout\""), "{lines}");
        assert!(lines.contains("\"by\":\"kari · panel"), "the write names the user: {lines}");
        assert!(!lines.contains("passord") && !lines.contains("feil"), "never a password: {lines}");
        let _ = std::fs::remove_file(&journal);
    }

    /// A page with a role (Studio 0.999.274) sends its values only to logins with that role, a
    /// write to it needs the role, and operators may log in with a PIN alone when the design
    /// allows it; the values change with the login.
    #[test]
    fn a_page_with_a_role_shows_its_values_only_to_that_role_and_a_pin_logs_in() {
        use crate::visu_design::{Input, LoginPolicy, Role};
        struct Pins;
        impl Source for Pins {
            fn name(&self) -> String {
                "pins".into()
            }
            fn read(&mut self) -> Result<Signals, String> {
                Ok(Signals::from([
                    ("Main.Level".into(), Signal::Text("12".into())),
                    ("Main.Limit".into(), Signal::Text("80".into())),
                    ("Main.Header".into(), Signal::Text("ok".into())),
                    ("Main.Shared".into(), Signal::Text("1".into())),
                ]))
            }
            fn write(&mut self, _path: &str, _value: &str) -> Result<(), String> {
                Ok(())
            }
            fn verify_pin(&mut self, pin: &str) -> Result<Option<(String, Role)>, String> {
                Ok(match pin {
                    "4711" => Some(("ola".into(), Role::Operator)),
                    "860512" => Some(("kari".into(), Role::Engineer)),
                    _ => None,
                })
            }
        }
        let mut design = Design::default();
        let numeric = |path: &str, panel: &str| {
            let mut widget = Widget::new(Preset::builtin(Kind::Numeric), 0, design.canvas);
            widget.preset.binding = path.into();
            widget.panel = panel.into();
            widget
        };
        design.widgets.push(numeric("Main.Level", "Overview"));
        let mut limit = numeric("Main.Limit", "Service");
        limit.preset.input = Some(Input::default());
        design.widgets.push(limit);
        design.widgets.push(numeric("Main.Header", ""));
        design.widgets.push(numeric("Main.Shared", "Service"));
        design.widgets.push(numeric("Main.Shared", "Overview"));
        let mut pages = BTreeMap::new();
        pages.insert("Service".to_owned(), Role::Engineer);
        design.login = Some(LoginPolicy { pin: true, pages, ..LoginPolicy::default() });
        let (paths, _) = restricted(&design);
        assert_eq!(paths.into_iter().collect::<Vec<_>>(), [("Main.Limit".to_owned(), Role::Engineer)]);

        let token = "0123456789abcdef".to_owned();
        let gateway = Gateway::start(
            Config {
                tls: None,
                listen: "127.0.0.1:0".parse().unwrap(),
                token: Some(token.clone()),
                interval: Duration::from_millis(30),
                journal: None,
                writes: true,
                hmis: single_hmi(design),
            },
            Box::new(Pins),
        )
        .unwrap();
        let link = GatewayLink::connect(&format!("ws://{}", gateway.local_addr()), Some(token), "panel", || {});
        // The values the client holds, kept up from every message it gets.
        let held = std::cell::RefCell::new(BTreeSet::<String>::new());
        let take = |events: &[LinkEvent]| {
            for event in events {
                if let LinkEvent::Values { full, values } = event {
                    let mut held = held.borrow_mut();
                    if *full {
                        held.clear();
                    }
                    for (path, value) in values {
                        if value.is_some() {
                            held.insert(path.clone());
                        } else {
                            held.remove(path);
                        }
                    }
                }
            }
        };
        let full = || -> Vec<String> { held.borrow().iter().cloned().collect() };
        // The session, and when asked the values the new role sees, which follow it.
        let session_with = |link: &GatewayLink, values: bool| {
            let mut events = wait_all(link, |event| matches!(event, LinkEvent::Session { .. }));
            if values {
                let after = events.iter().rposition(|event| matches!(event, LinkEvent::Session { .. })).unwrap_or(0);
                if !events[after..].iter().any(|event| matches!(event, LinkEvent::Values { full: true, .. })) {
                    events.extend(wait_all(link, |event| matches!(event, LinkEvent::Values { full: true, .. })));
                }
            }
            take(&events);
            match events.iter().rev().find(|event| matches!(event, LinkEvent::Session { .. })) {
                Some(LinkEvent::Session { user, role, message }) => (user.clone(), *role, message.clone()),
                other => panic!("{other:?}"),
            }
        };
        let session = |link: &GatewayLink| session_with(link, false);
        let events = wait_all(&link, |event| matches!(event, LinkEvent::Status { online: true, .. }));
        assert!(
            events.iter().any(|event| matches!(event, LinkEvent::Connected { server, .. } if crate::hmi_link::gateway_has_pin(server))),
            "{events:?}"
        );
        take(&events);
        if !held.borrow().contains("Main.Level") {
            take(&wait_all(&link, |event| matches!(event, LinkEvent::Values { .. })));
        }
        // Logged out, the service page's own value stays away.
        let shown: Vec<String> = held.borrow().iter().cloned().collect();
        assert!(shown.contains(&"Main.Level".to_owned()) && shown.contains(&"Main.Shared".to_owned()), "{shown:?}");
        assert!(!shown.contains(&"Main.Limit".to_owned()), "{shown:?}");
        link.command(1, "Main.Limit", CommandAction::Input, "90");
        let events = wait_all(&link, |event| matches!(event, LinkEvent::CommandResult { .. }));
        assert!(matches!(events.iter().rev().find(|event| matches!(event, LinkEvent::CommandResult { .. })), Some(LinkEvent::CommandResult { ok: false, message, .. }) if message.contains("engineer")), "{events:?}");
        // A wrong PIN, an operator who still does not see it, then the engineer who does.
        link.login_pin("0000");
        assert_eq!(session(&link).2, "Wrong PIN.");
        link.login_pin("4711");
        assert_eq!(session(&link).1, Some(Role::Operator));
        link.login_pin("860512");
        assert_eq!(session_with(&link, true).0.as_deref(), Some("kari"));
        assert!(full().contains(&"Main.Limit".to_owned()));
        link.active();
        link.logout();
        assert_eq!(session_with(&link, true).0, None);
        assert!(!full().contains(&"Main.Limit".to_owned()), "gone again after the logout");
        gateway.stop();
    }

    /// A gateway's shared state without a gateway around it, for one HMI per entry.
    fn test_shared(hmis: &[Hmi]) -> Shared {
        Shared {
            alarm_design: Design::default(),
            severities: BTreeMap::new(),
            hmis: hmis
                .iter()
                .map(|hmi| Served {
                    id: hmi.id.clone(),
                    name: hmi.name.clone(),
                    paths: BTreeSet::new(),
                    alarms: BTreeSet::new(),
                    commands: Vec::new(),
                    inputs: Vec::new(),
                    secrets: BTreeSet::new(),
                    design: Arc::new(Vec::new()),
                    page: Arc::new(String::new()),
                    plc_alarms: BTreeMap::new(),
                    login: hmi.design.login.clone(),
                    roles: restricted(&hmi.design).0,
                    alarm_roles: restricted(&hmi.design).1,
                })
                .collect(),
            paths: BTreeSet::new(),
            values: Signals::new(),
            online: true,
            status: String::new(),
            alarms: AlarmTracker::default(),
            clients: Vec::new(),
            journal: None,
            notes: Vec::new(),
            writes: true,
            pending: Vec::new(),
            wake: None,
            history: GatewayHistory::default(),
            next_client: 0,
            life: SourceLife::without("test"),
            logins: Vec::new(),
            wrong_logins: VecDeque::new(),
        }
    }

    /// An operator who does nothing for longer than the design allows is logged out, and told.
    #[test]
    fn an_idle_operator_is_logged_out_and_told_why() {
        use crate::visu_design::{LoginPolicy, Role};
        let design = Design { login: Some(LoginPolicy { logout_after_s: 120, ..LoginPolicy::default() }), ..Default::default() };
        let hmis = single_hmi(design);
        let (sender, receiver) = mpsc::sync_channel(4);
        let mut shared = test_shared(&hmis);
        let now = Instant::now();
        shared.clients.push(Client {
            id: 1,
            sender,
            hmi: 0,
            history: false,
            name: "panel".into(),
            session: Some(Session { user: "ola".into(), role: Role::Operator, used: now }),
            failures: 0,
            paused: None,
        });
        shared.expire_sessions(now + Duration::from_secs(119));
        assert!(shared.clients[0].session.is_some());
        // A touch on the panel (Studio 0.999.274) starts the time again.
        std::thread::sleep(Duration::from_millis(20));
        shared.active(1);
        shared.expire_sessions(now + Duration::from_secs(120));
        assert!(shared.clients[0].session.is_some(), "the touch keeps the login");
        shared.expire_sessions(now + Duration::from_secs(121));
        assert!(shared.clients[0].session.is_none());
        let message: ServerMessage = serde_json::from_str(&receiver.try_recv().unwrap()).unwrap();
        assert_eq!(
            message,
            ServerMessage::Session { user: None, role: None, message: "Logged out after 2 min without use.".into() }
        );
    }

    #[test]
    fn a_pin_is_written_but_never_published_or_journalled() {
        use crate::visu_design::Input;
        struct Pin(Arc<Mutex<Vec<(String, String)>>>);
        impl Source for Pin {
            fn name(&self) -> String {
                "pin".into()
            }
            fn read(&mut self) -> Result<Signals, String> {
                Ok(Signals::from([
                    ("Main.Pin".into(), Signal::Text("4711".into())),
                    ("Main.Temp".into(), Signal::Text("21".into())),
                ]))
            }
            fn write(&mut self, path: &str, value: &str) -> Result<(), String> {
                self.0.lock().unwrap().push((path.into(), value.into()));
                Ok(())
            }
        }
        let mut design = Design::default();
        for (binding, password) in [("Main.Pin", true), ("Main.Temp", false)] {
            let mut numeric = Widget::new(Preset::builtin(Kind::Numeric), 0, design.canvas);
            numeric.preset.binding = binding.into();
            numeric.preset.input = password.then(|| Input {
                allowed: "0123456789".into(),
                password: true,
                ..Default::default()
            });
            design.widgets.push(numeric);
        }
        let token = "0123456789abcdef".to_owned();
        let journal = std::env::temp_dir().join(format!("procerion-pin-journal-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&journal);
        let written = Arc::new(Mutex::new(Vec::new()));
        let gateway = Gateway::start(
            Config {
                tls: None,
                listen: "127.0.0.1:0".parse().unwrap(),
                token: Some(token.clone()),
                interval: Duration::from_millis(30),
                journal: Some(journal.clone()),
                writes: true,
                hmis: single_hmi(design),
            },
            Box::new(Pin(written.clone())),
        )
        .unwrap();
        let link = GatewayLink::connect(&format!("ws://{}", gateway.local_addr()), Some(token), "panel", || {});
        // Values arrive after the first read, when the gateway is online.
        let events = wait_for(&link, |event| matches!(event, LinkEvent::Values { values, .. } if !values.is_empty()));
        let published: Vec<String> = events
            .iter()
            .filter_map(|event| match event {
                LinkEvent::Values { values, .. } => Some(values.iter().map(|(path, _)| path.clone()).collect::<Vec<_>>()),
                _ => None,
            })
            .flatten()
            .collect();
        assert!(published.contains(&"Main.Temp".to_owned()), "{published:?}");
        assert!(!published.contains(&"Main.Pin".to_owned()), "a PIN is never published: {published:?}");
        link.command(1, "Main.Pin", CommandAction::Input, "1234");
        let events = wait_for(&link, |event| matches!(event, LinkEvent::CommandResult { .. }));
        match events.last() {
            Some(LinkEvent::CommandResult { ok: true, message, .. }) => {
                assert!(!message.contains("1234"), "{message}");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(*written.lock().unwrap(), [("Main.Pin".to_owned(), "1234".to_owned())]);
        gateway.stop();
        let lines = std::fs::read_to_string(&journal).unwrap();
        assert!(lines.contains("\"path\":\"Main.Pin\"") && !lines.contains("1234"), "{lines}");
        let _ = std::fs::remove_file(&journal);
    }

    /// One HTTP request to the gateway: (status line, headers, body).
    fn http(address: SocketAddr, request: &str) -> (String, String, String) {
        use std::io::Read;
        let mut stream = TcpStream::connect(address).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        let (head, body) = response.split_once("\r\n\r\n").unwrap();
        let (status, headers) = head.split_once("\r\n").unwrap_or((head, ""));
        (status.to_owned(), headers.to_owned(), body.to_owned())
    }

    #[test]
    fn requests_are_told_apart_by_their_head() {
        assert_eq!(
            parse_request("GET /sone-2?x=1 HTTP/1.1\r\nHost: plc:8790"),
            Request::Get { path: "/sone-2".into(), head: false, host: "plc:8790".into() }
        );
        assert_eq!(
            parse_request("GET /sone-2 HTTP/1.1\r\nHost: plc\r\nConnection: Upgrade\r\nUpgrade: WebSocket"),
            Request::WebSocket
        );
        assert!(matches!(parse_request("HEAD / HTTP/1.1"), Request::Get { head: true, .. }));
        assert_eq!(parse_request("POST / HTTP/1.1"), Request::Other);
        assert_eq!(parse_request("GET http://elsewhere/ HTTP/1.1"), Request::Other);
    }

    #[test]
    fn the_gateway_serves_each_hmi_as_a_web_page_beside_its_websocket() {
        let hmi = |id: &str, name: &str| {
            let mut design = Design::default();
            let mut numeric = Widget::new(Preset::builtin(Kind::Numeric), 0, design.canvas);
            numeric.preset.binding = format!("{name}.Temp");
            design.widgets.push(numeric);
            Hmi { id: id.into(), name: name.into(), design }
        };
        let values = Arc::new(Mutex::new(Ok(Signals::from([("Sone2.Temp".into(), Signal::Text("23".into()))]))));
        let token = "panel-token-0123456789";
        let gateway = Gateway::start(
            Config {
                tls: None,
                listen: "127.0.0.1:0".parse().unwrap(),
                token: Some(token.into()),
                interval: Duration::from_millis(30),
                journal: None,
                writes: false,
                hmis: vec![hmi("resepsjon", "Resepsjon <A&B>"), hmi("sone-2", "Sone2")],
            },
            Box::new(Scripted(values)),
        )
        .unwrap();
        let address = gateway.local_addr();
        let host = format!("Host: {address}\r\n");
        // / lists the HMIs, escaped.
        let (status, _, body) = http(address, &format!("GET / HTTP/1.1\r\n{host}\r\n"));
        assert_eq!(status, "HTTP/1.1 200 OK");
        assert!(body.contains("<a href=\"/sone-2\">Sone2</a>"));
        assert!(body.contains("Resepsjon &lt;A&amp;B&gt;"));
        // /<id> is the page: it knows its HMI, that it needs the token, but not the token.
        let (status, headers, body) = http(address, &format!("GET /sone-2 HTTP/1.1\r\n{host}\r\n"));
        assert_eq!(status, "HTTP/1.1 200 OK");
        assert!(body.contains(r#"id="served">{"hmi":"sone-2","name":"Sone2","token":true}</script>"#), "{}", &body[..400.min(body.len())]);
        assert!(body.contains("Sone2.Temp") && !body.contains(token));
        assert!(headers.contains("Content-Type: text/html; charset=utf-8"));
        assert!(headers.contains(&format!("connect-src 'self' ws://{address} wss://{address}")));
        assert!(headers.contains("X-Frame-Options: DENY") && headers.contains("Cache-Control: no-store"));
        // HEAD has no body; unknown HMIs and other methods are refused.
        let (status, headers, body) = http(address, &format!("HEAD /sone-2 HTTP/1.1\r\n{host}\r\n"));
        assert_eq!(status, "HTTP/1.1 200 OK");
        assert!(body.is_empty() && !headers.contains("Content-Length: 0"));
        assert_eq!(http(address, &format!("GET /sone-9 HTTP/1.1\r\n{host}\r\n")).0, "HTTP/1.1 404 Not Found");
        assert_eq!(http(address, "POST /sone-2 HTTP/1.1\r\n\r\n").0, "HTTP/1.1 405 Method Not Allowed");
        // The WebSocket on the same port still needs the token and serves values.
        let url = format!("ws://{address}/sone-2");
        let refused = GatewayLink::connect(&url, None, "test", || {});
        assert!(wait_for(&refused, |event| matches!(event, LinkEvent::Disconnected(_)))
            .iter()
            .any(|event| matches!(event, LinkEvent::Disconnected(error) if error.contains("token"))));
        let panel = GatewayLink::connect(&url, Some(token.into()), "browser", || {});
        let events = wait_for(&panel, |event| matches!(event, LinkEvent::Values { .. }));
        assert!(events.iter().any(|event| matches!(event, LinkEvent::Values { values, .. }
            if values.iter().any(|(path, _)| path == "Sone2.Temp"))));
        gateway.stop();
    }

    #[test]
    fn a_gateway_with_one_hmi_opens_it_from_the_root() {
        let gateway = Gateway::start(
            Config {
                tls: None,
                listen: "127.0.0.1:0".parse().unwrap(),
                token: None,
                interval: Duration::from_secs(1),
                journal: None,
                writes: false,
                hmis: single_hmi(Design::default()),
            },
            Box::new(Scripted(Arc::new(Mutex::new(Ok(Signals::new()))))),
        )
        .unwrap();
        let address = gateway.local_addr();
        let (status, headers, _) = http(address, "GET / HTTP/1.1\r\n\r\n");
        assert_eq!(status, "HTTP/1.1 302 Found");
        assert!(headers.contains(&format!("Location: /{LEGACY_ID}")));
        let (_, _, body) = http(address, &format!("GET /{LEGACY_ID} HTTP/1.1\r\n\r\n"));
        assert!(body.contains(r#""token":false"#));
        gateway.stop();
    }

    /// With a certificate the gateway serves HTTPS and WSS (as on the PLC from runtime
    /// v0.72.0); a panel checks it against the CA, and plain HTTP gets nothing.
    #[test]
    fn with_a_certificate_the_gateway_serves_https_and_wss() {
        use std::io::{Read, Write};
        let dir = crate::hmi_tls::tests::scratch("gateway");
        let (ca, certificate, key) = crate::hmi_tls::tests::certificate_set(&dir);
        let mut design = Design::default();
        let mut gauge = Widget::new(Preset::builtin(Kind::Gauge), 0, design.canvas);
        gauge.preset.binding = "Tank.Level".into();
        design.widgets.push(gauge);
        let values = Ok(Signals::from([("Tank.Level".into(), Signal::Text("42".into()))]));
        let token = "0123456789abcdef".to_owned();
        let gateway = Gateway::start(
            Config {
                tls: Some(Arc::new(crate::hmi_tls::ServerTls::load(&certificate, &key).unwrap())),
                listen: "127.0.0.1:0".parse().unwrap(),
                token: Some(token.clone()),
                interval: Duration::from_millis(30),
                journal: None,
                writes: false,
                hmis: single_hmi(design),
            },
            Box::new(Scripted(Arc::new(Mutex::new(values)))),
        )
        .unwrap();
        let port = gateway.local_addr().port();
        let link = GatewayLink::connect_with(&format!("wss://127.0.0.1:{port}"), Some(token.clone()), "panel", false, Some(ca.clone()), || {});
        let events = wait_for(&link, |event| matches!(event, LinkEvent::Values { .. }));
        assert!(events.iter().any(|event| matches!(event, LinkEvent::Values { values, .. }
            if values.iter().any(|(path, _)| path == "Tank.Level"))));
        // Against the public roots the gateway's own CA is not trusted.
        let stranger = GatewayLink::connect(&format!("wss://127.0.0.1:{port}"), Some(token), "panel", || {});
        assert!(wait_for(&stranger, |event| matches!(event, LinkEvent::Disconnected(_)))
            .iter()
            .any(|event| matches!(event, LinkEvent::Disconnected(error) if error.contains("handshake") || error.contains("certificate"))));
        // The page over HTTPS.
        let tcp = TcpStream::connect(("127.0.0.1", port)).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut page = crate::hmi_tls::ClientStream::secure(tcp, "localhost", Some(&ca)).unwrap();
        write!(page, "GET /{LEGACY_ID} HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n").unwrap();
        let mut answer = String::new();
        let _ = page.read_to_string(&mut answer);
        assert!(answer.starts_with("HTTP/1.1 200 OK"), "{answer}");
        assert!(answer.contains(&format!("wss://localhost:{port}")));
        // Plain HTTP on the same port gets no page.
        let mut plain = TcpStream::connect(("127.0.0.1", port)).unwrap();
        plain.set_read_timeout(Some(Duration::from_secs(6))).unwrap();
        let _ = write!(plain, "GET / HTTP/1.1\r\n\r\n");
        let mut answer = String::new();
        let _ = plain.read_to_string(&mut answer);
        assert!(!answer.contains("200 OK"));
        drop(link);
        gateway.stop();
        let _ = std::fs::remove_dir_all(dir);
    }
}
