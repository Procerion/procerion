//! Data sources (runtime v0.65.0): HTTP(S) GET of JSON on one thread per source, never in a
//! scan, with the values picked out by JSON pointers and written into the program between two
//! scans. See `plc_runtime_client::datasources` for the contract.
//!
//! The HTTP client is our own and small: GET only, HTTP/1.1 with `Connection: close`, no
//! redirects (the address must be the final one), `Content-Length`, chunked or until close,
//! never more than the source's `max_bytes`. TLS with rustls: the public web roots, or the
//! source's own CA.
//!
//! MQTT brokers (runtime v0.66.0) are in `crate::mqtt_sources` and share the connections, the
//! value picking and the secrets with the web sources.
//!
//! Secrets for headers are kept in `secrets.json` beside the runtime's other state, readable by
//! the runtime's user only, and never logged.
use plc_runtime_client::datasources::{
    is_string_type, DataSetup, DataStatus, Header, HttpSource, SecretList, SecretSet, SourceStatus,
    SourceValue, FILE, STATUS_CONNECTION, STATUS_HTTP, STATUS_NOT_JSON, STATUS_OK, STATUS_SECRET,
    STATUS_TOO_BIG, STATUS_VALUE, STATUS_WAITING, STATUS_WRITE,
};
use plc_runtime_client::datasources::{join_days, VALUE_TYPES};
use plc_runtime_client::url_template::{self, Missing, Template, Zone};
use plc_runtime_client::IecValue;
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::program::Variable;
use crate::scan::{WriteJob, WriteKind};

/// The file of secrets in the runtime's state folder.
pub const SECRETS_FILE: &str = "secrets.json";
/// How often a source looks at its `fetch` variable.
const POLL: Duration = Duration::from_millis(200);
/// The longest response head.
const MAX_HEAD: usize = 16 * 1024;

/// Reads `datasources.json` of the program in `dir`, checked; `None` without one.
pub fn load(dir: &Path) -> Result<Option<DataSetup>, String> {
    let path = dir.join(FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let setup: DataSetup = serde_json::from_str(&text).map_err(|e| format!("{FILE}: {e}"))?;
    setup.check().map_err(|e| format!("{FILE}: {e}"))?;
    Ok(Some(setup))
}

// ---------------------------------------------------------------------------------------------
// Secrets

/// The secrets kept on the PLC: name → value.
#[derive(Default)]
pub struct Secrets {
    path: Option<PathBuf>,
    values: BTreeMap<String, String>,
}

impl Secrets {
    /// The secrets in `dir/secrets.json`, or none yet.
    pub fn open(dir: &Path) -> Self {
        let path = dir.join(SECRETS_FILE);
        let values = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self {
            path: Some(path),
            values,
        }
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    pub fn list(&self) -> SecretList {
        SecretList {
            names: self.values.keys().cloned().collect(),
        }
    }

    /// Keeps `set.value` as the secret `set.name`, or removes it when the value is empty.
    pub fn set(&mut self, set: &SecretSet) -> Result<(), String> {
        set.check()?;
        let Some(path) = &self.path else {
            return Err("this runtime keeps no secrets (no state folder)".into());
        };
        let mut values = self.values.clone();
        if set.value.is_empty() {
            values.remove(&set.name);
        } else {
            if !values.contains_key(&set.name)
                && values.len() >= plc_runtime_client::datasources::MAX_SECRETS
            {
                return Err(format!(
                    "at most {} secrets",
                    plc_runtime_client::datasources::MAX_SECRETS
                ));
            }
            values.insert(set.name.clone(), set.value.clone());
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let text = serde_json::to_string(&values).map_err(|e| e.to_string())?;
        crate::hmi::write_private(path, &text)?;
        self.values = values;
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// HTTP

/// An address split for a GET.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub tls: bool,
    pub host: String,
    pub port: u16,
    /// Path and query, from the first '/'.
    pub target: String,
}

pub fn parse_url(text: &str) -> Result<Url, String> {
    let text = text.trim();
    let lower = text.to_ascii_lowercase();
    let (tls, rest) = if lower.starts_with("https://") {
        (true, &text[8..])
    } else if lower.starts_with("http://") {
        (false, &text[7..])
    } else {
        return Err("the address must start with http:// or https://".into());
    };
    let rest = rest.split('#').next().unwrap_or_default();
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, target) = rest.split_at(end);
    if authority.contains('@') {
        return Err("put a user and password in a header with a secret, not in the address".into());
    }
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let (host, after) = inner
            .split_once(']')
            .ok_or("an IPv6 address needs its closing ]")?;
        (host, after.strip_prefix(':'))
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        }
    };
    if host.is_empty() || host.chars().any(|c| c.is_control() || c == ' ') {
        return Err("the address has no host".into());
    }
    let port = match port {
        Some(port) => port
            .parse::<u16>()
            .ok()
            .filter(|p| *p != 0)
            .ok_or("the port is not a number from 1 to 65535")?,
        None if tls => 443,
        None => 80,
    };
    let target = if target.is_empty() {
        "/".to_owned()
    } else if target.starts_with('?') {
        format!("/{target}")
    } else {
        target.to_owned()
    };
    Ok(Url {
        tls,
        host: host.to_owned(),
        port,
        target,
    })
}

/// Why a fetch failed: the `status` it gives, and the words for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub status: i16,
    pub message: String,
    pub http_status: Option<u16>,
}

impl Failure {
    fn connection(message: impl Into<String>) -> Self {
        Self {
            status: STATUS_CONNECTION,
            message: message.into(),
            http_status: None,
        }
    }
}

/// A server's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
    pub location: Option<String>,
}

/// A connection to read from and write to: TCP, or TLS over TCP.
pub(crate) trait Stream: Read + Write {}
impl<T: Read + Write> Stream for T {}

pub(crate) fn tls_config(ca_pem: &str) -> Result<Arc<rustls::ClientConfig>, String> {
    use rustls::pki_types::{pem::PemObject, CertificateDer};
    let mut roots = rustls::RootCertStore::empty();
    if ca_pem.trim().is_empty() {
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        // CAs trusted in the runtime's certificate store (runtime v0.72.0), for servers with a
        // plant CA; a source with its own CA certificate trusts only that.
        for authority in crate::certificate::outgoing_authorities() {
            let _ = roots.add(authority);
        }
    } else {
        for certificate in CertificateDer::pem_slice_iter(ca_pem.as_bytes()) {
            let certificate =
                certificate.map_err(|e| format!("the source's CA certificate: {e}"))?;
            roots
                .add(certificate)
                .map_err(|e| format!("the source's CA certificate: {e}"))?;
        }
        if roots.is_empty() {
            return Err("the source's CA certificate has no certificate".into());
        }
    }
    Ok(Arc::new(
        rustls::ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth(),
    ))
}

/// GET `url` with `headers`, within `timeout`, reading at most `max_bytes` of body.
pub fn fetch(
    url: &Url,
    headers: &[(String, String)],
    timeout: Duration,
    max_bytes: usize,
    ca_pem: &str,
) -> Result<Answer, Failure> {
    let deadline = Instant::now() + timeout;
    let (mut stream, tcp) = open(&url.host, url.port, url.tls, ca_pem, deadline)?;
    let default_port = if url.tls { 443 } else { 80 };
    let host = if url.host.contains(':') {
        format!("[{}]", url.host)
    } else {
        url.host.clone()
    };
    let host = if url.port == default_port {
        host
    } else {
        format!("{host}:{}", url.port)
    };
    let mut request = format!(
        "GET {} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: procerion-runtime/{}\r\nAccept: application/json\r\nAccept-Encoding: identity\r\nConnection: close\r\n",
        url.target,
        env!("CARGO_PKG_VERSION")
    );
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    let broken = |e: std::io::Error| {
        if matches!(
            e.kind(),
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
        ) {
            Failure::connection(format!("no answer within {} ms", timeout.as_millis()))
        } else {
            Failure::connection(e.to_string())
        }
    };
    stream.write_all(request.as_bytes()).map_err(broken)?;
    stream.flush().map_err(broken)?;
    read_answer(&mut *stream, &tcp, deadline, max_bytes, timeout)
}

/// Opens a TCP connection to `host`:`port` before `deadline`, with TLS when `tls` (the public
/// roots, or `ca_pem`). Gives the stream to use and the TCP socket under it, for its timeouts.
pub(crate) fn open(
    host: &str,
    port: u16,
    tls: bool,
    ca_pem: &str,
    deadline: Instant,
) -> Result<(Box<dyn Stream>, TcpStream), Failure> {
    let left = || {
        deadline
            .saturating_duration_since(Instant::now())
            .max(Duration::from_millis(1))
    };
    let addresses: Vec<_> = (host, port)
        .to_socket_addrs()
        .map_err(|e| Failure::connection(format!("{host}: {e}")))?
        .collect();
    let mut last = None;
    let mut tcp = None;
    for address in addresses {
        match TcpStream::connect_timeout(&address, left()) {
            Ok(stream) => {
                tcp = Some(stream);
                break;
            }
            Err(error) => last = Some(error),
        }
        if Instant::now() >= deadline {
            break;
        }
    }
    let tcp = tcp.ok_or_else(|| {
        Failure::connection(match last {
            Some(error) => format!("{host}:{port}: {error}"),
            None => format!("{host}: no address"),
        })
    })?;
    let _ = tcp.set_nodelay(true);
    tcp.set_write_timeout(Some(left()))
        .map_err(|e| Failure::connection(e.to_string()))?;
    tcp.set_read_timeout(Some(left()))
        .map_err(|e| Failure::connection(e.to_string()))?;
    let stream: Box<dyn Stream> = if tls {
        let config = tls_config(ca_pem).map_err(Failure::connection)?;
        let name = rustls::pki_types::ServerName::try_from(host.to_string())
            .map_err(|_| Failure::connection(format!("{host} is not a host name for TLS")))?;
        let connection = rustls::ClientConnection::new(config, name)
            .map_err(|e| Failure::connection(e.to_string()))?;
        Box::new(rustls::StreamOwned::new(
            connection,
            tcp.try_clone()
                .map_err(|e| Failure::connection(e.to_string()))?,
        ))
    } else {
        Box::new(
            tcp.try_clone()
                .map_err(|e| Failure::connection(e.to_string()))?,
        )
    };
    Ok((stream, tcp))
}

/// Reads a response: head, then the body as the head says.
fn read_answer(
    stream: &mut dyn Stream,
    tcp: &TcpStream,
    deadline: Instant,
    max_bytes: usize,
    timeout: Duration,
) -> Result<Answer, Failure> {
    let mut raw = Vec::new();
    let mut chunk = [0u8; 8192];
    let mut closed = false;
    // Reads more into `raw`; false at the end of the stream.
    let mut more = |raw: &mut Vec<u8>, limit: usize| -> Result<bool, Failure> {
        if closed {
            return Ok(false);
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Failure::connection(format!(
                "no whole answer within {} ms",
                timeout.as_millis()
            )));
        }
        let _ = tcp.set_read_timeout(Some(left));
        match stream.read(&mut chunk) {
            Ok(0) => {
                closed = true;
                Ok(false)
            }
            Ok(n) => {
                raw.extend_from_slice(&chunk[..n]);
                if raw.len() > limit {
                    return Err(Failure {
                        status: STATUS_TOO_BIG,
                        message: format!("the answer is larger than {limit} bytes"),
                        http_status: None,
                    });
                }
                Ok(true)
            }
            // A server that closes without TLS close_notify: the end of the stream.
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                closed = true;
                Ok(false)
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                Err(Failure::connection(format!(
                    "no whole answer within {} ms",
                    timeout.as_millis()
                )))
            }
            Err(e) => Err(Failure::connection(e.to_string())),
        }
    };
    let head_end = loop {
        if let Some(end) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break end;
        }
        if raw.len() > MAX_HEAD {
            return Err(Failure::connection("the answer's head is too long"));
        }
        if !more(&mut raw, MAX_HEAD + 8192)? {
            return Err(Failure::connection(
                "the server closed the connection without an answer",
            ));
        }
    };
    let head = String::from_utf8_lossy(&raw[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .filter(|_| status_line.starts_with("HTTP/1."))
        .ok_or_else(|| {
            Failure::connection(format!(
                "not an HTTP answer: {:?}",
                status_line.chars().take(40).collect::<String>()
            ))
        })?;
    let mut length = None;
    let mut chunked = false;
    let mut location = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "content-length" => {
                length = Some(
                    value
                        .parse::<usize>()
                        .map_err(|_| Failure::connection("a broken Content-Length"))?,
                );
            }
            "transfer-encoding" => {
                chunked = value
                    .to_ascii_lowercase()
                    .split(',')
                    .any(|v| v.trim() == "chunked")
            }
            "location" => location = Some(value.chars().take(200).collect()),
            _ => {}
        }
    }
    let mut body = raw.split_off(head_end + 4);
    let too_big = || Failure {
        status: STATUS_TOO_BIG,
        message: format!("the answer is larger than {max_bytes} bytes"),
        http_status: Some(status),
    };
    if chunked {
        // The framing of the chunks takes a little more than the data.
        let limit = max_bytes + max_bytes / 8 + 4096;
        loop {
            match dechunk(&body) {
                Ok(Some(data)) => {
                    if data.len() > max_bytes {
                        return Err(too_big());
                    }
                    body = data;
                    break;
                }
                Ok(None) => {}
                Err(message) => return Err(Failure::connection(message)),
            }
            if !more(&mut body, limit).map_err(|f| {
                if f.status == STATUS_TOO_BIG {
                    too_big()
                } else {
                    f
                }
            })? {
                return Err(Failure::connection("the answer ended inside a chunk"));
            }
        }
    } else if let Some(length) = length {
        if length > max_bytes {
            return Err(too_big());
        }
        while body.len() < length {
            if !more(&mut body, length)? {
                return Err(Failure::connection(format!(
                    "the answer ended after {} of {length} bytes",
                    body.len()
                )));
            }
        }
        body.truncate(length);
    } else {
        while more(&mut body, max_bytes).map_err(|f| {
            if f.status == STATUS_TOO_BIG {
                too_big()
            } else {
                f
            }
        })? {}
    }
    Ok(Answer {
        status,
        body,
        location,
    })
}

/// The data of a chunked body: `None` while the last chunk has not come.
fn dechunk(raw: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let mut data = Vec::new();
    let mut at = 0;
    loop {
        let Some(line_end) = raw[at..].windows(2).position(|w| w == b"\r\n") else {
            return Ok(None);
        };
        let line =
            std::str::from_utf8(&raw[at..at + line_end]).map_err(|_| "a broken chunk size")?;
        let size = usize::from_str_radix(line.split(';').next().unwrap_or_default().trim(), 16)
            .map_err(|_| "a broken chunk size")?;
        at += line_end + 2;
        if size == 0 {
            return Ok(Some(data));
        }
        if raw.len() < at + size + 2 {
            return Ok(None);
        }
        data.extend_from_slice(&raw[at..at + size]);
        if &raw[at + size..at + size + 2] != b"\r\n" {
            return Err("a chunk without its line end".into());
        }
        at += size + 2;
    }
}

// ---------------------------------------------------------------------------------------------
// Values

/// Where a value goes in the program.
#[derive(Clone, Debug)]
pub enum Target {
    One(Variable),
    Many {
        elements: Vec<Variable>,
        length: Option<Variable>,
    },
}

/// One value of a source with the program's variables for it.
#[derive(Clone, Debug)]
pub struct Planned {
    pub value: SourceValue,
    pub target: Target,
}

/// The kind the program's variable has for a value of `kind` (a STRING of any length is a
/// STRING).
pub(crate) fn program_kind(kind: &str) -> &str {
    if is_string_type(kind) {
        "STRING"
    } else {
        kind
    }
}

/// The program's variable `path` of `kind`; `what` names the source in the error.
pub fn find_variable(
    what: &str,
    variables: &[Variable],
    path: &str,
    kind: &str,
) -> Result<Variable, String> {
    variables
        .iter()
        .find(|v| v.path.eq_ignore_ascii_case(path.trim()) && v.kind == kind)
        .cloned()
        .ok_or_else(|| format!("{what}: {} is not a {kind} of the program", path.trim()))
}

/// Finds a source's variables among the program's.
pub fn plan(
    source: &HttpSource,
    variables: &[Variable],
) -> Result<(Vec<Variable>, Vec<Planned>), String> {
    let what = format!("data source {}", source.name);
    let find = |path: &str, kind: &str| find_variable(&what, variables, path, kind);
    let control = vec![
        find(&source.control.status, "INT")?,
        find(&source.control.age, "DINT")?,
        find(&source.control.fetch, "BOOL")?,
    ];
    Ok((control, plan_values(&what, &source.values, variables)?))
}

/// Finds the variables of `values` among the program's.
pub fn plan_values(
    what: &str,
    values: &[SourceValue],
    variables: &[Variable],
) -> Result<Vec<Planned>, String> {
    let find = |path: &str, kind: &str| find_variable(what, variables, path, kind);
    let mut planned = Vec::new();
    for value in values {
        let kind = program_kind(&value.kind);
        let target = match value.count {
            None => Target::One(find(&value.path, kind)?),
            Some(count) => {
                let elements = (0..count as i64)
                    .map(|i| find(&format!("{}[{}]", value.path.trim(), value.first + i), kind))
                    .collect::<Result<Vec<_>, String>>()?;
                let length = (!value.length.trim().is_empty())
                    .then(|| find(&value.length, "DINT"))
                    .transpose()?;
                Target::Many { elements, length }
            }
        };
        planned.push(Planned {
            value: value.clone(),
            target,
        });
    }
    Ok(planned)
}

/// A JSON value as a value of `kind`: numbers also from text ("12.5"), BOOL also from 0/1 and
/// "true"/"false", a STRING also from a number, cut to the longest the runtime carries.
pub fn convert(kind: &str, value: &Value) -> Result<IecValue, String> {
    let kind = program_kind(kind);
    let wrong = || format!("{} is not a {kind}", short(value));
    let value = match (kind, value) {
        ("STRING", Value::String(text)) => {
            let mut end = text.len().min(plc_runtime_client::MAX_STRING_BYTES);
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            return Ok(IecValue::String(text[..end].replace('\0', "")));
        }
        ("STRING", Value::Number(n)) => return convert(kind, &Value::String(n.to_string())),
        ("STRING", Value::Bool(b)) => return convert(kind, &Value::String(b.to_string())),
        ("BOOL", Value::Number(n)) => match n.as_f64() {
            Some(0.0) => Value::Bool(false),
            Some(1.0) => Value::Bool(true),
            _ => return Err(wrong()),
        },
        ("BOOL", Value::String(text)) => match text.trim().to_ascii_lowercase().as_str() {
            "true" | "1" => Value::Bool(true),
            "false" | "0" => Value::Bool(false),
            _ => return Err(wrong()),
        },
        (_, Value::String(text)) if kind != "BOOL" => {
            let text = text.trim();
            if let Ok(n) = text.parse::<i64>() {
                Value::from(n)
            } else if let Ok(n) = text.parse::<u64>() {
                Value::from(n)
            } else if let Some(n) = (kind != "REAL" && kind != "LREAL")
                .then(|| plc_runtime_client::datasources::timestamp_seconds(text))
                .flatten()
            {
                // A time for an integer variable: seconds since 1970 in UTC.
                Value::from(n)
            } else if let Some(n) = text
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .and_then(serde_json::Number::from_f64)
            {
                Value::Number(n)
            } else {
                return Err(wrong());
            }
        }
        _ => value.clone(),
    };
    // A whole number for an integer type, written as 12.0 in JSON.
    let value = match (&value, kind) {
        (Value::Number(n), "REAL" | "LREAL" | "BOOL" | "STRING") => Value::Number(n.clone()),
        (Value::Number(n), _) if n.is_f64() => match n.as_f64() {
            Some(x) if x.fract() == 0. && x.abs() < 9.0e15 => Value::from(x as i64),
            _ => return Err(wrong()),
        },
        _ => value,
    };
    // LINT/ULINT go as text, as the plugin API writes them.
    let value = match (kind, &value) {
        ("LINT" | "ULINT", Value::Number(n)) => Value::String(n.to_string()),
        _ => value,
    };
    IecValue::from_json(kind, &value).map_err(|_| wrong())
}

fn short(value: &Value) -> String {
    let text = value.to_string();
    if text.chars().count() > 40 {
        format!("{}…", text.chars().take(40).collect::<String>())
    } else {
        text
    }
}

/// The value 0 / FALSE / "" of `kind`, for array elements the answer did not have.
fn zero(kind: &str) -> IecValue {
    match program_kind(kind) {
        "BOOL" => IecValue::Bool(false),
        "STRING" => IecValue::String(String::new()),
        kind => convert(kind, &Value::from(0)).unwrap_or(IecValue::Bool(false)),
    }
}

/// NaN for a REAL or LREAL that the answer has no value for (null, or a field missing in an array
/// element, as forecasts often have): `None` for other types, which stay an error.
fn no_value(kind: &str) -> Option<IecValue> {
    match program_kind(kind) {
        "REAL" => Some(IecValue::Real(f32::NAN)),
        "LREAL" => Some(IecValue::Lreal(f64::NAN)),
        _ => None,
    }
}

/// `value` as `kind`, with NaN for null in a REAL or LREAL.
fn convert_or_nan(kind: &str, value: &Value) -> Result<IecValue, String> {
    match (value, no_value(kind)) {
        (Value::Null, Some(nan)) => Ok(nan),
        _ => convert(kind, value),
    }
}

pub(crate) fn job(variable: &Variable, value: IecValue) -> WriteJob {
    WriteJob {
        variable: variable.clone(),
        kind: WriteKind::Write,
        bytes: value.to_le_bytes(),
    }
}

/// The writes for `answer`: every value, or the first one missing or of the wrong kind.
pub fn extract(answer: &Value, planned: &[Planned]) -> Result<Vec<WriteJob>, String> {
    let mut jobs = Vec::new();
    for item in planned {
        let value = &item.value;
        let at = answer
            .pointer(&value.pointer)
            .ok_or_else(|| format!("{}: the answer has no {:?}", value.path, value.pointer))?;
        match &item.target {
            Target::One(variable) => {
                jobs.push(job(
                    variable,
                    convert_or_nan(&value.kind, at).map_err(|e| format!("{}: {e}", value.path))?,
                ));
            }
            Target::Many { elements, length } => {
                let list = at
                    .as_array()
                    .ok_or_else(|| format!("{}: {:?} is not a list", value.path, value.pointer))?;
                for (index, variable) in elements.iter().enumerate() {
                    let converted = match list.get(index) {
                        Some(element) => {
                            match (element.pointer(&value.field), no_value(&value.kind)) {
                                (None, Some(nan)) => nan,
                                (None, None) => {
                                    return Err(format!(
                                        "{}[{}]: the element has no {:?}",
                                        value.path,
                                        value.first + index as i64,
                                        value.field
                                    ))
                                }
                                (Some(element), _) => convert_or_nan(&value.kind, element)
                                    .map_err(|e| {
                                        format!(
                                            "{}[{}]: {e}",
                                            value.path,
                                            value.first + index as i64
                                        )
                                    })?,
                            }
                        }
                        None => zero(&value.kind),
                    };
                    jobs.push(job(variable, converted));
                }
                if let Some(length) = length {
                    jobs.push(job(
                        length,
                        IecValue::Dint(list.len().min(i32::MAX as usize) as i32),
                    ));
                }
            }
        }
    }
    Ok(jobs)
}

// ---------------------------------------------------------------------------------------------
// Running the sources

/// What a source thread needs from the controller.
pub trait Program: Send + Sync {
    /// The running program's identity.
    fn identity(&self) -> String;
    fn read(&self, variables: Vec<Variable>) -> Result<Vec<Vec<u8>>, String>;
    fn write(&self, jobs: Vec<WriteJob>) -> Result<(), String>;
}

/// One source ready to run.
pub struct Prepared {
    pub source: HttpSource,
    /// The address with its placeholders filled in by samples: the server it talks to.
    pub url: Url,
    pub template: Template,
    pub zone: Zone,
    /// The variables in the address: (the placeholder's path, the program's variable).
    pub url_variables: Vec<(String, Variable)>,
    /// status, age, fetch.
    pub control: Vec<Variable>,
    pub planned: Vec<Planned>,
}

/// A source with its address, time zone and variables found among the program's.
pub fn prepare(source: &HttpSource, variables: &[Variable]) -> Result<Prepared, String> {
    let what = format!("data source {}", source.name);
    let template = url_template::parse(source.url.trim()).map_err(|e| format!("{what}: {e}"))?;
    let url = parse_url(&template.sample()).map_err(|e| format!("{what}: {e}"))?;
    let zone = url_template::parse_zone(&source.time_zone).map_err(|e| format!("{what}: {e}"))?;
    let url_variables = template
        .variables()
        .into_iter()
        .map(|path| {
            let variable = variables
                .iter()
                .find(|v| v.path.eq_ignore_ascii_case(path))
                .ok_or_else(|| {
                    format!("{what}: {path} in the address is not a variable of the program")
                })?;
            if !VALUE_TYPES.contains(&variable.kind.as_str()) && variable.kind != "STRING" {
                return Err(format!(
                    "{what}: {path} in the address is a {}, not a number, BOOL or STRING",
                    variable.kind
                ));
            }
            Ok((path.to_owned(), variable.clone()))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let (control, planned) = plan(source, variables)?;
    Ok(Prepared {
        source: source.clone(),
        url,
        template,
        zone,
        url_variables,
        control,
        planned,
    })
}

/// Seconds east of UTC of the PLC's own time zone at `utc` (seconds since 1970).
#[cfg(unix)]
pub fn local_offset(utc: i64) -> i64 {
    let time = utc as libc::time_t;
    // SAFETY: localtime_r writes only into `tm`, which lives on this stack.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&time, &mut tm).is_null() {
            0
        } else {
            tm.tm_gmtoff as i64
        }
    }
}

/// Seconds east of UTC of the PC's time zone now (Windows: the simulation).
#[cfg(windows)]
pub fn local_offset(_utc: i64) -> i64 {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    // SAFETY: the call fills the struct it is given.
    unsafe {
        let mut info: TIME_ZONE_INFORMATION = std::mem::zeroed();
        let id = GetTimeZoneInformation(&mut info);
        let bias = info.Bias
            + match id {
                2 => info.DaylightBias,
                1 => info.StandardBias,
                _ => 0,
            };
        -i64::from(bias) * 60
    }
}

#[cfg(not(any(unix, windows)))]
pub fn local_offset(_utc: i64) -> i64 {
    0
}

/// The local time of `zone` as seconds since 1970 at `utc`.
pub fn local_seconds(zone: &Zone, utc: i64) -> i64 {
    utc + match zone {
        Zone::Plc => local_offset(utc),
        Zone::Utc => 0,
        Zone::Rule(rule) => rule.offset_at(utc),
    }
}

/// The sources of the running program and their threads.
#[derive(Default)]
pub struct Sources {
    setup: Option<DataSetup>,
    stop: Option<Arc<AtomicBool>>,
    statuses: Arc<Mutex<Vec<SourceStatus>>>,
    pub message: Option<String>,
}

impl Sources {
    /// Stops the threads of the sources before.
    pub fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop.store(true, Ordering::SeqCst);
        }
        self.setup = None;
        self.statuses
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    /// Runs `prepared` and `brokers` for the program `identity`, each on a thread of its own,
    /// with the secrets from `secrets`. The statuses list the web sources, then the brokers.
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        &mut self,
        setup: DataSetup,
        prepared: Vec<Prepared>,
        brokers: Vec<crate::mqtt_sources::PreparedBroker>,
        identity: String,
        program: std::sync::Weak<dyn Program>,
        secrets: Arc<Mutex<Secrets>>,
    ) {
        self.stop();
        let stop = Arc::new(AtomicBool::new(false));
        *self.statuses.lock().unwrap_or_else(|e| e.into_inner()) = prepared
            .iter()
            .map(|p| p.source.name.clone())
            .chain(brokers.iter().map(|b| b.broker.name.clone()))
            .map(|name| SourceStatus {
                name,
                status: STATUS_WAITING,
                ..Default::default()
            })
            .collect();
        let first_broker = prepared.len();
        for (index, source) in prepared.into_iter().enumerate() {
            let worker = Worker {
                index,
                source,
                identity: identity.clone(),
                program: program.clone(),
                secrets: secrets.clone(),
                statuses: self.statuses.clone(),
                stop: stop.clone(),
            };
            let name = format!("procerion-data-{index}");
            let _ = std::thread::Builder::new()
                .name(name)
                .spawn(move || worker.run());
        }
        for (offset, broker) in brokers.into_iter().enumerate() {
            let index = first_broker + offset;
            let worker = crate::mqtt_sources::Worker {
                index,
                broker,
                identity: identity.clone(),
                program: program.clone(),
                secrets: secrets.clone(),
                statuses: self.statuses.clone(),
                stop: stop.clone(),
            };
            let _ = std::thread::Builder::new()
                .name(format!("procerion-mqtt-{offset}"))
                .spawn(move || worker.run());
        }
        self.stop = Some(stop);
        self.setup = Some(setup);
        self.message = None;
    }

    pub fn status(&self) -> DataStatus {
        DataStatus {
            configured: self.setup.is_some(),
            sources: self
                .statuses
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            message: self.message.clone(),
        }
    }
}

impl Drop for Sources {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

struct Worker {
    index: usize,
    source: Prepared,
    identity: String,
    program: std::sync::Weak<dyn Program>,
    secrets: Arc<Mutex<Secrets>>,
    statuses: Arc<Mutex<Vec<SourceStatus>>>,
    stop: Arc<AtomicBool>,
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

    /// The program, while it is still the one the source belongs to.
    fn program(&self) -> Option<Arc<dyn Program>> {
        self.program
            .upgrade()
            .filter(|program| program.identity() == self.identity)
    }

    fn run(self) {
        let interval = Duration::from_secs(self.source.source.interval_s as u64);
        let [status, age, fetch] = [0, 1, 2].map(|i| self.source.control[i].clone());
        let mut last_ok: Option<Instant> = None;
        let mut code = STATUS_WAITING;
        let mut due = Instant::now();
        let mut last_logged: Option<(String, Instant)> = None;
        let mut age_written = None;
        loop {
            if self.stop.load(Ordering::SeqCst) {
                return;
            }
            let Some(program) = self.program() else {
                return;
            };
            let asked = program
                .read(vec![fetch.clone()])
                .ok()
                .and_then(|values| values.first().and_then(|b| b.first().copied()))
                .is_some_and(|b| b != 0);
            if asked || Instant::now() >= due {
                let texts = self.url_texts(program.as_ref());
                drop(program);
                let outcome = self.fetch_once(&texts);
                if self.stop.load(Ordering::SeqCst) {
                    return;
                }
                let Some(program) = self.program() else {
                    return;
                };
                let mut jobs = Vec::new();
                let message = match outcome {
                    Ok((values, note)) => {
                        jobs = values;
                        code = STATUS_OK;
                        last_ok = Some(Instant::now());
                        note
                    }
                    Err(failure) => {
                        code = failure.status;
                        failure.message
                    }
                };
                jobs.push(job(&status, IecValue::Int(code)));
                jobs.push(job(
                    &age,
                    IecValue::Dint(
                        last_ok.map_or(-1, |t| t.elapsed().as_secs().min(i32::MAX as u64) as i32),
                    ),
                ));
                jobs.push(job(&fetch, IecValue::Bool(false)));
                if let Err(error) = program.write(jobs) {
                    code = STATUS_WRITE;
                    let _ = program.write(vec![
                        job(&status, IecValue::Int(code)),
                        job(&fetch, IecValue::Bool(false)),
                    ]);
                    self.update(|s| {
                        s.status = code;
                        s.message = error.clone();
                    });
                    self.log(&mut last_logged, &error);
                } else {
                    self.update(|s| {
                        s.status = code;
                        if code == STATUS_OK {
                            s.last_ok_ms = Some(now_ms());
                        }
                        s.message = message.clone();
                    });
                    if code != STATUS_OK {
                        self.log(&mut last_logged, &message);
                    }
                }
                age_written = Some(Instant::now());
                due = Instant::now() + interval;
                continue;
            }
            // The age once a second.
            if age_written.is_none_or(|t: Instant| t.elapsed() >= Duration::from_secs(1)) {
                let seconds =
                    last_ok.map_or(-1, |t| t.elapsed().as_secs().min(i32::MAX as u64) as i32);
                let _ = program.write(vec![
                    job(&age, IecValue::Dint(seconds)),
                    job(&status, IecValue::Int(code)),
                ]);
                age_written = Some(Instant::now());
            }
            drop(program);
            std::thread::sleep(POLL);
        }
    }

    /// One line in the log per new problem, or the same again after ten minutes.
    fn log(&self, last: &mut Option<(String, Instant)>, message: &str) {
        let again = last
            .as_ref()
            .is_none_or(|(text, at)| text != message || at.elapsed() >= Duration::from_secs(600));
        if again {
            eprintln!("data source {}: {message}", self.source.source.name);
            *last = Some((message.to_owned(), Instant::now()));
        }
    }

    /// The values of the variables in the address, as text, read now.
    fn url_texts(&self, program: &dyn Program) -> BTreeMap<String, String> {
        let variables = &self.source.url_variables;
        if variables.is_empty() {
            return BTreeMap::new();
        }
        let Ok(values) = program.read(variables.iter().map(|(_, v)| v.clone()).collect()) else {
            return BTreeMap::new();
        };
        variables
            .iter()
            .zip(values)
            .filter_map(|((path, variable), bytes)| {
                let text = crate::mqtt_sources::message_text(&variable.kind, &bytes)?;
                Some((path.to_ascii_uppercase(), text))
            })
            .collect()
    }

    /// One fetch (a GET per day): the values to write and a note, or why not.
    fn fetch_once(
        &self,
        texts: &BTreeMap<String, String>,
    ) -> Result<(Vec<WriteJob>, String), Failure> {
        let source = &self.source.source;
        self.update(|s| {
            s.last_try_ms = Some(now_ms());
            s.fetches += 1;
        });
        let utc = (now_ms() / 1000) as i64;
        let local = local_seconds(&self.source.zone, utc);
        let days = source.days.max(1);
        // The secrets only while the addresses and headers are made, not over the network.
        let (headers, urls) = {
            let secrets = self.secrets.lock().unwrap_or_else(|e| e.into_inner());
            let headers = headers(&source.headers, &secrets)?;
            let urls = (0..days)
                .map(|day| address(&self.source, local, day as i32, texts, &secrets))
                .collect::<Result<Vec<_>, Failure>>()?;
            (headers, urls)
        };
        let mut answers = Vec::new();
        let mut bytes = 0u64;
        let mut last_status = 0;
        for (day, url) in urls.iter().enumerate() {
            let answer = fetch(
                url,
                &headers,
                Duration::from_millis(source.timeout_ms as u64),
                source.max_bytes as usize,
                &source.ca_pem,
            )?;
            bytes += answer.body.len() as u64;
            last_status = answer.status;
            self.update(|s| {
                s.http_status = Some(answer.status);
                s.bytes = bytes;
            });
            // A later day the server does not have yet.
            if day > 0 && answer.status == 404 {
                break;
            }
            answers.push(json_of(&answer)?);
        }
        let got = answers.len();
        let joined = if days == 1 {
            answers.pop().unwrap_or(Value::Null)
        } else {
            join_days(answers, &source.join).map_err(|message| Failure {
                status: STATUS_VALUE,
                message,
                http_status: Some(last_status),
            })?
        };
        let jobs = extract(&joined, &self.source.planned).map_err(|message| Failure {
            status: STATUS_VALUE,
            message,
            http_status: Some(last_status),
        })?;
        let note = if days == 1 {
            format!("HTTP {last_status} · {bytes} bytes")
        } else if got < days as usize {
            format!("{got} of {days} days (the next are not there yet) · {bytes} bytes")
        } else {
            format!("{got} of {days} days · {bytes} bytes")
        };
        Ok((jobs, note))
    }
}

/// The request headers, with the secrets in.
pub fn headers(headers: &[Header], secrets: &Secrets) -> Result<Vec<(String, String)>, Failure> {
    headers
        .iter()
        .map(|header| match (&header.value, &header.secret) {
            (Some(value), _) => Ok((header.name.clone(), value.clone())),
            (None, Some(secret)) => match secrets.get(secret) {
                Some(value) => Ok((header.name.clone(), format!("{}{value}", header.prefix))),
                None => Err(Failure {
                    status: STATUS_SECRET,
                    message: format!("the secret {secret} is not kept on the PLC (set it in Studio: Data sources → Secrets)"),
                    http_status: None,
                }),
            },
            (None, None) => Ok((header.name.clone(), String::new())),
        })
        .collect()
}

/// The address of `day` (0 = the first) at the local time `local`: the placeholders filled
/// in with `texts` (the address's variables by upper-case path) and `secrets`.
pub fn address(
    prepared: &Prepared,
    local: i64,
    day: i32,
    texts: &BTreeMap<String, String>,
    secrets: &Secrets,
) -> Result<Url, Failure> {
    if prepared.template.is_plain() {
        return Ok(prepared.url.clone());
    }
    let rendered = prepared
        .template
        .render(&url_template::Fill {
            local_seconds: local,
            day,
            variable: &|path| texts.get(&path.to_ascii_uppercase()).cloned(),
            secret: &|name| secrets.get(name).map(str::to_owned),
        })
        .map_err(|missing| match missing {
            Missing::Variable(path) => Failure {
                status: STATUS_VALUE,
                message: format!("{path} in the address could not be read"),
                http_status: None,
            },
            Missing::Secret(name) => Failure {
                status: STATUS_SECRET,
                message: format!("the secret {name} is not kept on the PLC (set it in Studio: Data sources → Secrets)"),
                http_status: None,
            },
        })?;
    // Never the address in the words: it may hold a secret.
    parse_url(&rendered).map_err(|_| Failure {
        status: STATUS_VALUE,
        message: "the address filled in is not an address".into(),
        http_status: None,
    })
}

/// The JSON of an answer with a 2xx status, or the status and words for what is wrong.
pub fn json_of(answer: &Answer) -> Result<Value, Failure> {
    if !(200..300).contains(&answer.status) {
        let mut message = format!("the server answered HTTP {}", answer.status);
        if let (300..=399, Some(location)) = (answer.status, &answer.location) {
            message.push_str(&format!(" (moved to {location}; use that address)"));
        }
        return Err(Failure {
            status: STATUS_HTTP,
            message,
            http_status: Some(answer.status),
        });
    }
    serde_json::from_slice(&answer.body).map_err(|e| Failure {
        status: STATUS_NOT_JSON,
        message: format!("the answer is not JSON: {e}"),
        http_status: Some(answer.status),
    })
}

/// What an answer gives: the writes, or the status and words for what is wrong with it.
pub fn judge(answer: &Answer, planned: &[Planned]) -> Result<Vec<WriteJob>, Failure> {
    let json = json_of(answer)?;
    extract(&json, planned).map_err(|message| Failure {
        status: STATUS_VALUE,
        message,
        http_status: Some(answer.status),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::net::TcpListener;

    /// A web server on 127.0.0.1 answering each connection with the next of `answers` (raw
    /// bytes after the request head), recording the requests.
    pub(crate) struct Server {
        pub address: String,
        pub requests: Arc<Mutex<Vec<String>>>,
    }

    pub(crate) fn server(answers: Vec<Vec<u8>>) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        std::thread::spawn(move || {
            let mut answers = answers.into_iter();
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
                    head.push(byte[0]);
                }
                seen.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&head).into_owned());
                let Some(answer) = answers.next() else { return };
                if answer == b"SILENT" {
                    std::thread::sleep(Duration::from_secs(3));
                    continue;
                }
                let _ = stream.write_all(&answer);
            }
        });
        Server { address, requests }
    }

    #[test]
    fn the_days_are_joined_at_their_array() {
        let days = vec![
            serde_json::json!({"area": "NO3", "prices": [1, 2]}),
            serde_json::json!({"area": "NO3", "prices": [3]}),
        ];
        assert_eq!(
            join_days(days.clone(), "/prices").unwrap(),
            serde_json::json!({"area": "NO3", "prices": [1, 2, 3]})
        );
        assert_eq!(
            join_days(vec![serde_json::json!([1]), serde_json::json!([2, 3])], "").unwrap(),
            serde_json::json!([1, 2, 3])
        );
        assert!(join_days(days, "/area")
            .unwrap_err()
            .contains("not an array"));
        let Zone::Rule(oslo) = url_template::parse_zone("CET-1CEST,M3.5.0,M10.5.0/3").unwrap()
        else {
            panic!()
        };
        // 23:30 UTC on 21 December is 00:30 on the 22nd in Norway.
        let utc = 1_797_895_800;
        assert_eq!(
            url_template::date_text(local_seconds(&Zone::Rule(oslo), utc), "YYYY-MM-DD hh:mm"),
            "2026-12-22 00:30"
        );
        assert_eq!(
            url_template::date_text(local_seconds(&Zone::Utc, utc), "YYYY-MM-DD hh:mm"),
            "2026-12-21 23:30"
        );
        // The PLC's own zone is some whole number of quarter hours from UTC.
        assert_eq!(local_offset(utc) % 900, 0);
    }

    pub(crate) fn ok(body: &str) -> Vec<u8> {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    }

    pub(crate) fn variable(path: &str, kind: &str) -> Variable {
        Variable {
            path: path.to_ascii_uppercase(),
            kind: kind.into(),
            array: 0,
            element: 0,
        }
    }

    #[test]
    fn addresses_are_split_for_a_get() {
        assert_eq!(
            parse_url("https://api.example.org/v1/prices?area=NO1#x").unwrap(),
            Url {
                tls: true,
                host: "api.example.org".into(),
                port: 443,
                target: "/v1/prices?area=NO1".into()
            }
        );
        assert_eq!(
            parse_url("http://[::1]:8080?a=1").unwrap(),
            Url {
                tls: false,
                host: "::1".into(),
                port: 8080,
                target: "/?a=1".into()
            }
        );
        assert_eq!(parse_url("HTTP://plc").unwrap().target, "/");
        assert!(parse_url("https://user:pw@host/")
            .unwrap_err()
            .contains("secret"));
        assert!(parse_url("http://host:0/").is_err());
        assert!(parse_url("ftp://host/").is_err());
    }

    #[test]
    fn answers_come_by_length_chunks_or_close_and_never_larger_than_allowed() {
        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n{\"a\"\r\n6;x=1\r\n:12.5}\r\n0\r\n\r\n".to_vec();
        let closed = b"HTTP/1.1 200 OK\r\n\r\n[1,2,3]".to_vec();
        let big = ok(&"x".repeat(5000));
        let server = server(vec![
            ok("{\"a\":1}"),
            chunked,
            closed,
            big,
            b"SILENT".to_vec(),
        ]);
        let url = parse_url(&format!("http://{}/prices?area=NO1", server.address)).unwrap();
        let get = |max| {
            fetch(
                &url,
                &[("X-Api-Key".into(), "k1".into())],
                Duration::from_millis(800),
                max,
                "",
            )
        };
        assert_eq!(get(1024).unwrap().body, b"{\"a\":1}");
        assert_eq!(get(1024).unwrap().body, b"{\"a\":12.5}");
        assert_eq!(get(1024).unwrap().body, b"[1,2,3]");
        assert_eq!(get(1024).unwrap_err().status, STATUS_TOO_BIG);
        let silent = get(1024).unwrap_err();
        assert_eq!(silent.status, STATUS_CONNECTION);
        assert!(silent.message.contains("800 ms"), "{}", silent.message);
        let request = server.requests.lock().unwrap()[0].clone();
        assert!(
            request.starts_with("GET /prices?area=NO1 HTTP/1.1\r\n"),
            "{request}"
        );
        assert!(request.contains(&format!("Host: {}\r\n", server.address)));
        assert!(request.contains("X-Api-Key: k1\r\n") && request.contains("Connection: close\r\n"));
    }

    #[test]
    fn values_are_picked_out_by_pointer_and_converted_to_the_variables_types() {
        let answer: Value = serde_json::from_str(
            r#"{"now":{"price":"1.25","area":"NO1","ok":1},"count":"7","hours":[{"v":0.5},{"v":-0.25},{"v":2}]}"#,
        )
        .unwrap();
        let source = HttpSource {
            name: "Spot".into(),
            url: "http://x/".into(),
            interval_s: 900,
            timeout_ms: 1000,
            max_bytes: 4096,
            ca_pem: String::new(),
            days: 1,
            join: String::new(),
            time_zone: String::new(),
            control: plc_runtime_client::datasources::SourceControl {
                status: "M.S".into(),
                age: "M.A".into(),
                fetch: "M.F".into(),
            },
            headers: vec![],
            values: vec![
                SourceValue {
                    pointer: "/now/price".into(),
                    path: "M.Price".into(),
                    kind: "REAL".into(),
                    count: None,
                    first: 0,
                    field: String::new(),
                    length: String::new(),
                },
                SourceValue {
                    pointer: "/now/area".into(),
                    path: "M.Area".into(),
                    kind: "STRING[8]".into(),
                    count: None,
                    first: 0,
                    field: String::new(),
                    length: String::new(),
                },
                SourceValue {
                    pointer: "/now/ok".into(),
                    path: "M.Ok".into(),
                    kind: "BOOL".into(),
                    count: None,
                    first: 0,
                    field: String::new(),
                    length: String::new(),
                },
                SourceValue {
                    pointer: "/count".into(),
                    path: "M.Count".into(),
                    kind: "INT".into(),
                    count: None,
                    first: 0,
                    field: String::new(),
                    length: String::new(),
                },
                SourceValue {
                    pointer: "/hours".into(),
                    path: "M.Hours".into(),
                    kind: "LREAL".into(),
                    count: Some(4),
                    first: 1,
                    field: "/v".into(),
                    length: "M.N".into(),
                },
            ],
        };
        let mut variables = vec![
            variable("M.S", "INT"),
            variable("M.A", "DINT"),
            variable("M.F", "BOOL"),
            variable("M.Price", "REAL"),
            variable("M.Area", "STRING"),
            variable("M.Ok", "BOOL"),
            variable("M.Count", "INT"),
            variable("M.N", "DINT"),
        ];
        variables.extend((1..=4).map(|i| variable(&format!("M.Hours[{i}]"), "LREAL")));
        let (control, planned) = plan(&source, &variables).unwrap();
        assert_eq!(control[0].path, "M.S");
        let jobs = extract(&answer, &planned).unwrap();
        let value = |path: &str| {
            let job = jobs
                .iter()
                .find(|j| j.variable.path == path.to_ascii_uppercase())
                .unwrap();
            IecValue::from_le_bytes(&job.variable.kind, &job.bytes).unwrap()
        };
        assert_eq!(value("M.Price"), IecValue::Real(1.25));
        assert_eq!(value("M.Area"), IecValue::String("NO1".into()));
        assert_eq!(value("M.Ok"), IecValue::Bool(true));
        assert_eq!(value("M.Count"), IecValue::Int(7));
        assert_eq!(value("M.Hours[1]"), IecValue::Lreal(0.5));
        assert_eq!(value("M.Hours[2]"), IecValue::Lreal(-0.25));
        assert_eq!(value("M.Hours[3]"), IecValue::Lreal(2.));
        assert_eq!(
            value("M.Hours[4]"),
            IecValue::Lreal(0.),
            "an element the answer lacks is 0"
        );
        assert_eq!(value("M.N"), IecValue::Dint(3));
        // A missing value or one of the wrong kind: nothing is written.
        let wrong: Value = serde_json::from_str(
            r#"{"now":{"price":"high","area":"NO1","ok":1},"count":7,"hours":[]}"#,
        )
        .unwrap();
        assert!(extract(&wrong, &planned).unwrap_err().contains("M.Price"));
        let missing: Value = serde_json::from_str(r#"{"now":{}}"#).unwrap();
        assert!(extract(&missing, &planned)
            .unwrap_err()
            .contains("/now/price"));
        // Null in a REAL, and null or a missing field in a REAL array element, is NaN: a
        // forecast that lacks a value at some points. Other types stay an error.
        let gaps: Value = serde_json::from_str(
            r#"{"now":{"price":null,"area":"NO1","ok":1},"count":7,"hours":[{"v":1},{"v":null},{}]}"#,
        )
        .unwrap();
        let jobs = extract(&gaps, &planned).unwrap();
        let value = |path: &str| {
            let job = jobs
                .iter()
                .find(|j| j.variable.path == path.to_ascii_uppercase())
                .unwrap();
            IecValue::from_le_bytes(&job.variable.kind, &job.bytes).unwrap()
        };
        assert!(matches!(value("M.Price"), IecValue::Real(x) if x.is_nan()));
        assert_eq!(value("M.Hours[1]"), IecValue::Lreal(1.));
        assert!(matches!(value("M.Hours[2]"), IecValue::Lreal(x) if x.is_nan()));
        assert!(matches!(value("M.Hours[3]"), IecValue::Lreal(x) if x.is_nan()));
        assert_eq!(value("M.N"), IecValue::Dint(3));
        let null_count: Value = serde_json::from_str(
            r#"{"now":{"price":1,"area":"NO1","ok":1},"count":null,"hours":[]}"#,
        )
        .unwrap();
        assert!(extract(&null_count, &planned)
            .unwrap_err()
            .contains("M.Count"));
        assert!(convert("INT", &Value::from(40000)).is_err());
        assert_eq!(
            convert("DINT", &serde_json::json!(12.0)).unwrap(),
            IecValue::Dint(12)
        );
        assert!(convert("DINT", &serde_json::json!(12.5)).is_err());
        // A time for an integer variable is seconds since 1970 in UTC; not for a REAL.
        assert_eq!(
            convert("LINT", &serde_json::json!("2026-12-09T00:00:00+01:00")).unwrap(),
            IecValue::Lint(1_796_770_800)
        );
        assert_eq!(
            convert("DINT", &serde_json::json!("2026-12-08T23:00:00Z")).unwrap(),
            IecValue::Dint(1_796_770_800)
        );
        assert!(convert("INT", &serde_json::json!("2026-12-08T23:00:00Z")).is_err());
        assert!(convert("REAL", &serde_json::json!("2026-12-08T23:00:00Z")).is_err());
        // A variable the program lacks is found before anything runs.
        variables.retain(|v| v.path != "M.HOURS[4]");
        assert!(plan(&source, &variables)
            .unwrap_err()
            .contains("M.Hours[4]"));
    }

    #[test]
    fn an_answer_is_judged_by_its_status_and_body() {
        let planned = vec![];
        let answer = |status, body: &str| Answer {
            status,
            body: body.as_bytes().to_vec(),
            location: Some("https://new/".into()),
        };
        assert!(judge(&answer(200, "{}"), &planned).unwrap().is_empty());
        let moved = judge(&answer(301, ""), &planned).unwrap_err();
        assert_eq!(moved.status, STATUS_HTTP);
        assert!(moved.message.contains("https://new/"));
        assert_eq!(
            judge(&answer(200, "<html>"), &planned).unwrap_err().status,
            STATUS_NOT_JSON
        );
    }

    #[test]
    fn secrets_are_kept_privately_and_a_missing_one_is_named() {
        let dir = tempfile::tempdir().unwrap();
        let mut secrets = Secrets::open(dir.path());
        let header = Header {
            name: "Authorization".into(),
            value: None,
            secret: Some("spot".into()),
            prefix: "Bearer ".into(),
        };
        let missing = headers(std::slice::from_ref(&header), &secrets).unwrap_err();
        assert_eq!(missing.status, STATUS_SECRET);
        secrets
            .set(&SecretSet {
                name: "spot".into(),
                value: "tok-123".into(),
            })
            .unwrap();
        assert_eq!(
            headers(&[header], &secrets).unwrap(),
            [("Authorization".to_owned(), "Bearer tok-123".to_owned())]
        );
        let again = Secrets::open(dir.path());
        assert_eq!(again.list().names, ["spot"]);
        assert_eq!(again.get("spot"), Some("tok-123"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.path().join(SECRETS_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        secrets
            .set(&SecretSet {
                name: "spot".into(),
                value: String::new(),
            })
            .unwrap();
        assert!(Secrets::open(dir.path()).list().names.is_empty());
    }
}
