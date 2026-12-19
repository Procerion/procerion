//! MQTT brokers among the data sources (runtime v0.66.0): one thread per broker stays connected
//! (MQTT 3.1.1, clean session), subscribed to the broker's topics, and writes the values of each
//! message into the program between two scans, never in a scan. See
//! `plc_runtime_client::datasources` for the contract and `plc_runtime_client::mqtt` for the
//! packets.
//!
//! A lost connection is tried again after 1 s, then after twice as long each time, at most
//! 30 s. While the connection is up the thread sends PINGREQ when it has sent nothing for half
//! the keepalive, and gives up the connection when the broker has not answered within the
//! source's timeout. The values of the last good message stay in the program; `status` and
//! `age` say how old they are. The password comes from a secret kept on the PLC.
//!
//! Publishing (runtime v0.67.0): the thread reads the published variables every 200 ms while
//! connected and publishes a value when it has changed (at most once per `min_interval_ms`), or
//! again after `every_s`, and every value once after each new connection. With a status topic
//! the broker gets the last will `offline` (retained) and the thread publishes `online`.
//!
//! Home Assistant was here in runtime v0.78.0–v0.79.0; since v0.80.0 it is the extension
//! org.procerion.homeassistant, a service beside the runtime.
use plc_runtime_client::datasources::{
    MqttBroker, SourceStatus, STATUS_CONNECTION, STATUS_NOT_JSON, STATUS_OK, STATUS_REFUSED,
    STATUS_SECRET, STATUS_VALUE, STATUS_WAITING, STATUS_WRITE,
};
use plc_runtime_client::mqtt::{self, Framer, Packet};
use plc_runtime_client::IecValue;
use serde_json::Value;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use crate::datasources::{
    extract, find_variable, job, now_ms, open, plan_values, Failure, Planned, Program, Secrets,
    Stream,
};
use crate::program::Variable;
use crate::scan::WriteJob;

/// How long one read waits, so the thread sees stop and writes the ages.
const READ_WAIT: Duration = Duration::from_millis(200);
const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(30);

/// One topic ready to run.
#[derive(Clone, Debug)]
pub struct PreparedTopic {
    pub filter: String,
    pub qos: u8,
    pub age: Option<Variable>,
    pub planned: Vec<Planned>,
}

/// One broker ready to run.
#[derive(Clone, Debug)]
pub struct PreparedBroker {
    pub broker: MqttBroker,
    pub host: String,
    pub port: u16,
    pub tls: bool,
    /// status, age.
    pub control: [Variable; 2],
    pub topics: Vec<PreparedTopic>,
    /// The published items with their variables.
    pub publish: Vec<(plc_runtime_client::datasources::MqttPublish, Variable)>,
}

/// Finds a broker's variables among the program's.
pub fn plan(broker: &MqttBroker, variables: &[Variable]) -> Result<PreparedBroker, String> {
    let what = format!("MQTT broker {}", broker.name);
    let (host, port, tls) = plc_runtime_client::datasources::mqtt_address(&broker.url)
        .ok_or_else(|| format!("{what}: the address {} cannot be used", broker.url))?;
    let control = [
        find_variable(&what, variables, &broker.control.status, "INT")?,
        find_variable(&what, variables, &broker.control.age, "DINT")?,
    ];
    let topics = broker
        .topics
        .iter()
        .map(|topic| {
            let what = format!("{what}, topic {}", topic.filter);
            Ok(PreparedTopic {
                filter: topic.filter.clone(),
                qos: topic.qos,
                age: (!topic.age.trim().is_empty())
                    .then(|| find_variable(&what, variables, &topic.age, "DINT"))
                    .transpose()?,
                planned: plan_values(&what, &topic.values, variables)?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let publish = broker
        .publish
        .iter()
        .map(|item| {
            let kind = crate::datasources::program_kind(&item.kind);
            find_variable(&format!("{what}, published"), variables, &item.path, kind)
                .map(|variable| (item.clone(), variable))
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(PreparedBroker {
        broker: broker.clone(),
        host,
        port,
        tls,
        control,
        topics,
        publish,
    })
}

/// A message as JSON; a message that is not JSON is its text, for a STRING value with an empty
/// pointer (or a number or TRUE/FALSE written as text).
pub fn message_value(payload: &[u8]) -> Result<Value, Failure> {
    if let Ok(value) = serde_json::from_slice(payload) {
        return Ok(value);
    }
    match std::str::from_utf8(payload) {
        Ok(text) => Ok(Value::String(text.trim().to_owned())),
        Err(_) => Err(Failure {
            status: STATUS_NOT_JSON,
            message: "the message is neither JSON nor text".into(),
            http_status: None,
        }),
    }
}

/// A variable's value as the text of a message: a number as JSON writes it, `true`/`false`, a
/// STRING as it is.
pub fn message_text(kind: &str, bytes: &[u8]) -> Option<String> {
    let value = IecValue::from_le_bytes(kind, bytes).ok()?;
    Some(match value.to_json() {
        Value::String(text) => text,
        other => other.to_string(),
    })
}

/// When each published item went last, and with what.
#[derive(Clone, Debug, Default)]
pub struct Published {
    pub last: Vec<Option<(String, Instant)>>,
}

impl Published {
    /// The items to publish now, given the values read (`None`: not read), as (index, text).
    pub fn due(
        &self,
        items: &[plc_runtime_client::datasources::MqttPublish],
        texts: &[Option<String>],
        now: Instant,
    ) -> Vec<(usize, String)> {
        let mut due = Vec::new();
        for (index, (item, text)) in items.iter().zip(texts).enumerate() {
            let Some(text) = text else { continue };
            let send = match self.last.get(index).and_then(|l| l.as_ref()) {
                None => true,
                Some((before, at)) => {
                    let since = now.saturating_duration_since(*at);
                    (before != text && since >= Duration::from_millis(item.min_interval_ms as u64))
                        || (item.every_s > 0 && since >= Duration::from_secs(item.every_s as u64))
                }
            };
            if send {
                due.push((index, text.clone()));
            }
        }
        due
    }

    pub fn sent(&mut self, index: usize, text: String, now: Instant) {
        if self.last.len() <= index {
            self.last.resize(index + 1, None);
        }
        self.last[index] = Some((text, now));
    }
}

/// The writes for a message on `topic`: each matching topic's values and its age, or why not.
pub fn writes(
    topics: &[PreparedTopic],
    topic: &str,
    payload: &[u8],
) -> Option<Result<Vec<WriteJob>, Failure>> {
    let matching: Vec<&PreparedTopic> = topics
        .iter()
        .filter(|t| mqtt::matches(&t.filter, topic))
        .collect();
    if matching.is_empty() {
        return None;
    }
    let value = match message_value(payload) {
        Ok(value) => value,
        Err(failure) => return Some(Err(failure)),
    };
    let mut jobs = Vec::new();
    for prepared in matching {
        match extract(&value, &prepared.planned) {
            Ok(found) => jobs.extend(found),
            Err(message) => {
                return Some(Err(Failure {
                    status: STATUS_VALUE,
                    message: format!("{topic}: {message}"),
                    http_status: None,
                }))
            }
        }
        if let Some(age) = &prepared.age {
            jobs.push(job(age, IecValue::Dint(0)));
        }
    }
    Some(Ok(jobs))
}

pub(crate) struct Worker {
    pub index: usize,
    pub broker: PreparedBroker,
    pub identity: String,
    pub program: Weak<dyn Program>,
    pub secrets: Arc<Mutex<Secrets>>,
    pub statuses: Arc<Mutex<Vec<SourceStatus>>>,
    pub stop: Arc<AtomicBool>,
}

/// How a session ended without a failure.
enum End {
    Stopped,
    ProgramGone,
}

/// What the thread knows between sessions.
struct State {
    code: i16,
    last_message: Option<Instant>,
    topic_messages: Vec<Option<Instant>>,
    ages_written: Option<Instant>,
    last_logged: Option<(String, Instant)>,
    client_id: String,
}

fn seconds(since: Option<Instant>) -> IecValue {
    IecValue::Dint(since.map_or(-1, |t| t.elapsed().as_secs().min(i32::MAX as u64) as i32))
}

impl Worker {
    fn update(&self, change: impl FnOnce(&mut SourceStatus)) {
        if let Some(status) = self
            .statuses
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(self.index)
        {
            change(status);
        }
    }

    fn program(&self) -> Option<Arc<dyn Program>> {
        self.program
            .upgrade()
            .filter(|program| program.identity() == self.identity)
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    pub(crate) fn run(self) {
        let mut state = State {
            code: STATUS_WAITING,
            last_message: None,
            topic_messages: vec![None; self.broker.topics.len()],
            ages_written: None,
            last_logged: None,
            client_id: if self.broker.broker.client_id.is_empty() {
                // At most 23 bytes: "prc-" + 8 + "-" + 8.
                format!(
                    "prc-{:08x}-{:08x}",
                    std::process::id(),
                    (now_ms() as u32) ^ (self.index as u32).rotate_left(24)
                )
            } else {
                self.broker.broker.client_id.clone()
            },
        };
        let mut retry = FIRST_RETRY;
        loop {
            if self.stopped() {
                return;
            }
            self.update(|s| s.last_try_ms = Some(now_ms()));
            let failure = match self.session(&mut state) {
                Ok(End::Stopped | End::ProgramGone) => return,
                Err((failure, connected)) => {
                    if connected {
                        retry = FIRST_RETRY;
                    }
                    failure
                }
            };
            state.code = failure.status;
            self.update(|s| {
                s.status = failure.status;
                s.message = failure.message.clone();
            });
            self.log(&mut state.last_logged, &failure.message);
            // Wait before trying again, writing the status and ages meanwhile.
            let until = Instant::now() + retry;
            while Instant::now() < until {
                if self.stopped() {
                    return;
                }
                let Some(program) = self.program() else {
                    return;
                };
                self.write_ages(&*program, &mut state, false);
                drop(program);
                std::thread::sleep(READ_WAIT);
            }
            retry = (retry * 2).min(LAST_RETRY);
        }
    }

    /// Writes the status and the ages once a second (or now).
    fn write_ages(&self, program: &dyn Program, state: &mut State, now: bool) {
        if !now
            && state
                .ages_written
                .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
        {
            return;
        }
        let [status, age] = &self.broker.control;
        let mut jobs = vec![
            job(status, IecValue::Int(state.code)),
            job(age, seconds(state.last_message)),
        ];
        for (topic, last) in self.broker.topics.iter().zip(&state.topic_messages) {
            if let Some(variable) = &topic.age {
                jobs.push(job(variable, seconds(*last)));
            }
        }
        let _ = program.write(jobs);
        state.ages_written = Some(Instant::now());
    }

    /// One connection: connects, subscribes and takes messages until it ends. The failure says
    /// whether the broker had taken the subscription (then the next try comes after 1 s).
    fn session(&self, state: &mut State) -> Result<End, (Failure, bool)> {
        let broker = &self.broker.broker;
        let timeout = Duration::from_millis(broker.timeout_ms as u64);
        let early = |failure: Failure| (failure, false);
        let password = match &broker.password_secret {
            Some(secret) => Some(
                self.secrets
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(secret)
                    .map(str::to_owned)
                    .ok_or_else(|| Failure {
                        status: STATUS_SECRET,
                        message: format!("the secret {secret} is not kept on the PLC (set it in Studio: Data sources → Secrets)"),
                        http_status: None,
                    })
                    .map_err(early)?,
            ),
            None => None,
        };
        let (mut stream, tcp) = open(
            &self.broker.host,
            self.broker.port,
            self.broker.tls,
            &broker.ca_pem,
            Instant::now() + timeout,
        )
        .map_err(early)?;
        let broken = |e: std::io::Error| Failure {
            status: STATUS_CONNECTION,
            message: format!("{}:{}: {e}", self.broker.host, self.broker.port),
            http_status: None,
        };
        let send = |stream: &mut Box<dyn Stream>, bytes: &[u8]| -> Result<(), Failure> {
            stream.write_all(bytes).map_err(broken)?;
            stream.flush().map_err(broken)
        };
        let _ = tcp.set_write_timeout(Some(timeout));
        send(
            &mut stream,
            &mqtt::connect(&mqtt::Connect {
                client_id: &state.client_id,
                username: (!broker.username.is_empty()).then_some(broker.username.as_str()),
                password: password.as_deref(),
                keepalive_s: broker.keepalive_s,
                will: (!broker.status_topic.is_empty()).then_some((
                    broker.status_topic.as_str(),
                    b"offline".as_slice(),
                    true,
                )),
            }),
        )
        .map_err(early)?;
        let mut published = Published::default();
        let filters: Vec<(String, u8)> = self
            .broker
            .topics
            .iter()
            .map(|t| (t.filter.clone(), t.qos))
            .collect();
        let mut next_id: u16 = 1;
        let mut take_id = || {
            next_id = if next_id == u16::MAX { 2 } else { next_id + 1 };
            next_id
        };
        let _ = tcp.set_read_timeout(Some(READ_WAIT));
        let mut framer = Framer::default();
        let mut chunk = vec![0u8; 16 * 1024];
        let max_bytes = broker.max_bytes as usize + 1024;
        let started = Instant::now();
        let mut connected = false;
        let mut subscribed = false;
        let mut last_sent = Instant::now();
        let mut ping_sent: Option<Instant> = None;
        let keepalive = Duration::from_secs(broker.keepalive_s as u64);
        loop {
            if self.stopped() {
                let _ = send(&mut stream, &mqtt::disconnect());
                return Ok(End::Stopped);
            }
            let Some(program) = self.program() else {
                let _ = send(&mut stream, &mqtt::disconnect());
                return Ok(End::ProgramGone);
            };
            let fail = move |failure: Failure| (failure, subscribed);
            match stream.read(&mut chunk) {
                Ok(0) => {
                    return Err(fail(broken(std::io::Error::new(
                        std::io::ErrorKind::ConnectionAborted,
                        "the broker closed the connection",
                    ))))
                }
                Ok(n) => framer.push(&chunk[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(e) => return Err(fail(broken(e))),
            }
            loop {
                let packet = match framer.next(max_bytes) {
                    Ok(Some(packet)) => packet,
                    Ok(None) => break,
                    Err(message) => {
                        return Err(fail(Failure {
                            status: STATUS_CONNECTION,
                            message,
                            http_status: None,
                        }))
                    }
                };
                match packet {
                    Packet::ConnAck { code: 0, .. } if !connected => {
                        connected = true;
                        if !broker.status_topic.is_empty() {
                            let id = take_id();
                            send(
                                &mut stream,
                                &mqtt::publish(&broker.status_topic, b"online", 1, true, Some(id)),
                            )
                            .map_err(fail)?;
                        }
                        if filters.is_empty() {
                            subscribed = true;
                            self.ready(&*program, state);
                        } else {
                            let list: Vec<(&str, u8)> =
                                filters.iter().map(|(f, q)| (f.as_str(), *q)).collect();
                            send(&mut stream, &mqtt::subscribe(1, &list)).map_err(fail)?;
                        }
                        last_sent = Instant::now();
                    }
                    Packet::ConnAck { code, .. } => {
                        return Err(fail(Failure {
                            status: STATUS_REFUSED,
                            message: format!(
                                "the broker refused the connection: {}",
                                mqtt::connack_text(code)
                            ),
                            http_status: None,
                        }))
                    }
                    Packet::SubAck { codes, .. } => {
                        if let Some(at) = codes.iter().position(|code| *code >= 0x80) {
                            let filter = filters.get(at).map_or("?", |(f, _)| f.as_str());
                            return Err(fail(Failure {
                                status: STATUS_REFUSED,
                                message: format!("the broker refused the topic {filter}"),
                                http_status: None,
                            }));
                        }
                        subscribed = true;
                        self.ready(&*program, state);
                    }
                    Packet::Publish {
                        topic,
                        payload,
                        qos,
                        packet_id,
                        ..
                    } => {
                        if qos == 1 {
                            send(&mut stream, &mqtt::puback(packet_id.unwrap_or(0)))
                                .map_err(fail)?;
                            last_sent = Instant::now();
                        }
                        self.message(&*program, state, &topic, &payload);
                    }
                    Packet::PingResp => ping_sent = None,
                    _ => {}
                }
            }
            if !subscribed && started.elapsed() > timeout {
                return Err(fail(Failure {
                    status: STATUS_CONNECTION,
                    message: format!(
                        "the broker did not take the connection and the topics within {} ms",
                        timeout.as_millis()
                    ),
                    http_status: None,
                }));
            }
            if ping_sent.is_some_and(|t| t.elapsed() > timeout) {
                return Err(fail(Failure {
                    status: STATUS_CONNECTION,
                    message: format!("no answer to PINGREQ within {} ms", timeout.as_millis()),
                    http_status: None,
                }));
            }
            if connected && ping_sent.is_none() && last_sent.elapsed() >= keepalive / 2 {
                send(&mut stream, &mqtt::pingreq()).map_err(fail)?;
                last_sent = Instant::now();
                ping_sent = Some(last_sent);
            }
            if subscribed && !self.broker.publish.is_empty() {
                let variables: Vec<Variable> =
                    self.broker.publish.iter().map(|(_, v)| v.clone()).collect();
                if let Ok(values) = program.read(variables) {
                    let texts: Vec<Option<String>> = self
                        .broker
                        .publish
                        .iter()
                        .zip(&values)
                        .map(|((_, variable), bytes)| message_text(&variable.kind, bytes))
                        .collect();
                    let items: Vec<_> = self
                        .broker
                        .publish
                        .iter()
                        .map(|(item, _)| item.clone())
                        .collect();
                    let now = Instant::now();
                    for (index, text) in published.due(&items, &texts, now) {
                        let item = &items[index];
                        let id = (item.qos > 0).then(&mut take_id);
                        send(
                            &mut stream,
                            &mqtt::publish(&item.topic, text.as_bytes(), item.qos, item.retain, id),
                        )
                        .map_err(fail)?;
                        last_sent = now;
                        published.sent(index, text, now);
                    }
                }
            }
            self.write_ages(&*program, state, false);
        }
    }

    /// The broker took the connection and the topics: status OK unless a message was wrong.
    fn ready(&self, program: &dyn Program, state: &mut State) {
        if state.code != STATUS_OK && state.code != STATUS_VALUE {
            state.code = STATUS_OK;
        }
        let topics = self.broker.topics.len();
        let publish = self.broker.publish.len();
        let code = state.code;
        self.update(|s| {
            s.status = code;
            s.message = format!("connected · {topics} topics · {publish} published");
        });
        self.write_ages(program, state, true);
    }

    /// A message on `topic`: its values into the program.
    fn message(&self, program: &dyn Program, state: &mut State, topic: &str, payload: &[u8]) {
        let Some(outcome) = writes(&self.broker.topics, topic, payload) else {
            return;
        };
        let bytes = payload.len() as u64;
        let (code, message) = match outcome {
            Ok(jobs) => match program.write(jobs) {
                Ok(()) => {
                    let now = Instant::now();
                    state.last_message = Some(now);
                    for (prepared, last) in self.broker.topics.iter().zip(&mut state.topic_messages)
                    {
                        if mqtt::matches(&prepared.filter, topic) {
                            *last = Some(now);
                        }
                    }
                    (STATUS_OK, format!("{topic} · {bytes} bytes"))
                }
                Err(error) => (STATUS_WRITE, error),
            },
            Err(failure) => (failure.status, failure.message),
        };
        state.code = code;
        self.update(|s| {
            s.status = code;
            s.fetches += 1;
            s.bytes += bytes;
            if code == STATUS_OK {
                s.last_ok_ms = Some(now_ms());
            }
            s.message = message.clone();
        });
        if code != STATUS_OK {
            self.log(&mut state.last_logged, &message);
        }
        self.write_ages(program, state, true);
    }

    /// One line in the log per new problem, or the same again after ten minutes.
    fn log(&self, last: &mut Option<(String, Instant)>, message: &str) {
        let again = last
            .as_ref()
            .is_none_or(|(text, at)| text != message || at.elapsed() >= Duration::from_secs(600));
        if again {
            eprintln!("MQTT broker {}: {message}", self.broker.broker.name);
            *last = Some((message.to_owned(), Instant::now()));
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};

    /// A broker on 127.0.0.1 for tests: takes one connection at a time, answers CONNECT
    /// (refusing a wrong password when `password` is set) and SUBSCRIBE (refusing filters that
    /// start with `refused/`), records them, and sends each client the messages put in `outbox`.
    pub(crate) struct Broker {
        pub address: String,
        pub connects: Arc<Mutex<Vec<Vec<u8>>>>,
        pub subscribed: Arc<Mutex<Vec<String>>>,
        pub acks: Arc<Mutex<Vec<u16>>>,
        pub outbox: Arc<Mutex<Vec<Vec<u8>>>>,
        pub drop_now: Arc<AtomicBool>,
        /// What clients published: (topic, message, retain).
        pub published: Arc<Mutex<Vec<(String, String, bool)>>>,
    }

    fn text(body: &[u8], at: &mut usize) -> String {
        let length = u16::from_be_bytes([body[*at], body[*at + 1]]) as usize;
        let text = String::from_utf8_lossy(&body[*at + 2..*at + 2 + length]).into_owned();
        *at += 2 + length;
        text
    }

    pub(crate) fn broker(password: Option<&'static str>) -> Broker {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let broker = Broker {
            address,
            connects: Arc::default(),
            subscribed: Arc::default(),
            acks: Arc::default(),
            outbox: Arc::default(),
            drop_now: Arc::default(),
            published: Arc::default(),
        };
        let published = broker.published.clone();
        let (connects, subscribed, acks, outbox, drop_now) = (
            broker.connects.clone(),
            broker.subscribed.clone(),
            broker.acks.clone(),
            broker.outbox.clone(),
            broker.drop_now.clone(),
        );
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                serve(
                    &mut stream,
                    password,
                    &connects,
                    &subscribed,
                    &acks,
                    &outbox,
                    &drop_now,
                    &published,
                );
            }
        });
        broker
    }

    #[allow(clippy::too_many_arguments)]
    fn serve(
        stream: &mut TcpStream,
        password: Option<&str>,
        connects: &Mutex<Vec<Vec<u8>>>,
        subscribed: &Mutex<Vec<String>>,
        acks: &Mutex<Vec<u16>>,
        outbox: &Mutex<Vec<Vec<u8>>>,
        drop_now: &AtomicBool,
        published: &Mutex<Vec<(String, String, bool)>>,
    ) {
        let _ = stream.set_read_timeout(Some(Duration::from_millis(20)));
        let mut framer = Framer::default();
        let mut chunk = [0u8; 4096];
        let mut ready = false;
        loop {
            if drop_now.swap(false, Ordering::SeqCst) {
                return;
            }
            match stream.read(&mut chunk) {
                Ok(0) => return,
                Ok(n) => framer.push(&chunk[..n]),
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::TimedOut => {}
                Err(_) => return,
            }
            while let Ok(Some(packet)) = framer.next(1 << 20) {
                match packet {
                    Packet::Other { kind: 1, body, .. } => {
                        connects.lock().unwrap().push(body.clone());
                        let flags = body[7];
                        let mut at = 10;
                        let _client = text(&body, &mut at);
                        if flags & 0x04 != 0 {
                            let _will_topic = text(&body, &mut at);
                            let _will_message = text(&body, &mut at);
                        }
                        let mut given = None;
                        if flags & 0x80 != 0 {
                            let _user = text(&body, &mut at);
                            if flags & 0x40 != 0 {
                                given = Some(text(&body, &mut at));
                            }
                        }
                        let code = match password {
                            Some(p) if given.as_deref() != Some(p) => 4,
                            _ => 0,
                        };
                        let _ = stream.write_all(&[0x20, 2, 0, code]);
                        if code != 0 {
                            return;
                        }
                    }
                    Packet::Other { kind: 8, body, .. } => {
                        let mut at = 2;
                        let mut codes = Vec::new();
                        while at < body.len() {
                            let filter = text(&body, &mut at);
                            let qos = body[at];
                            at += 1;
                            codes.push(if filter.starts_with("refused/") {
                                0x80
                            } else {
                                qos
                            });
                            subscribed.lock().unwrap().push(filter);
                        }
                        let mut answer = vec![0x90, 2 + codes.len() as u8, body[0], body[1]];
                        answer.extend(codes);
                        let _ = stream.write_all(&answer);
                        ready = true;
                    }
                    Packet::PubAck(id) => acks.lock().unwrap().push(id),
                    Packet::Publish {
                        topic,
                        payload,
                        qos,
                        retain,
                        packet_id,
                    } => {
                        published.lock().unwrap().push((
                            topic,
                            String::from_utf8_lossy(&payload).into_owned(),
                            retain,
                        ));
                        if qos == 1 {
                            let _ = stream.write_all(&mqtt::puback(packet_id.unwrap_or(0)));
                        }
                    }
                    Packet::Other { kind: 12, .. } => {
                        let _ = stream.write_all(&[0xD0, 0]);
                    }
                    Packet::Other { kind: 14, .. } => return,
                    _ => {}
                }
            }
            if ready {
                for message in outbox.lock().unwrap().drain(..) {
                    let _ = stream.write_all(&message);
                }
            }
        }
    }

    #[test]
    fn a_value_is_published_when_it_changes_or_its_time_has_come() {
        let item = |min, every| plc_runtime_client::datasources::MqttPublish {
            topic: "t".into(),
            path: "Main.X".into(),
            kind: "INT".into(),
            min_interval_ms: min,
            every_s: every,
            qos: 0,
            retain: false,
        };
        let items = [item(1000, 0), item(100, 2)];
        let t0 = Instant::now();
        let mut published = Published::default();
        let texts = [Some("1".to_string()), Some("5".to_string())];
        let due = published.due(&items, &texts, t0);
        assert_eq!(due.len(), 2, "everything at the start");
        for (index, text) in due {
            published.sent(index, text, t0);
        }
        assert!(published
            .due(&items, &texts, t0 + Duration::from_millis(500))
            .is_empty());
        let changed = [Some("2".to_string()), Some("6".to_string())];
        assert_eq!(
            published.due(&items, &changed, t0 + Duration::from_millis(500)),
            [(1, "6".to_string())],
            "the first waits for its interval"
        );
        assert_eq!(
            published
                .due(&items, &changed, t0 + Duration::from_secs(1))
                .len(),
            2
        );
        assert_eq!(
            published.due(&items, &texts, t0 + Duration::from_secs(2)),
            [(1, "5".to_string())],
            "again after every_s"
        );
        assert_eq!(
            published.due(&items, &[None, None], t0 + Duration::from_secs(9)),
            []
        );
        assert_eq!(message_text("BOOL", &[1]).as_deref(), Some("true"));
        assert_eq!(
            message_text("INT", &(-7i16).to_le_bytes()).as_deref(),
            Some("-7")
        );
    }

    #[test]
    fn a_message_gives_the_values_of_every_matching_topic() {
        let variable = crate::datasources::tests::variable;
        let variables = vec![
            variable("Main.T", "REAL"),
            variable("Main.Text", "STRING"),
            variable("Main.Age", "DINT"),
        ];
        let value =
            |pointer: &str, path: &str, kind: &str| plc_runtime_client::datasources::SourceValue {
                pointer: pointer.into(),
                path: path.into(),
                kind: kind.into(),
                count: None,
                first: 0,
                field: String::new(),
                length: String::new(),
            };
        let topics = vec![
            PreparedTopic {
                filter: "home/+/temp".into(),
                qos: 0,
                age: Some(variables[2].clone()),
                planned: plan_values("t", &[value("/t", "Main.T", "REAL")], &variables).unwrap(),
            },
            PreparedTopic {
                filter: "home/door".into(),
                qos: 0,
                age: None,
                planned: plan_values("t", &[value("", "Main.Text", "STRING")], &variables).unwrap(),
            },
        ];
        assert!(writes(&topics, "other", b"1").is_none());
        let jobs = writes(&topics, "home/kitchen/temp", br#"{"t": 21.5}"#)
            .unwrap()
            .unwrap();
        assert_eq!(jobs.len(), 2, "the value and the topic's age");
        assert_eq!(jobs[0].bytes, 21.5f32.to_le_bytes());
        let jobs = writes(&topics, "home/door", b"open").unwrap().unwrap();
        assert_eq!(
            IecValue::from_le_bytes("STRING", &jobs[0].bytes).unwrap(),
            IecValue::String("open".into())
        );
        let failure = writes(&topics, "home/kitchen/temp", b"{}")
            .unwrap()
            .unwrap_err();
        assert_eq!(failure.status, STATUS_VALUE);
        assert!(failure.message.starts_with("home/kitchen/temp: "));
        assert_eq!(
            message_value(&[0xff, 0xfe]).unwrap_err().status,
            STATUS_NOT_JSON
        );
    }
}
