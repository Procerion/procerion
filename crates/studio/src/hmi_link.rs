//! Procerion HMI protocol v1: JSON text messages over WebSocket between an HMI gateway and
//! native, web or Android visualizations. See docs/HMI-KOMMUNIKASJON.md.

use crate::visu_alarms::{AlarmEntry, AlarmKey, AlarmStatus, HistoryEvent};
use crate::visu_design::{Design, Role, Severity};
use crate::visu_signals::{parse_value, valid_path, Signal};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc;
use std::time::Duration;
use tungstenite::{protocol::WebSocketConfig, Message};

pub const PROTOCOL: u32 = 1;
pub const DEFAULT_PORT: u16 = 8790;
pub const MAX_MESSAGE_BYTES: usize = 256 * 1024;
pub const MIN_TOKEN_CHARS: usize = 16;
/// Design parts stay below the message limit even when every character is escaped twice.
pub const DESIGN_PART_BYTES: usize = 64 * 1024;
pub const MAX_DESIGN_BYTES: usize = 16 * 1024 * 1024;
/// The first gateway that serves the PLC's alarm history (`history`); an older one closes the
/// connection on a message it does not know, so a client asks only a gateway at least this new.
pub const HISTORY_SINCE: [u32; 3] = [0, 999, 199];

/// The first gateway that logs operators in (`login`, Studio 0.999.273).
pub const LOGIN_SINCE: [u32; 3] = [0, 999, 273];

/// The first gateway that takes a PIN (`pin`) and keeps a login alive on activity (`active`),
/// Studio 0.999.274.
pub const PIN_SINCE: [u32; 3] = [0, 999, 274];

/// Whether the gateway that sent `welcome` with this `server` takes `pin` and `active`.
pub fn gateway_has_pin(server: &str) -> bool {
    gateway_at_least(server, PIN_SINCE)
}

/// Whether the gateway that sent `welcome` with this `server` serves the alarm history.
pub fn gateway_has_history(server: &str) -> bool {
    gateway_at_least(server, HISTORY_SINCE)
}

/// Whether the gateway that sent `welcome` with this `server` logs operators in.
pub fn gateway_has_login(server: &str) -> bool {
    gateway_at_least(server, LOGIN_SINCE)
}

fn gateway_at_least(server: &str, since: [u32; 3]) -> bool {
    let Some(version) = server.split_whitespace().last() else { return false };
    let parts: Vec<u32> = version.split('.').map_while(|part| part.parse().ok()).collect();
    parts.len() == 3 && parts[..] >= since[..]
}

/// An operator's password on its way to the gateway: never shown by `Debug`.
#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Password(pub String);

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Password(****)")
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ClientMessage {
    Hello {
        protocol: u32,
        client: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<String>,
        /// The HMI id to serve, from the path of the gateway address (`ws://plc:8790/sone-2`).
        /// May be left out when the gateway serves a single HMI.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hmi: Option<String>,
        /// Asks the gateway to send the HMI's design after `welcome` (gateway 0.975.0 or later).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        design: bool,
    },
    /// Acknowledges every unacknowledged alarm of the client's HMI.
    Acknowledge {},
    /// Runs a button's write (gateway 0.999.41 or later). The gateway writes only what the
    /// HMI's design declares for `path`; `value` is the design's value of a `value` action.
    Command {
        id: u32,
        path: String,
        action: CommandAction,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        value: String,
    },
    /// Asks for the PLC's alarm history of the HMI's alarms after `after` (a `seq`; 0: the
    /// newest the gateway holds), and for each new event from then on (gateway 0.999.199 or
    /// later, see [`gateway_has_history`]).
    History {
        #[serde(default)]
        after: u64,
    },
    /// Asks for the program's signs of life: `life` every [`crate::visu_life::LIFE_PERIOD`]
    /// from now on (gateway 0.999.248 or later, see [`crate::visu_life::gateway_has_life`]).
    Life {},
    /// Logs an operator in with a user of the runtime (gateway 0.999.273 or later, see
    /// [`gateway_has_login`]); the answer is `session`.
    Login {
        name: String,
        password: Password,
    },
    /// Logs the operator out; the answer is `session` without a user.
    Logout {},
    /// Logs an operator in with a PIN alone, when the design allows it (gateway 0.999.274 or
    /// later, see [`gateway_has_pin`]); the answer is `session`.
    Pin { pin: Password },
    /// The operator touched the panel: keeps the login alive (gateway 0.999.274 or later).
    /// No answer.
    Active {},
}

/// What the operator did with a command button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandAction {
    Set,
    Reset,
    Toggle,
    /// A momentary button was pressed (TRUE) …
    Press,
    /// … and released (FALSE).
    Release,
    Value,
    /// A value the operator typed for a widget with operator input.
    Input,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct AlarmState {
    pub binding: String,
    pub label: String,
    pub severity: Severity,
    pub since: String,
    pub status: AlarmStatus,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ServerMessage {
    Welcome {
        protocol: u32,
        server: String,
        source: String,
        /// Whether the gateway runs command buttons (started with --allow-writes).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        writes: bool,
    },
    /// The outcome of a `command`.
    CommandResult {
        id: u32,
        ok: bool,
        message: String,
    },
    /// Current values; `null` marks a signal that is no longer available.
    Values {
        full: bool,
        values: BTreeMap<String, serde_json::Value>,
    },
    /// The complete alarm list owned by the gateway.
    Alarms {
        alarms: Vec<AlarmState>,
    },
    /// Whether the gateway currently reaches its PLC source.
    Status {
        online: bool,
        message: String,
    },
    /// One part of the HMI's design as JSON text, sent after `welcome` to a client that asked
    /// for it. The parts arrive in order; joined they are the design.
    Design {
        index: u32,
        count: u32,
        text: String,
    },
    /// The PLC's alarm history of the HMI's alarms, oldest first, to a client that asked for it:
    /// `full` replaces what the client holds, else the events follow what it has.
    History {
        available: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        full: bool,
        events: Vec<HistoryEvent>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    Error {
        message: String,
    },
    /// Who is logged in on this connection, after a `login` or `logout` and when the gateway
    /// logs the operator out by itself (gateway 0.999.273): no `user` when nobody is.
    /// `message` says why a login failed or the operator was logged out.
    Session {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        user: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        role: Option<Role>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        message: String,
    },
    /// The program's sign of life, to a client that asked for it (LifeEdge): `seq` counts the
    /// messages to this client from 1, `scans` is the program's scan count and `age_ms` how
    /// long ago it last changed, `limit_ms` the deadline; without `scans` the gateway says
    /// in `message` why it has none.
    Life {
        seq: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scans: Option<u64>,
        age_ms: u64,
        limit_ms: u64,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        message: String,
    },
}

pub fn config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_message_size(Some(MAX_MESSAGE_BYTES))
        .max_frame_size(Some(MAX_MESSAGE_BYTES))
}

pub fn encode<T: Serialize>(message: &T) -> String {
    serde_json::to_string(message).unwrap_or_default()
}

pub fn timed_out(error: &tungstenite::Error) -> bool {
    matches!(error, tungstenite::Error::Io(error)
        if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut))
}

/// The `design` messages that carry `design` to a client.
pub fn design_messages(design: &Design) -> Result<Vec<String>, String> {
    split_design(design, DESIGN_PART_BYTES)
}

fn split_design(design: &Design, part_bytes: usize) -> Result<Vec<String>, String> {
    let text = serde_json::to_string(design).map_err(|error| error.to_string())?;
    if text.len() > MAX_DESIGN_BYTES {
        return Err(format!(
            "The design is larger than {} MiB.",
            MAX_DESIGN_BYTES >> 20
        ));
    }
    let mut parts = Vec::new();
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let mut end = rest.len().min(part_bytes);
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        parts.push(&rest[..end]);
        rest = &rest[end..];
    }
    let count = parts.len() as u32;
    Ok(parts
        .into_iter()
        .enumerate()
        .map(|(index, text)| {
            encode(&ServerMessage::Design {
                index: index as u32,
                count,
                text: text.to_owned(),
            })
        })
        .collect())
}

/// Joins the parts of a design as they arrive.
#[derive(Default)]
struct DesignParts {
    count: u32,
    text: String,
    received: u32,
}

impl DesignParts {
    fn add(&mut self, index: u32, count: u32, text: String) -> Result<Option<Design>, String> {
        let most = (MAX_DESIGN_BYTES / DESIGN_PART_BYTES + 1) as u32;
        if index == 0 {
            *self = Self {
                count,
                ..Self::default()
            };
        }
        if count == 0
            || count > most
            || count != self.count
            || index != self.received
            || self.text.len() + text.len() > MAX_DESIGN_BYTES
        {
            return Err("The gateway sent the design out of order.".into());
        }
        self.text.push_str(&text);
        self.received += 1;
        if self.received < self.count {
            return Ok(None);
        }
        let design: Design = serde_json::from_str(&std::mem::take(&mut self.text))
            .map_err(|error| format!("The gateway sent an invalid design: {error}"))?;
        design
            .validate()
            .map_err(|error| format!("The gateway sent an invalid design: {error}"))?;
        Ok(Some(design))
    }
}

#[derive(Debug, PartialEq)]
pub enum LinkEvent {
    Connected {
        server: String,
        source: String,
        /// Whether command buttons write through this gateway.
        writes: bool,
    },
    CommandResult {
        id: u32,
        ok: bool,
        message: String,
    },
    /// Changed values; `None` removes a signal.
    Values {
        full: bool,
        values: Vec<(String, Option<Signal>)>,
    },
    Alarms(BTreeMap<AlarmKey, AlarmEntry>, BTreeMap<AlarmKey, Severity>),
    Status {
        online: bool,
        message: String,
    },
    /// The complete design of the HMI, for a client that asked for it.
    Design(Box<Design>),
    /// The PLC's alarm history, for a client that asked for it.
    History {
        available: bool,
        full: bool,
        events: Vec<HistoryEvent>,
        message: Option<String>,
    },
    /// Who is logged in on the connection ([`GatewayLink::login`]).
    Session {
        user: Option<String>,
        role: Option<Role>,
        message: String,
    },
    /// A sign of life, for a client that asked for it ([`GatewayLink::life`]).
    Life {
        seq: u64,
        scans: Option<u64>,
        age_ms: u64,
        limit_ms: u64,
        message: String,
    },
    Disconnected(String),
}

enum Request {
    Acknowledge,
    Command(ClientMessage),
}

/// A connection from a visualization to an HMI gateway, served by a worker thread.
pub struct GatewayLink {
    pub url: String,
    events: mpsc::Receiver<LinkEvent>,
    commands: mpsc::Sender<Request>,
}

impl GatewayLink {
    /// Connects to `ws://host:port` or `wss://host:port` (checked against the public roots);
    /// `notify` runs on the worker after each event.
    pub fn connect(
        url: &str,
        token: Option<String>,
        client: &str,
        notify: impl Fn() + Send + 'static,
    ) -> Self {
        Self::open(url, token, client, false, None, notify)
    }

    /// Like `connect`; a `wss://` gateway is checked against the CA in `ca_pem` (the runtime's
    /// `ca.pem` for a gateway on the PLC), else against the public roots. `design` asks for
    /// the HMI's design as in [`Self::connect_for_design`].
    pub fn connect_with(
        url: &str,
        token: Option<String>,
        client: &str,
        design: bool,
        ca_pem: Option<String>,
        notify: impl Fn() + Send + 'static,
    ) -> Self {
        Self::open(url, token, client, design, ca_pem, notify)
    }

    /// Like `connect`, and asks the gateway for the HMI's design ([`LinkEvent::Design`]).
    pub fn connect_for_design(
        url: &str,
        token: Option<String>,
        client: &str,
        notify: impl Fn() + Send + 'static,
    ) -> Self {
        Self::open(url, token, client, true, None, notify)
    }

    fn open(
        url: &str,
        token: Option<String>,
        client: &str,
        design: bool,
        ca_pem: Option<String>,
        notify: impl Fn() + Send + 'static,
    ) -> Self {
        let (events, receiver) = mpsc::channel();
        let (commands, command_receiver) = mpsc::channel();
        let target = url.trim().to_owned();
        let client = client.to_owned();
        std::thread::Builder::new()
            .name("hmi-link".into())
            .spawn(move || {
                let error = run(
                    &target,
                    Hello { token, client: &client, design, ca_pem: ca_pem.as_deref() },
                    &events,
                    &command_receiver,
                    &notify,
                )
                .err()
                .unwrap_or_else(|| "Disconnected.".into());
                let _ = events.send(LinkEvent::Disconnected(error));
                notify();
            })
            .ok();
        Self {
            url: url.trim().to_owned(),
            events: receiver,
            commands,
        }
    }

    pub fn acknowledge(&self) {
        let _ = self.commands.send(Request::Acknowledge);
    }

    /// Sends a button's write; the outcome arrives as [`LinkEvent::CommandResult`] with `id`.
    pub fn command(&self, id: u32, path: &str, action: CommandAction, value: &str) {
        let _ = self.commands.send(Request::Command(ClientMessage::Command {
            id,
            path: path.to_owned(),
            action,
            value: value.to_owned(),
        }));
    }

    /// Asks for the PLC's alarm history after `after`; it arrives as [`LinkEvent::History`],
    /// and so does every new event. Only for a gateway that has it ([`gateway_has_history`]).
    pub fn history(&self, after: u64) {
        let _ = self.commands.send(Request::Command(ClientMessage::History { after }));
    }

    /// Asks for the program's signs of life; they arrive as [`LinkEvent::Life`]. Only for a
    /// gateway that sends them ([`crate::visu_life::gateway_has_life`]).
    pub fn life(&self) {
        let _ = self.commands.send(Request::Command(ClientMessage::Life {}));
    }

    /// Logs an operator in; the outcome arrives as [`LinkEvent::Session`]. Only for a gateway
    /// that logs operators in ([`gateway_has_login`]).
    pub fn login(&self, name: &str, password: &str) {
        let _ = self.commands.send(Request::Command(ClientMessage::Login {
            name: name.trim().to_owned(),
            password: Password(password.to_owned()),
        }));
    }

    pub fn logout(&self) {
        let _ = self.commands.send(Request::Command(ClientMessage::Logout {}));
    }

    /// Logs an operator in with a PIN ([`gateway_has_pin`]).
    pub fn login_pin(&self, pin: &str) {
        let _ = self.commands.send(Request::Command(ClientMessage::Pin { pin: Password(pin.to_owned()) }));
    }

    /// Tells the gateway the operator is at the panel ([`gateway_has_pin`]).
    pub fn active(&self) {
        let _ = self.commands.send(Request::Command(ClientMessage::Active {}));
    }

    pub fn poll(&self) -> Vec<LinkEvent> {
        self.events.try_iter().collect()
    }
}

/// The address after `ws://` or `wss://`, and whether it is `wss://`.
fn scheme(url: &str) -> Option<(bool, &str)> {
    let url = url.trim();
    url.strip_prefix("wss://").map(|rest| (true, rest)).or_else(|| url.strip_prefix("ws://").map(|rest| (false, rest)))
}

/// The host of `host:port` for the TLS name check: without the port and the brackets.
fn host_name(address: &str) -> &str {
    let host = address.rsplit_once(':').map_or(address, |(host, _)| host);
    host.trim_start_matches('[').trim_end_matches(']')
}

fn address(url: &str) -> Result<String, String> {
    let (_, rest) = scheme(url).ok_or(procerion_i18n::tr("Use a ws://host:port or wss://host:port gateway address."))?;
    let host = rest.split('/').next().unwrap_or_default();
    if host.is_empty() || host.contains('@') {
        return Err(procerion_i18n::tr("Invalid gateway address.").into());
    }
    Ok(
        if host
            .rsplit_once(':')
            .is_some_and(|(_, port)| port.parse::<u16>().is_ok())
        {
            host.to_owned()
        } else {
            format!("{host}:{DEFAULT_PORT}")
        },
    )
}

/// The HMI id in the path of a gateway address: `sone-2` in `ws://plc:8790/sone-2`.
pub fn hmi_of(url: &str) -> Result<Option<String>, String> {
    let rest = scheme(url).map_or(url.trim(), |(_, rest)| rest);
    let path = rest.split_once('/').map_or("", |(_, path)| path);
    let id = path
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .trim_matches('/');
    if id.is_empty() {
        return Ok(None);
    }
    if !crate::visu_project::valid_id(id) {
        return Err(format!(
            "«{id}» is not an HMI id (lowercase letters, digits and -)."
        ));
    }
    Ok(Some(id.to_owned()))
}

/// What a link opens with: the hello's fields and the CA for `wss://`.
struct Hello<'a> {
    token: Option<String>,
    client: &'a str,
    design: bool,
    ca_pem: Option<&'a str>,
}

fn run(
    url: &str,
    hello: Hello,
    events: &mpsc::Sender<LinkEvent>,
    commands: &mpsc::Receiver<Request>,
    notify: &dyn Fn(),
) -> Result<(), String> {
    let Hello { token, client, design, ca_pem } = hello;
    let host = address(url)?;
    let hmi = hmi_of(url)?;
    let mut parts = DesignParts::default();
    let target = host
        .to_socket_addrs()
        .map_err(|error| procerion_i18n::format("Could not find the gateway: {}", &[&error.to_string()]))?
        .next()
        .ok_or(procerion_i18n::tr("Could not find the gateway."))?;
    let stream = TcpStream::connect_timeout(&target, Duration::from_secs(5))
        .map_err(|error| procerion_i18n::format("Could not reach the gateway: {}", &[&error.to_string()]))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .and_then(|()| stream.set_write_timeout(Some(Duration::from_secs(5))))
        .map_err(|error| error.to_string())?;
    let secure = scheme(url).is_some_and(|(secure, _)| secure);
    let stream = match secure {
        true => crate::hmi_tls::ClientStream::secure(stream, host_name(&host), ca_pem)?,
        false => crate::hmi_tls::ClientStream::Plain(stream),
    };
    // The request is the same over TLS; the stream is already encrypted.
    let request = format!("ws://{host}/{}", hmi.as_deref().unwrap_or_default());
    let (mut socket, _) = tungstenite::client::client_with_config(request, stream, Some(config()))
        .map_err(|error| procerion_i18n::format("The gateway did not accept the connection: {}", &[&error.to_string()]))?;
    socket
        .send(Message::text(encode(&ClientMessage::Hello {
            protocol: PROTOCOL,
            client: client.into(),
            token,
            hmi,
            design,
        })))
        .map_err(|error| error.to_string())?;
    socket
        .get_ref()
        .tcp()
        .set_read_timeout(Some(Duration::from_millis(100)))
        .map_err(|error| error.to_string())?;
    loop {
        for command in commands.try_iter() {
            match command {
                Request::Acknowledge => socket
                    .send(Message::text(encode(&ClientMessage::Acknowledge {})))
                    .map_err(|error| error.to_string())?,
                Request::Command(message) => socket
                    .send(Message::text(encode(&message)))
                    .map_err(|error| error.to_string())?,
            }
        }
        if matches!(commands.try_recv(), Err(mpsc::TryRecvError::Disconnected)) {
            let _ = socket.close(None);
            return Ok(());
        }
        let text = match socket.read() {
            Ok(Message::Text(text)) => text,
            Ok(Message::Close(_)) => return Err(procerion_i18n::tr("The gateway closed the connection.").into()),
            Ok(_) => continue,
            Err(error) if timed_out(&error) => continue,
            Err(error) => return Err(procerion_i18n::format("The connection to the gateway was lost: {}", &[&error.to_string()])),
        };
        let message: ServerMessage = serde_json::from_str(text.as_str())
            .map_err(|_| "The gateway sent an invalid message.")?;
        let event = match message {
            ServerMessage::Welcome {
                protocol,
                server,
                source,
                writes,
            } => {
                if protocol != PROTOCOL {
                    return Err(format!("Unsupported gateway protocol {protocol}."));
                }
                LinkEvent::Connected { server, source, writes }
            }
            ServerMessage::CommandResult { id, ok, message } => {
                LinkEvent::CommandResult { id, ok, message }
            }
            ServerMessage::Values { full, values } => LinkEvent::Values {
                full,
                values: values
                    .into_iter()
                    .filter(|(path, _)| valid_path(path))
                    .map(|(path, value)| {
                        let signal = (!value.is_null())
                            .then(|| parse_value(&path, value))
                            .transpose();
                        signal.map(|signal| (path, signal))
                    })
                    .collect::<Result<_, _>>()?,
            },
            ServerMessage::Alarms { alarms } => {
                let severities = alarms
                    .iter()
                    .map(|alarm| ((alarm.binding.clone(), alarm.label.clone()), alarm.severity))
                    .collect();
                let entries = alarms
                    .into_iter()
                    .map(|alarm| {
                        (
                            (alarm.binding, alarm.label),
                            AlarmEntry {
                                since: alarm.since,
                                status: alarm.status,
                            },
                        )
                    })
                    .collect();
                LinkEvent::Alarms(entries, severities)
            }
            ServerMessage::Status { online, message } => LinkEvent::Status { online, message },
            ServerMessage::Error { message } => return Err(message),
            ServerMessage::History { available, full, events, message } => {
                LinkEvent::History { available, full, events, message }
            }
            ServerMessage::Life { seq, scans, age_ms, limit_ms, message } => {
                LinkEvent::Life { seq, scans, age_ms, limit_ms, message }
            }
            ServerMessage::Session { user, role, message } => LinkEvent::Session { user, role, message },
            ServerMessage::Design { index, count, text } => match parts.add(index, count, text)? {
                Some(design) => LinkEvent::Design(Box::new(design)),
                None => continue,
            },
        };
        if events.send(event).is_err() {
            let _ = socket.close(None);
            return Ok(());
        }
        notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_login_carries_the_password_but_never_shows_it() {
        let login = ClientMessage::Login { name: "ola".into(), password: Password("hemmelig-1".into()) };
        assert!(!format!("{login:?}").contains("hemmelig"));
        let text = encode(&login);
        assert_eq!(text, r#"{"type":"login","name":"ola","password":"hemmelig-1"}"#);
        assert_eq!(serde_json::from_str::<ClientMessage>(&text).unwrap(), login);
        assert!(gateway_has_login("procerion-hmi-gateway 0.999.273"));
        assert!(!gateway_has_login("procerion-hmi-gateway 0.999.272"));
        let session = ServerMessage::Session { user: None, role: None, message: String::new() };
        assert_eq!(encode(&session), r#"{"type":"session"}"#);
        let pin = ClientMessage::Pin { pin: Password("4711".into()) };
        assert!(!format!("{pin:?}").contains("4711"));
        assert_eq!(encode(&pin), r#"{"type":"pin","pin":"4711"}"#);
        assert_eq!(encode(&ClientMessage::Active {}), r#"{"type":"active"}"#);
        assert!(gateway_has_pin("procerion-hmi-gateway 0.999.274") && !gateway_has_pin("procerion-hmi-gateway 0.999.273"));
    }

    #[test]
    fn a_design_travels_in_ordered_parts_split_between_characters() {
        use crate::visu_design::{Kind, Preset, Widget};
        let mut design = Design::default();
        for index in 0..6 {
            let mut preset = Preset::builtin(Kind::Gauge);
            preset.title = format!("Sone {index} – kjølebaffel øst");
            preset.binding = format!("MAIN.ZONE{index}.TEMP");
            design
                .widgets
                .push(Widget::new(preset, index, design.canvas));
        }
        let messages = split_design(&design, 97).unwrap();
        assert!(messages.len() > 5);
        let parts: Vec<(u32, u32, String)> = messages
            .iter()
            .map(|text| match serde_json::from_str(text).unwrap() {
                ServerMessage::Design { index, count, text } => (index, count, text),
                other => panic!("{other:?}"),
            })
            .collect();
        let mut joined = DesignParts::default();
        let mut result = None;
        for (index, count, text) in parts.clone() {
            result = joined.add(index, count, text).unwrap();
        }
        assert_eq!(result, Some(design));
        let mut skipped = DesignParts::default();
        skipped.add(0, parts[0].1, parts[0].2.clone()).unwrap();
        assert!(skipped.add(2, parts[2].1, parts[2].2.clone()).is_err());
        assert!(DesignParts::default().add(0, 0, String::new()).is_err());
        let mut broken = DesignParts::default();
        assert!(broken.add(0, 1, "{\"widgets\":7}".into()).is_err());
    }

    #[test]
    fn the_hmi_id_comes_from_the_path_of_the_gateway_address() {
        assert_eq!(hmi_of("ws://plc:8790").unwrap(), None);
        assert_eq!(hmi_of("ws://plc:8790/").unwrap(), None);
        assert_eq!(
            hmi_of("ws://plc:8790/sone-2").unwrap().as_deref(),
            Some("sone-2")
        );
        assert_eq!(
            hmi_of(" ws://plc/resepsjon/?x=1 ").unwrap().as_deref(),
            Some("resepsjon")
        );
        assert!(hmi_of("ws://plc:8790/Sone 2").is_err());
        assert_eq!(address("ws://plc/sone-2").unwrap(), "plc:8790");
    }

    #[test]
    fn messages_use_tagged_snake_case_json() {
        assert_eq!(
            encode(&ClientMessage::Hello {
                protocol: 1,
                client: "visu".into(),
                token: None,
                hmi: None,
                design: false,
            }),
            r#"{"type":"hello","protocol":1,"client":"visu"}"#
        );
        assert_eq!(
            serde_json::from_str::<ClientMessage>(r#"{"type":"acknowledge"}"#).unwrap(),
            ClientMessage::Acknowledge {}
        );
        let alarms = ServerMessage::Alarms {
            alarms: vec![AlarmState {
                binding: "Tank.High".into(),
                label: "Tank high".into(),
                severity: Severity::Medium,
                since: "10:00:00".into(),
                status: AlarmStatus::Cleared,
            }],
        };
        let text = encode(&alarms);
        assert_eq!(
            text,
            r#"{"type":"alarms","alarms":[{"binding":"Tank.High","label":"Tank high","severity":"medium","since":"10:00:00","status":"cleared"}]}"#
        );
        assert_eq!(
            serde_json::from_str::<ServerMessage>(&text).unwrap(),
            alarms
        );
        assert!(serde_json::from_str::<ClientMessage>(r#"{"type":"write","path":"X"}"#).is_err());
        assert_eq!(
            encode(&ClientMessage::History { after: 12 }),
            r#"{"type":"history","after":12}"#
        );
        let history = ServerMessage::History {
            available: true,
            full: true,
            events: vec![HistoryEvent {
                seq: 3,
                time_ms: 1_765_101_600_000,
                binding: "MAININSTANCE.Alarm_Tank_Active".into(),
                alarm: "Tank".into(),
                event: "raised".into(),
                severity: Some(Severity::High),
                message: "Tank high".into(),
            }],
            message: None,
        };
        let text = encode(&history);
        assert_eq!(
            text,
            r#"{"type":"history","available":true,"full":true,"events":[{"seq":3,"time_ms":1765101600000,"binding":"MAININSTANCE.Alarm_Tank_Active","alarm":"Tank","event":"raised","severity":"high","message":"Tank high"}]}"#
        );
        assert_eq!(serde_json::from_str::<ServerMessage>(&text).unwrap(), history);
    }

    #[test]
    fn only_a_gateway_new_enough_is_asked_for_the_history() {
        assert!(gateway_has_history("procerion-hmi-gateway 0.999.199"));
        assert!(gateway_has_history("procerion-hmi-gateway 1.0.0"));
        assert!(!gateway_has_history("procerion-hmi-gateway 0.999.198"));
        assert!(!gateway_has_history("procerion-hmi-gateway 0.975.0"));
        assert!(!gateway_has_history("something else"));
        assert!(!gateway_has_history(""));
    }

    #[test]
    fn gateway_addresses_default_the_port_and_reject_other_schemes() {
        assert_eq!(address("ws://127.0.0.1:9000/").unwrap(), "127.0.0.1:9000");
        assert_eq!(address("ws://plc.local").unwrap(), "plc.local:8790");
        assert_eq!(address("ws://[::1]:8790").unwrap(), "[::1]:8790");
        assert_eq!(address("ws://[::1]").unwrap(), "[::1]:8790");
        assert_eq!(address("wss://plc.local/sone-2").unwrap(), "plc.local:8790");
        assert_eq!(hmi_of("wss://plc.local/sone-2").unwrap().as_deref(), Some("sone-2"));
        assert_eq!(host_name("[::1]:8790"), "::1");
        assert_eq!(host_name("plc.local:8790"), "plc.local");
        for invalid in ["http://plc", "https://plc", "ws://", "ws://user@plc", "wss://"] {
            assert!(address(invalid).is_err(), "{invalid}");
        }
    }
}
