//! EtherNet/IP adapters (runtime v0.57.0, F3): a coupler, a drive or a valve terminal that an
//! EtherNet/IP scanner reaches with an implicit (class 1) connection. The runtime is the
//! scanner (originator): it opens a session over TCP 44818, makes the connection with
//! Forward_Open to the adapter's assemblies, and then exchanges the input assembly (T→O) and
//! the output assembly (O→T) over UDP 2222 at the requested packet interval (RPI). The input
//! assembly's bytes are the device's part of the input image, the output assembly's bytes come
//! from its part of the output image, so the program reads `Status AT %IB2000 : BYTE`.
//!
//! The bus `ethernetip` in `fieldbus.json`:
//!
//! ```json
//! { "name": "Drive1", "vendor": "generic", "article": "ethernet-ip", "address": "192.168.1.40",
//!   "input_offset": 2000, "output_offset": 2000,
//!   "communication": { "rpi_ms": 10,
//!     "input": { "instance": 100, "size": 8 }, "output": { "instance": 150, "size": 4 },
//!     "config": { "instance": 1 } } }
//! ```
//!
//! Written from the encapsulation and CIP rules (ODVA, The CIP Networks Library vol. 1 and 2),
//! no foreign code. The output connection carries the 32-bit run/idle header by default
//! (`run_idle_output`): while the program runs the runtime sends RUN, when it stops IDLE, so the
//! adapter puts its outputs in their idle state (as it is configured: off or hold). A device
//! whose output connection has no such header gets zeros when the program stops. Nothing goes
//! out as RUN before the program has scanned twice after a start. When the adapter's data stop
//! for the connection's timeout (RPI × 4 << `multiplier`) the device is lost and the runtime
//! makes the connection again; when the runtime lets the device go it closes the connection
//! (Forward_Close).
//!
//! Inputs from the adapter come to one UDP socket per process on port 2222 (the standard's port;
//! a test or a PLC where it is taken uses another and tells the adapter in the Forward_Open), and
//! are sorted by connection ID.
//!
//! Not yet: Large_Forward_Open (connections over 505 bytes), multicast inputs, explicit
//! messages from the program, EDS import in the runtime (Studio does it).
use crate::io::{EmergencyOff, IoAdapter};
use serde::Deserialize;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

/// The encapsulation port (TCP and UDP).
pub const PORT: u16 = 44818;
/// The port of implicit (class 1) data.
pub const IO_PORT: u16 = 2222;
/// The largest connection a Forward_Open (not Large_Forward_Open) can make: 511 bytes less the
/// sequence count and the run/idle header.
pub const MAX_DATA: u16 = 505;

const LIST_IDENTITY: u16 = 0x63;
const REGISTER_SESSION: u16 = 0x65;
const UNREGISTER_SESSION: u16 = 0x66;
const SEND_RR_DATA: u16 = 0x6F;

const ITEM_NULL: u16 = 0x0000;
const ITEM_IDENTITY: u16 = 0x000C;
const ITEM_CONNECTED_DATA: u16 = 0x00B1;
const ITEM_UNCONNECTED_DATA: u16 = 0x00B2;
const ITEM_SOCKADDR_O_T: u16 = 0x8000;
const ITEM_SOCKADDR_T_O: u16 = 0x8001;
const ITEM_SEQUENCED_ADDRESS: u16 = 0x8002;

const FORWARD_OPEN: u8 = 0x54;
const FORWARD_CLOSE: u8 = 0x4E;
/// The connection manager: class 6, instance 1.
const CONNECTION_MANAGER: [u8; 4] = [0x20, 0x06, 0x24, 0x01];

/// The originator's vendor ID in Forward_Open (with the originator serial number it names the
/// connection; Procerion has no ODVA vendor ID).
pub const ORIGINATOR_VENDOR: u16 = 0xFFFE;

// ------------------------------------------------------------------------------------------
// Encapsulation (vol. 2 chapter 2).

/// An encapsulation header and its data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    pub command: u16,
    pub session: u32,
    pub status: u32,
    pub context: [u8; 8],
    pub data: Vec<u8>,
}

impl Packet {
    pub fn new(command: u16, session: u32, data: Vec<u8>) -> Self {
        Self {
            command,
            session,
            status: 0,
            context: *b"procerio",
            data,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(24 + self.data.len());
        out.extend_from_slice(&self.command.to_le_bytes());
        out.extend_from_slice(&(self.data.len() as u16).to_le_bytes());
        out.extend_from_slice(&self.session.to_le_bytes());
        out.extend_from_slice(&self.status.to_le_bytes());
        out.extend_from_slice(&self.context);
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&self.data);
        out
    }

    /// A packet from the start of `data`, and how many bytes it took; None when incomplete.
    pub fn decode(data: &[u8]) -> Option<(Self, usize)> {
        if data.len() < 24 {
            return None;
        }
        let length = usize::from(u16::from_le_bytes([data[2], data[3]]));
        let end = 24 + length;
        if data.len() < end {
            return None;
        }
        Some((
            Self {
                command: u16::from_le_bytes([data[0], data[1]]),
                session: u32::from_le_bytes(data[4..8].try_into().ok()?),
                status: u32::from_le_bytes(data[8..12].try_into().ok()?),
                context: data[12..20].try_into().ok()?,
                data: data[24..end].to_vec(),
            },
            end,
        ))
    }
}

/// The text of an encapsulation status.
pub fn status_text(status: u32) -> String {
    match status {
        0x0001 => "invalid or unsupported command".into(),
        0x0002 => "insufficient memory in the adapter".into(),
        0x0003 => "poorly formed data".into(),
        0x0064 => "invalid session handle".into(),
        0x0065 => "invalid length".into(),
        0x0069 => "unsupported protocol version".into(),
        other => format!("encapsulation status 0x{other:04X}"),
    }
}

/// Common packet format items.
pub fn cpf(items: &[(u16, &[u8])]) -> Vec<u8> {
    let mut out = (items.len() as u16).to_le_bytes().to_vec();
    for (kind, data) in items {
        out.extend_from_slice(&kind.to_le_bytes());
        out.extend_from_slice(&(data.len() as u16).to_le_bytes());
        out.extend_from_slice(data);
    }
    out
}

/// The items of a common packet format.
pub fn items(data: &[u8]) -> Result<Vec<(u16, &[u8])>, String> {
    let count = u16::from_le_bytes([
        *data.first().ok_or("no item count")?,
        *data.get(1).ok_or("no item count")?,
    ]);
    let mut at = 2;
    let mut out = Vec::new();
    for _ in 0..count {
        let head = data.get(at..at + 4).ok_or("an item is cut short")?;
        let kind = u16::from_le_bytes([head[0], head[1]]);
        let length = usize::from(u16::from_le_bytes([head[2], head[3]]));
        let body = data
            .get(at + 4..at + 4 + length)
            .ok_or("an item is cut short")?;
        out.push((kind, body));
        at += 4 + length;
    }
    Ok(out)
}

/// A socket address item (big-endian, as `struct sockaddr_in`).
pub fn sockaddr(address: SocketAddrV4) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[0..2].copy_from_slice(&2u16.to_be_bytes());
    out[2..4].copy_from_slice(&address.port().to_be_bytes());
    out[4..8].copy_from_slice(&address.ip().octets());
    out
}

pub fn read_sockaddr(data: &[u8]) -> Option<SocketAddrV4> {
    if data.len() < 8 {
        return None;
    }
    let port = u16::from_be_bytes([data[2], data[3]]);
    Some(SocketAddrV4::new(
        Ipv4Addr::new(data[4], data[5], data[6], data[7]),
        port,
    ))
}

// ------------------------------------------------------------------------------------------
// Identity (ListIdentity, vol. 2 2-4.3).

/// What a device answers ListIdentity with.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Identity {
    pub address: Option<SocketAddrV4>,
    pub vendor_id: u16,
    pub device_type: u16,
    pub product_code: u16,
    pub major: u8,
    pub minor: u8,
    pub status: u16,
    pub serial: u32,
    pub name: String,
    pub state: u8,
}

impl Identity {
    pub fn item(&self) -> Vec<u8> {
        let mut out = 1u16.to_le_bytes().to_vec();
        out.extend_from_slice(&sockaddr(
            self.address
                .unwrap_or(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, PORT)),
        ));
        out.extend_from_slice(&self.vendor_id.to_le_bytes());
        out.extend_from_slice(&self.device_type.to_le_bytes());
        out.extend_from_slice(&self.product_code.to_le_bytes());
        out.extend_from_slice(&[self.major, self.minor]);
        out.extend_from_slice(&self.status.to_le_bytes());
        out.extend_from_slice(&self.serial.to_le_bytes());
        out.push(self.name.len().min(255) as u8);
        out.extend_from_slice(&self.name.as_bytes()[..self.name.len().min(255)]);
        out.push(self.state);
        out
    }

    pub fn parse(item: &[u8]) -> Result<Self, String> {
        let short = || "an identity item is cut short".to_string();
        let u16_at = |at: usize| -> Result<u16, String> {
            Ok(u16::from_le_bytes([
                *item.get(at).ok_or_else(short)?,
                *item.get(at + 1).ok_or_else(short)?,
            ]))
        };
        let address = read_sockaddr(item.get(2..18).ok_or_else(short)?);
        let name_length = usize::from(*item.get(32).ok_or_else(short)?);
        let name = item.get(33..33 + name_length).ok_or_else(short)?;
        Ok(Self {
            address,
            vendor_id: u16_at(18)?,
            device_type: u16_at(20)?,
            product_code: u16_at(22)?,
            major: *item.get(24).ok_or_else(short)?,
            minor: *item.get(25).ok_or_else(short)?,
            status: u16_at(26)?,
            serial: u32::from_le_bytes(item.get(28..32).ok_or_else(short)?.try_into().unwrap()),
            name: name.iter().map(|&c| c as char).collect(),
            state: item.get(33 + name_length).copied().unwrap_or(0xFF),
        })
    }
}

// ------------------------------------------------------------------------------------------
// CIP (vol. 1).

/// A logical segment: class 0x20, instance 0x24, connection point 0x2C (8 or 16 bits).
fn logical(out: &mut Vec<u8>, kind: u8, value: u32) {
    if value <= 0xFF {
        out.extend_from_slice(&[kind, value as u8]);
    } else {
        out.extend_from_slice(&[kind | 1, 0]);
        out.extend_from_slice(&(value as u16).to_le_bytes());
    }
}

/// A CIP request: service, path (padded to words) and data.
pub fn request(service: u8, path: &[u8], data: &[u8]) -> Vec<u8> {
    let mut out = vec![service, (path.len() / 2) as u8];
    out.extend_from_slice(path);
    out.extend_from_slice(data);
    out
}

/// A CIP reply: (service, general status, extended status, data).
pub type Reply<'a> = (u8, u8, Vec<u16>, &'a [u8]);
/// Items of a CPF list: (type, data).
pub type Items = Vec<(u16, Vec<u8>)>;

/// Parses a CIP reply.
pub fn reply(data: &[u8]) -> Result<Reply<'_>, String> {
    if data.len() < 4 {
        return Err("a CIP reply is cut short".into());
    }
    let words = usize::from(data[3]);
    let extended = (0..words)
        .map(|n| {
            data.get(4 + 2 * n..6 + 2 * n)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .ok_or_else(|| "a CIP reply is cut short".to_string())
        })
        .collect::<Result<Vec<u16>, String>>()?;
    Ok((data[0], data[2], extended, &data[4 + 2 * words..]))
}

/// The text of a CIP general status (and the connection manager's extended status).
pub fn cip_text(general: u8, extended: &[u16]) -> String {
    let text = match general {
        0x01 => "connection failure",
        0x02 => "resource unavailable",
        0x03 => "invalid parameter value",
        0x04 => "path segment error",
        0x05 => "path destination unknown",
        0x08 => "service not supported",
        0x0C => "object state conflict",
        0x13 => "not enough data",
        0x15 => "too much data",
        0x16 => "object does not exist",
        0x1E => "embedded service error",
        0x26 => "path size invalid",
        _ => "",
    };
    let detail = extended.first().map(|&e| match e {
        0x0100 => "connection in use or duplicate Forward_Open".to_string(),
        0x0103 => "transport class and trigger not supported".into(),
        0x0106 => "ownership conflict (another scanner owns the outputs)".into(),
        0x0107 => "target connection not found".into(),
        0x0108 => "invalid network connection parameter".into(),
        0x0109 => "invalid connection size".into(),
        0x0111 => "RPI not supported".into(),
        0x0113 => "out of connections".into(),
        0x0114 => "vendor ID or product code does not match".into(),
        0x0115 => "device type does not match".into(),
        0x0116 => "revision does not match".into(),
        0x0117 => "invalid produced or consumed application path".into(),
        0x0118 => "invalid or inconsistent configuration path".into(),
        0x0119 => "non-listen only connection not opened".into(),
        0x0127 => "invalid O→T size (the output assembly has another size)".into(),
        0x0128 => "invalid T→O size (the input assembly has another size)".into(),
        0x0129 => "invalid configuration application path".into(),
        0x012A => "invalid consuming application path".into(),
        0x012B => "invalid producing application path".into(),
        0x0203 => "connection timed out".into(),
        0x0204 => "unconnected request timed out".into(),
        0x0315 => "invalid segment in the connection path".into(),
        other => format!("extended status 0x{other:04X}"),
    });
    match (text, detail) {
        ("", None) => format!("CIP status 0x{general:02X}"),
        ("", Some(d)) => format!("CIP status 0x{general:02X}: {d}"),
        (t, None) => t.into(),
        (t, Some(d)) => format!("{t}: {d}"),
    }
}

// ------------------------------------------------------------------------------------------
// The device's setup.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Assembly {
    pub instance: u32,
    #[serde(default)]
    pub size: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub instance: u32,
    /// Configuration data sent with the Forward_Open (hex), empty for none.
    #[serde(default)]
    pub data: String,
}

/// An electronic key the adapter checks the scanner's expectation against.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key {
    pub vendor_id: u16,
    pub device_type: u16,
    pub product_code: u16,
    #[serde(default)]
    pub major: u8,
    #[serde(default)]
    pub minor: u8,
    /// A compatible device (any revision the device says it can stand in for) is enough.
    #[serde(default = "yes")]
    pub compatible: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    Low,
    High,
    #[default]
    Scheduled,
    Urgent,
}

/// How the device is reached: `communication` in `fieldbus.json`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Communication {
    /// The requested packet interval in both directions (ms).
    #[serde(default = "rpi_ms")]
    pub rpi_ms: u32,
    /// The input assembly (T→O, the adapter produces it).
    pub input: Assembly,
    /// The output assembly (O→T); size 0 with a heartbeat instance for an input-only
    /// connection.
    pub output: Assembly,
    pub config: Config,
    #[serde(default = "yes")]
    pub run_idle_output: bool,
    #[serde(default)]
    pub run_idle_input: bool,
    /// The connection timeout is RPI × (4 << multiplier); 2: 16 RPIs.
    #[serde(default = "multiplier")]
    pub multiplier: u8,
    #[serde(default)]
    pub priority: Priority,
    #[serde(default)]
    pub key: Option<Key>,
}

fn rpi_ms() -> u32 {
    10
}
fn multiplier() -> u8 {
    2
}
fn yes() -> bool {
    true
}

impl Communication {
    pub fn parse(value: &serde_json::Value) -> Result<Self, String> {
        let c: Self =
            serde_json::from_value(value.clone()).map_err(|e| format!("communication: {e}"))?;
        if !(1..=10_000).contains(&c.rpi_ms) {
            return Err("rpi_ms must be 1–10000".into());
        }
        if c.multiplier > 7 {
            return Err("multiplier must be 0–7".into());
        }
        if c.input.size > MAX_DATA || c.output.size > MAX_DATA {
            return Err(format!(
                "an assembly of more than {MAX_DATA} bytes needs Large_Forward_Open, which the runtime does not make yet"
            ));
        }
        if c.input.size == 0 {
            return Err("the input assembly has no bytes".into());
        }
        for (name, instance) in [
            ("input", c.input.instance),
            ("output", c.output.instance),
            ("config", c.config.instance),
        ] {
            if instance > 0xFFFF {
                return Err(format!("the {name} instance must be 0–65535"));
            }
        }
        let data = c.config_data()?;
        if c.config.instance == 0 && !data.is_empty() {
            return Err("config data needs a config instance".into());
        }
        Ok(c)
    }

    pub fn config_data(&self) -> Result<Vec<u8>, String> {
        let hex: String = self
            .config
            .data
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        if !hex.len().is_multiple_of(2) || hex.len() > 2 * 400 {
            return Err("config data must be whole bytes in hex, at most 400".into());
        }
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
            .collect::<Result<Vec<u8>, _>>()
            .map_err(|_| "config data is not hex".to_string())
    }

    /// The bytes of the O→T connection: sequence count, run/idle header, data.
    pub fn output_size(&self) -> u16 {
        self.output.size + 2 + if self.run_idle_output { 4 } else { 0 }
    }
    pub fn input_size(&self) -> u16 {
        self.input.size + 2 + if self.run_idle_input { 4 } else { 0 }
    }

    /// A network connection parameter: point-to-point, priority, fixed size.
    fn parameters(&self, size: u16) -> u16 {
        let priority = match self.priority {
            Priority::Low => 0,
            Priority::High => 1,
            Priority::Scheduled => 2,
            Priority::Urgent => 3,
        };
        (2 << 13) | (priority << 10) | (size & 0x1FF)
    }

    /// The connection path: key, assembly class, configuration instance, output and input
    /// connection points, configuration data.
    pub fn path(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        if let Some(key) = self.key {
            out.extend_from_slice(&[0x34, 0x04]);
            out.extend_from_slice(&key.vendor_id.to_le_bytes());
            out.extend_from_slice(&key.device_type.to_le_bytes());
            out.extend_from_slice(&key.product_code.to_le_bytes());
            out.push(key.major & 0x7F | if key.compatible { 0x80 } else { 0 });
            out.push(key.minor);
        }
        logical(&mut out, 0x20, 0x04);
        // Instance 0: no configuration (an input-only or listen-only connection's path).
        if self.config.instance != 0 {
            logical(&mut out, 0x24, self.config.instance);
        }
        logical(&mut out, 0x2C, self.output.instance);
        logical(&mut out, 0x2C, self.input.instance);
        let data = self.config_data()?;
        if !data.is_empty() {
            out.push(0x80);
            out.push(data.len().div_ceil(2) as u8);
            out.extend_from_slice(&data);
            if data.len() % 2 == 1 {
                out.push(0);
            }
        }
        Ok(out)
    }

    pub fn timeout(&self) -> Duration {
        Duration::from_millis(u64::from(self.rpi_ms) * (4u64 << self.multiplier))
            .max(Duration::from_millis(100))
    }
}

/// Who the scanner is in a connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Originator {
    pub serial: u32,
    pub connection_serial: u16,
    pub t_o_id: u32,
}

impl Originator {
    /// A new connection's numbers: different in every process and for every connection.
    pub fn next() -> Self {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let serial = std::process::id().rotate_left(16) ^ seed;
        Self {
            serial,
            connection_serial: (n as u16).wrapping_add(seed as u16),
            t_o_id: (serial.rotate_left(8) ^ n.wrapping_mul(0x9E37_79B9)) | 1,
        }
    }
}

/// The Forward_Open request data.
pub fn forward_open(c: &Communication, who: Originator) -> Result<Vec<u8>, String> {
    let rpi = (c.rpi_ms * 1000).to_le_bytes();
    let mut out = vec![0x0A, 0x0E];
    out.extend_from_slice(&0u32.to_le_bytes()); // O→T ID: the target chooses it
    out.extend_from_slice(&who.t_o_id.to_le_bytes());
    out.extend_from_slice(&who.connection_serial.to_le_bytes());
    out.extend_from_slice(&ORIGINATOR_VENDOR.to_le_bytes());
    out.extend_from_slice(&who.serial.to_le_bytes());
    out.extend_from_slice(&[c.multiplier, 0, 0, 0]);
    out.extend_from_slice(&rpi);
    out.extend_from_slice(&c.parameters(c.output_size()).to_le_bytes());
    out.extend_from_slice(&rpi);
    out.extend_from_slice(&c.parameters(c.input_size()).to_le_bytes());
    out.push(0x01); // class 1, cyclic, client
    let path = c.path()?;
    out.push((path.len() / 2) as u8);
    out.extend_from_slice(&path);
    Ok(out)
}

/// The Forward_Close request data.
pub fn forward_close(c: &Communication, who: Originator) -> Result<Vec<u8>, String> {
    let mut out = vec![0x0A, 0x0E];
    out.extend_from_slice(&who.connection_serial.to_le_bytes());
    out.extend_from_slice(&ORIGINATOR_VENDOR.to_le_bytes());
    out.extend_from_slice(&who.serial.to_le_bytes());
    let path = c.path()?;
    out.push((path.len() / 2) as u8);
    out.push(0);
    out.extend_from_slice(&path);
    Ok(out)
}

/// What the adapter answered a Forward_Open with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opened {
    pub o_t_id: u32,
    pub t_o_id: u32,
    pub o_t_api_us: u32,
    pub t_o_api_us: u32,
}

pub fn opened(data: &[u8]) -> Result<Opened, String> {
    if data.len() < 26 {
        return Err("a Forward_Open reply is cut short".into());
    }
    let u32_at = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
    Ok(Opened {
        o_t_id: u32_at(0),
        t_o_id: u32_at(4),
        o_t_api_us: u32_at(16),
        t_o_api_us: u32_at(20),
    })
}

// ------------------------------------------------------------------------------------------
// A session (TCP).

pub struct Session {
    stream: TcpStream,
    handle: u32,
    buffer: Vec<u8>,
}

impl Session {
    pub fn open(address: SocketAddr, timeout: Duration) -> Result<Self, String> {
        let stream =
            TcpStream::connect_timeout(&address, timeout).map_err(|e| format!("{address}: {e}"))?;
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(timeout));
        let _ = stream.set_write_timeout(Some(timeout));
        let mut session = Self {
            stream,
            handle: 0,
            buffer: Vec::new(),
        };
        let answer = session.exchange(Packet::new(REGISTER_SESSION, 0, vec![1, 0, 0, 0]))?;
        session.handle = answer.session;
        Ok(session)
    }

    fn exchange(&mut self, packet: Packet) -> Result<Packet, String> {
        self.stream
            .write_all(&packet.encode())
            .map_err(|e| e.to_string())?;
        let mut chunk = [0u8; 2048];
        loop {
            if let Some((answer, used)) = Packet::decode(&self.buffer) {
                self.buffer.drain(..used);
                if answer.command != packet.command {
                    continue;
                }
                if answer.status != 0 {
                    return Err(status_text(answer.status));
                }
                return Ok(answer);
            }
            let n = self.stream.read(&mut chunk).map_err(|e| match e.kind() {
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => {
                    "no answer".to_string()
                }
                _ => e.to_string(),
            })?;
            if n == 0 {
                return Err("the device closed the session".into());
            }
            self.buffer.extend_from_slice(&chunk[..n]);
        }
    }

    /// An unconnected CIP request; the reply's items besides the CIP reply come along.
    pub fn send(&mut self, cip: &[u8], extra: &[(u16, &[u8])]) -> Result<(Vec<u8>, Items), String> {
        let mut list: Vec<(u16, &[u8])> = vec![(ITEM_NULL, &[]), (ITEM_UNCONNECTED_DATA, cip)];
        list.extend_from_slice(extra);
        let mut data = vec![0, 0, 0, 0, 10, 0];
        data.extend_from_slice(&cpf(&list));
        let answer = self.exchange(Packet::new(SEND_RR_DATA, self.handle, data))?;
        let found = items(
            answer
                .data
                .get(6..)
                .ok_or("a SendRRData reply is cut short")?,
        )?;
        let mut cip_reply = None;
        let mut others = Vec::new();
        for (kind, body) in found {
            if kind == ITEM_UNCONNECTED_DATA {
                cip_reply = Some(body.to_vec());
            } else {
                others.push((kind, body.to_vec()));
            }
        }
        Ok((cip_reply.ok_or("no CIP reply in the answer")?, others))
    }

    pub fn close(mut self) {
        let _ = self
            .stream
            .write_all(&Packet::new(UNREGISTER_SESSION, self.handle, Vec::new()).encode());
    }
}

/// Resolves an address; the encapsulation port when none is given.
pub fn resolve(address: &str) -> Result<SocketAddr, String> {
    let address = address.trim();
    let with_port = if address.contains(':') {
        address.to_owned()
    } else {
        format!("{address}:{PORT}")
    };
    with_port
        .to_socket_addrs()
        .map_err(|e| format!("{address}: {e}"))?
        .find(|a| a.is_ipv4())
        .ok_or_else(|| format!("{address}: no IPv4 address"))
}

// ------------------------------------------------------------------------------------------
// The implicit data (UDP 2222): one socket per process, inputs sorted by connection ID.

/// A class 1 packet: (connection ID, encapsulation sequence number, connected data).
pub fn io_packet(connection: u32, sequence: u32, data: &[u8]) -> Vec<u8> {
    let mut address = connection.to_le_bytes().to_vec();
    address.extend_from_slice(&sequence.to_le_bytes());
    cpf(&[
        (ITEM_SEQUENCED_ADDRESS, &address),
        (ITEM_CONNECTED_DATA, data),
    ])
}

pub fn read_io_packet(data: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let found = items(data).ok()?;
    let (_, address) = found.iter().find(|(k, _)| *k == ITEM_SEQUENCED_ADDRESS)?;
    let (_, body) = found.iter().find(|(k, _)| *k == ITEM_CONNECTED_DATA)?;
    if address.len() < 8 {
        return None;
    }
    Some((
        u32::from_le_bytes(address[0..4].try_into().ok()?),
        u32::from_le_bytes(address[4..8].try_into().ok()?),
        body.to_vec(),
    ))
}

pub struct Hub {
    socket: UdpSocket,
    routes: Mutex<HashMap<u32, mpsc::Sender<Vec<u8>>>>,
    stop: AtomicBool,
}

impl Hub {
    /// The process's I/O socket, made on first use and given up when the last device lets it go.
    pub fn get() -> Result<Arc<Self>, String> {
        static HUB: Mutex<Weak<Hub>> = Mutex::new(Weak::new());
        let mut held = HUB.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hub) = held.upgrade() {
            return Ok(hub);
        }
        // Tests listen on the loopback only (no firewall question on a desktop).
        let socket = if cfg!(test) {
            UdpSocket::bind("127.0.0.1:0")
        } else {
            UdpSocket::bind(("0.0.0.0", IO_PORT)).or_else(|_| UdpSocket::bind("0.0.0.0:0"))
        }
        .map_err(|e| format!("UDP {IO_PORT}: {e}"))?;
        socket
            .set_read_timeout(Some(Duration::from_millis(100)))
            .map_err(|e| e.to_string())?;
        let hub = Arc::new(Hub {
            socket,
            routes: Mutex::new(HashMap::new()),
            stop: AtomicBool::new(false),
        });
        let weak = Arc::downgrade(&hub);
        std::thread::Builder::new()
            .name("procerion-eip-io".into())
            .spawn(move || Hub::receive(weak))
            .map_err(|e| e.to_string())?;
        *held = Arc::downgrade(&hub);
        Ok(hub)
    }

    fn receive(hub: Weak<Hub>) {
        let mut buffer = [0u8; 1600];
        loop {
            let Some(hub) = hub.upgrade() else {
                return;
            };
            if hub.stop.load(Ordering::SeqCst) {
                return;
            }
            let Ok((n, _)) = hub.socket.recv_from(&mut buffer) else {
                continue;
            };
            if let Some((connection, _, data)) = read_io_packet(&buffer[..n]) {
                let routes = hub.routes.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(to) = routes.get(&connection) {
                    let _ = to.send(data);
                }
            }
        }
    }

    pub fn port(&self) -> u16 {
        self.socket
            .local_addr()
            .map(|a| a.port())
            .unwrap_or(IO_PORT)
    }

    pub fn route(&self, connection: u32) -> mpsc::Receiver<Vec<u8>> {
        let (to, from) = mpsc::channel();
        self.routes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(connection, to);
        from
    }

    pub fn forget(&self, connection: u32) {
        self.routes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&connection);
    }

    pub fn send(&self, to: SocketAddr, data: &[u8]) -> std::io::Result<usize> {
        self.socket.send_to(data, to)
    }
}

impl Drop for Hub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

// ------------------------------------------------------------------------------------------
// The adapter for the scan loop.

#[derive(Default)]
struct Shared {
    inputs: Vec<u8>,
    outputs: Vec<u8>,
    latest: Vec<u8>,
    halted: bool,
    fresh: u8,
    state: String,
    message: Option<String>,
}

pub struct EipIo {
    shared: Arc<Mutex<Shared>>,
    errors: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    name: String,
    address: String,
    inputs: Vec<u8>,
}

impl EipIo {
    pub fn open(
        name: &str,
        address: &str,
        bus: &serde_json::Value,
        timeout_ms: u64,
    ) -> Result<Self, String> {
        let communication =
            Communication::parse(bus.get("communication").unwrap_or(&serde_json::Value::Null))
                .map_err(|e| format!("{name}: {e}"))?;
        let peer = resolve(address).map_err(|e| format!("{name}: {e}"))?;
        let hub = Hub::get().map_err(|e| format!("{name}: {e}"))?;
        let shared = Arc::new(Mutex::new(Shared {
            inputs: vec![0; usize::from(communication.input.size)],
            outputs: vec![0; usize::from(communication.output.size)],
            latest: vec![0; usize::from(communication.output.size)],
            halted: true,
            fresh: 0,
            state: "lost".into(),
            message: Some("not connected yet".into()),
        }));
        let errors = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let inputs = vec![0; usize::from(communication.input.size)];
        let thread = {
            let (shared, errors, stop) = (shared.clone(), errors.clone(), stop.clone());
            let label = name.to_owned();
            let timeout = Duration::from_millis(timeout_ms.clamp(100, 10_000));
            std::thread::Builder::new()
                .name("procerion-eip".into())
                .spawn(move || {
                    exchange(
                        &label,
                        communication,
                        peer,
                        timeout,
                        hub,
                        &shared,
                        &errors,
                        &stop,
                    )
                })
                .map_err(|e| e.to_string())?
        };
        Ok(Self {
            shared,
            errors,
            stop,
            thread: Some(thread),
            name: name.to_owned(),
            address: address.to_owned(),
            inputs,
        })
    }
}

/// An open connection.
struct Connection {
    session: Session,
    who: Originator,
    opened: Opened,
    /// Where the outputs go: the adapter's address on port 2222, or what it answered.
    to: SocketAddr,
    from: mpsc::Receiver<Vec<u8>>,
}

fn open_connection(
    c: &Communication,
    peer: SocketAddr,
    timeout: Duration,
    hub: &Hub,
) -> Result<Connection, String> {
    let mut session = Session::open(peer, timeout)?;
    let who = Originator::next();
    let from = hub.route(who.t_o_id);
    let port = hub.port();
    let tell = sockaddr(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port));
    // Tell the adapter where the inputs go when this is not the standard port.
    let extra: Vec<(u16, &[u8])> = if port == IO_PORT {
        Vec::new()
    } else {
        vec![(ITEM_SOCKADDR_T_O, &tell[..])]
    };
    let cip = request(FORWARD_OPEN, &CONNECTION_MANAGER, &forward_open(c, who)?);
    let result = session.send(&cip, &extra);
    let (answer, others) = match result {
        Ok(a) => a,
        Err(e) => {
            hub.forget(who.t_o_id);
            return Err(e);
        }
    };
    let (_, general, extended, data) = reply(&answer)?;
    if general != 0 {
        hub.forget(who.t_o_id);
        session.close();
        return Err(format!("Forward_Open: {}", cip_text(general, &extended)));
    }
    let opened = opened(data)?;
    let mut to = SocketAddr::new(peer.ip(), IO_PORT);
    if let Some((_, item)) = others.iter().find(|(k, _)| *k == ITEM_SOCKADDR_O_T) {
        if let Some(a) = read_sockaddr(item) {
            let ip = if a.ip().is_unspecified() {
                peer.ip()
            } else {
                std::net::IpAddr::V4(*a.ip())
            };
            to = SocketAddr::new(ip, a.port());
        }
    }
    if opened.t_o_id != who.t_o_id {
        // The adapter chose its own T→O ID (it may for a multicast connection).
        hub.forget(who.t_o_id);
        let from = hub.route(opened.t_o_id);
        return Ok(Connection {
            session,
            who,
            opened,
            to,
            from,
        });
    }
    Ok(Connection {
        session,
        who,
        opened,
        to,
        from,
    })
}

fn close_connection(c: &Communication, connection: Connection, hub: &Hub) {
    hub.forget(connection.opened.t_o_id);
    let mut session = connection.session;
    if let Ok(data) = forward_close(c, connection.who) {
        let _ = session.send(&request(FORWARD_CLOSE, &CONNECTION_MANAGER, &data), &[]);
    }
    session.close();
}

#[allow(clippy::too_many_arguments)]
fn exchange(
    name: &str,
    c: Communication,
    peer: SocketAddr,
    timeout: Duration,
    hub: Arc<Hub>,
    shared: &Mutex<Shared>,
    errors: &AtomicU64,
    stop: &AtomicBool,
) {
    let rpi = Duration::from_millis(u64::from(c.rpi_ms));
    let lost_after = c.timeout();
    let mut connection: Option<Connection> = None;
    let mut sequence: u32 = 0;
    let mut reported = Instant::now() - Duration::from_secs(60);
    let mut retry = Instant::now();
    let mut last_input = Instant::now();
    let set_state = |state: &str, message: Option<String>| {
        let mut shared = shared.lock().unwrap_or_else(|e| e.into_inner());
        shared.state = state.into();
        shared.message = message;
    };
    let mut next = Instant::now();
    while !stop.load(Ordering::SeqCst) {
        if connection.is_none() {
            if Instant::now() < retry {
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
            match open_connection(&c, peer, timeout, &hub) {
                Ok(open) => {
                    connection = Some(open);
                    last_input = Instant::now();
                    next = Instant::now();
                    set_state("online", None);
                }
                Err(text) => {
                    errors.fetch_add(1, Ordering::Relaxed);
                    if reported.elapsed() > Duration::from_secs(60) {
                        eprintln!("ethernet/ip {name}: {text}");
                        reported = Instant::now();
                    }
                    set_state(
                        if text.starts_with("Forward_Open") {
                            "error"
                        } else {
                            "lost"
                        },
                        Some(text),
                    );
                    retry = Instant::now() + Duration::from_secs(1);
                    continue;
                }
            }
        }
        let Some(open) = connection.as_mut() else {
            continue;
        };
        // The outputs, at the RPI.
        let (data, run) = {
            let shared = shared.lock().unwrap_or_else(|e| e.into_inner());
            let run = !shared.halted && shared.fresh >= 2;
            let data = if run || c.run_idle_output {
                shared.outputs.clone()
            } else {
                vec![0; shared.outputs.len()]
            };
            (data, run)
        };
        sequence = sequence.wrapping_add(1);
        let mut connected = (sequence as u16).to_le_bytes().to_vec();
        if c.run_idle_output {
            connected.extend_from_slice(&u32::from(run).to_le_bytes());
        }
        connected.extend_from_slice(&data);
        if hub
            .send(
                open.to,
                &io_packet(open.opened.o_t_id, sequence, &connected),
            )
            .is_err()
        {
            errors.fetch_add(1, Ordering::Relaxed);
        }
        // The inputs that came, until the next send.
        next += rpi;
        let now = Instant::now();
        if next < now {
            next = now;
        }
        let header = 2 + if c.run_idle_input { 4 } else { 0 };
        loop {
            let left = next.saturating_duration_since(Instant::now());
            match open.from.recv_timeout(left.max(Duration::from_micros(200))) {
                Ok(packet) => {
                    if packet.len() >= header + usize::from(c.input.size) {
                        let mut shared = shared.lock().unwrap_or_else(|e| e.into_inner());
                        let size = shared.inputs.len();
                        shared
                            .inputs
                            .copy_from_slice(&packet[header..header + size]);
                        last_input = Instant::now();
                    } else {
                        errors.fetch_add(1, Ordering::Relaxed);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            if Instant::now() >= next {
                break;
            }
        }
        if last_input.elapsed() > lost_after {
            errors.fetch_add(1, Ordering::Relaxed);
            let text = format!(
                "no inputs for {} ms (RPI {} ms)",
                lost_after.as_millis(),
                c.rpi_ms
            );
            if reported.elapsed() > Duration::from_secs(60) {
                eprintln!("ethernet/ip {name}: {text}");
                reported = Instant::now();
            }
            set_state("lost", Some(text));
            if let Some(open) = connection.take() {
                close_connection(&c, open, &hub);
            }
            retry = Instant::now() + Duration::from_secs(1);
        }
    }
    if let Some(open) = connection.take() {
        // The last word is IDLE (or zeros), then the connection is closed.
        let mut connected = (sequence.wrapping_add(1) as u16).to_le_bytes().to_vec();
        if c.run_idle_output {
            connected.extend_from_slice(&0u32.to_le_bytes());
            connected.extend_from_slice(&shared.lock().unwrap_or_else(|e| e.into_inner()).outputs);
        } else {
            connected.extend(std::iter::repeat_n(0u8, usize::from(c.output.size)));
        }
        let _ = hub.send(
            open.to,
            &io_packet(open.opened.o_t_id, sequence.wrapping_add(1), &connected),
        );
        close_connection(&c, open, &hub);
    }
}

impl Drop for EipIo {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl IoAdapter for EipIo {
    fn read_inputs(&mut self, inputs: &mut [u8]) {
        if let Ok(shared) = self.shared.try_lock() {
            self.inputs.clone_from(&shared.inputs);
        }
        let n = self.inputs.len().min(inputs.len());
        inputs[..n].copy_from_slice(&self.inputs[..n]);
        inputs[n..].fill(0);
    }

    fn write_outputs(&mut self, outputs: &[u8]) {
        let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        // Send the scan before this one: the zeros of a stopping loop never go out.
        let latest = std::mem::take(&mut shared.latest);
        shared.outputs = latest;
        let mut next = vec![0; shared.outputs.len()];
        let n = next.len().min(outputs.len());
        next[..n].copy_from_slice(&outputs[..n]);
        shared.latest = next;
        shared.fresh = shared.fresh.saturating_add(1);
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn started(&mut self, _watchdog_ns: u64) {
        let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        shared.halted = false;
        shared.fresh = 0;
    }

    fn emergency_off(&mut self) -> Option<EmergencyOff> {
        let shared = self.shared.clone();
        Some(Box::new(move || {
            shared.lock().unwrap_or_else(|e| e.into_inner()).halted = true;
            Ok(())
        }))
    }

    fn stopped(&mut self) {
        self.shared.lock().unwrap_or_else(|e| e.into_inner()).halted = true;
    }

    fn errors(&self) -> u64 {
        self.errors.load(Ordering::Relaxed)
    }

    fn modules(&self) -> Option<plc_runtime_client::IoBus> {
        let shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        Some(plc_runtime_client::IoBus {
            kind: "ethernetip".into(),
            modules: Vec::new(),
            address: Some(self.address.clone()),
            sizes: None,
            name: Some(self.name.clone()),
            state: Some(shared.state.clone()),
            message: shared.message.clone(),
        })
    }
}

// ------------------------------------------------------------------------------------------
// Scanning (ListIdentity).

/// Asks `target` (a device or a broadcast address) with ListIdentity over UDP and collects the
/// answers for `wait`.
pub fn list_identity(target: SocketAddr, wait: Duration) -> Result<Vec<Identity>, String> {
    let socket = UdpSocket::bind(if target.ip().is_loopback() {
        "127.0.0.1:0"
    } else {
        "0.0.0.0:0"
    })
    .map_err(|e| e.to_string())?;
    let _ = socket.set_broadcast(true);
    socket
        .send_to(&Packet::new(LIST_IDENTITY, 0, Vec::new()).encode(), target)
        .map_err(|e| format!("{target}: {e}"))?;
    let deadline = Instant::now() + wait;
    let mut found: Vec<Identity> = Vec::new();
    let mut buffer = [0u8; 1600];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || found.len() >= 255 {
            break;
        }
        let _ = socket.set_read_timeout(Some(left.max(Duration::from_millis(1))));
        let Ok((n, from)) = socket.recv_from(&mut buffer) else {
            if Instant::now() >= deadline {
                break;
            }
            continue;
        };
        let Some((packet, _)) = Packet::decode(&buffer[..n]) else {
            continue;
        };
        if packet.command != LIST_IDENTITY {
            continue;
        }
        let Ok(list) = items(&packet.data) else {
            continue;
        };
        for (kind, body) in list {
            if kind != ITEM_IDENTITY {
                continue;
            }
            if let Ok(mut identity) = Identity::parse(body) {
                // The address the answer came from (devices may leave it 0).
                if let SocketAddr::V4(from) = from {
                    if identity.address.is_none_or(|a| a.ip().is_unspecified()) {
                        identity.address = Some(SocketAddrV4::new(*from.ip(), PORT));
                    }
                    if from.ip().is_loopback() {
                        identity.address = Some(from);
                    }
                }
                if !found.iter().any(|f| f.address == identity.address) {
                    found.push(identity);
                }
            }
        }
        // A device asked by its address answers once.
        if !target.ip().is_unspecified()
            && !matches!(target.ip(), std::net::IpAddr::V4(ip) if ip.is_broadcast() || ip.octets()[3] == 255)
            && !found.is_empty()
        {
            break;
        }
    }
    Ok(found)
}

pub fn describe(found: &[Identity]) -> Vec<plc_runtime_client::bus::ScannedDevice> {
    found
        .iter()
        .enumerate()
        .map(|(n, f)| {
            let mut identity = std::collections::BTreeMap::new();
            identity.insert("vendor_id".into(), f.vendor_id.into());
            identity.insert("device_type".into(), f.device_type.into());
            identity.insert("product_code".into(), f.product_code.into());
            identity.insert("revision".into(), format!("{}.{}", f.major, f.minor).into());
            identity.insert("serial".into(), format!("{:08x}", f.serial).into());
            identity.insert("status".into(), f.status.into());
            identity.insert("product_name".into(), f.name.clone().into());
            plc_runtime_client::bus::ScannedDevice {
                position: (n + 1) as u16,
                address: f.address.map(|a| {
                    if a.port() == PORT {
                        a.ip().to_string()
                    } else {
                        a.to_string()
                    }
                }),
                identity,
                label: (!f.name.is_empty()).then(|| f.name.clone()),
                modules: Vec::new(),
            }
        })
        .collect()
}

pub fn scan(
    request: &plc_runtime_client::bus::ScanRequest,
) -> Result<plc_runtime_client::bus::ScanResult, String> {
    let address = request
        .address
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty());
    let target = match address {
        Some(a) => resolve(a)?,
        None => SocketAddr::from(([255, 255, 255, 255], PORT)),
    };
    let wait = Duration::from_millis(
        request
            .communication
            .get("wait_ms")
            .and_then(|w| w.as_u64())
            .unwrap_or(if address.is_some() { 1000 } else { 3000 })
            .clamp(200, 10_000),
    );
    let found = list_identity(target, wait)?;
    Ok(plc_runtime_client::bus::ScanResult {
        protocol: "ethernetip".into(),
        devices: describe(&found),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::net::TcpListener;

    /// An EtherNet/IP adapter on the loopback: ListIdentity over UDP, sessions and
    /// Forward_Open/Forward_Close over TCP, and class 1 data: the inputs at the RPI, the outputs
    /// kept with their run/idle header.
    pub struct Adapter {
        pub address: SocketAddr,
        pub state: Arc<Mutex<AdapterState>>,
        stop: Arc<AtomicBool>,
        threads: Vec<std::thread::JoinHandle<()>>,
    }

    #[derive(Default)]
    pub struct AdapterState {
        pub identity: Identity,
        pub input_instance: u32,
        pub input_size: u16,
        pub output_instance: u32,
        pub output_size: u16,
        pub inputs: Vec<u8>,
        /// The last outputs and whether they came as RUN.
        pub outputs: Vec<u8>,
        pub run: Option<bool>,
        pub opens: usize,
        pub closes: usize,
        /// The connection: (O→T ID, T→O ID, where the inputs go, RPI).
        connection: Option<(u32, u32, SocketAddr, Duration)>,
        /// Stops producing inputs (a device that went away).
        pub silent: bool,
        pub last_path: Vec<u8>,
    }

    impl Adapter {
        pub fn start() -> Self {
            let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
            let address = udp.local_addr().unwrap();
            let tcp = TcpListener::bind(address).unwrap();
            tcp.set_nonblocking(true).unwrap();
            let io = UdpSocket::bind("127.0.0.1:0").unwrap();
            io.set_read_timeout(Some(Duration::from_millis(5))).unwrap();
            udp.set_read_timeout(Some(Duration::from_millis(20)))
                .unwrap();
            let state = Arc::new(Mutex::new(AdapterState {
                identity: Identity {
                    vendor_id: 0xFFF1,
                    device_type: 12,
                    product_code: 42,
                    major: 2,
                    minor: 3,
                    serial: 0x1234_5678,
                    name: "Example IO adapter".into(),
                    state: 3,
                    ..Default::default()
                },
                input_instance: 100,
                input_size: 4,
                output_instance: 150,
                output_size: 2,
                inputs: vec![1, 2, 3, 4],
                ..Default::default()
            }));
            let stop = Arc::new(AtomicBool::new(false));
            let mut threads = Vec::new();
            // ListIdentity.
            {
                let (state, stop) = (state.clone(), stop.clone());
                threads.push(std::thread::spawn(move || {
                    let mut buffer = [0u8; 1600];
                    while !stop.load(Ordering::SeqCst) {
                        let Ok((n, from)) = udp.recv_from(&mut buffer) else {
                            continue;
                        };
                        let Some((packet, _)) = Packet::decode(&buffer[..n]) else {
                            continue;
                        };
                        if packet.command == LIST_IDENTITY {
                            let item = state.lock().unwrap().identity.item();
                            let answer =
                                Packet::new(LIST_IDENTITY, 0, cpf(&[(ITEM_IDENTITY, &item)]));
                            let _ = udp.send_to(&answer.encode(), from);
                        }
                    }
                }));
            }
            // Sessions.
            {
                let (state, stop) = (state.clone(), stop.clone());
                let io_port = io.local_addr().unwrap().port();
                threads.push(std::thread::spawn(move || {
                    let mut clients: Vec<(TcpStream, Vec<u8>)> = Vec::new();
                    while !stop.load(Ordering::SeqCst) {
                        if let Ok((stream, _)) = tcp.accept() {
                            stream.set_nonblocking(true).unwrap();
                            clients.push((stream, Vec::new()));
                        }
                        let mut chunk = [0u8; 2048];
                        clients.retain_mut(|(stream, buffer)| {
                            match stream.read(&mut chunk) {
                                Ok(0) => return false,
                                Ok(n) => buffer.extend_from_slice(&chunk[..n]),
                                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                                Err(_) => return false,
                            }
                            while let Some((packet, used)) = Packet::decode(buffer) {
                                buffer.drain(..used);
                                let peer = stream.peer_addr().unwrap();
                                if let Some(answer) = session(&state, packet, peer, io_port) {
                                    let _ = stream.write_all(&answer.encode());
                                }
                            }
                            true
                        });
                        std::thread::sleep(Duration::from_millis(2));
                    }
                }));
            }
            // Class 1 data.
            {
                let (state, stop) = (state.clone(), stop.clone());
                threads.push(std::thread::spawn(move || {
                    let mut buffer = [0u8; 1600];
                    let mut sent = Instant::now();
                    let mut sequence = 0u32;
                    while !stop.load(Ordering::SeqCst) {
                        if let Ok((n, _)) = io.recv_from(&mut buffer) {
                            if let Some((connection, _, data)) = read_io_packet(&buffer[..n]) {
                                let mut state = state.lock().unwrap();
                                if state.connection.is_some_and(|c| c.0 == connection)
                                    && data.len() >= 6
                                {
                                    state.run = Some(
                                        u32::from_le_bytes(data[2..6].try_into().unwrap()) & 1 == 1,
                                    );
                                    state.outputs = data[6..].to_vec();
                                }
                            }
                        }
                        let state = state.lock().unwrap();
                        if let Some((_, t_o, to, rpi)) = state.connection {
                            if !state.silent && sent.elapsed() >= rpi {
                                sequence += 1;
                                let mut data = (sequence as u16).to_le_bytes().to_vec();
                                data.extend_from_slice(&state.inputs);
                                let _ = io.send_to(&io_packet(t_o, sequence, &data), to);
                                sent = Instant::now();
                            }
                        }
                    }
                }));
            }
            Self {
                address,
                state,
                stop,
                threads,
            }
        }
    }

    impl Drop for Adapter {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            for t in self.threads.drain(..) {
                let _ = t.join();
            }
        }
    }

    fn cip_answer(service: u8, general: u8, extended: &[u16], data: &[u8]) -> Vec<u8> {
        let mut out = vec![service | 0x80, 0, general, extended.len() as u8];
        for e in extended {
            out.extend_from_slice(&e.to_le_bytes());
        }
        out.extend_from_slice(data);
        out
    }

    fn session(
        state: &Mutex<AdapterState>,
        packet: Packet,
        peer: SocketAddr,
        io_port: u16,
    ) -> Option<Packet> {
        match packet.command {
            REGISTER_SESSION => Some(Packet {
                session: 0x1001,
                ..Packet::new(REGISTER_SESSION, 0x1001, packet.data)
            }),
            UNREGISTER_SESSION => None,
            SEND_RR_DATA => {
                let list = items(&packet.data[6..]).ok()?;
                let (_, cip) = list.iter().find(|(k, _)| *k == ITEM_UNCONNECTED_DATA)?;
                let back = list
                    .iter()
                    .find(|(k, _)| *k == ITEM_SOCKADDR_T_O)
                    .and_then(|(_, a)| read_sockaddr(a))
                    .map(|a| SocketAddr::new(peer.ip(), a.port()))
                    .unwrap_or(SocketAddr::new(peer.ip(), IO_PORT));
                let service = cip[0];
                let path_words = usize::from(cip[1]);
                let body = &cip[2 + 2 * path_words..];
                let mut state = state.lock().unwrap();
                let answer = match service {
                    FORWARD_OPEN => {
                        let t_o_id = u32::from_le_bytes(body[6..10].try_into().unwrap());
                        let rpi = u32::from_le_bytes(body[22..26].try_into().unwrap());
                        let o_t_size = u16::from_le_bytes(body[26..28].try_into().unwrap()) & 0x1FF;
                        let t_o_size = u16::from_le_bytes(body[32..34].try_into().unwrap()) & 0x1FF;
                        let path_size = usize::from(body[35]) * 2;
                        state.last_path = body[36..36 + path_size].to_vec();
                        let expected_path = [
                            0x20,
                            0x04,
                            0x24,
                            0x01,
                            0x2C,
                            state.output_instance as u8,
                            0x2C,
                            state.input_instance as u8,
                        ];
                        if !state.last_path.ends_with(&expected_path) {
                            cip_answer(service, 0x01, &[0x0117], &[])
                        } else if o_t_size != state.output_size + 6 {
                            cip_answer(service, 0x01, &[0x0127], &[])
                        } else if t_o_size != state.input_size + 2 {
                            cip_answer(service, 0x01, &[0x0128], &[])
                        } else if state.connection.is_some() {
                            cip_answer(service, 0x01, &[0x0106], &[])
                        } else {
                            let o_t_id = 0x2000_0000 + state.opens as u32;
                            state.opens += 1;
                            state.connection =
                                Some((o_t_id, t_o_id, back, Duration::from_micros(u64::from(rpi))));
                            let mut data = o_t_id.to_le_bytes().to_vec();
                            data.extend_from_slice(&t_o_id.to_le_bytes());
                            data.extend_from_slice(&body[10..18]); // serial, vendor, originator serial
                            data.extend_from_slice(&rpi.to_le_bytes());
                            data.extend_from_slice(&rpi.to_le_bytes());
                            data.extend_from_slice(&[0, 0]);
                            cip_answer(service, 0, &[], &data)
                        }
                    }
                    FORWARD_CLOSE => {
                        state.closes += 1;
                        state.connection = None;
                        cip_answer(service, 0, &[], &body[2..10])
                    }
                    _ => cip_answer(service, 0x08, &[], &[]),
                };
                let o_t = sockaddr(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, io_port));
                let mut list: Vec<(u16, &[u8])> =
                    vec![(ITEM_NULL, &[]), (ITEM_UNCONNECTED_DATA, &answer)];
                if service == FORWARD_OPEN {
                    list.push((ITEM_SOCKADDR_O_T, &o_t));
                }
                let mut data = vec![0, 0, 0, 0, 0, 0];
                data.extend_from_slice(&cpf(&list));
                Some(Packet::new(SEND_RR_DATA, packet.session, data))
            }
            _ => None,
        }
    }

    fn communication() -> serde_json::Value {
        serde_json::json!({
            "rpi_ms": 10,
            "input": {"instance": 100, "size": 4},
            "output": {"instance": 150, "size": 2},
            "config": {"instance": 1}
        })
    }

    fn eventually(what: &str, mut condition: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !condition() {
            assert!(Instant::now() < deadline, "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn packets_are_encoded_as_the_specification_shows() {
        // RegisterSession: command 0x65, 4 bytes, protocol version 1.
        assert_eq!(
            Packet::new(REGISTER_SESSION, 0, vec![1, 0, 0, 0]).encode()[..4],
            [0x65, 0x00, 0x04, 0x00]
        );
        let packet = Packet::new(SEND_RR_DATA, 0x11223344, vec![9, 8, 7]);
        assert_eq!(Packet::decode(&packet.encode()), Some((packet.clone(), 27)));
        assert!(Packet::decode(&packet.encode()[..26]).is_none());
        let identity = Identity {
            address: Some(SocketAddrV4::new(Ipv4Addr::new(192, 168, 1, 40), PORT)),
            vendor_id: 1,
            device_type: 12,
            product_code: 99,
            major: 3,
            minor: 1,
            status: 0x30,
            serial: 0xDEADBEEF,
            name: "Adapter".into(),
            state: 3,
        };
        assert_eq!(Identity::parse(&identity.item()), Ok(identity));
        // The connection path: assembly class 4, configuration 1, output 150, input 100.
        let c = Communication::parse(&communication()).unwrap();
        assert_eq!(
            c.path().unwrap(),
            [0x20, 0x04, 0x24, 0x01, 0x2C, 150, 0x2C, 100]
        );
        // Point-to-point, scheduled, fixed: 0x4800 | size.
        assert_eq!(c.parameters(c.output_size()), 0x4808);
        assert_eq!(c.parameters(c.input_size()), 0x4806);
        // A 16-bit instance and a key; configuration data is padded to words.
        let mut wide = communication();
        wide["input"]["instance"] = 0x0300.into();
        wide["key"] = serde_json::json!({"vendor_id": 1, "device_type": 12, "product_code": 99, "major": 3, "minor": 1});
        wide["config"]["data"] = "01 02 03".into();
        let path = Communication::parse(&wide).unwrap().path().unwrap();
        assert_eq!(&path[..10], [0x34, 0x04, 1, 0, 12, 0, 99, 0, 0x83, 1]);
        assert_eq!(&path[16..20], [0x2D, 0x00, 0x00, 0x03]);
        assert_eq!(&path[20..], [0x80, 2, 1, 2, 3, 0]);
        assert_eq!(path.len() % 2, 0);
        // An input-only connection as an EDS file has it: no configuration segment.
        let mut input_only = communication();
        input_only["config"] = serde_json::json!({"instance": 0});
        input_only["output"] = serde_json::json!({"instance": 198, "size": 0});
        assert_eq!(
            Communication::parse(&input_only).unwrap().path().unwrap(),
            [0x20, 0x04, 0x2C, 198, 0x2C, 100]
        );
        input_only["config"]["data"] = "01".into();
        assert!(Communication::parse(&input_only).is_err());
        let mut bad = communication();
        bad["input"]["size"] = 600.into();
        assert!(Communication::parse(&bad)
            .unwrap_err()
            .contains("Large_Forward_Open"));
        bad = communication();
        bad["config"]["data"] = "0g".into();
        assert!(Communication::parse(&bad).is_err());
        assert_eq!(
            Communication::parse(&communication()).unwrap().timeout(),
            Duration::from_millis(160)
        );
        assert!(cip_text(0x01, &[0x0127]).contains("O→T size"));
        let (address, sequence, data) = read_io_packet(&io_packet(7, 9, &[1, 2])).unwrap();
        assert_eq!((address, sequence, data), (7, 9, vec![1, 2]));
    }

    #[test]
    fn an_adapter_is_connected_exchanged_with_idled_and_closed() {
        let adapter = Adapter::start();
        let bus = serde_json::json!({"name": "IO1", "communication": communication()});
        let mut io = EipIo::open("IO1", &adapter.address.to_string(), &bus, 1000).unwrap();
        eventually("online", || {
            io.modules().unwrap().state.as_deref() == Some("online")
        });
        let mut inputs = vec![0u8; 4];
        eventually("inputs", || {
            io.read_inputs(&mut inputs);
            inputs == [1, 2, 3, 4]
        });
        adapter.state.lock().unwrap().inputs = vec![9, 8, 7, 6];
        eventually("new inputs", || {
            io.read_inputs(&mut inputs);
            inputs == [9, 8, 7, 6]
        });
        // IDLE until the program has scanned twice.
        eventually("idle", || adapter.state.lock().unwrap().run == Some(false));
        io.started(0);
        for _ in 0..3 {
            io.write_outputs(&[0x55, 0xAA]);
        }
        eventually("run with the outputs", || {
            let state = adapter.state.lock().unwrap();
            state.run == Some(true) && state.outputs == [0x55, 0xAA]
        });
        io.stopped();
        eventually("idle after the stop", || {
            adapter.state.lock().unwrap().run == Some(false)
        });
        assert_eq!(adapter.state.lock().unwrap().outputs, [0x55, 0xAA]);
        // A device that stops producing is lost, and connected again when it answers.
        adapter.state.lock().unwrap().silent = true;
        eventually("lost", || {
            io.modules().unwrap().state.as_deref() == Some("lost")
        });
        assert!(io.modules().unwrap().message.unwrap().contains("no inputs"));
        adapter.state.lock().unwrap().silent = false;
        eventually("online again", || {
            io.modules().unwrap().state.as_deref() == Some("online")
        });
        assert!(adapter.state.lock().unwrap().opens >= 2);
        let closes = adapter.state.lock().unwrap().closes;
        drop(io);
        assert_eq!(adapter.state.lock().unwrap().closes, closes + 1);
        assert!(adapter.state.lock().unwrap().connection.is_none());
    }

    #[test]
    fn a_wrong_assembly_size_is_the_adapters_answer() {
        let adapter = Adapter::start();
        let mut c = communication();
        c["output"]["size"] = 3.into();
        let bus = serde_json::json!({"name": "IO2", "communication": c});
        let io = EipIo::open("IO2", &adapter.address.to_string(), &bus, 1000).unwrap();
        eventually("error", || {
            io.modules().unwrap().state.as_deref() == Some("error")
        });
        let message = io.modules().unwrap().message.unwrap();
        assert!(message.contains("O→T size"), "{message}");
    }

    #[test]
    fn list_identity_finds_the_adapter() {
        let adapter = Adapter::start();
        let result = scan(&plc_runtime_client::bus::ScanRequest {
            protocol: "ethernetip".into(),
            address: Some(adapter.address.to_string()),
            unit: None,
            interface: None,
            communication: serde_json::json!({}),
        })
        .unwrap();
        assert_eq!(result.devices.len(), 1);
        let device = &result.devices[0];
        assert_eq!(device.label.as_deref(), Some("Example IO adapter"));
        assert_eq!(device.identity["vendor_id"], 0xFFF1);
        assert_eq!(device.identity["product_code"], 42);
        assert_eq!(device.identity["revision"], "2.3");
        assert_eq!(
            device.address.as_deref(),
            Some(adapter.address.to_string().as_str())
        );
    }
}
