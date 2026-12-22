//! Data sources on the PLC (plugin API v1.35): web data the program uses, such as spot prices
//! or weather, fetched by the runtime with HTTP(S) GET on threads of its own, never in a scan.
//! Each source comes with the program (`datasources.json` in the package). The runtime picks
//! the values out of the JSON answer with JSON pointers (RFC 6901) and writes them into the
//! program between two scans, together with three variables Studio declares for the source:
//! `status` (INT, see the `STATUS_*` constants), `age` (DINT, seconds since the last good
//! answer, −1 before the first) and `fetch` (BOOL: TRUE fetches now; the runtime sets it back).
//!
//! A failed fetch keeps the last good values: the program sees from `status` and `age` how old
//! they are. Secrets for headers (an API key, a bearer token) are kept on the PLC alone
//! (`runtime.secrets.set`), never in the project, the package or a log; a header names its
//! secret.
use serde::{Deserialize, Serialize};

/// The package file with the data sources.
pub const FILE: &str = "datasources.json";
/// The state of each source now.
pub const STATUS_METHOD: &str = "runtime.datasources.status";
/// Keeps or removes a secret on the PLC (users only, never the HMI service).
pub const SECRET_SET_METHOD: &str = "runtime.secrets.set";
/// The names of the secrets the PLC keeps (never their values).
pub const SECRET_LIST_METHOD: &str = "runtime.secrets.list";

pub const MAX_SOURCES: usize = 32;
pub const MAX_HEADERS: usize = 16;
pub const MAX_VALUES: usize = 256;
/// At most this many elements of one array value.
pub const MAX_COUNT: u32 = 1024;
pub const MAX_NAME: usize = 64;
pub const MAX_URL: usize = 2048;
pub const MAX_SECRET_BYTES: usize = 4096;
pub const MAX_SECRETS: usize = 64;

/// `status`: the last fetch gave every value.
pub const STATUS_OK: i16 = 0;
/// `status`: no answer yet since the program started.
pub const STATUS_WAITING: i16 = 1;
/// `status`: no connection, no answer in time or a broken answer.
pub const STATUS_CONNECTION: i16 = -1;
/// `status`: the server answered with a status other than 2xx.
pub const STATUS_HTTP: i16 = -2;
/// `status`: the answer was larger than `max_bytes`.
pub const STATUS_TOO_BIG: i16 = -3;
/// `status`: the answer was not JSON.
pub const STATUS_NOT_JSON: i16 = -4;
/// `status`: a value was missing or of the wrong kind; no value was written.
pub const STATUS_VALUE: i16 = -5;
/// `status`: a header's secret is not kept on the PLC.
pub const STATUS_SECRET: i16 = -6;
/// `status`: the values could not be written into the program.
pub const STATUS_WRITE: i16 = -7;
/// `status`: the MQTT broker refused the connection or a subscription.
pub const STATUS_REFUSED: i16 = -8;

pub const MAX_BROKERS: usize = 8;
pub const MAX_TOPICS: usize = 64;
/// At most this many published variables per broker.
pub const MAX_PUBLISH: usize = 256;

/// The program variables of one source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceControl {
    /// INT: see the `STATUS_*` constants.
    pub status: String,
    /// DINT: seconds since the last good answer, −1 before the first.
    pub age: String,
    /// BOOL: TRUE fetches now; the runtime sets it back to FALSE.
    pub fetch: String,
}

/// A request header: a value, or the name of a secret kept on the PLC.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
    /// Put in front of the secret's value, e.g. "Bearer ".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prefix: String,
}

/// One value of the answer for one program variable, or with `count` the elements of an array
/// for an array variable: element i of the JSON array (its `field` when given) goes to
/// `path[first + i]`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceValue {
    /// JSON pointer into the answer; empty: the whole answer.
    #[serde(default)]
    pub pointer: String,
    pub path: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub first: i64,
    /// JSON pointer inside each element (with `count`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub field: String,
    /// The number of elements the answer had (DINT; with `count`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub length: String,
}

fn is_zero(value: &i64) -> bool {
    *value == 0
}

fn default_interval() -> u32 {
    900
}

fn one_day() -> u8 {
    1
}

fn is_one_day(days: &u8) -> bool {
    *days == 1
}

/// The most days one source fetches.
pub const MAX_DAYS: u8 = 7;

fn default_timeout() -> u32 {
    10_000
}

fn default_max_bytes() -> u32 {
    256 * 1024
}

/// One web source fetched with GET.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HttpSource {
    pub name: String,
    pub url: String,
    /// Seconds between two fetches, 10–86400; `fetch` fetches in between.
    #[serde(default = "default_interval")]
    pub interval_s: u32,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u32,
    #[serde(default = "default_max_bytes")]
    pub max_bytes: u32,
    /// A CA certificate (PEM) the server's certificate must come from, for a server with its
    /// own CA; without it the usual public roots.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ca_pem: String,
    /// Fetches the address for this many days in a row (1–7; v1.51): each `{date…}` of the
    /// address one day further for each, the arrays at `join` put together into the first
    /// answer. A later day the server does not have yet (HTTP 404) is left out.
    #[serde(default = "one_day", skip_serializing_if = "is_one_day")]
    pub days: u8,
    /// JSON pointer to the array the days are joined at; empty: the whole answer.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub join: String,
    /// The time zone of `{date…}` (v1.51): empty for the PLC's own, `UTC`, or a POSIX TZ rule.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub time_zone: String,
    pub control: SourceControl,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<Header>,
    pub values: Vec<SourceValue>,
}

/// The program variables of one MQTT broker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MqttControl {
    /// INT: see the `STATUS_*` constants (`STATUS_OK` while connected and subscribed).
    pub status: String,
    /// DINT: seconds since the last message on any of the broker's topics, −1 before the first.
    pub age: String,
}

/// One topic filter of a broker and the values its messages give. A message is JSON, or with an
/// empty pointer and a STRING value any text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MqttTopic {
    /// May hold `+` (one level) and `#` (the rest).
    pub filter: String,
    /// 0 or 1.
    #[serde(default)]
    pub qos: u8,
    /// DINT: seconds since the last message on this topic, −1 before the first (optional).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub age: String,
    pub values: Vec<SourceValue>,
}

fn default_keepalive() -> u16 {
    60
}

fn default_min_interval() -> u32 {
    1000
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero_u8(value: &u8) -> bool {
    *value == 0
}

fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

/// One program variable the runtime publishes to a topic (plugin API v1.37,
/// `capabilities.mqtt_publish`): when it changes, at most once per `min_interval_ms`, and
/// again every `every_s` (0: only on change). The message is the value as text: a number as
/// JSON writes it, `true`/`false`, a STRING as it is. After each new connection every value is
/// published once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MqttPublish {
    /// A topic without wildcards.
    pub topic: String,
    pub path: String,
    #[serde(rename = "type")]
    pub kind: String,
    /// 100–3600000 ms.
    #[serde(default = "default_min_interval")]
    pub min_interval_ms: u32,
    /// 0, or 1–86400 s.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub every_s: u32,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub qos: u8,
    /// The broker keeps the last value for new subscribers.
    #[serde(default, skip_serializing_if = "is_false")]
    pub retain: bool,
}

/// An MQTT broker (3.1.1) the runtime stays connected to, subscribed to its topics.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MqttBroker {
    pub name: String,
    /// `mqtt://host[:port]` or `mqtts://host[:port]` (TLS).
    pub url: String,
    /// Empty: the runtime makes one of its own.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub client_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub username: String,
    /// The name of the secret on the PLC that holds the password.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_secret: Option<String>,
    /// 10–3600 s.
    #[serde(default = "default_keepalive")]
    pub keepalive_s: u16,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u32,
    /// The largest message taken.
    #[serde(default = "default_max_bytes")]
    pub max_bytes: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ca_pem: String,
    pub control: MqttControl,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub topics: Vec<MqttTopic>,
    /// Variables the runtime publishes (v1.37).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub publish: Vec<MqttPublish>,
    /// A topic where the runtime keeps `online` (retained) while connected; the broker puts
    /// `offline` there when the connection is lost (the last will; v1.37).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub status_topic: String,
}

/// `datasources.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataSetup {
    pub format: u32,
    #[serde(default)]
    pub http: Vec<HttpSource>,
    /// MQTT brokers (plugin API v1.36, `capabilities.mqtt`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mqtt: Vec<MqttBroker>,
}

/// The types a value may have.
pub const VALUE_TYPES: [&str; 14] = [
    "BOOL", "SINT", "INT", "DINT", "LINT", "USINT", "UINT", "UDINT", "ULINT", "REAL", "LREAL",
    "BYTE", "WORD", "DWORD",
];

/// Whether `name` may name a source or a secret: letters, digits, `_`, `-`, `.` (not first).
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// A header name as HTTP has them (a token), and not one the runtime sets itself.
pub fn valid_header_name(name: &str) -> bool {
    const OWN: [&str; 6] = [
        "host",
        "content-length",
        "transfer-encoding",
        "connection",
        "accept-encoding",
        "user-agent",
    ];
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c))
        && !OWN.contains(&name.to_ascii_lowercase().as_str())
}

/// Whether `text` may stand in a header or a URL: no control characters.
fn plain(text: &str) -> bool {
    !text.chars().any(char::is_control)
}

impl DataSetup {
    /// Every rule the runtime holds a setup to; the first broken one.
    pub fn check(&self) -> Result<(), String> {
        if self.format != 1 {
            return Err(format!("datasources format {} is unknown (1)", self.format));
        }
        if self.http.len() > MAX_SOURCES {
            return Err(format!("at most {MAX_SOURCES} data sources"));
        }
        for (index, source) in self.http.iter().enumerate() {
            let name = &source.name;
            if !valid_name(name) {
                return Err(format!(
                    "data source {name:?}: a name of letters, digits, '_', '-', '.'"
                ));
            }
            if self.http[..index]
                .iter()
                .any(|other| other.name.eq_ignore_ascii_case(name))
            {
                return Err(format!("data source {name}: the name is used twice"));
            }
            let url = source.url.trim();
            let template =
                crate::url_template::parse(url).map_err(|e| format!("data source {name}: {e}"))?;
            if url[..crate::url_template::authority_end(url)].contains('{') {
                return Err(format!(
                    "data source {name}: placeholders belong in the path or the query, not in the host"
                ));
            }
            let sample = template.sample();
            let lower = sample.to_ascii_lowercase();
            if url.len() > MAX_URL
                || !plain(&sample)
                || sample.contains(' ')
                || !(lower.starts_with("http://") || lower.starts_with("https://"))
            {
                return Err(format!(
                    "data source {name}: the address must be an http:// or https:// URL"
                ));
            }
            if !(1..=MAX_DAYS).contains(&source.days) {
                return Err(format!("data source {name}: days 1–{MAX_DAYS}"));
            }
            if source.days > 1 && !template.has_dates() {
                return Err(format!(
                    "data source {name}: several days need a {{date:…}} in the address"
                ));
            }
            if !(source.join.is_empty() || source.join.starts_with('/')) || !plain(&source.join) {
                return Err(format!(
                    "data source {name}: a JSON pointer starts with '/'"
                ));
            }
            crate::url_template::parse_zone(&source.time_zone)
                .map_err(|e| format!("data source {name}: {e}"))?;
            if !(10..=86_400).contains(&source.interval_s) {
                return Err(format!("data source {name}: interval 10–86400 s"));
            }
            if !(500..=60_000).contains(&source.timeout_ms) {
                return Err(format!("data source {name}: timeout 500–60000 ms"));
            }
            if !(1024..=4 * 1024 * 1024).contains(&source.max_bytes) {
                return Err(format!("data source {name}: max_bytes 1 KiB–4 MiB"));
            }
            if source.headers.len() > MAX_HEADERS {
                return Err(format!("data source {name}: at most {MAX_HEADERS} headers"));
            }
            for header in &source.headers {
                if !valid_header_name(&header.name) {
                    return Err(format!(
                        "data source {name}: the header name {:?} cannot be used",
                        header.name
                    ));
                }
                match (&header.value, &header.secret) {
                    (Some(value), None)
                        if plain(value) && value.len() <= 1024 && header.prefix.is_empty() => {}
                    (None, Some(secret))
                        if valid_name(secret)
                            && plain(&header.prefix)
                            && header.prefix.len() <= 64 => {}
                    _ => {
                        return Err(format!(
                        "data source {name}: header {} has a value or a secret's name, not both",
                        header.name
                    ))
                    }
                }
            }
            if source.values.is_empty() || source.values.len() > MAX_VALUES {
                return Err(format!("data source {name}: 1–{MAX_VALUES} values"));
            }
            let control = &source.control;
            for path in [&control.status, &control.age, &control.fetch] {
                if path.trim().is_empty() {
                    return Err(format!(
                        "data source {name}: a control variable has no path"
                    ));
                }
            }
            for value in &source.values {
                check_value(&format!("data source {name}"), value)?;
            }
        }
        if self.mqtt.len() > MAX_BROKERS {
            return Err(format!("at most {MAX_BROKERS} MQTT brokers"));
        }
        for (index, broker) in self.mqtt.iter().enumerate() {
            let name = &broker.name;
            if !valid_name(name) {
                return Err(format!(
                    "MQTT broker {name:?}: a name of letters, digits, '_', '-', '.'"
                ));
            }
            if self.mqtt[..index]
                .iter()
                .map(|other| &other.name)
                .chain(self.http.iter().map(|other| &other.name))
                .any(|other| other.eq_ignore_ascii_case(name))
            {
                return Err(format!("MQTT broker {name}: the name is used twice"));
            }
            if mqtt_address(&broker.url).is_none() {
                return Err(format!(
                    "MQTT broker {name}: the address must be mqtt://host[:port] or mqtts://host[:port]"
                ));
            }
            if broker.client_id.len() > crate::mqtt::MAX_CLIENT_ID
                || !broker
                    .client_id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
            {
                return Err(format!(
                    "MQTT broker {name}: a client id of at most {} letters, digits, '_', '-', '.'",
                    crate::mqtt::MAX_CLIENT_ID
                ));
            }
            if broker.username.len() > 256 || !plain(&broker.username) {
                return Err(format!("MQTT broker {name}: the user name cannot be used"));
            }
            if let Some(secret) = &broker.password_secret {
                if !valid_name(secret) {
                    return Err(format!("MQTT broker {name}: the password's secret name"));
                }
                if broker.username.is_empty() {
                    return Err(format!("MQTT broker {name}: a password needs a user name"));
                }
            }
            if !(10..=3600).contains(&broker.keepalive_s) {
                return Err(format!("MQTT broker {name}: keepalive 10–3600 s"));
            }
            if !(500..=60_000).contains(&broker.timeout_ms) {
                return Err(format!("MQTT broker {name}: timeout 500–60000 ms"));
            }
            if !(1024..=4 * 1024 * 1024).contains(&broker.max_bytes) {
                return Err(format!("MQTT broker {name}: max_bytes 1 KiB–4 MiB"));
            }
            for path in [&broker.control.status, &broker.control.age] {
                if path.trim().is_empty() {
                    return Err(format!(
                        "MQTT broker {name}: a control variable has no path"
                    ));
                }
            }
            if broker.topics.len() > MAX_TOPICS {
                return Err(format!("MQTT broker {name}: at most {MAX_TOPICS} topics"));
            }
            if broker.topics.is_empty() && broker.publish.is_empty() {
                return Err(format!(
                    "MQTT broker {name}: a topic to subscribe or a variable to publish"
                ));
            }
            if broker.publish.len() > MAX_PUBLISH {
                return Err(format!(
                    "MQTT broker {name}: at most {MAX_PUBLISH} published variables"
                ));
            }
            if !broker.status_topic.is_empty() && !crate::mqtt::valid_topic(&broker.status_topic) {
                return Err(format!(
                    "MQTT broker {name}: the status topic {:?} cannot be used",
                    broker.status_topic
                ));
            }
            for item in &broker.publish {
                let what = format!("MQTT broker {name}, published {}", item.path.trim());
                if !crate::mqtt::valid_topic(&item.topic) {
                    return Err(format!("{what}: the topic {:?} cannot be used", item.topic));
                }
                if item.path.trim().is_empty() {
                    return Err(format!(
                        "MQTT broker {name}: a published value has no variable"
                    ));
                }
                if !VALUE_TYPES.contains(&item.kind.as_str()) && !is_string_type(&item.kind) {
                    return Err(format!(
                        "{what}: the type {} cannot be published",
                        item.kind
                    ));
                }
                if !(100..=3_600_000).contains(&item.min_interval_ms) {
                    return Err(format!("{what}: min_interval_ms 100–3600000"));
                }
                if item.every_s > 86_400 {
                    return Err(format!("{what}: every_s 0–86400"));
                }
                if item.qos > 1 {
                    return Err(format!("{what}: QoS 0 or 1"));
                }
            }
            for (at, topic) in broker.topics.iter().enumerate() {
                let filter = &topic.filter;
                if !crate::mqtt::valid_filter(filter) {
                    return Err(format!(
                        "MQTT broker {name}: the topic filter {filter:?} cannot be used"
                    ));
                }
                if broker.topics[..at]
                    .iter()
                    .any(|other| &other.filter == filter)
                {
                    return Err(format!(
                        "MQTT broker {name}: the topic {filter} is used twice"
                    ));
                }
                if topic.qos > 1 {
                    return Err(format!("MQTT broker {name}, topic {filter}: QoS 0 or 1"));
                }
                if topic.values.is_empty() || topic.values.len() > MAX_VALUES {
                    return Err(format!(
                        "MQTT broker {name}, topic {filter}: 1–{MAX_VALUES} values"
                    ));
                }
                for value in &topic.values {
                    check_value(&format!("MQTT broker {name}, topic {filter}"), value)?;
                }
            }
        }
        Ok(())
    }
}

/// The answers of the days joined: the arrays at `pointer` of all of them, in order, put into
/// the first.
pub fn join_days(
    mut answers: Vec<serde_json::Value>,
    pointer: &str,
) -> Result<serde_json::Value, String> {
    let mut all = Vec::new();
    for (day, answer) in answers.iter_mut().enumerate() {
        let shown = if pointer.is_empty() {
            "the answer"
        } else {
            pointer
        };
        match answer.pointer_mut(pointer) {
            Some(serde_json::Value::Array(items)) => all.append(items),
            Some(_) => return Err(format!("day {}: {shown} is not an array", day + 1)),
            None => return Err(format!("day {}: {pointer} is not in the answer", day + 1)),
        }
    }
    let mut first = answers
        .into_iter()
        .next()
        .unwrap_or(serde_json::Value::Null);
    if let Some(slot) = first.pointer_mut(pointer) {
        *slot = serde_json::Value::Array(all);
    }
    Ok(first)
}

/// The host, port and TLS of an `mqtt://` or `mqtts://` address.
pub fn mqtt_address(url: &str) -> Option<(String, u16, bool)> {
    let url = url.trim();
    if url.len() > MAX_URL || !plain(url) || url.contains(' ') {
        return None;
    }
    let lower = url.to_ascii_lowercase();
    let (rest, tls) = if let Some(rest) = lower.strip_prefix("mqtts://") {
        (rest, true)
    } else {
        (lower.strip_prefix("mqtt://")?, false)
    };
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    if rest.contains(['/', '@', '?', '#']) {
        return None;
    }
    let (host, port) = if let Some(inner) = rest.strip_prefix('[') {
        let (host, after) = inner.split_once(']')?;
        let port = match after.strip_prefix(':') {
            Some(port) => port.parse().ok()?,
            None if after.is_empty() => default_mqtt_port(tls),
            None => return None,
        };
        (host.to_string(), port)
    } else {
        match rest.rsplit_once(':') {
            Some((host, port)) => (host.to_string(), port.parse().ok()?),
            None => (rest.to_string(), default_mqtt_port(tls)),
        }
    };
    if host.is_empty() || port == 0 {
        return None;
    }
    Some((host, port, tls))
}

fn default_mqtt_port(tls: bool) -> u16 {
    if tls {
        crate::mqtt::TLS_PORT
    } else {
        crate::mqtt::PORT
    }
}

/// The rules for one value of a source or a topic; `what` names it in the error.
fn check_value(what: &str, value: &SourceValue) -> Result<(), String> {
    let item = || format!("{what}, value {}", value.path);
    if value.path.trim().is_empty() {
        return Err(format!("{what}: a value has no variable"));
    }
    if !VALUE_TYPES.contains(&value.kind.as_str()) && !is_string_type(&value.kind) {
        return Err(format!(
            "{}: the type {} cannot be filled from JSON",
            item(),
            value.kind
        ));
    }
    for pointer in [&value.pointer, &value.field] {
        if !(pointer.is_empty() || pointer.starts_with('/')) || !plain(pointer) {
            return Err(format!("{}: a JSON pointer starts with '/'", item()));
        }
    }
    match value.count {
        Some(count) if count == 0 || count > MAX_COUNT => {
            return Err(format!("{}: 1–{MAX_COUNT} elements", item()));
        }
        None if !value.field.is_empty() || !value.length.is_empty() || value.first != 0 => {
            return Err(format!(
                "{}: field, first and length belong to an array value",
                item()
            ));
        }
        _ => {}
    }
    Ok(())
}

/// `STRING` or `STRING[n]`.
pub fn is_string_type(kind: &str) -> bool {
    kind == "STRING"
        || kind
            .strip_prefix("STRING[")
            .and_then(|rest| rest.strip_suffix(']'))
            .is_some_and(|n| n.parse::<u32>().is_ok_and(|n| (1..=255).contains(&n)))
}

/// The state of one source, in `runtime.datasources.status`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceStatus {
    pub name: String,
    pub status: i16,
    /// What went wrong, or a short note of the last good answer.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message: String,
    /// When the last good answer came (ms since 1970).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_ok_ms: Option<u64>,
    /// When the last fetch began (ms since 1970).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_try_ms: Option<u64>,
    /// The last answer's HTTP status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub fetches: u64,
}

/// `runtime.datasources.status`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataStatus {
    /// Whether the running program brought data sources.
    pub configured: bool,
    pub sources: Vec<SourceStatus>,
    /// Why the program's data sources are not used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// `runtime.secrets.set`: an empty value removes the secret.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecretSet {
    pub name: String,
    pub value: String,
}

impl std::fmt::Debug for SecretSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretSet")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl SecretSet {
    pub fn check(&self) -> Result<(), String> {
        if !valid_name(&self.name) {
            return Err(format!(
                "the secret's name {:?}: letters, digits, '_', '-', '.'",
                self.name
            ));
        }
        if self.value.len() > MAX_SECRET_BYTES || !plain(&self.value) {
            return Err(format!(
                "a secret is at most {MAX_SECRET_BYTES} bytes, without control characters"
            ));
        }
        Ok(())
    }
}

/// `runtime.secrets.list`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecretList {
    pub names: Vec<String>,
}

/// The seconds since 1970-01-01 00:00:00 UTC of a time as RFC 3339 / ISO 8601 writes it, for
/// an integer variable (a price period's start, for example): `2026-12-09T13:00:00+01:00`,
/// `2026-12-09T12:00:00Z`, `2026-12-09 12:00`, seconds and fractions optional (fractions are
/// dropped), a space allowed for the `T`. A time without an offset is UTC. None for anything
/// else, so a plain number stays a number.
pub fn timestamp_seconds(text: &str) -> Option<i64> {
    let text = text.trim().as_bytes();
    let digits = |from: usize, len: usize| -> Option<i64> {
        let part = text.get(from..from + len)?;
        part.iter()
            .all(u8::is_ascii_digit)
            .then(|| part.iter().fold(0i64, |n, d| n * 10 + i64::from(d - b'0')))
    };
    let year = digits(0, 4)?;
    if text.get(4) != Some(&b'-') || text.get(7) != Some(&b'-') {
        return None;
    }
    let (month, day) = (digits(5, 2)?, digits(8, 2)?);
    if !matches!(text.get(10), Some(b'T' | b't' | b' ')) || text.get(13) != Some(&b':') {
        return None;
    }
    let (hour, minute) = (digits(11, 2)?, digits(14, 2)?);
    let mut at = 16;
    let mut second = 0;
    if text.get(at) == Some(&b':') {
        second = digits(at + 1, 2)?;
        at += 3;
        if matches!(text.get(at), Some(b'.' | b',')) {
            at += 1;
            let start = at;
            while text.get(at).is_some_and(u8::is_ascii_digit) {
                at += 1;
            }
            if at == start {
                return None;
            }
        }
    }
    let offset = match text.get(at) {
        None => 0,
        Some(b'Z' | b'z') if at + 1 == text.len() => 0,
        Some(sign @ (b'+' | b'-')) => {
            let hours = digits(at + 1, 2)?;
            let minutes = match text.get(at + 3) {
                Some(b':') if at + 6 == text.len() => digits(at + 4, 2)?,
                None => 0,
                Some(_) if at + 5 == text.len() => digits(at + 3, 2)?,
                _ => return None,
            };
            if hours > 23 || minutes > 59 {
                return None;
            }
            let offset = hours * 3600 + minutes * 60;
            if *sign == b'-' {
                -offset
            } else {
                offset
            }
        }
        _ => return None,
    };
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if day < 1 || day > days_in_month || hour > 24 || minute > 59 || second > 60 {
        return None;
    }
    if hour == 24 && (minute != 0 || second != 0) {
        return None;
    }
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second.min(59) - offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_with_an_offset_becomes_seconds_since_1970_in_utc() {
        assert_eq!(timestamp_seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            timestamp_seconds("2026-12-09T00:00:00+01:00"),
            Some(1_796_770_800)
        );
        assert_eq!(
            timestamp_seconds("2026-12-08T23:00:00Z"),
            Some(1_796_770_800)
        );
        assert_eq!(timestamp_seconds("2026-12-08 23:00"), Some(1_796_770_800));
        assert_eq!(
            timestamp_seconds("2026-12-08T23:00:00.123456Z"),
            Some(1_796_770_800)
        );
        assert_eq!(
            timestamp_seconds("2026-12-08T18:00:00-0500"),
            Some(1_796_770_800)
        );
        assert_eq!(
            timestamp_seconds("2026-12-09T01:00+02"),
            Some(1_796_770_800)
        );
        assert_eq!(
            timestamp_seconds("2024-02-29T00:00:00Z"),
            Some(1_709_164_800)
        );
        assert_eq!(timestamp_seconds("1969-12-31T23:59:59Z"), Some(-1));
        assert_eq!(
            timestamp_seconds("2026-12-08T24:00:00Z"),
            Some(1_796_774_400)
        );
        for wrong in [
            "",
            "1765234800",
            "2026-12-09",
            "2026-13-01T00:00Z",
            "2025-02-29T00:00Z",
            "2026-12-09T00:00:00+0100x",
            "2026-12-09T00:60Z",
            "2026-12-09T24:01Z",
            "2026-12-09T00:00:00.Z",
            "2026/12/09T00:00Z",
        ] {
            assert_eq!(timestamp_seconds(wrong), None, "{wrong}");
        }
    }

    fn source() -> HttpSource {
        HttpSource {
            name: "Spot".into(),
            url: "https://example.org/prices?area=NO1".into(),
            interval_s: 900,
            timeout_ms: 10_000,
            max_bytes: 65_536,
            ca_pem: String::new(),
            days: 1,
            join: String::new(),
            time_zone: String::new(),
            control: SourceControl {
                status: "Main.S".into(),
                age: "Main.A".into(),
                fetch: "Main.F".into(),
            },
            headers: vec![Header {
                name: "Authorization".into(),
                value: None,
                secret: Some("spot-key".into()),
                prefix: "Bearer ".into(),
            }],
            values: vec![
                SourceValue {
                    pointer: "/price".into(),
                    path: "Main.Price".into(),
                    kind: "REAL".into(),
                    count: None,
                    first: 0,
                    field: String::new(),
                    length: String::new(),
                },
                SourceValue {
                    pointer: "/hours".into(),
                    path: "Main.Prices".into(),
                    kind: "REAL".into(),
                    count: Some(24),
                    first: 0,
                    field: "/value".into(),
                    length: "Main.N".into(),
                },
            ],
        }
    }

    #[test]
    fn a_setup_is_checked_before_it_is_used() {
        let mut setup = DataSetup {
            format: 1,
            http: vec![source()],
            mqtt: Vec::new(),
        };
        assert_eq!(setup.check(), Ok(()));
        let text = serde_json::to_string(&setup).unwrap();
        assert_eq!(serde_json::from_str::<DataSetup>(&text).unwrap(), setup);
        let broken = |change: &dyn Fn(&mut HttpSource), says: &str| {
            let mut setup = DataSetup {
                format: 1,
                http: vec![source()],
                mqtt: Vec::new(),
            };
            change(&mut setup.http[0]);
            let error = setup.check().unwrap_err();
            assert!(error.contains(says), "{error}");
        };
        broken(&|s| s.url = "ftp://x".into(), "http://");
        broken(&|s| s.url = "https://x/\r\nX: y".into(), "http://");
        broken(&|s| s.interval_s = 1, "interval");
        broken(&|s| s.headers[0].name = "Host".into(), "cannot be used");
        broken(&|s| s.headers[0].value = Some("x".into()), "not both");
        broken(&|s| s.values[0].kind = "TIME".into(), "cannot be filled");
        broken(&|s| s.values[0].pointer = "price".into(), "pointer");
        broken(&|s| s.values[1].count = Some(0), "elements");
        broken(&|s| s.values[0].field = "/x".into(), "array value");
        broken(&|s| s.control.age.clear(), "control variable");
        broken(
            &|s| s.url = "https://{Host}/prices".into(),
            "not in the host",
        );
        broken(&|s| s.url = "https://x/{date:YYYY".into(), "'{'");
        broken(&|s| s.days = 2, "{date");
        broken(&|s| s.days = 8, "days 1");
        broken(&|s| s.join = "items".into(), "pointer");
        broken(&|s| s.time_zone = "Europe/Oslo".into(), "POSIX");
        let mut dated = source();
        dated.url =
            "https://example.org/prices/{date:YYYY/MM-DD}_{Main.Area}.json?key={secret:k}".into();
        dated.days = 2;
        dated.time_zone = "CET-1CEST,M3.5.0,M10.5.0/3".into();
        let with_dates = DataSetup {
            format: 1,
            http: vec![dated],
            mqtt: Vec::new(),
        };
        assert_eq!(with_dates.check(), Ok(()));
        let text = serde_json::to_string(&with_dates).unwrap();
        assert!(text.contains("\"days\":2"), "{text}");
        assert_eq!(
            serde_json::from_str::<DataSetup>(&text).unwrap(),
            with_dates
        );
        assert!(!serde_json::to_string(&setup).unwrap().contains("days"));
        setup.http.push(source());
        assert!(setup.check().unwrap_err().contains("twice"));
        assert!(is_string_type("STRING[80]") && !is_string_type("STRING[0]"));
    }

    fn broker() -> MqttBroker {
        MqttBroker {
            name: "Weather".into(),
            url: "mqtts://broker.example.org".into(),
            client_id: String::new(),
            username: "plc".into(),
            password_secret: Some("mqtt-pass".into()),
            keepalive_s: 60,
            timeout_ms: 10_000,
            max_bytes: 65_536,
            ca_pem: String::new(),
            control: MqttControl {
                status: "Main.MS".into(),
                age: "Main.MA".into(),
            },
            topics: vec![MqttTopic {
                filter: "weather/+/temp".into(),
                qos: 1,
                age: String::new(),
                values: vec![SourceValue {
                    pointer: "/t".into(),
                    path: "Main.Outdoor".into(),
                    kind: "REAL".into(),
                    count: None,
                    first: 0,
                    field: String::new(),
                    length: String::new(),
                }],
            }],
            publish: vec![MqttPublish {
                topic: "plc/pump".into(),
                path: "Main.Pump".into(),
                kind: "BOOL".into(),
                min_interval_ms: 1000,
                every_s: 60,
                qos: 1,
                retain: true,
            }],
            status_topic: "plc/status".into(),
        }
    }

    #[test]
    fn a_broker_is_checked_before_it_is_used() {
        let setup = DataSetup {
            format: 1,
            http: vec![source()],
            mqtt: vec![broker()],
        };
        assert_eq!(setup.check(), Ok(()));
        let text = serde_json::to_string(&setup).unwrap();
        assert_eq!(serde_json::from_str::<DataSetup>(&text).unwrap(), setup);
        let only: DataSetup = serde_json::from_str(r#"{"format":1,"mqtt":[]}"#).unwrap();
        assert!(only.http.is_empty());
        let broken = |change: &dyn Fn(&mut MqttBroker), says: &str| {
            let mut setup = DataSetup {
                format: 1,
                http: vec![source()],
                mqtt: vec![broker()],
            };
            change(&mut setup.mqtt[0]);
            let error = setup.check().unwrap_err();
            assert!(error.contains(says), "{error}");
        };
        broken(&|b| b.url = "https://x".into(), "mqtt://");
        broken(&|b| b.url = "mqtt://user@x".into(), "mqtt://");
        broken(&|b| b.name = "spot".into(), "twice");
        broken(&|b| b.topics[0].filter = "a/#/b".into(), "filter");
        broken(&|b| b.topics[0].qos = 2, "QoS");
        broken(&|b| b.username.clear(), "user name");
        broken(&|b| b.keepalive_s = 5, "keepalive");
        broken(&|b| b.client_id = "a b".into(), "client id");
        broken(
            &|b| b.topics[0].values[0].kind = "TIME".into(),
            "cannot be filled",
        );
        broken(&|b| b.topics.push(b.topics[0].clone()), "twice");
        broken(&|b| b.publish[0].topic = "plc/+".into(), "cannot be used");
        broken(
            &|b| b.publish[0].kind = "TIME".into(),
            "cannot be published",
        );
        broken(&|b| b.publish[0].min_interval_ms = 10, "min_interval_ms");
        broken(&|b| b.status_topic = "a/#".into(), "status topic");
        broken(
            &|b| {
                b.topics.clear();
                b.publish.clear();
            },
            "a topic to subscribe",
        );
        let mut only_publish = broker();
        only_publish.topics.clear();
        assert_eq!(
            DataSetup {
                format: 1,
                http: Vec::new(),
                mqtt: vec![only_publish]
            }
            .check(),
            Ok(())
        );
        assert_eq!(
            mqtt_address("mqtt://10.0.0.5"),
            Some(("10.0.0.5".into(), 1883, false))
        );
        assert_eq!(
            mqtt_address("MQTTS://Broker:8884/"),
            Some(("broker".into(), 8884, true))
        );
        assert_eq!(
            mqtt_address("mqtt://[::1]:1884"),
            Some(("::1".into(), 1884, false))
        );
        assert_eq!(mqtt_address("mqtt://x:0"), None);
    }

    #[test]
    fn a_secret_is_never_shown_by_debug() {
        let secret = SecretSet {
            name: "spot-key".into(),
            value: "abc-very-secret".into(),
        };
        assert!(!format!("{secret:?}").contains("very-secret"));
        assert_eq!(secret.check(), Ok(()));
        assert!(SecretSet {
            name: "a b".into(),
            value: String::new()
        }
        .check()
        .is_err());
        assert!(SecretSet {
            name: "k".into(),
            value: "a\nb".into()
        }
        .check()
        .is_err());
    }
}
