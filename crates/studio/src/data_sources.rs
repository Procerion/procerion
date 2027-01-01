//! Data sources (Studio 0.999.249, runtime v0.65.0): web services the PLC fetches with GET,
//! JSON values picked with JSON pointers into program variables. The runtime fetches on a
//! thread of its own, never in a scan; the program sees each source's status, the age of its
//! values and can ask for a fetch now through three variables Studio declares in the program.
//! Secrets for request headers (API keys) are kept on the PLC only, never in the project.
//!
//! MQTT brokers (Studio 0.999.253, runtime v0.66.0): the PLC stays connected to each broker,
//! subscribed to its topics, and writes the values of each message the same way; the program
//! sees each broker's status and the age of its last message.
//!
//! Publishing (Studio 0.999.254, runtime v0.67.0): a broker can also publish chosen variables
//! (on change, at most once per interval, and again every so many seconds) and keep
//! `online`/`offline` on a status topic.

use crate::icons::Icon;
use crate::{Studio, Tab};
use eframe::egui;
use plc_runtime_client::datasources::{self as client, Header, SourceValue};
use plc_runtime_client::url_template;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

fn default_interval() -> u32 {
    900
}

fn default_timeout() -> u32 {
    10_000
}

fn default_max_bytes() -> u32 {
    256 * 1024
}

fn one_day() -> u8 {
    1
}

fn is_one_day(days: &u8) -> bool {
    *days == 1
}

/// One web source as the project keeps it; the control variables follow from its name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub name: String,
    pub url: String,
    #[serde(default = "default_interval")]
    pub interval_s: u32,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u32,
    #[serde(default = "default_max_bytes")]
    pub max_bytes: u32,
    /// Days fetched in a row and joined (Studio 0.999.338, runtime v0.93.0); 1: one fetch.
    #[serde(default = "one_day", skip_serializing_if = "is_one_day")]
    pub days: u8,
    /// The array the days are joined at (JSON pointer); empty: the whole answer.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub join: String,
    /// The time zone of `{date…}`: empty for the PLC's own, `UTC` or a POSIX TZ rule.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub time_zone: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ca_pem: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<Header>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<SourceValue>,
}

impl Source {
    pub fn new(name: &str) -> Self {
        Source {
            name: name.into(),
            url: "https://".into(),
            interval_s: default_interval(),
            timeout_ms: default_timeout(),
            max_bytes: default_max_bytes(),
            days: 1,
            join: String::new(),
            time_zone: String::new(),
            ca_pem: String::new(),
            headers: Vec::new(),
            values: vec![new_value()],
        }
    }

    /// Whether the PLC must fill in the address or join days (runtime v0.93.0).
    pub fn uses_templates(&self) -> bool {
        self.days > 1
            || !self.time_zone.trim().is_empty()
            || url_template::parse(self.url.trim()).map_or(true, |t| !t.is_plain())
    }

    /// The address as the runtime gets it: a variable without a dot is the program's own.
    pub fn address(&self, instance: &str) -> String {
        match url_template::parse(self.url.trim()) {
            Ok(template) if !template.is_plain() => {
                template.with_paths(|path| full_path(instance, path))
            }
            _ => self.url.trim().to_owned(),
        }
    }

    /// The program's variables for this source: status (INT), age (DINT) and fetch (BOOL).
    pub fn control_names(&self) -> [String; 3] {
        procerion_codegen::injected::data_controls(&self.name)
    }
}

fn default_keepalive() -> u16 {
    60
}

/// One topic filter of a broker and the values of its messages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Topic {
    pub filter: String,
    #[serde(default)]
    pub qos: u8,
    /// A DINT for the seconds since this topic's last message (optional; a name without a dot
    /// is the program's own).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub age: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<SourceValue>,
}

impl Topic {
    pub fn new(filter: &str) -> Self {
        Topic {
            filter: filter.into(),
            qos: 0,
            age: String::new(),
            values: vec![new_value()],
        }
    }
}

/// One MQTT broker as the project keeps it; the control variables follow from its name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Broker {
    pub name: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub client_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub username: String,
    /// The name of the secret on the PLC with the password; empty: no password.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub password_secret: String,
    #[serde(default = "default_keepalive")]
    pub keepalive_s: u16,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u32,
    #[serde(default = "default_max_bytes")]
    pub max_bytes: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ca_pem: String,
    /// `online` while connected, `offline` (the last will) when not; empty: none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub status_topic: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub topics: Vec<Topic>,
    /// Variables the PLC publishes; a name without a dot is the program's own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub publish: Vec<client::MqttPublish>,
    /// Home Assistant as Studio 0.999.289–0.999.293 kept it: read only so that an older project
    /// moves it to the extension's setup (`extension_setup::migrate`), never written. Kept as
    /// JSON: the setup's rules belong to the extension now.
    #[serde(default, skip_serializing)]
    pub home_assistant: Option<serde_json::Value>,
}

impl Broker {
    pub fn new(name: &str) -> Self {
        Broker {
            name: name.into(),
            url: "mqtt://".into(),
            client_id: String::new(),
            username: String::new(),
            password_secret: String::new(),
            keepalive_s: default_keepalive(),
            timeout_ms: default_timeout(),
            max_bytes: default_max_bytes(),
            ca_pem: String::new(),
            status_topic: String::new(),
            topics: vec![Topic::new("plant/#")],
            publish: Vec::new(),
            home_assistant: None,
        }
    }

    /// Whether the broker needs a runtime that publishes (v0.67.0).
    pub fn publishes(&self) -> bool {
        !self.publish.is_empty() || !self.status_topic.trim().is_empty()
    }

    /// The program's variables for this broker: status (INT) and age (DINT).
    pub fn control_names(&self) -> [String; 2] {
        procerion_codegen::injected::mqtt_controls(&self.name)
    }
}

fn values_for(instance: &str, values: &[SourceValue]) -> Vec<SourceValue> {
    values
        .iter()
        .map(|value| SourceValue {
            pointer: value.pointer.trim().to_owned(),
            path: full_path(instance, &value.path),
            kind: value.kind.clone(),
            count: value.count,
            first: value.first,
            field: value.field.trim().to_owned(),
            length: full_path(instance, &value.length),
        })
        .collect()
}

fn new_value() -> SourceValue {
    SourceValue {
        pointer: String::new(),
        path: String::new(),
        kind: "REAL".into(),
        count: None,
        first: 0,
        field: String::new(),
        length: String::new(),
    }
}

/// The PLC's data sources.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// The program that declares the control variables (a task's call); empty: the first one a
    /// task calls.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub program: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<Source>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub brokers: Vec<Broker>,
}

/// A variable as the runtime names it: a name without a dot is the program's own.
pub fn full_path(instance: &str, path: &str) -> String {
    let path = path.trim();
    if path.is_empty() || path.contains('.') {
        path.to_owned()
    } else {
        format!("{instance}.{path}")
    }
}

impl Settings {
    /// Whether there is nothing for the PLC to fetch or subscribe.
    pub fn is_empty(&self) -> bool {
        self.sources.is_empty() && self.brokers.is_empty()
    }

    pub fn program_among<'a>(&'a self, calls: &'a [crate::task::Call]) -> Option<&'a str> {
        crate::task::program_among(&self.program, calls)
    }

    /// The instance of the program that declares the control variables.
    pub fn instance(&self, calls: &[crate::task::Call]) -> Option<String> {
        let program = self.program_among(calls)?;
        calls
            .iter()
            .find(|call| call.program.eq_ignore_ascii_case(program))
            .map(|call| call.instance.clone())
    }

    /// The setup the runtime gets, with the variables under `instance`.
    pub(crate) fn draft(&self, instance: &str) -> client::DataSetup {
        client::DataSetup {
            format: 1,
            http: self
                .sources
                .iter()
                .map(|source| {
                    let [status, age, fetch] = source
                        .control_names()
                        .map(|name| format!("{instance}.{name}"));
                    client::HttpSource {
                        name: source.name.trim().to_owned(),
                        url: source.address(instance),
                        interval_s: source.interval_s,
                        timeout_ms: source.timeout_ms,
                        max_bytes: source.max_bytes,
                        ca_pem: source.ca_pem.trim().to_owned(),
                        days: source.days,
                        join: source.join.trim().to_owned(),
                        time_zone: source.time_zone.trim().to_owned(),
                        control: client::SourceControl { status, age, fetch },
                        headers: source
                            .headers
                            .iter()
                            .map(|header| Header {
                                name: header.name.trim().to_owned(),
                                value: header.value.clone(),
                                secret: header.secret.as_ref().map(|s| s.trim().to_owned()),
                                prefix: header.prefix.clone(),
                            })
                            .collect(),
                        values: values_for(instance, &source.values),
                    }
                })
                .collect(),
            mqtt: self
                .brokers
                .iter()
                .map(|broker| {
                    let [status, age] = broker
                        .control_names()
                        .map(|name| format!("{instance}.{name}"));
                    client::MqttBroker {
                        name: broker.name.trim().to_owned(),
                        url: broker.url.trim().to_owned(),
                        client_id: broker.client_id.trim().to_owned(),
                        username: broker.username.trim().to_owned(),
                        password_secret: (!broker.password_secret.trim().is_empty())
                            .then(|| broker.password_secret.trim().to_owned()),
                        keepalive_s: broker.keepalive_s,
                        timeout_ms: broker.timeout_ms,
                        max_bytes: broker.max_bytes,
                        ca_pem: broker.ca_pem.trim().to_owned(),
                        control: client::MqttControl { status, age },
                        topics: broker
                            .topics
                            .iter()
                            .map(|topic| client::MqttTopic {
                                filter: topic.filter.trim().to_owned(),
                                qos: topic.qos,
                                age: full_path(instance, &topic.age),
                                values: values_for(instance, &topic.values),
                            })
                            .collect(),
                        publish: broker
                            .publish
                            .iter()
                            .map(|item| client::MqttPublish {
                                topic: item.topic.trim().to_owned(),
                                path: full_path(instance, &item.path),
                                ..item.clone()
                            })
                            .collect(),
                        status_topic: broker.status_topic.trim().to_owned(),
                    }
                })
                .collect(),
        }
    }

    /// What stops the data sources from being built, the first problem first.
    pub fn problems(&self) -> Vec<String> {
        let format = crate::i18n::format;
        let mut problems = Vec::new();
        // The runtime's names (one list for sources and brokers) and the variable names.
        let mut names = BTreeMap::new();
        let mut variables = BTreeMap::new();
        let all = self
            .sources
            .iter()
            .map(|s| (s.name.trim(), "DATA"))
            .chain(self.brokers.iter().map(|b| (b.name.trim(), "MQTT")));
        for (name, prefix) in all {
            if !client::valid_name(name) {
                problems.push(format(
                    "The data source «{}» needs a name of letters, digits, '_', '-' and '.' (not first).",
                    &[name],
                ));
                continue;
            }
            let id = crate::recipes::identifier(name);
            if id.is_empty() || id.starts_with(|c: char| c.is_ascii_digit()) {
                problems.push(format(
                    "The data source «{}» needs a name that starts with a letter.",
                    &[name],
                ));
                continue;
            }
            if let Some(other) = names.insert(name.to_ascii_lowercase(), name.to_owned()) {
                problems.push(format(
                    "The name «{}» is used by more than one data source or broker.",
                    &[&other],
                ));
                continue;
            }
            let key = format!("{prefix}_{}", id.to_ascii_uppercase());
            if let Some(other) = variables.insert(key, name.to_owned()) {
                problems.push(format(
                    "The data sources «{}» and «{}» give the same variable names.",
                    &[&other, name],
                ));
            }
        }
        if problems.is_empty() {
            if let Err(error) = self.draft("Program").check() {
                problems.push(error);
            }
        }
        problems
    }

    /// `datasources.json` for the package.
    pub fn setup(&self, instance: &str) -> Result<String, String> {
        if let Some(problem) = self.problems().into_iter().next() {
            return Err(crate::i18n::format("Data sources: {}", &[&problem]));
        }
        let setup = self.draft(instance);
        setup.check()?;
        serde_json::to_string_pretty(&setup).map_err(|e| e.to_string())
    }

    /// The control variables as one line (`VAR … END_VAR`), or none.
    pub fn declarations(&self) -> Option<String> {
        let names: Vec<(String, &str)> = self
            .sources
            .iter()
            .flat_map(|source| {
                let [status, age, fetch] = source.control_names();
                [(status, "INT"), (age, "DINT"), (fetch, "BOOL")]
            })
            .chain(self.brokers.iter().flat_map(|broker| {
                let [status, age] = broker.control_names();
                [(status, "INT"), (age, "DINT")]
            }))
            .collect();
        procerion_codegen::injected::var_line(&names)
    }

    /// `source` with the control variables in PROGRAM `program`, right after its declarations
    /// on that same line (line numbers stay).
    pub fn inject(&self, source: &str, program: &str) -> Result<String, String> {
        let Some(text) = self.declarations() else {
            return Ok(source.to_owned());
        };
        if let Some(problem) = self.problems().into_iter().next() {
            return Err(problem);
        }
        procerion_codegen::injected::after_declarations(source, program, &text).ok_or_else(|| {
            crate::i18n::format(
                "The program {} for the data sources was not found.",
                &[program],
            )
        })
    }
}

/// Whether `method` is one whose answer belongs to [`Answers`].
pub fn answers(method: &str) -> bool {
    [
        client::STATUS_METHOD,
        client::SECRET_SET_METHOD,
        client::SECRET_LIST_METHOD,
    ]
    .contains(&method)
}

/// What the PLC last said about its data sources and secrets.
#[derive(Default)]
pub struct Answers {
    pub status: Option<Result<client::DataStatus, String>>,
    pub secrets: Option<Result<Vec<String>, String>>,
    /// The outcome of the last secret saved or removed.
    pub message: String,
    /// The secret on its way: (name, removed).
    pub setting: Option<(String, bool)>,
    /// The secret list should be read again.
    pub stale: bool,
}

impl Answers {
    pub fn receive(&mut self, method: &str, result: Result<serde_json::Value, String>) {
        let format = crate::i18n::format;
        if method == client::STATUS_METHOD {
            self.status =
                Some(result.and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string())));
        } else if method == client::SECRET_LIST_METHOD {
            self.secrets = Some(
                result
                    .and_then(|v| {
                        serde_json::from_value::<client::SecretList>(v).map_err(|e| e.to_string())
                    })
                    .map(|l| l.names),
            );
        } else if method == client::SECRET_SET_METHOD {
            let (name, removed) = self.setting.take().unwrap_or_default();
            self.message = match (result, removed) {
                (Ok(_), false) => format("The secret {} is saved on the PLC.", &[&name]),
                (Ok(_), true) => format("The secret {} is removed from the PLC.", &[&name]),
                (Err(error), _) => format("The secret {} was not saved: {}", &[&name, &error]),
            };
            self.stale = true;
        }
    }
}

/// The text for a status code of a source.
pub fn status_text(status: i16) -> &'static str {
    match status {
        client::STATUS_OK => "OK",
        client::STATUS_WAITING => "Waiting for the first fetch",
        client::STATUS_CONNECTION => "No connection",
        client::STATUS_HTTP => "The server answered with an error",
        client::STATUS_TOO_BIG => "The answer is too big",
        client::STATUS_NOT_JSON => "The answer is not JSON",
        client::STATUS_VALUE => "A value is missing or does not fit",
        client::STATUS_SECRET => "A secret is missing on the PLC",
        client::STATUS_WRITE => "A variable could not be written",
        client::STATUS_REFUSED => "The broker refused the connection or a topic",
        _ => "Unknown",
    }
}

/// One value as the test fetch found it.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub path: String,
    pub value: Result<String, String>,
}

/// What a fetch from Studio gave.
#[derive(Clone, Debug, PartialEq)]
pub struct Tested {
    pub http_status: u16,
    pub bytes: usize,
    /// With several days: how many the server had.
    pub days: Option<usize>,
    pub values: Vec<Found>,
}

/// Whether `json` fits a variable of `kind`, as the runtime takes it; the text shown for it.
pub fn describe(kind: &str, json: &serde_json::Value) -> Result<String, String> {
    use serde_json::Value;
    let tr = crate::i18n::tr;
    if client::is_string_type(kind) {
        return match json {
            Value::String(text) => Ok(format!("'{text}'")),
            Value::Number(n) => Ok(format!("'{n}'")),
            Value::Bool(b) => Ok(format!("'{b}'")),
            _ => Err(tr("not a text").into()),
        };
    }
    if kind == "BOOL" {
        return match json {
            Value::Bool(b) => Ok(if *b { "TRUE" } else { "FALSE" }.into()),
            Value::Number(n) if n.as_f64() == Some(0.0) => Ok("FALSE".into()),
            Value::Number(n) if n.as_f64() == Some(1.0) => Ok("TRUE".into()),
            Value::String(t) if t.eq_ignore_ascii_case("true") => Ok("TRUE".into()),
            Value::String(t) if t.eq_ignore_ascii_case("false") => Ok("FALSE".into()),
            _ => Err(tr("not TRUE/FALSE").into()),
        };
    }
    let integer = kind != "REAL" && kind != "LREAL";
    if !integer && json.is_null() {
        // Runtime v0.94.0 and newer: no value, NaN in the program.
        return Ok(tr("NaN (no value)").into());
    }
    let number = match json {
        Value::Number(n) => n.as_f64(),
        Value::String(t) => t.trim().parse::<f64>().ok().or_else(|| {
            integer
                .then(|| client::timestamp_seconds(t))
                .flatten()
                .map(|s| s as f64)
        }),
        _ => None,
    }
    .filter(|n| n.is_finite())
    .ok_or_else(|| tr("not a number").to_owned())?;
    if kind == "REAL" || kind == "LREAL" {
        return Ok(number.to_string());
    }
    if number.fract() != 0.0 {
        return Err(crate::i18n::format(
            "{} is not a whole number for {}",
            &[&number.to_string(), kind],
        ));
    }
    let (low, high): (f64, f64) = match kind {
        "SINT" => (-128.0, 127.0),
        "INT" => (-32768.0, 32767.0),
        "DINT" => (-2147483648.0, 2147483647.0),
        "USINT" | "BYTE" => (0.0, 255.0),
        "UINT" | "WORD" => (0.0, 65535.0),
        "UDINT" | "DWORD" => (0.0, 4294967295.0),
        "ULINT" => (0.0, f64::MAX),
        _ => (f64::MIN, f64::MAX),
    };
    if number < low || number > high {
        return Err(crate::i18n::format(
            "{} does not fit in {}",
            &[&number.to_string(), kind],
        ));
    }
    Ok(number.to_string())
}

/// The values of one source in an answer, as the runtime would write them.
pub fn evaluate(source: &Source, instance: &str, json: &serde_json::Value) -> Vec<Found> {
    let tr = crate::i18n::tr;
    let mut found = Vec::new();
    for value in &source.values {
        let path = full_path(instance, &value.path);
        let Some(at) = json.pointer(value.pointer.trim()) else {
            found.push(Found {
                path,
                value: Err(crate::i18n::format(
                    "{} is not in the answer",
                    &[&value.pointer],
                )),
            });
            continue;
        };
        match value.count {
            None => found.push(Found {
                path,
                value: describe(&value.kind, at),
            }),
            Some(count) => {
                let Some(list) = at.as_array() else {
                    found.push(Found {
                        path,
                        value: Err(tr("not an array").into()),
                    });
                    continue;
                };
                for (i, item) in list.iter().enumerate().take((count as usize).min(8)) {
                    let element = if value.field.trim().is_empty() {
                        Some(item)
                    } else {
                        item.pointer(value.field.trim())
                    };
                    let at = format!("{path}[{}]", value.first + i as i64);
                    found.push(Found {
                        path: at,
                        value: match element {
                            Some(element) => describe(&value.kind, element),
                            // A REAL or LREAL element without the field: NaN, as for null.
                            None if matches!(value.kind.as_str(), "REAL" | "LREAL") => {
                                Ok(tr("NaN (no value)").into())
                            }
                            None => Err(tr("no field").to_owned()),
                        },
                    });
                }
                if !value.length.trim().is_empty() {
                    found.push(Found {
                        path: full_path(instance, &value.length),
                        value: Ok(list.len().to_string()),
                    });
                }
                if list.len() > 8 && count > 8 {
                    found.push(Found {
                        path: format!("{path}[…]"),
                        value: Ok(crate::i18n::format(
                            "{} elements in the answer",
                            &[&list.len().to_string()],
                        )),
                    });
                }
            }
        }
    }
    found
}

/// The local time of `zone` as seconds since 1970, on this PC: the PLC's own zone is taken as
/// the PC's.
pub fn local_seconds(zone: &str, utc: i64) -> i64 {
    match url_template::parse_zone(zone) {
        Ok(url_template::Zone::Rule(rule)) => utc + rule.offset_at(utc),
        Ok(url_template::Zone::Utc) => utc,
        _ => utc + plc_studio::visu_alarms::local_offset(),
    }
}

/// The addresses of `source` for each of its days at `utc`, with the values typed for the
/// variables and secrets; a placeholder without a value stays as it is written.
pub fn addresses(
    source: &Source,
    utc: i64,
    values: &BTreeMap<String, String>,
    secrets: &BTreeMap<String, String>,
) -> Result<Vec<String>, String> {
    let template = url_template::parse(source.url.trim())?;
    let local = local_seconds(&source.time_zone, utc);
    let typed = |map: &BTreeMap<String, String>, name: &str| {
        map.get(name.trim()).filter(|v| !v.is_empty()).cloned()
    };
    (0..source.days.max(1))
        .map(|day| {
            template
                .render(&url_template::Fill {
                    local_seconds: local,
                    day: day as i32,
                    variable: &|path| typed(values, path),
                    secret: &|name| typed(secrets, name),
                })
                .map_err(|missing| match missing {
                    url_template::Missing::Variable(path) => crate::i18n::format(
                        "Type a value for {} for the test.",
                        &[&path],
                    ),
                    url_template::Missing::Secret(name) => crate::i18n::format(
                        "Type the secret {} for the test (it is not kept).",
                        &[&name],
                    ),
                })
        })
        .collect()
}

/// The address of the first day as it looks now: the date filled in, variables and secrets
/// shown by name.
pub fn preview(source: &Source) -> Option<String> {
    let template = url_template::parse(source.url.trim()).ok()?;
    if template.is_plain() {
        return None;
    }
    let utc = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let local = local_seconds(&source.time_zone, utc);
    let shown = url_template::Template {
        pieces: template
            .pieces
            .into_iter()
            .map(|piece| match piece {
                url_template::Piece::Date { offset, format } => url_template::Piece::Text(
                    url_template::date_text(local + i64::from(offset) * 86_400, &format),
                ),
                other => other,
            })
            .collect(),
    };
    Some(shown.with_paths(str::to_owned))
}

/// Fetches `source` from this PC, with the values and secrets typed for the test; never stored.
pub fn test_fetch(
    source: &Source,
    instance: &str,
    values: &BTreeMap<String, String>,
    secrets: &BTreeMap<String, String>,
) -> Result<Tested, String> {
    let utc = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let urls = addresses(source, utc, values, secrets)?;
    let mut answers = Vec::new();
    let mut bytes = 0;
    let mut http_status = 0;
    for (day, url) in urls.iter().enumerate() {
        match fetch_one(source, url, secrets, day > 0)? {
            Some((status, size, json)) => {
                http_status = status;
                bytes += size;
                answers.push(json);
            }
            None => break,
        }
    }
    let days = answers.len();
    let json = if source.days > 1 {
        client::join_days(answers, source.join.trim())?
    } else {
        answers.pop().unwrap_or_default()
    };
    Ok(Tested {
        http_status,
        bytes,
        days: (source.days > 1).then_some(days),
        values: evaluate(source, instance, &json),
    })
}

/// One GET from this PC: the status, the size and the JSON; none for a later day the server
/// does not have yet (404).
fn fetch_one(
    source: &Source,
    url: &str,
    secrets: &BTreeMap<String, String>,
    later_day: bool,
) -> Result<Option<(u16, usize, serde_json::Value)>, String> {
    let format = crate::i18n::format;
    let mut builder = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_millis(
            source.timeout_ms.max(500) as u64
        ))
        .user_agent(concat!("Procerion-Studio/", env!("CARGO_PKG_VERSION")));
    if !source.ca_pem.trim().is_empty() {
        let certificate = reqwest::Certificate::from_pem(source.ca_pem.trim().as_bytes())
            .map_err(|e| e.to_string())?;
        builder = builder.add_root_certificate(certificate);
    }
    let client = builder.build().map_err(|e| e.to_string())?;
    let mut request = client.get(url).header("Accept", "application/json");
    for header in &source.headers {
        let value = match (&header.value, &header.secret) {
            (Some(value), _) => value.clone(),
            (None, Some(secret)) => {
                let typed = secrets
                    .get(secret.trim())
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        format(
                            "Type the secret {} for the test (it is not kept).",
                            &[secret.trim()],
                        )
                    })?;
                format!("{}{typed}", header.prefix)
            }
            (None, None) => continue,
        };
        request = request.header(header.name.trim(), value);
    }
    // Without the address in the words: it may hold a secret.
    let answer = request
        .send()
        .map_err(|e| format("No answer: {}", &[&e.without_url().to_string()]))?;
    let status = answer.status();
    if later_day && status.as_u16() == 404 {
        return Ok(None);
    }
    if status.is_redirection() {
        let location = answer
            .headers()
            .get("location")
            .and_then(|l| l.to_str().ok())
            .unwrap_or("")
            .to_owned();
        return Err(format(
            "The server sends elsewhere ({}): {}. Use that address.",
            &[&status.as_u16().to_string(), &location],
        ));
    }
    let mut body = Vec::new();
    use std::io::Read;
    answer
        .take(source.max_bytes as u64 + 1)
        .read_to_end(&mut body)
        .map_err(|e| format("The answer broke off: {}", &[&e.kind().to_string()]))?;
    if body.len() > source.max_bytes as usize {
        return Err(format(
            "The answer is bigger than {} bytes.",
            &[&source.max_bytes.to_string()],
        ));
    }
    if !status.is_success() {
        let start: String = String::from_utf8_lossy(&body).chars().take(200).collect();
        return Err(format(
            "The server answered {}: {}",
            &[&status.as_u16().to_string(), &start],
        ));
    }
    let json: serde_json::Value = serde_json::from_slice(&body)
        .map_err(|e| format("The answer is not JSON: {}", &[&e.to_string()]))?;
    Ok(Some((status.as_u16(), body.len(), json)))
}

type TestSlot = Arc<Mutex<Option<Result<Tested, String>>>>;

/// The pages of the editor.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug)]
pub enum Page {
    #[default]
    Web,
    Mqtt,
    Plc,
}

/// When the build source was read, and its declared variables.
type Declared = (std::time::Instant, Vec<(String, String)>);

/// The editor's own state.
#[derive(Default)]
pub struct View {
    selected: usize,
    broker: usize,
    remove: Option<u64>,
    /// Secrets typed for a test fetch from Studio, by name; never saved.
    test_secrets: BTreeMap<String, String>,
    /// Values typed for the variables in an address, for a test fetch.
    test_values: BTreeMap<String, String>,
    /// The custom POSIX TZ rule is being typed (the menu shows «Own rule»).
    own_zone: bool,
    test: Option<(usize, TestSlot)>,
    tested: Option<(usize, Result<Tested, String>)>,
    secret_name: String,
    secret_value: String,
    asked: Option<std::time::Instant>,
    filter: String,
    page: Page,
    /// The declared variables of the build source, read again every 2 s.
    comments: Option<Declared>,
    /// «From an example …»: the example to add once the page is drawn.
    example: Option<&'static str>,
}

impl View {
    /// Shows the last of `count` web sources (an example just added).
    pub(crate) fn select_last_source(&mut self, count: usize) {
        self.selected = count.saturating_sub(1);
        self.page = Page::Web;
    }
}

impl Studio {
    /// The menu's «Data Sources …»: makes the PLC's data sources and opens them.
    pub(super) fn begin_data_sources(&mut self, owner: Option<u64>) {
        let tr = crate::i18n::tr;
        let Some(index) = owner.and_then(|id| self.instances.iter().position(|d| d.id == id))
        else {
            self.project_message = tr("Data sources belong to a PLC: add a device first.").into();
            return;
        };
        if !self.instances[index].entry.package.programmable() {
            self.project_message =
                tr("This device runs no program of its own, so it has no data sources.").into();
            return;
        }
        let runtime = &mut self.instances[index].runtime;
        if runtime.data_sources.is_none() {
            runtime.data_sources = Some(Settings {
                program: String::new(),
                sources: vec![Source::new("Source1")],
                brokers: Vec::new(),
            });
        }
        self.select_device(owner);
        self.open(Tab::DataSources);
    }

    /// The tree row under a PLC with data sources.
    pub(super) fn data_tree_row(&mut self, ui: &mut egui::Ui, index: usize) {
        let tr = crate::i18n::tr;
        let id = self.instances[index].id;
        let Some(count) = self.instances[index]
            .runtime
            .data_sources
            .as_ref()
            .map(|s| s.sources.len() + s.brokers.len())
        else {
            return;
        };
        let selected = self.active == Tab::DataSources && self.active_device == Some(id);
        let response = crate::icon_tree_row(
            ui,
            Icon::DataSource,
            &format!("{} ({count})", tr("Data Sources")),
            selected,
        )
        .on_hover_text(tr(
            "Web services and MQTT brokers the PLC reads into its variables",
        ));
        if response.clicked() {
            self.select_device(Some(id));
            self.open(Tab::DataSources);
        }
        procerion_ui::menu::context(&response, |ui| {
            if ui.button(tr("Åpne")).clicked() {
                self.select_device(Some(id));
                self.open(Tab::DataSources);
                procerion_ui::menu::close(ui);
            }
            ui.separator();
            if ui.button(tr("Slett …")).clicked() {
                self.data_view.remove = Some(id);
                procerion_ui::menu::close(ui);
            }
        });
    }

    pub(super) fn data_dialogs(&mut self, ctx: &egui::Context) {
        let tr = crate::i18n::tr;
        let Some(id) = self.data_view.remove else {
            return;
        };
        let (mut keep, mut decided) = (true, false);
        egui::Window::new(tr("Delete the data sources")).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center())
            .collapsible(false)
            .resizable(false)
            .open(&mut keep)
            .show(ctx, |ui| {
                ui.label(tr("The PLC stops fetching them at the next build and upload. Secrets stay on the PLC."));
                crate::page::dialog_buttons(ui, |ui| {
                    if crate::page::danger(ui, true, tr("Slett")).clicked() {
                        if let Some(device) = self.instances.iter_mut().find(|d| d.id == id) {
                            device.runtime.data_sources = None;
                        }
                        if self.active == Tab::DataSources && self.active_device == Some(id) {
                            self.close(Tab::DataSources);
                        }
                        decided = true;
                    }
                    if ui.button(tr("Avbryt")).clicked() {
                        decided = true;
                    }
                });
            });
        if decided || !keep {
            self.data_view.remove = None;
        }
    }

    /// The editor: the sources, their headers and values, a test fetch from Studio, the
    /// secrets and the status on the PLC.
    pub(super) fn data_sources_ui(&mut self, ui: &mut egui::Ui) {
        let tr = crate::i18n::tr;
        let format = crate::i18n::format;
        let Some(index) = self
            .instances
            .iter()
            .position(|d| Some(d.id) == self.active_device)
        else {
            ui.label(tr("Velg en enhet i prosjekttreet."));
            return;
        };
        let mut view = std::mem::take(&mut self.data_view);
        if view
            .comments
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() >= std::time::Duration::from_secs(2))
        {
            let source = self.configured_build_source().unwrap_or_default();
            view.comments = Some((
                std::time::Instant::now(),
                crate::extension_setup::declared_variables(&source),
            ));
        }
        let declared = view
            .comments
            .as_ref()
            .map(|(_, d)| d.clone())
            .unwrap_or_default();
        let runtime = &mut self.instances[index].runtime;
        let Some(mut settings) = runtime.data_sources.clone() else {
            self.data_view = view;
            if crate::page::empty(
                ui,
                crate::icons::Icon::DataSource,
                tr("No data sources yet"),
                tr("Values from the web and from MQTT brokers go into the program's variables, and the program's values can be published."),
                Some(tr("Add data sources")),
            ) {
                self.begin_data_sources(self.active_device);
            }
            return;
        };
        let calls = runtime.task.entries();
        let instance = settings
            .instance(&calls)
            .or_else(|| calls.is_empty().then(|| runtime.task.instance.clone()))
            .unwrap_or_else(|| "Program".into());
        let mut variables: Vec<(String, String)> = runtime
            .built_variables()
            .map(|(_, list)| {
                let prefix = format!("{}.", instance.to_ascii_uppercase());
                list.iter()
                    .filter(|v| {
                        client::VALUE_TYPES.contains(&v.kind.as_str())
                            || client::is_string_type(&v.kind)
                    })
                    .map(|v| {
                        let path = if v.path.to_ascii_uppercase().starts_with(&prefix)
                            && !v.path[prefix.len()..].contains('.')
                        {
                            v.path[prefix.len()..].to_owned()
                        } else {
                            v.path.clone()
                        };
                        (path, v.kind.clone())
                    })
                    .filter(|(path, _)| {
                        let upper = path.to_ascii_uppercase();
                        !upper.starts_with("DATA_") && !upper.starts_with("MQTT_")
                    })
                    .collect()
            })
            .unwrap_or_default();
        if variables.is_empty() {
            // Not built yet: the variables the program declares, so a variable can be chosen
            // before the first build.
            variables = declared
                .into_iter()
                .filter(|(path, _)| {
                    let upper = path.to_ascii_uppercase();
                    !upper.starts_with("DATA_") && !upper.starts_with("MQTT_")
                })
                .collect();
        }
        let supported = runtime.data_sources_supported();
        let mqtt_supported = runtime.mqtt_supported();
        let mqtt_publish_supported = runtime.mqtt_publish_supported();
        let connected = runtime.connected();

        let device_name = self.instances[index].name.clone();
        crate::page::header(
            ui,
            crate::icons::Icon::DataSource,
            tr("Data Sources"),
            &device_name,
            tr("Values from the web and from MQTT brokers go into the program's variables, and the program's values can be published."),
            |_| (),
        );
        ui.horizontal(|ui| {
            ui.label(tr("Program"));
            let shown = settings.program_among(&calls).unwrap_or("").to_owned();
            egui::ComboBox::from_id_salt("data-program")
                .selected_text(if settings.program.trim().is_empty() {
                    format("{} (the first task call)", &[&shown])
                } else {
                    shown
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut settings.program,
                        String::new(),
                        tr("First task call"),
                    );
                    for call in &calls {
                        ui.selectable_value(
                            &mut settings.program,
                            call.program.clone(),
                            &call.program,
                        );
                    }
                });
            ui.label(format("Instance: {}", &[&instance]));
        });
        match supported {
            Some(false) => {
                ui.colored_label(crate::theme::warning(), tr("The connected runtime cannot fetch data sources (runtime v0.65.0 or newer)."));
            }
            None => {
                ui.weak(tr(
                    "Not connected: the build checks the runtime when it is connected.",
                ));
            }
            Some(true) => {}
        }
        for problem in settings.problems() {
            ui.colored_label(crate::theme::error(), problem);
        }
        ui.separator();
        let pages = [
            (
                Page::Web,
                format!("{} ({})", tr("Web sources"), settings.sources.len()),
            ),
            (
                Page::Mqtt,
                format!("{} ({})", tr("MQTT brokers"), settings.brokers.len()),
            ),
            (Page::Plc, tr("On the PLC").to_owned()),
        ];
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (page, label) in &pages {
                if crate::theme::panel_tab(ui, view.page == *page, label).clicked() {
                    view.page = *page;
                }
            }
        });
        ui.add_space(4.0);
        let page = view.page;
        let runtime = &mut self.instances[index].runtime;
        egui::ScrollArea::vertical()
            .id_salt(("data-page", page))
            .auto_shrink([false, false])
            .show(ui, |ui| match page {
                Page::Web => web_page(ui, &mut settings, &mut view, &variables, &instance),
                Page::Mqtt => mqtt_page(
                    ui,
                    &mut settings,
                    &mut view,
                    &variables,
                    mqtt_supported,
                    mqtt_publish_supported,
                ),
                Page::Plc => plc_page(ui, runtime, &mut view, supported, connected),
            });
        if runtime.data_sources.as_ref() != Some(&settings) {
            runtime.data_sources = Some(settings);
        }
        let example = view.example.take();
        self.data_view = view;
        if let Some(key) = example {
            self.project_message = self.apply_data_example(index, key);
        }
    }
}

/// The page of web sources: each source, its headers and values, and a test fetch from Studio.
/// The time zone of a source's dates: the PLC's own, UTC, a common one or a POSIX TZ rule.
fn zone_choice(ui: &mut egui::Ui, zone: &mut String, own: &mut bool) {
    let tr = crate::i18n::tr;
    let known = url_template::ZONES
        .iter()
        .find(|(rule, _)| zone.trim() == *rule);
    let shown = if zone.trim().is_empty() {
        tr("The PLC's own").to_owned()
    } else if let (Some((rule, places)), false) = (known, *own) {
        format!("{} ({rule})", tr(places))
    } else {
        tr("Own rule (POSIX TZ)").to_owned()
    };
    egui::ComboBox::from_id_salt("data-time-zone")
        .selected_text(shown)
        .width(320.0)
        .show_ui(ui, |ui| {
            if ui.selectable_label(zone.trim().is_empty(), tr("The PLC's own")).clicked() {
                zone.clear();
                *own = false;
            }
            for (rule, places) in url_template::ZONES {
                if ui
                    .selectable_label(!*own && zone.trim() == rule, format!("{} ({rule})", tr(places)))
                    .clicked()
                {
                    *zone = rule.to_owned();
                    *own = false;
                }
            }
            if ui.selectable_label(*own, tr("Own rule (POSIX TZ)")).clicked() {
                *own = true;
            }
        });
    if *own || (!zone.trim().is_empty() && known.is_none()) {
        ui.add(
            crate::theme::field(zone)
                .hint_text(crate::theme::hint("CET-1CEST,M3.5.0,M10.5.0/3"))
                .desired_width(232.0),
        );
        if let Err(error) = url_template::parse_zone(zone) {
            ui.colored_label(crate::theme::error(), error);
        }
    } else if zone.trim().is_empty() {
        ui.weak(tr("as the PLC's clock is set; choose a zone when the PLC runs in UTC"));
    }
}

fn web_page(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    view: &mut View,
    variables: &[(String, String)],
    instance: &str,
) {
    let tr = crate::i18n::tr;
    let format = crate::i18n::format;
    ui.label(tr("The PLC fetches these web services with GET on a thread of its own, never in a scan, and writes the JSON values into the variables. A failed fetch keeps the old values; the program sees why in the status variable."));
    // The list of sources.
    view.selected = view.selected.min(settings.sources.len().saturating_sub(1));
    ui.horizontal_wrapped(|ui| {
        for (i, source) in settings.sources.iter().enumerate() {
            if ui
                .selectable_label(view.selected == i, &source.name)
                .clicked()
            {
                view.selected = i;
            }
        }
        if settings.sources.len() < client::MAX_SOURCES && ui.button(tr("+ Source")).clicked() {
            let mut n = settings.sources.len() + 1;
            while settings
                .sources
                .iter()
                .any(|s| s.name.eq_ignore_ascii_case(&format!("Source{n}")))
            {
                n += 1;
            }
            settings.sources.push(Source::new(&format!("Source{n}")));
            view.selected = settings.sources.len() - 1;
        }
        if settings.sources.len() < client::MAX_SOURCES {
            procerion_ui::menu::button(ui, tr("From an example…"), |ui| {
                ui.set_max_width(460.0);
                ui.weak(tr("Makes the whole source, adds the library whose block takes the series, and declares and calls the blocks in the program above."));
                for example in crate::data_examples::EXAMPLES {
                    if ui
                        .button(tr(example.name))
                        .on_hover_text(tr(example.description))
                        .clicked()
                    {
                        view.example = Some(example.key);
                        procerion_ui::menu::close(ui);
                    }
                }
            });
        }
    });
    let mut remove_source = false;
    if let Some(source) = settings.sources.get_mut(view.selected) {
        egui::Grid::new("data-source").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            ui.label(tr("Name"));
            ui.horizontal(|ui| {
                ui.add(crate::theme::field(&mut source.name).desired_width(212.0));
                if ui.button(tr("Fjern …")).on_hover_text(tr("Remove this source")).clicked() {
                    remove_source = true;
                }
            });
            ui.end_row();
            ui.label(tr("Address (URL)"));
            ui.add(crate::theme::field(&mut source.url).desired_width(f32::INFINITY))
                .on_hover_text(tr("Placeholders the PLC fills in at each fetch: {date:YYYY-MM-DD} the date (also hh, mm, ss, YY), {date+1:…} tomorrow, {Variable} a variable of the program, {secret:Name} a secret on the PLC. Only in the path and the query."));
            ui.end_row();
            let template = url_template::parse(source.url.trim());
            ui.label("");
            ui.vertical(|ui| {
                match &template {
                    Err(error) => {
                        ui.colored_label(crate::theme::error(), error);
                    }
                    Ok(_) => match preview(source) {
                        Some(shown) => {
                            ui.weak(format("Now: {}", &[&shown]));
                        }
                        None => {
                            ui.weak(tr("{date:YYYY/MM-DD}, {date+1:…}, {Variable} and {secret:Name} in the address are filled in by the PLC at each fetch."));
                        }
                    },
                }
            });
            ui.end_row();
            let dated = template.as_ref().is_ok_and(|t| t.has_dates());
            if dated || source.days > 1 {
                ui.label(tr("Days"));
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut source.days).range(1..=client::MAX_DAYS as u32));
                    ui.weak(tr("in a row: each {date…} one day further for each, the answers joined into one array"));
                });
                ui.end_row();
                if source.days > 1 {
                    ui.label(tr("Join at"));
                    ui.horizontal(|ui| {
                        ui.add(
                            crate::theme::field(&mut source.join)
                                .hint_text(crate::theme::hint(tr("empty: the whole answer")))
                                .desired_width(172.0),
                        );
                        ui.weak(tr("A later day the server does not have yet (HTTP 404) is left out; the length variable says how many elements came."));
                    });
                    ui.end_row();
                }
            }
            if dated || !source.time_zone.trim().is_empty() {
                ui.label(tr("Time zone"));
                ui.horizontal(|ui| {
                    zone_choice(ui, &mut source.time_zone, &mut view.own_zone);
                });
                ui.end_row();
            }
            ui.label(tr("Interval"));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut source.interval_s).range(10..=86_400).suffix(" s"));
                ui.label(tr("Timeout"));
                ui.add(egui::DragValue::new(&mut source.timeout_ms).range(500..=60_000).suffix(" ms"));
                ui.label(tr("Largest answer"));
                let mut kib = source.max_bytes / 1024;
                if ui.add(egui::DragValue::new(&mut kib).range(1..=4096).suffix(" KiB")).changed() {
                    source.max_bytes = kib * 1024;
                }
            });
            ui.end_row();
            ui.label(tr("Program variables"));
            let [status, age, fetch] = source.control_names();
            ui.label(format("{} (INT) · {} (DINT, s) · {} (BOOL: TRUE fetches now)", &[&status, &age, &fetch]))
                .on_hover_text(tr("Status: 0 OK, 1 waiting, −1 no connection, −2 HTTP error, −3 too big, −4 not JSON, −5 value, −6 secret missing, −7 write. Age: seconds since the last good fetch, −1 before it."));
            ui.end_row();
        });
        egui::CollapsingHeader::new(tr("Own CA certificate (PEM)")).id_salt("data-ca").show(ui, |ui| {
            ui.weak(tr("Only for a server with a certificate from its own CA; otherwise the usual public roots."));
            ui.add(egui::TextEdit::multiline(&mut source.ca_pem).desired_rows(4).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
        });

        ui.add_space(6.0);
        ui.strong(tr("Request headers"));
        let mut remove_header = None;
        egui::Grid::new("data-headers")
            .num_columns(5)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                for (i, header) in source.headers.iter_mut().enumerate() {
                    ui.add(
                        crate::theme::field(&mut header.name)
                            .hint_text(crate::theme::hint("Authorization"))
                            .desired_width(152.0),
                    );
                    let mut secret = header.secret.is_some();
                    egui::ComboBox::from_id_salt(("data-header-kind", i))
                        .selected_text(if secret {
                            tr("Secret on the PLC")
                        } else {
                            tr("Value")
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut secret, false, tr("Value"));
                            ui.selectable_value(&mut secret, true, tr("Secret on the PLC"));
                        });
                    if secret && header.secret.is_none() {
                        header.secret = Some(String::new());
                        header.value = None;
                    } else if !secret && header.value.is_none() {
                        header.value = Some(String::new());
                        header.secret = None;
                        header.prefix.clear();
                    }
                    if let Some(value) = header.value.as_mut() {
                        ui.add(crate::theme::field(value).desired_width(232.0));
                        ui.label("");
                    } else if let Some(name) = header.secret.as_mut() {
                        ui.add(
                            crate::theme::field(name)
                                .hint_text(crate::theme::hint(tr("secret's name")))
                                .desired_width(232.0),
                        );
                        ui.add(
                            crate::theme::field(&mut header.prefix)
                                .hint_text(crate::theme::hint(tr("prefix, e.g. «Bearer »")))
                                .desired_width(132.0),
                        );
                    }
                    if ui.small_button("×").on_hover_text(tr("Remove")).clicked() {
                        remove_header = Some(i);
                    }
                    ui.end_row();
                }
            });
        if let Some(i) = remove_header {
            source.headers.remove(i);
        }
        if source.headers.len() < client::MAX_HEADERS && ui.button(tr("+ Header")).clicked() {
            source.headers.push(Header {
                name: String::new(),
                value: Some(String::new()),
                secret: None,
                prefix: String::new(),
            });
        }
        ui.weak(tr("A secret (an API key) is kept on the PLC only, never in the project file: give its name here and save it under «Secrets on the PLC»."));

        ui.add_space(6.0);
        ui.strong(tr("Values"));
        ui.weak(tr("JSON pointer: /data/price picks a field, /items/0 an element; empty takes the whole answer. A variable without a dot is the program's own. With elements, an array of the answer fills an array variable from index First."));
        values_grid(
            ui,
            "data-values",
            &mut source.values,
            variables,
            &mut view.filter,
        );

        // A fetch from this PC, to see the answer before the PLC fetches it.
        ui.add_space(6.0);
        ui.strong(tr("Test from Studio"));
        ui.weak(tr("Fetches the address from this PC, not from the PLC, and shows the values the PLC would write. Secrets typed here are used for this test only and never kept."));
        let secret_names: Vec<String> = source
            .headers
            .iter()
            .filter_map(|h| h.secret.clone())
            .filter(|s| !s.trim().is_empty())
            .collect();
        let variable_names: Vec<String> = url_template::parse(source.url.trim())
            .map(|t| t.variables().into_iter().map(str::to_owned).collect())
            .unwrap_or_default();
        for name in &variable_names {
            ui.horizontal(|ui| {
                ui.label(format("Value of {}", &[name]));
                let typed = view.test_values.entry(name.trim().to_owned()).or_default();
                ui.add(crate::theme::field(typed).desired_width(252.0));
            });
        }
        let secret_names: Vec<String> = secret_names
            .into_iter()
            .chain(
                url_template::parse(source.url.trim())
                    .map(|t| t.secrets().into_iter().map(str::to_owned).collect::<Vec<_>>())
                    .unwrap_or_default(),
            )
            .fold(Vec::new(), |mut all, name| {
                if !all.contains(&name) {
                    all.push(name);
                }
                all
            });
        for name in &secret_names {
            ui.horizontal(|ui| {
                ui.label(format("Secret {}", &[name]));
                let typed = view.test_secrets.entry(name.trim().to_owned()).or_default();
                ui.add(
                    crate::theme::field(typed)
                        .password(true)
                        .desired_width(252.0),
                );
            });
        }
        let running = view.test.is_some();
        if ui
            .add_enabled(
                !running,
                egui::Button::new(if running {
                    tr("Fetching…")
                } else {
                    tr("Fetch now from Studio")
                }),
            )
            .clicked()
        {
            let slot: TestSlot = Arc::new(Mutex::new(None));
            let (source, instance, values, secrets, ctx) = (
                source.clone(),
                instance.to_owned(),
                view.test_values.clone(),
                view.test_secrets.clone(),
                ui.ctx().clone(),
            );
            let out = slot.clone();
            std::thread::spawn(move || {
                let result = test_fetch(&source, &instance, &values, &secrets);
                *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
                ctx.request_repaint();
            });
            view.test = Some((view.selected, slot));
            view.tested = None;
        }
        if let Some((at, slot)) = view.test.take() {
            match slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
                Some(result) => view.tested = Some((at, result)),
                None => view.test = Some((at, slot.clone())),
            }
        }
        match view.tested.as_ref().filter(|(at, _)| *at == view.selected) {
            Some((_, Ok(tested))) => {
                ui.label(match tested.days {
                    Some(days) => format(
                        "{} of {} days · {} bytes",
                        &[&days.to_string(), &source.days.to_string(), &tested.bytes.to_string()],
                    ),
                    None => format(
                        "HTTP {} · {} bytes",
                        &[&tested.http_status.to_string(), &tested.bytes.to_string()],
                    ),
                });
                egui::Grid::new("data-tested")
                    .num_columns(2)
                    .striped(true)
                    .show(ui, |ui| {
                        for found in &tested.values {
                            ui.monospace(&found.path);
                            match &found.value {
                                Ok(text) => ui.monospace(text),
                                Err(error) => ui.colored_label(crate::theme::error(), error),
                            };
                            ui.end_row();
                        }
                    });
            }
            Some((_, Err(error))) => {
                ui.colored_label(crate::theme::error(), error);
            }
            None => {}
        }
    }
    if remove_source {
        settings.sources.remove(view.selected);
        view.selected = view.selected.saturating_sub(1);
    }
}

/// The page of MQTT brokers: the connection, the topics the PLC subscribes to and what it publishes.
fn mqtt_page(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    view: &mut View,
    variables: &[(String, String)],
    mqtt_supported: Option<bool>,
    mqtt_publish_supported: Option<bool>,
) {
    let tr = crate::i18n::tr;
    let format = crate::i18n::format;
    ui.label(tr("The PLC stays connected to each broker (MQTT 3.1.1), subscribed to its topics, and writes the values of each message into the variables. A message is JSON; a message that is not JSON is taken as text, with an empty pointer."));
    if mqtt_supported == Some(false) && !settings.brokers.is_empty() {
        ui.colored_label(crate::theme::warning(), tr("The connected runtime cannot subscribe to MQTT brokers (runtime v0.66.0 or newer)."));
    }
    view.broker = view.broker.min(settings.brokers.len().saturating_sub(1));
    ui.horizontal_wrapped(|ui| {
        for (i, broker) in settings.brokers.iter().enumerate() {
            if ui
                .selectable_label(view.broker == i, &broker.name)
                .clicked()
            {
                view.broker = i;
            }
        }
        if settings.brokers.len() < client::MAX_BROKERS
            && ui.button(tr("+ MQTT broker")).clicked()
        {
            let mut n = settings.brokers.len() + 1;
            while settings
                .brokers
                .iter()
                .any(|b| b.name.eq_ignore_ascii_case(&format!("Broker{n}")))
            {
                n += 1;
            }
            settings.brokers.push(Broker::new(&format!("Broker{n}")));
            view.broker = settings.brokers.len() - 1;
        }
    });
    let mut remove_broker = false;
    if let Some(broker) = settings.brokers.get_mut(view.broker) {
        egui::Grid::new("data-broker").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            ui.label(tr("Name"));
            ui.horizontal(|ui| {
                ui.add(crate::theme::field(&mut broker.name).desired_width(212.0));
                if ui.button(tr("Fjern …")).on_hover_text(tr("Remove this broker")).clicked() {
                    remove_broker = true;
                }
            });
            ui.end_row();
            ui.label(tr("Address"));
            ui.add(crate::theme::field(&mut broker.url).hint_text(crate::theme::hint("mqtt://broker:1883 · mqtts://broker:8883")).desired_width(f32::INFINITY));
            ui.end_row();
            ui.label(tr("User name"));
            ui.horizontal(|ui| {
                ui.add(crate::theme::field(&mut broker.username).desired_width(172.0));
                ui.label(tr("Password from the secret"));
                ui.add(crate::theme::field(&mut broker.password_secret).hint_text(crate::theme::hint(tr("secret's name"))).desired_width(172.0));
            });
            ui.end_row();
            ui.label(tr("Client id"));
            ui.add(crate::theme::field(&mut broker.client_id).hint_text(crate::theme::hint(tr("empty: the PLC makes one"))).desired_width(212.0));
            ui.end_row();
            ui.label(tr("Keepalive"));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut broker.keepalive_s).range(10..=3600).suffix(" s"));
                ui.label(tr("Timeout"));
                ui.add(egui::DragValue::new(&mut broker.timeout_ms).range(500..=60_000).suffix(" ms"));
                ui.label(tr("Largest message"));
                let mut kib = broker.max_bytes / 1024;
                if ui.add(egui::DragValue::new(&mut kib).range(1..=4096).suffix(" KiB")).changed() {
                    broker.max_bytes = kib * 1024;
                }
            });
            ui.end_row();
            ui.label(tr("Program variables"));
            let [status, age] = broker.control_names();
            ui.label(format("{} (INT) · {} (DINT, s since the last message)", &[&status, &age]))
                .on_hover_text(tr("Status: 0 OK (connected and subscribed), 1 waiting, −1 no connection, −4 neither JSON nor text, −5 value, −6 secret missing, −7 write, −8 refused by the broker. Age: seconds since the last message, −1 before it."));
            ui.end_row();
        });
        egui::CollapsingHeader::new(tr("Own CA certificate (PEM)")).id_salt("broker-ca").show(ui, |ui| {
            ui.weak(tr("Only for a broker with a certificate from its own CA; otherwise the usual public roots."));
            ui.add(egui::TextEdit::multiline(&mut broker.ca_pem).desired_rows(4).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
        });
        ui.add_space(6.0);
        ui.strong(tr("Topics"));
        ui.weak(tr("+ stands for one level of the topic, # (last) for the rest: plant/+/temperature, plant/#. QoS 1: the broker sends each message until the PLC has taken it."));
        let mut remove_topic = None;
        for (t, topic) in broker.topics.iter_mut().enumerate() {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(tr("Topic"));
                    ui.add(crate::theme::field(&mut topic.filter).desired_width(252.0));
                    egui::ComboBox::from_id_salt(("broker-qos", t))
                        .selected_text(format!("QoS {}", topic.qos))
                        .width(70.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut topic.qos, 0, "QoS 0");
                            ui.selectable_value(&mut topic.qos, 1, "QoS 1");
                        });
                    ui.label(tr("Age into"));
                    ui.add(crate::theme::field(&mut topic.age).hint_text(crate::theme::hint("DINT")).desired_width(132.0))
                        .on_hover_text(tr("Optional: a DINT that gets the seconds since this topic's last message."));
                    if ui.small_button("×").on_hover_text(tr("Remove the topic")).clicked() {
                        remove_topic = Some(t);
                    }
                });
                values_grid(ui, &format!("broker-values-{t}"), &mut topic.values, variables, &mut view.filter);
            });
        }
        if let Some(t) = remove_topic {
            broker.topics.remove(t);
        }
        if broker.topics.len() < client::MAX_TOPICS && ui.button(tr("+ Topic")).clicked() {
            broker.topics.push(Topic::new(""));
        }
        ui.add_space(6.0);
        ui.strong(tr("Publish"));
        ui.weak(tr("The PLC publishes these variables as text (a number, true/false, or the STRING itself) when they change, and all of them once after each new connection."));
        if mqtt_publish_supported == Some(false) && broker.publishes() {
            ui.colored_label(crate::theme::warning(), tr("The connected runtime cannot publish to MQTT brokers (runtime v0.67.0 or newer)."));
        }
        ui.horizontal(|ui| {
            ui.label(tr("Status topic"));
            ui.add(crate::theme::field(&mut broker.status_topic).hint_text(crate::theme::hint("plc/status")).desired_width(212.0))
                .on_hover_text(tr("Optional: the PLC keeps «online» here while connected, and the broker puts «offline» here when the connection is lost (retained)."));
        });
        publish_grid(ui, &mut broker.publish, variables, &mut view.filter);
    }
    if remove_broker {
        settings.brokers.remove(view.broker);
        view.broker = view.broker.saturating_sub(1);
    }
}

/// The page on the PLC: the status of the sources and the secrets.
fn plc_page(
    ui: &mut egui::Ui,
    runtime: &mut crate::runtime::RuntimePanel,
    view: &mut View,
    supported: Option<bool>,
    connected: bool,
) {
    let tr = crate::i18n::tr;
    if supported == Some(true) && connected {
        let due = view
            .asked
            .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(5));
        if due && !runtime.busy() {
            view.asked = Some(std::time::Instant::now());
            if runtime.data_answers.secrets.is_none() || runtime.data_answers.stale {
                // The secrets first; the status a second later.
                runtime.data_answers.stale = false;
                view.asked =
                    Some(std::time::Instant::now() - std::time::Duration::from_secs(4));
                let _ = runtime.data_request(client::SECRET_LIST_METHOD, serde_json::json!({}));
            } else {
                let _ = runtime.data_request(client::STATUS_METHOD, serde_json::json!({}));
            }
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(1));
        match &runtime.data_answers.status {
            Some(Ok(status)) if !status.configured => {
                ui.weak(tr("The PLC has no data sources yet: build and upload."));
            }
            Some(Ok(status)) => {
                if let Some(message) = &status.message {
                    ui.colored_label(crate::theme::warning(), message);
                }
                egui::Grid::new("data-status")
                    .num_columns(5)
                    .striped(true)
                    .show(ui, |ui| {
                        for header in [
                            "Source",
                            "Status",
                            "Last good fetch",
                            "HTTP",
                            "Fetches · messages",
                        ] {
                            crate::theme::column(ui, tr(header));
                        }
                        ui.end_row();
                        for source in &status.sources {
                            ui.label(&source.name);
                            let text =
                                format!("{} {}", source.status, tr(status_text(source.status)));
                            let shown = if source.status < 0 {
                                ui.colored_label(crate::theme::error(), text)
                            } else {
                                ui.label(text)
                            };
                            if !source.message.is_empty() {
                                shown.on_hover_text(&source.message);
                            }
                            ui.label(
                                source
                                    .last_ok_ms
                                    .map(plc_studio::visu_alarms::local_text_of)
                                    .unwrap_or_else(|| "—".into()),
                            );
                            ui.label(
                                source
                                    .http_status
                                    .map(|s| s.to_string())
                                    .unwrap_or_else(|| "—".into()),
                            );
                            ui.label(source.fetches.to_string());
                            ui.end_row();
                        }
                    });
            }
            Some(Err(error)) => {
                ui.colored_label(crate::theme::error(), error);
            }
            None => {}
        }
    } else if supported == Some(false) {
        ui.weak(tr(
            "The connected runtime cannot fetch data sources (runtime v0.65.0 or newer).",
        ));
    } else {
        ui.weak(tr(
            "Connect to the PLC to see the status of its data sources and its secrets.",
        ));
    }

    ui.add_space(6.0);
    ui.strong(tr("Secrets on the PLC"));
    ui.weak(tr("Kept in a file only the runtime can read; Studio can set and remove them but never read them back."));
    if let Some(Ok(names)) = &runtime.data_answers.secrets {
        let mut remove = None;
        for name in names {
            ui.horizontal(|ui| {
                ui.monospace(name);
                if ui.small_button(tr("Remove")).clicked() {
                    remove = Some(name.clone());
                }
            });
        }
        if let Some(name) = remove {
            runtime.data_answers.setting = Some((name.clone(), true));
            if let Err(error) = runtime.data_request(
                client::SECRET_SET_METHOD,
                serde_json::json!({"name": name, "value": ""}),
            ) {
                runtime.data_answers.setting = None;
                runtime.data_answers.message = error;
            }
        }
    } else if let Some(Err(error)) = &runtime.data_answers.secrets {
        ui.colored_label(crate::theme::error(), error);
    }
    ui.horizontal(|ui| {
        ui.label(tr("Name"));
        ui.add(crate::theme::field(&mut view.secret_name).desired_width(152.0));
        ui.label(tr("Value"));
        ui.add(crate::theme::field(&mut view.secret_value).password(true).desired_width(252.0));
        let ready = supported == Some(true)
            && connected
            && client::valid_name(view.secret_name.trim())
            && !view.secret_value.is_empty()
            && view.secret_value.len() <= client::MAX_SECRET_BYTES;
        if ui.add_enabled(ready, egui::Button::new(tr("Save on the PLC"))).clicked() {
            let name = view.secret_name.trim().to_owned();
            runtime.data_answers.setting = Some((name.clone(), false));
            let params = serde_json::json!({"name": name, "value": std::mem::take(&mut view.secret_value)});
            if let Err(error) = runtime.data_request(client::SECRET_SET_METHOD, params) {
                runtime.data_answers.setting = None;
                runtime.data_answers.message = error;
            }
        }
    });
    if !runtime.data_answers.message.is_empty() {
        ui.label(&runtime.data_answers.message);
    }
}

/// A variable's name with «…» to choose among the built program's variables.
fn variable_picker(
    ui: &mut egui::Ui,
    variables: &[(String, String)],
    filter: &mut String,
    path: &mut String,
    kind: &mut String,
) {
    let tr = crate::i18n::tr;
    ui.add(crate::theme::field(path).desired_width(172.0));
    procerion_ui::menu::button(ui, "…", |ui| {
        if variables.is_empty() {
            ui.label(tr("Build first to choose among the program's variables."));
            return;
        }
        ui.add(crate::theme::field(filter).hint_text(crate::theme::hint(tr("Search the variables"))));
        let wanted = filter.to_ascii_lowercase();
        egui::ScrollArea::vertical()
            .max_height(300.0)
            .show(ui, |ui| {
                for (name, of) in variables
                    .iter()
                    .filter(|(p, _)| p.to_ascii_lowercase().contains(&wanted))
                    .take(300)
                {
                    if ui.button(format!("{name} : {of}")).clicked() {
                        *path = name.clone();
                        *kind = of.clone();
                        procerion_ui::menu::close(ui);
                    }
                }
            });
    });
}

/// The variables a broker publishes, with «+ Publish».
fn publish_grid(
    ui: &mut egui::Ui,
    items: &mut Vec<client::MqttPublish>,
    variables: &[(String, String)],
    filter: &mut String,
) {
    let tr = crate::i18n::tr;
    let mut remove = None;
    if !items.is_empty() {
        egui::Grid::new("broker-publish")
            .num_columns(8)
            .spacing([8.0, 4.0])
            .striped(true)
            .show(ui, |ui| {
                for header in [
                    "Topic",
                    "Variable",
                    "Type",
                    "At most every",
                    "Again every",
                    "QoS",
                    "Retain",
                    "",
                ] {
                    crate::theme::column(ui, tr(header));
                }
                ui.end_row();
                for (i, item) in items.iter_mut().enumerate() {
                    ui.add(
                        crate::theme::field(&mut item.topic)
                            .hint_text(crate::theme::hint("plc/pump"))
                            .desired_width(172.0),
                    );
                    ui.horizontal(|ui| {
                        variable_picker(ui, variables, filter, &mut item.path, &mut item.kind);
                    });
                    egui::ComboBox::from_id_salt(("publish-type", i))
                        .selected_text(&item.kind)
                        .width(80.0)
                        .show_ui(ui, |ui| {
                            for kind in client::VALUE_TYPES.iter().chain(["STRING"].iter()) {
                                ui.selectable_value(&mut item.kind, (*kind).to_owned(), *kind);
                            }
                        });
                    ui.add(
                        egui::DragValue::new(&mut item.min_interval_ms)
                            .range(100..=3_600_000)
                            .suffix(" ms"),
                    )
                    .on_hover_text(tr("A changed value is published at most this often."));
                    ui.add(
                        egui::DragValue::new(&mut item.every_s)
                            .range(0..=86_400)
                            .suffix(" s"),
                    )
                    .on_hover_text(tr(
                        "0: only when it changes; otherwise also this often without a change.",
                    ));
                    egui::ComboBox::from_id_salt(("publish-qos", i))
                        .selected_text(format!("QoS {}", item.qos))
                        .width(70.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut item.qos, 0, "QoS 0");
                            ui.selectable_value(&mut item.qos, 1, "QoS 1");
                        });
                    ui.checkbox(&mut item.retain, "").on_hover_text(tr(
                        "The broker keeps the last value for those who subscribe later.",
                    ));
                    if ui.small_button("×").on_hover_text(tr("Remove")).clicked() {
                        remove = Some(i);
                    }
                    ui.end_row();
                }
            });
    }
    if let Some(i) = remove {
        items.remove(i);
    }
    if items.len() < client::MAX_PUBLISH && ui.button(tr("+ Publish")).clicked() {
        items.push(client::MqttPublish {
            topic: String::new(),
            path: String::new(),
            kind: "REAL".into(),
            min_interval_ms: 1000,
            every_s: 0,
            qos: 0,
            retain: false,
        });
    }
}

/// The grid of values (a source's or a topic's) with the variable picker and «+ Value».
fn values_grid(
    ui: &mut egui::Ui,
    id: &str,
    values: &mut Vec<SourceValue>,
    variables: &[(String, String)],
    filter: &mut String,
) {
    let tr = crate::i18n::tr;
    let mut remove_value = None;
    egui::Grid::new(id)
        .num_columns(8)
        .spacing([8.0, 4.0])
        .striped(true)
        .show(ui, |ui| {
            for header in [
                "JSON pointer",
                "Variable",
                "Type",
                "Elements",
                "First",
                "Field",
                "Length into",
                "",
            ] {
                crate::theme::column(ui, tr(header));
            }
            ui.end_row();
            for (i, value) in values.iter_mut().enumerate() {
                ui.add(
                    crate::theme::field(&mut value.pointer)
                        .hint_text(crate::theme::hint("/price"))
                        .desired_width(162.0),
                );
                ui.horizontal(|ui| {
                    variable_picker(ui, variables, filter, &mut value.path, &mut value.kind);
                });
                egui::ComboBox::from_id_salt((id, "type", i))
                    .selected_text(&value.kind)
                    .width(80.0)
                    .show_ui(ui, |ui| {
                        for kind in client::VALUE_TYPES.iter().chain(["STRING"].iter()) {
                            ui.selectable_value(&mut value.kind, (*kind).to_owned(), *kind);
                        }
                    });
                let mut count = value.count.unwrap_or(0);
                if ui
                    .add(egui::DragValue::new(&mut count).range(0..=client::MAX_COUNT))
                    .on_hover_text(tr("0: one value; more: that many elements of an array"))
                    .changed()
                {
                    value.count = (count > 0).then_some(count);
                }
                if value.count.is_some() {
                    ui.add(egui::DragValue::new(&mut value.first).range(-32768..=32767));
                    ui.add(
                        crate::theme::field(&mut value.field)
                            .hint_text(crate::theme::hint("/price"))
                            .desired_width(102.0),
                    );
                    ui.add(
                        crate::theme::field(&mut value.length)
                            .hint_text(crate::theme::hint("DINT"))
                            .desired_width(122.0),
                    );
                } else {
                    value.first = 0;
                    value.field.clear();
                    value.length.clear();
                    ui.label("");
                    ui.label("");
                    ui.label("");
                }
                if ui.small_button("×").on_hover_text(tr("Remove")).clicked() {
                    remove_value = Some(i);
                }
                ui.end_row();
            }
        });
    if let Some(i) = remove_value {
        values.remove(i);
    }
    ui.horizontal(|ui| {
        if values.len() < client::MAX_VALUES && ui.button(tr("+ Value")).clicked() {
            values.push(new_value());
        }
        if values.len() + 3 <= client::MAX_VALUES {
            series_menu(ui, id, values, variables);
        }
    });
}

/// What «Add series …» asks for, kept between frames.
#[derive(Clone)]
struct SeriesForm {
    /// A time series (FB_TIME_SERIES) or price periods (FB_PRICE_SERIES).
    time: bool,
    instance: String,
    array: String,
    start: String,
    end: String,
    price: String,
    times: String,
    time_field: String,
    values: String,
    value_field: String,
}

impl Default for SeriesForm {
    fn default() -> Self {
        SeriesForm {
            time: true,
            instance: "Prices".into(),
            array: String::new(),
            start: "/time_start".into(),
            end: "/time_end".into(),
            price: "/NOK_per_kWh".into(),
            times: "/hourly/time".into(),
            time_field: String::new(),
            values: "/hourly/temperature_2m".into(),
            value_field: String::new(),
        }
    }
}

/// The periods an FB_PRICE_SERIES of the energy price library holds.
pub const SERIES_PERIODS: u32 = 192;

/// The four values that fill an FB_PRICE_SERIES instance from an array of the answer: the start,
/// end and price of each element (times become seconds since 1970 in UTC in the LINT arrays),
/// and the number of elements into `Count`.
pub fn price_series_values(
    instance: &str,
    array: &str,
    start: &str,
    end: &str,
    price: &str,
) -> Vec<SourceValue> {
    let instance = instance.trim();
    let value = |member: &str, kind: &str, field: &str, length: String| SourceValue {
        pointer: array.trim().to_owned(),
        path: format!("{instance}.{member}"),
        kind: kind.into(),
        count: Some(SERIES_PERIODS),
        first: 1,
        field: field.trim().to_owned(),
        length,
    };
    vec![
        value("StartTime", "LINT", start, format!("{instance}.Count")),
        value("EndTime", "LINT", end, String::new()),
        value("Price", "REAL", price, String::new()),
    ]
}

/// The points an FB_TIME_SERIES of the data series library holds.
pub const SERIES_POINTS: u32 = 192;

/// The three values that fill an FB_TIME_SERIES instance: the time of each point (seconds since
/// 1970 in UTC in the LINT array, with the number of elements into `Count`) and its value (REAL;
/// null or a missing field is NaN, no value). Times and values come from one array of objects
/// (the same array, a field each) or from two parallel arrays (empty fields).
pub fn time_series_values(
    instance: &str,
    times: &str,
    time_field: &str,
    values: &str,
    value_field: &str,
) -> Vec<SourceValue> {
    let instance = instance.trim();
    let value = |pointer: &str, member: &str, kind: &str, field: &str, length: String| SourceValue {
        pointer: pointer.trim().to_owned(),
        path: format!("{instance}.{member}"),
        kind: kind.into(),
        count: Some(SERIES_POINTS),
        first: 1,
        field: field.trim().to_owned(),
        length,
    };
    vec![
        value(times, "Times", "LINT", time_field, format!("{instance}.Count")),
        value(values, "Values", "REAL", value_field, String::new()),
    ]
}

/// The FB_PRICE_SERIES instances among the built variables (they have StartTime[1] as LINT).
pub fn series_instances(variables: &[(String, String)]) -> Vec<String> {
    instances_with(variables, ".STARTTIME[1]")
}

/// The FB_TIME_SERIES instances among the built variables (they have Times[1] as LINT).
pub fn time_series_instances(variables: &[(String, String)]) -> Vec<String> {
    instances_with(variables, ".TIMES[1]")
}

fn instances_with(variables: &[(String, String)], member: &str) -> Vec<String> {
    let mut found: Vec<String> = variables
        .iter()
        .filter(|(path, kind)| {
            kind == "LINT"
                && path.len() > member.len()
                && path.is_char_boundary(path.len() - member.len())
                && path[path.len() - member.len()..].eq_ignore_ascii_case(member)
        })
        .map(|(path, _)| path[..path.len() - member.len()].to_owned())
        .collect();
    found.dedup();
    found
}

fn series_menu(
    ui: &mut egui::Ui,
    id: &str,
    values: &mut Vec<SourceValue>,
    variables: &[(String, String)],
) {
    let tr = crate::i18n::tr;
    let key = egui::Id::unique((id, "price-series"));
    procerion_ui::menu::button(ui, tr("Add series…"), |ui| {
        let mut form: SeriesForm = ui.data(|d| d.get_temp(key)).unwrap_or_default();
        ui.set_max_width(440.0);
        ui.horizontal(|ui| {
            ui.radio_value(&mut form.time, true, tr("Time series"));
            ui.radio_value(&mut form.time, false, tr("Price periods"));
        });
        if form.time {
            ui.weak(tr("Fills an FB_TIME_SERIES of the Data Series library: the time and value of each point (up to 192), and Count from the number of points. Weather, pollen, tide and other forecasts or measurements. A time such as 2026-12-22T11:00:00Z, or a Unix time, becomes seconds since 1970 in UTC; null or a missing field is no value."));
            if form.instance == "Prices" {
                form.instance = "Temperature".into();
            }
            egui::Grid::new((id, "time-series-grid"))
                .num_columns(3)
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    ui.label(tr("Instance"));
                    ui.horizontal(|ui| {
                        ui.add(crate::theme::field(&mut form.instance).desired_width(172.0));
                        let found = time_series_instances(variables);
                        if !found.is_empty() {
                            procerion_ui::menu::button(ui, "…", |ui| {
                                for name in found {
                                    if ui.button(&name).clicked() {
                                        form.instance = name;
                                        procerion_ui::menu::close(ui);
                                    }
                                }
                            });
                        }
                    });
                    ui.label("");
                    ui.end_row();
                    ui.label("");
                    ui.weak(tr("Array (JSON pointer)"));
                    ui.weak(tr("Field in each element"));
                    ui.end_row();
                    ui.label(tr("Times"));
                    ui.add(crate::theme::field(&mut form.times).hint_text(crate::theme::hint(tr("empty: the whole answer"))).desired_width(172.0));
                    ui.add(crate::theme::field(&mut form.time_field).hint_text(crate::theme::hint("/time")).desired_width(132.0));
                    ui.end_row();
                    ui.label(tr("Values"));
                    ui.add(crate::theme::field(&mut form.values).hint_text(crate::theme::hint(tr("empty: the whole answer"))).desired_width(172.0));
                    ui.add(crate::theme::field(&mut form.value_field).hint_text(crate::theme::hint("/value")).desired_width(132.0));
                    ui.end_row();
                });
            ui.weak(tr("One array of objects: the same array twice, with a field each. Two parallel arrays: fields empty."));
            let ready = !form.instance.trim().is_empty() && values.len() + 2 <= client::MAX_VALUES;
            if ui.add_enabled(ready, egui::Button::new(tr("Add"))).clicked() {
                values.extend(time_series_values(
                    &form.instance,
                    &form.times,
                    &form.time_field,
                    &form.values,
                    &form.value_field,
                ));
                procerion_ui::menu::close(ui);
            }
            ui.data_mut(|d| d.insert_temp(key, form));
            return;
        }
        ui.weak(tr("Fills an FB_PRICE_SERIES of the Energy Prices library: the start, end and price of each element of an array in the answer (up to 192), and Count from the number of elements. A time such as 2026-12-09T13:00:00+01:00 becomes seconds since 1970 in UTC."));
        egui::Grid::new((id, "price-series-grid"))
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                ui.label(tr("Instance"));
                ui.horizontal(|ui| {
                    ui.add(crate::theme::field(&mut form.instance).desired_width(172.0));
                    let found = series_instances(variables);
                    if !found.is_empty() {
                        procerion_ui::menu::button(ui, "…", |ui| {
                            for name in found {
                                if ui.button(&name).clicked() {
                                    form.instance = name;
                                    procerion_ui::menu::close(ui);
                                }
                            }
                        });
                    }
                });
                ui.end_row();
                ui.label(tr("Array (JSON pointer)"));
                ui.add(
                    crate::theme::field(&mut form.array)
                        .hint_text(crate::theme::hint(tr("empty: the whole answer")))
                        .desired_width(172.0),
                );
                ui.end_row();
                ui.label(tr("Start field"));
                ui.add(crate::theme::field(&mut form.start).desired_width(172.0));
                ui.end_row();
                ui.label(tr("End field"));
                ui.add(crate::theme::field(&mut form.end).desired_width(172.0));
                ui.end_row();
                ui.label(tr("Price field"));
                ui.add(crate::theme::field(&mut form.price).desired_width(172.0));
                ui.end_row();
            });
        let ready = !form.instance.trim().is_empty()
            && !form.start.trim().is_empty()
            && !form.end.trim().is_empty()
            && !form.price.trim().is_empty();
        if ui.add_enabled(ready, egui::Button::new(tr("Add"))).clicked() {
            values.extend(price_series_values(
                &form.instance,
                &form.array,
                &form.start,
                &form.end,
                &form.price,
            ));
            procerion_ui::menu::close(ui);
        }
        ui.data_mut(|d| d.insert_temp(key, form));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_series_is_four_values_into_the_instance() {
        let values = price_series_values(" Prices ", "/data", "/start", "/end", "/price");
        assert_eq!(values.len(), 3);
        assert_eq!(values[0].path, "Prices.StartTime");
        assert_eq!(values[0].kind, "LINT");
        assert_eq!(values[0].count, Some(SERIES_PERIODS));
        assert_eq!(values[0].first, 1);
        assert_eq!(values[0].field, "/start");
        assert_eq!(values[0].length, "Prices.Count");
        assert_eq!(values[1].path, "Prices.EndTime");
        assert_eq!(values[1].length, "");
        assert_eq!(values[2].path, "Prices.Price");
        assert_eq!(values[2].kind, "REAL");
        assert!(values.iter().all(|v| v.pointer == "/data"));
        // The runtime takes them as they are.
        let mut source = Source::new("Spot");
        source.url = "https://example.invalid/prices".into();
        source.values = values;
        let settings = Settings {
            program: String::new(),
            sources: vec![source],
            brokers: Vec::new(),
        };
        settings.setup("MainInstance").unwrap();

        let variables = vec![
            ("Prices.STARTTIME[1]".to_owned(), "LINT".to_owned()),
            ("Prices.STARTTIME[2]".to_owned(), "LINT".to_owned()),
            ("GVL.Other.StartTime[1]".to_owned(), "LINT".to_owned()),
            ("Wrong.StartTime[1]".to_owned(), "DINT".to_owned()),
        ];
        assert_eq!(series_instances(&variables), vec!["Prices", "GVL.Other"]);
    }

    #[test]
    fn a_time_fits_an_integer_variable_as_seconds_since_1970() {
        let time = serde_json::json!("2026-12-09T00:00:00+01:00");
        assert_eq!(describe("LINT", &time).unwrap(), "1796770800");
        assert_eq!(describe("DINT", &time).unwrap(), "1796770800");
        assert!(describe("INT", &time).is_err());
        assert!(describe("REAL", &time).is_err());
    }

    fn sample() -> Settings {
        let mut source = Source::new("Spot-price");
        source.url = "https://example.invalid/prices".into();
        source.headers.push(Header {
            name: "Authorization".into(),
            value: None,
            secret: Some("prices".into()),
            prefix: "Bearer ".into(),
        });
        source.values = vec![
            SourceValue {
                pointer: "/now".into(),
                path: "Price".into(),
                kind: "REAL".into(),
                count: None,
                first: 0,
                field: String::new(),
                length: String::new(),
            },
            SourceValue {
                pointer: "/hours".into(),
                path: "GVL.Prices".into(),
                kind: "REAL".into(),
                count: Some(24),
                first: 0,
                field: "/price".into(),
                length: "Hours".into(),
            },
        ];
        Settings {
            program: String::new(),
            sources: vec![source],
            brokers: Vec::new(),
        }
    }

    fn with_broker() -> Settings {
        let mut settings = sample();
        let mut broker = Broker::new("Home");
        broker.url = "mqtt://192.168.1.10".into();
        broker.username = "plc".into();
        broker.password_secret = "mqtt-pass".into();
        broker.ca_pem = "-----BEGIN CERTIFICATE-----\nx\n-----END CERTIFICATE-----".into();
        broker.topics = vec![Topic {
            filter: "home/+/temp".into(),
            qos: 1,
            age: "TempAge".into(),
            values: vec![SourceValue {
                pointer: "/t".into(),
                path: "Outdoor".into(),
                kind: "REAL".into(),
                count: None,
                first: 0,
                field: String::new(),
                length: String::new(),
            }],
        }];
        settings.brokers.push(broker);
        settings
    }

    /// Studio 0.999.254: what a broker publishes goes under the instance, a publishing broker
    /// needs no topic, and a runtime that cannot publish stops the build.
    #[test]
    fn a_broker_publishes_variables_under_the_instance() {
        let mut settings = with_broker();
        let broker = &mut settings.brokers[0];
        broker.topics.clear();
        broker.status_topic = " plc/status ".into();
        broker.publish.push(client::MqttPublish {
            topic: "plc/pump".into(),
            path: "Pump".into(),
            kind: "BOOL".into(),
            min_interval_ms: 1000,
            every_s: 60,
            qos: 1,
            retain: true,
        });
        assert!(settings.brokers[0].publishes());
        assert!(settings.problems().is_empty(), "{:?}", settings.problems());
        let setup: client::DataSetup =
            serde_json::from_str(&settings.setup("MainInstance").unwrap()).unwrap();
        assert_eq!(setup.mqtt[0].publish[0].path, "MainInstance.Pump");
        assert_eq!(setup.mqtt[0].status_topic, "plc/status");
        let mut wrong = settings.clone();
        wrong.brokers[0].publish[0].topic = "plc/#".into();
        assert!(!wrong.problems().is_empty());
        let mut panel = crate::runtime::RuntimePanel::default();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
        let catalog = plc_catalog::RuntimeCatalog::discover(&root);
        panel.select(
            catalog
                .packages
                .iter()
                .find(|p| p.id == "org.procerion.runtime")
                .unwrap()
                .clone(),
        );
        panel.data_sources = Some(settings);
        let mut snapshot: plc_runtime_client::Snapshot = serde_json::from_value(serde_json::json!({
            "version": "procerion-runtime 0.66.0", "state": "RUNNING", "test_server": false,
            "capabilities": {"status": true, "start_stop": true, "deploy": true, "debug": false, "data_sources": true, "mqtt": true},
        }))
        .unwrap();
        panel.snapshot = Some(snapshot.clone());
        assert!(panel
            .data_sources_file_for_test()
            .unwrap_err()
            .contains("publish"));
        snapshot.capabilities.mqtt_publish = true;
        panel.snapshot = Some(snapshot);
        assert!(panel.data_sources_file_for_test().unwrap().is_some());
    }

    /// Studio 0.999.253: a broker gives its control variables, its topics with the paths under
    /// the instance, and the password's secret by name only.
    #[test]
    fn a_broker_is_set_up_with_its_topics_and_variables() {
        let settings = with_broker();
        assert!(settings.problems().is_empty(), "{:?}", settings.problems());
        let text = settings.setup("MainInstance").unwrap();
        let setup: client::DataSetup = serde_json::from_str(&text).unwrap();
        setup.check().unwrap();
        let broker = &setup.mqtt[0];
        assert_eq!(broker.control.status, "MainInstance.Mqtt_Home_Status");
        assert_eq!(broker.control.age, "MainInstance.Mqtt_Home_Age");
        assert_eq!(broker.password_secret.as_deref(), Some("mqtt-pass"));
        assert_eq!(broker.topics[0].age, "MainInstance.TempAge");
        assert_eq!(broker.topics[0].values[0].path, "MainInstance.Outdoor");
        let declared = settings.declarations().unwrap();
        assert!(
            declared.contains("Mqtt_Home_Status : INT; Mqtt_Home_Age : DINT;"),
            "{declared}"
        );
        // The name is the runtime's for sources and brokers alike.
        let mut clash = with_broker();
        clash.brokers[0].name = "spot-price".into();
        assert!(
            clash.problems().iter().any(|p| p.contains("more than one")),
            "{:?}",
            clash.problems()
        );
        let mut broken = with_broker();
        broken.brokers[0].topics[0].filter = "home/#/x".into();
        assert!(broken.problems().iter().any(|p| p.contains("filter")));
        // Brokers alone are data sources too.
        let mut only = with_broker();
        only.sources.clear();
        assert!(!only.is_empty() && only.problems().is_empty());
    }

    #[test]
    fn the_setup_names_the_control_variables_and_the_paths_under_the_instance() {
        let settings = sample();
        assert!(settings.problems().is_empty(), "{:?}", settings.problems());
        let text = settings.setup("MainInstance").unwrap();
        let setup: client::DataSetup = serde_json::from_str(&text).unwrap();
        setup.check().unwrap();
        let source = &setup.http[0];
        assert_eq!(source.control.status, "MainInstance.Data_Spot_price_Status");
        assert_eq!(source.control.fetch, "MainInstance.Data_Spot_price_Fetch");
        assert_eq!(source.values[0].path, "MainInstance.Price");
        assert_eq!(source.values[1].path, "GVL.Prices");
        assert_eq!(source.values[1].length, "MainInstance.Hours");
        assert_eq!(source.headers[0].secret.as_deref(), Some("prices"));
        assert!(!text.contains("Bearer x"));
    }

    #[test]
    fn the_control_variables_go_into_the_program_on_its_declarations_line() {
        let settings = sample();
        let source = "PROGRAM Main\nVAR\n  Price : REAL;\nEND_VAR\nPrice := Price;\nEND_PROGRAM\n";
        let out = settings.inject(source, "Main").unwrap();
        assert_eq!(out.lines().count(), source.lines().count());
        assert!(out.contains("END_VAR VAR Data_Spot_price_Status : INT; Data_Spot_price_Age : DINT; Data_Spot_price_Fetch : BOOL; END_VAR"));
    }

    #[test]
    fn names_that_clash_or_break_the_rules_are_problems() {
        let mut settings = sample();
        settings.sources.push(Source {
            name: "Spot_price".into(),
            ..settings.sources[0].clone()
        });
        assert!(settings
            .problems()
            .iter()
            .any(|p| p.contains("same variable names")));
        settings.sources[1].name = "Strøm".into();
        assert!(!settings.problems().is_empty());
        settings.sources.truncate(1);
        settings.sources[0].values.clear();
        assert!(!settings.problems().is_empty());
    }

    #[test]
    fn a_test_answer_is_judged_as_the_runtime_would_write_it() {
        let settings = sample();
        let json = serde_json::json!({"now": 1.25, "hours": [{"price": 1}, {"price": "2.5"}, {"nothing": 0}]});
        let found = evaluate(&settings.sources[0], "Main", &json);
        assert_eq!(
            found[0],
            Found {
                path: "Main.Price".into(),
                value: Ok("1.25".into())
            }
        );
        assert_eq!(found[1].value, Ok("1".into()));
        assert_eq!(found[2].value, Ok("2.5".into()));
        // A REAL element without the field is no value, NaN, as the runtime (v0.94.0) writes it.
        assert!(found[3].value.as_ref().unwrap().contains("NaN"), "{:?}", found[3]);
        assert_eq!(
            found[4],
            Found {
                path: "Main.Hours".into(),
                value: Ok("3".into())
            }
        );
        assert!(describe("INT", &serde_json::json!(40000)).is_err());
        assert_eq!(describe("BOOL", &serde_json::json!(1)), Ok("TRUE".into()));
        assert!(describe("DINT", &serde_json::json!(1.5)).is_err());
    }

    #[test]
    fn the_settings_survive_the_project_file() {
        #[derive(Serialize, Deserialize)]
        struct Holder {
            data_sources: Settings,
        }
        let settings = with_broker();
        let text = toml::to_string(&Holder {
            data_sources: settings.clone(),
        })
        .unwrap();
        let back: Holder = toml::from_str(&text).unwrap();
        assert_eq!(back.data_sources, settings);
    }

    /// The build carries `datasources.json` for the Procerion runtime only, and stops against
    /// one that cannot fetch.
    #[test]
    fn the_build_takes_the_data_sources_for_a_runtime_that_fetches_them() {
        let mut panel = crate::runtime::RuntimePanel::default();
        panel.data_sources = Some(sample());
        assert!(
            panel.data_sources_file_for_test().is_err(),
            "not for another runtime"
        );
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
        let catalog = plc_catalog::RuntimeCatalog::discover(&root);
        panel.select(
            catalog
                .packages
                .iter()
                .find(|p| p.id == "org.procerion.runtime")
                .unwrap()
                .clone(),
        );
        let (name, text) = panel.data_sources_file_for_test().unwrap().unwrap();
        assert_eq!(name, client::FILE);
        let instance = panel.task.instance.clone();
        assert!(
            text.contains(&format!("{instance}.Data_Spot_price_Age")),
            "{text}"
        );
        let snapshot = |data: bool| -> plc_runtime_client::Snapshot {
            serde_json::from_value(serde_json::json!({
                "version": "procerion-runtime 0.64.0", "state": "RUNNING", "test_server": false,
                "capabilities": {"status": true, "start_stop": true, "deploy": true, "debug": false, "data_sources": data},
            }))
            .unwrap()
        };
        panel.snapshot = Some(snapshot(false));
        assert!(panel
            .data_sources_file_for_test()
            .unwrap_err()
            .contains("0.64.0"));
        panel.snapshot = Some(snapshot(true));
        assert!(panel.data_sources_file_for_test().unwrap().is_some());
        // Brokers need a runtime that subscribes (v0.66.0).
        panel.data_sources = Some(with_broker());
        assert!(panel
            .data_sources_file_for_test()
            .unwrap_err()
            .contains("MQTT"));
        let mut newer = snapshot(true);
        newer.capabilities.mqtt = true;
        panel.snapshot = Some(newer);
        let (_, text) = panel.data_sources_file_for_test().unwrap().unwrap();
        assert!(text.contains("Mqtt_Home_Status"), "{text}");
        // An address with placeholders needs a runtime that fills them in (v0.93.0).
        let mut dated = sample();
        dated.sources[0].url = "https://example.invalid/prices/{date:YYYY/MM-DD}_{Area}.json".into();
        dated.sources[0].days = 2;
        panel.data_sources = Some(dated);
        assert!(panel
            .data_sources_file_for_test()
            .unwrap_err()
            .contains("v0.93.0"));
        let mut newest = snapshot(true);
        newest.capabilities.url_templates = true;
        panel.snapshot = Some(newest);
        let (_, text) = panel.data_sources_file_for_test().unwrap().unwrap();
        assert!(
            text.contains(&format!("_{{{instance}.Area}}.json")) && text.contains("\"days\": 2"),
            "{text}"
        );
        panel.data_sources = Some(Settings::default());
        assert_eq!(panel.data_sources_file_for_test().unwrap(), None);
    }

    /// Studio 0.999.338: the address takes the date, a variable and a secret; the test from
    /// Studio fetches two days, the second one missing (404), and joins them like the PLC.
    #[test]
    fn a_test_fetch_fills_in_the_address_and_joins_the_days() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for answer in [
                Some(r#"[{"p": 1.5}, {"p": 2.5}]"#),
                Some(r#"[{"p": 3.5}]"#),
                Some(r#"[{"p": 0.5}]"#),
                None,
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut buffer = [0u8; 2048];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = stream.read(&mut buffer).unwrap();
                    request.extend_from_slice(&buffer[..n]);
                }
                match answer {
                    Some(body) => write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap(),
                    None => write!(stream, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap(),
                }
                requests.push(String::from_utf8_lossy(&request).lines().next().unwrap_or("").to_owned());
            }
            requests
        });
        let mut source = Source::new("Spot");
        source.url = format!("http://127.0.0.1:{port}/p/{{date:YYYY/MM-DD}}_{{Area}}.json?k={{secret:key}}");
        source.days = 2;
        source.time_zone = "UTC".into();
        source.values = vec![SourceValue {
            pointer: String::new(),
            path: "Price".into(),
            kind: "REAL".into(),
            count: Some(4),
            first: 1,
            field: "/p".into(),
            length: "Count".into(),
        }];
        assert!(source.uses_templates());
        assert_eq!(
            source.address("Main_1"),
            format!("http://127.0.0.1:{port}/p/{{date:YYYY/MM-DD}}_{{Main_1.Area}}.json?k={{secret:key}}")
        );
        let shown = preview(&source).unwrap();
        assert!(shown.contains("_{Area}.json?k={secret:key}") && !shown.contains("{date"), "{shown}");
        let mut values = BTreeMap::new();
        let mut secrets = BTreeMap::new();
        let error = test_fetch(&source, "Main", &values, &secrets).err().unwrap();
        assert!(error.contains("Area"), "{error}");
        values.insert("Area".to_owned(), "NO3".to_owned());
        secrets.insert("key".to_owned(), "a b".to_owned());
        let tested = test_fetch(&source, "Main", &values, &secrets).unwrap();
        assert_eq!(tested.days, Some(2));
        let shown: Vec<_> = tested.values.iter().map(|f| (f.path.clone(), f.value.clone())).collect();
        assert_eq!(shown[0], ("Main.Price[1]".into(), Ok("1.5".into())));
        assert_eq!(shown[2], ("Main.Price[3]".into(), Ok("3.5".into())));
        assert_eq!(shown[3], ("Main.Count".into(), Ok("3".into())));
        let tested = test_fetch(&source, "Main", &values, &secrets).unwrap();
        assert_eq!(tested.days, Some(1), "tomorrow is not there yet");
        let requests = server.join().unwrap();
        let utc = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        let day = |n: i64| url_template::date_text(utc + n * 86_400, "YYYY/MM-DD");
        assert_eq!(requests[0], format!("GET /p/{}_NO3.json?k=a%20b HTTP/1.1", day(0)));
        assert_eq!(requests[1], format!("GET /p/{}_NO3.json?k=a%20b HTTP/1.1", day(1)));
        // The project file keeps the days, the join and the time zone.
        let mut settings = Settings::default();
        source.join = "/data".into();
        settings.sources.push(source);
        #[derive(Serialize, Deserialize)]
        struct Holder {
            data_sources: Settings,
        }
        let text = toml::to_string(&Holder { data_sources: settings.clone() }).unwrap();
        assert_eq!(toml::from_str::<Holder>(&text).unwrap().data_sources, settings);
    }

    #[test]
    fn a_test_fetch_reads_a_local_server_with_a_typed_secret() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 2048];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut buffer).unwrap();
                request.extend_from_slice(&buffer[..n]);
            }
            let body = br#"{"now": 0.75, "hours": []}"#;
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
            stream.write_all(body).unwrap();
            String::from_utf8_lossy(&request).to_string()
        });
        let mut source = sample().sources.remove(0);
        source.url = format!("http://127.0.0.1:{port}/prices");
        let mut secrets = BTreeMap::new();
        assert!(
            test_fetch(&source, "Main", &BTreeMap::new(), &secrets).is_err(),
            "a missing secret stops the test before it is sent"
        );
        secrets.insert("prices".to_owned(), "abc".to_owned());
        let tested = test_fetch(&source, "Main", &BTreeMap::new(), &secrets).unwrap();
        assert_eq!(tested.http_status, 200);
        assert_eq!(tested.values[0].value, Ok("0.75".into()));
        let request = server.join().unwrap();
        assert!(
            request
                .to_ascii_lowercase()
                .contains("authorization: bearer abc"),
            "{request}"
        );
    }

    #[test]
    fn the_editor_shows_one_page_at_a_time() {
        let mut studio = crate::template_brewing::studio();
        let device = studio.instances.first().map(|d| d.id);
        studio.select_device(device);
        studio.begin_data_sources(device);
        let settings = studio.instances[0].runtime.data_sources.as_mut().unwrap();
        settings.brokers.push(Broker::new("Plant"));
        let ctx = egui::Context::default();
        let page = |studio: &mut crate::Studio, page: Page| {
            studio.data_view.page = page;
            crate::ui_preview::render(&ctx, egui::vec2(1300., 700.), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| studio.data_sources_ui(ui));
            })
        };
        let web = page(&mut studio, Page::Web);
        assert!(web.contains("Fetch now from Studio"));
        assert!(!web.contains("Keepalive"));
        let mqtt = page(&mut studio, Page::Mqtt);
        assert!(mqtt.contains("Keepalive") && !mqtt.contains("Fetch now from Studio"));
        let plc = page(&mut studio, Page::Plc);
        assert!(plc.contains("Secrets on the PLC") && !plc.contains("Keepalive"));
    }
}
