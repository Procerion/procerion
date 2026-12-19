//! A WAGO 750-362 Modbus TCP coupler as an I/O adapter (`"io": {"kind": "modbus", ...}`).
//!
//! The process image is the coupler's own, the same layout as the K-bus on a PFC: word-based
//! modules (analog and complex ones such as 750-643, 750-652, 753-646, 753-647) first in slot
//! order, then the digital bits packed. Register n is `%IWn`/`%QWn` (low byte first), so
//! the module libraries (`libraries/wago-*`) work on a coupler as on the K-bus.
//!
//! An exchange thread writes the outputs (FC16 from register 0) and reads the inputs (FC04
//! from register 0) every `cycle_ms`, so a scan never waits for the network. The sizes come
//! from the coupler (registers 0x1022–0x1025). The scan reads the latest inputs and leaves
//! its outputs for the next exchange; after a lost connection the inputs keep their last
//! values and the thread connects again.
//!
//! The coupler's Modbus watchdog (manual 750-362, registers 0x1000–0x100A) is armed with
//! `watchdog_ms` and kept alive by the output writes: if the runtime or the network stops,
//! the coupler turns all outputs off by itself. After a time-out (exception 4 on writes) the
//! thread restarts it through 0x1003. When the adapter is dropped, it writes zeros and stops
//! the watchdog.
//!
//! On each connection the thread also reads the module list (0x2030–0x2033): the status
//! reports it (plugin API v1.11, `IoBus` with `kind` = `modbus`). The coupler gives each
//! module's article number, not its size, so only the digital modules get offsets.
//!
//! Another coupler with a process image gives its registers in its device description
//! ([`Profile::from_description`]). A Weidmüller UR20-FBC-MOD-TCP keeps its outputs from 0x0800,
//! gives both image lengths in two registers, has a watchdog kept alive by rising edges
//! ([`TimerWatchdog`]) and lists its modules as 32-bit identifiers with the offset of each
//! module's data ([`IdentifierList`]), so its status has every module's place.
use crate::io::{EmergencyOff, IoAdapter, ModuleSource};
use plc_runtime_client::{IoBus, IoModule, IoSizes};
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModbusConfig {
    /// `host:port` of the coupler; port 502 when left out.
    pub address: String,
    /// Modbus unit ID (the coupler answers any).
    #[serde(default = "default_unit")]
    pub unit: u8,
    /// Exchange interval.
    #[serde(default = "default_cycle")]
    pub cycle_ms: u64,
    /// Answer time-out per request.
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
    /// The coupler's Modbus watchdog: outputs off when no output write arrives for this long
    /// (rounded up to 100 ms). 0 leaves the watchdog alone.
    #[serde(default = "default_watchdog")]
    pub watchdog_ms: u64,
    /// Where the coupler keeps its image, sizes, watchdog and module list (the device
    /// description's `[communication.modbus]`); a WAGO 750-362 when left out.
    #[serde(default, skip_serializing_if = "Profile::is_default")]
    pub profile: Profile,
}

/// A coupler with a process image over Modbus: the registers it keeps it in. The default is the
/// WAGO 750-362 (its manual); another coupler with the same kind of image gives its own from its
/// device description (catalog format 3, `[communication.modbus]`, docs/FELTBUSS-OG-ENHETSPAKKER.md).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Profile {
    /// First input register (read with FC04).
    pub input_start: u16,
    /// First output register (written with FC16).
    pub output_start: u16,
    /// Registers with the image sizes in bits: word outputs, word inputs, digital outputs,
    /// digital inputs. 0 is a register the coupler does not have (a Weidmüller UR20 gives all
    /// outputs and all inputs in two registers).
    pub image_sizes: [u16; 4],
    /// The watchdog: time (in 100 ms), mask, trigger and stop registers; none to leave it.
    pub watchdog: Option<[u16; 4]>,
    /// The first register of the module list (the coupler's own number, then one code per
    /// module, continued in the next registers while full); none when it has none.
    pub module_list: Option<u16>,
    /// A watchdog kept alive by rising edges in a reset register (Weidmüller UR20), in place
    /// of `watchdog`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watchdog_timer: Option<TimerWatchdog>,
    /// A module list of 32-bit identifiers with each module's place in the image (Weidmüller
    /// UR20), in place of `module_list`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module_ids: Option<IdentifierList>,
}

/// A watchdog with a time register and a reset register (Weidmüller UR20-FBC-MOD-TCP: 0x1120 in
/// 10 ms, 0x1121). Writing the time starts it, 0 stops it; a rising edge on bit 0 of the reset
/// register loads the time again, so the exchange toggles it; a rising edge on bit 8 starts an
/// expired one again, and `remaining` (0x1030) is 0 when it has expired.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimerWatchdog {
    pub time: u16,
    pub unit_ms: u16,
    pub reset: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining: Option<u16>,
}

/// A module list of identifiers (Weidmüller UR20-FBC-MOD-TCP): the number of modules in
/// `count` (0x27FE), two registers per identifier from `start` (0x2A00, high word first), and
/// from `offsets` (0x2B00) two registers per module with the bit offsets of its outputs and its
/// inputs (0xFFFF: none). An output offset counts from `output_base` (0x8000, the coils).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdentifierList {
    pub count: u16,
    pub start: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offsets: Option<u16>,
    #[serde(default)]
    pub output_base: u16,
}

/// The most modules an identifier list is read for.
const MAX_IDENTIFIED: u16 = 64;

impl Default for Profile {
    fn default() -> Self {
        Self {
            input_start: 0,
            output_start: 0,
            image_sizes: [
                reg::OUTPUT_WORD_BITS,
                reg::INPUT_WORD_BITS,
                reg::OUTPUT_DIGITAL_BITS,
                reg::INPUT_DIGITAL_BITS,
            ],
            watchdog: Some([reg::WATCHDOG_TIME, reg::WATCHDOG_MASK, reg::WATCHDOG_TRIGGER, reg::WATCHDOG_STOP]),
            module_list: Some(reg::MODULES),
            watchdog_timer: None,
            module_ids: None,
        }
    }
}

impl Profile {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The profile from a device description's `[communication.modbus]` (`profile =
    /// "process-image"`): register numbers as numbers or `"0x…"` text; anything left out keeps
    /// the 750-362's. `image_sizes = { out_bits, in_bits }` names two size registers in place of
    /// four, `watchdog = { kind = "timer", time, reset, unit_ms, remaining }` a watchdog kept
    /// alive by edges and `module_list = { kind = "identifiers", count, start, offsets,
    /// output_base }` a list of identifiers.
    pub fn from_description(communication: &serde_json::Value) -> Result<Self, String> {
        if communication.get("profile").and_then(|p| p.as_str()) != Some("process-image") {
            return Err("the Modbus description is not a coupler with a process image".into());
        }
        let register = |value: Option<&serde_json::Value>, what: &str| -> Result<Option<u16>, String> {
            let Some(value) = value else { return Ok(None) };
            let number = match value {
                serde_json::Value::Number(n) => n.as_u64(),
                serde_json::Value::String(s) => match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
                    Some(hex) => u64::from_str_radix(hex, 16).ok(),
                    None => s.parse().ok(),
                },
                _ => None,
            };
            number
                .and_then(|n| u16::try_from(n).ok())
                .map(Some)
                .ok_or_else(|| format!("{what} is not a register number"))
        };
        let mut profile = Self::default();
        let at = |path: &[&str]| path.iter().try_fold(communication, |v, key| v.get(key));
        if let Some(start) = register(at(&["inputs", "start"]), "inputs.start")? {
            profile.input_start = start;
        }
        if let Some(start) = register(at(&["outputs", "start"]), "outputs.start")? {
            profile.output_start = start;
        }
        for (index, key) in ["analog_out_bits", "analog_in_bits", "digital_out_bits", "digital_in_bits"].iter().enumerate() {
            if let Some(address) = register(at(&["image_sizes", key]), key)? {
                profile.image_sizes[index] = address;
            }
        }
        let output_bits = register(at(&["image_sizes", "out_bits"]), "out_bits")?;
        let input_bits = register(at(&["image_sizes", "in_bits"]), "in_bits")?;
        match (output_bits, input_bits) {
            (Some(output), Some(input)) => profile.image_sizes = [output, input, 0, 0],
            (None, None) => {}
            _ => return Err("image_sizes needs both out_bits and in_bits".into()),
        }
        match communication.get("watchdog") {
            Some(serde_json::Value::Bool(false)) => profile.watchdog = None,
            Some(watchdog) if watchdog.get("kind").and_then(|k| k.as_str()) == Some("timer") => {
                let needed = |key: &str| register(watchdog.get(key), key)?.ok_or_else(|| format!("watchdog.{key} is missing"));
                let unit_ms = register(watchdog.get("unit_ms"), "unit_ms")?.unwrap_or(10);
                if unit_ms == 0 {
                    return Err("watchdog.unit_ms must be above 0".into());
                }
                profile.watchdog = None;
                profile.watchdog_timer = Some(TimerWatchdog {
                    time: needed("time")?,
                    unit_ms,
                    reset: needed("reset")?,
                    remaining: register(watchdog.get("remaining"), "remaining")?,
                });
            }
            Some(watchdog) => {
                let mut registers = profile.watchdog.unwrap_or([reg::WATCHDOG_TIME, reg::WATCHDOG_MASK, reg::WATCHDOG_TRIGGER, reg::WATCHDOG_STOP]);
                for (index, key) in ["time", "mask", "restart", "stop"].iter().enumerate() {
                    if let Some(address) = register(watchdog.get(key), key)? {
                        registers[index] = address;
                    }
                }
                profile.watchdog = Some(registers);
            }
            None => {}
        }
        match communication.get("module_list") {
            Some(serde_json::Value::Bool(false)) => profile.module_list = None,
            Some(list) if list.get("kind").and_then(|k| k.as_str()) == Some("identifiers") => {
                let needed = |key: &str| register(list.get(key), key)?.ok_or_else(|| format!("module_list.{key} is missing"));
                profile.module_list = None;
                profile.module_ids = Some(IdentifierList {
                    count: needed("count")?,
                    start: needed("start")?,
                    offsets: register(list.get("offsets"), "offsets")?,
                    output_base: register(list.get("output_base"), "output_base")?.unwrap_or(0),
                });
            }
            Some(list) => profile.module_list = register(list.get("start"), "module_list.start")?.or(profile.module_list),
            None => {}
        }
        Ok(profile)
    }
}

fn default_unit() -> u8 {
    1
}
fn default_cycle() -> u64 {
    10
}
fn default_timeout() -> u64 {
    200
}
fn default_watchdog() -> u64 {
    500
}

/// Register addresses from the 750-362 manual.
mod reg {
    pub const OUTPUT_WORD_BITS: u16 = 0x1022;
    pub const INPUT_WORD_BITS: u16 = 0x1023;
    pub const OUTPUT_DIGITAL_BITS: u16 = 0x1024;
    pub const INPUT_DIGITAL_BITS: u16 = 0x1025;
    pub const WATCHDOG_TIME: u16 = 0x1000;
    pub const WATCHDOG_MASK: u16 = 0x1001;
    pub const WATCHDOG_TRIGGER: u16 = 0x1003;
    pub const WATCHDOG_STOP: u16 = 0x1008;
    /// The module list: the coupler's own number, then one code per module, 0 after the
    /// last. 0x2031–0x2033 continue it when it is full.
    pub const MODULES: u16 = 0x2030;
}
/// The largest process image area (a 750-362 has 0x0000–0x00FF, a UR20 0x0000–0x01FF).
const MAX_WORDS: usize = 512;
const READ_CHUNK: usize = 125;
const WRITE_CHUNK: usize = 123;

/// A Modbus TCP client for one connection.
pub struct Client {
    stream: TcpStream,
    unit: u8,
    transaction: u16,
}

/// A Modbus exception answer.
#[derive(Debug)]
pub struct Exception(pub u8);
impl std::fmt::Display for Exception {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Modbus exception {}", self.0)
    }
}
impl std::error::Error for Exception {}

/// No answer within the time-out: `WouldBlock` on Linux («Resource temporarily unavailable»,
/// os error 11), `TimedOut` on Windows.
fn timed_out(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut)
}

/// An error for the log: a time-out says how long it waited.
fn describe(error: &io::Error, timeout_ms: u64) -> String {
    if timed_out(error) {
        format!("no answer within {timeout_ms} ms")
    } else {
        error.to_string()
    }
}

fn exception_code(error: &io::Error) -> Option<u8> {
    error
        .get_ref()
        .and_then(|e| e.downcast_ref::<Exception>())
        .map(|e| e.0)
}

impl Client {
    pub fn connect(address: SocketAddr, unit: u8, timeout: Duration) -> io::Result<Self> {
        let stream = TcpStream::connect_timeout(&address, timeout)?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        stream.set_nodelay(true)?;
        Ok(Self {
            stream,
            unit,
            transaction: 0,
        })
    }

    /// Sends a PDU and returns the answer's PDU (function code first).
    pub(crate) fn request(&mut self, pdu: &[u8]) -> io::Result<Vec<u8>> {
        self.transaction = self.transaction.wrapping_add(1);
        let mut frame = Vec::with_capacity(7 + pdu.len());
        frame.extend_from_slice(&self.transaction.to_be_bytes());
        frame.extend_from_slice(&[0, 0]);
        frame.extend_from_slice(&((pdu.len() + 1) as u16).to_be_bytes());
        frame.push(self.unit);
        frame.extend_from_slice(pdu);
        self.stream.write_all(&frame)?;
        // Skip late answers to earlier requests.
        for _ in 0..4 {
            let mut header = [0u8; 7];
            self.stream.read_exact(&mut header)?;
            let length = u16::from_be_bytes([header[4], header[5]]) as usize;
            if !(2..=254).contains(&length) || header[2..4] != [0, 0] {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "bad Modbus header",
                ));
            }
            let mut answer = vec![0u8; length - 1];
            self.stream.read_exact(&mut answer)?;
            if u16::from_be_bytes([header[0], header[1]]) != self.transaction {
                continue;
            }
            if answer[0] == pdu[0] | 0x80 {
                let code = answer.get(1).copied().unwrap_or(0);
                return Err(io::Error::other(Exception(code)));
            }
            if answer[0] != pdu[0] {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "wrong function in answer",
                ));
            }
            return Ok(answer);
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "no answer to this request",
        ))
    }

    fn read(&mut self, function: u8, address: u16, count: u16) -> io::Result<Vec<u16>> {
        let mut pdu = vec![function];
        pdu.extend_from_slice(&address.to_be_bytes());
        pdu.extend_from_slice(&count.to_be_bytes());
        let answer = self.request(&pdu)?;
        if answer.len() != 2 + 2 * count as usize || answer[1] as usize != 2 * count as usize {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "wrong answer length",
            ));
        }
        Ok(answer[2..]
            .chunks(2)
            .map(|w| u16::from_be_bytes([w[0], w[1]]))
            .collect())
    }

    /// FC03.
    pub fn read_holding(&mut self, address: u16, count: u16) -> io::Result<Vec<u16>> {
        self.read(3, address, count)
    }

    /// FC04.
    pub fn read_input(&mut self, address: u16, count: u16) -> io::Result<Vec<u16>> {
        self.read(4, address, count)
    }

    /// FC06.
    pub fn write_single(&mut self, address: u16, value: u16) -> io::Result<()> {
        let mut pdu = vec![6];
        pdu.extend_from_slice(&address.to_be_bytes());
        pdu.extend_from_slice(&value.to_be_bytes());
        let answer = self.request(&pdu)?;
        if answer != pdu {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "wrong FC06 echo",
            ));
        }
        Ok(())
    }

    /// FC16.
    pub fn write_multiple(&mut self, address: u16, values: &[u16]) -> io::Result<()> {
        let mut pdu = vec![16];
        pdu.extend_from_slice(&address.to_be_bytes());
        pdu.extend_from_slice(&(values.len() as u16).to_be_bytes());
        pdu.push((values.len() * 2) as u8);
        for v in values {
            pdu.extend_from_slice(&v.to_be_bytes());
        }
        let answer = self.request(&pdu)?;
        if answer.len() != 5 || answer[1..5] != pdu[1..5] {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "wrong FC16 answer",
            ));
        }
        Ok(())
    }
}

pub fn resolve(address: &str) -> Result<SocketAddr, String> {
    let with_port = if address
        .rsplit_once(':')
        .is_some_and(|(_, p)| p.parse::<u16>().is_ok())
    {
        address.to_owned()
    } else {
        format!("{address}:502")
    };
    with_port
        .to_socket_addrs()
        .map_err(|e| format!("Modbus address {address}: {e}"))?
        .next()
        .ok_or_else(|| format!("Modbus address {address}: not found"))
}

/// Process image sizes in words, from the coupler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sizes {
    pub inputs: usize,
    pub outputs: usize,
}

/// Reads the size registers one by one (a 750-362 answers 0x1022–0x1025 separately).
pub fn image_bits(client: &mut Client, profile: &Profile) -> io::Result<IoSizes> {
    let [output_word, input_word, output_digital, input_digital] = profile.image_sizes;
    // 0: the coupler has no such register.
    let mut one = |address| if address == 0 { Ok(0) } else { client.read_holding(address, 1).map(|v| v[0]) };
    Ok(IoSizes {
        output_word_bits: one(output_word)?,
        input_word_bits: one(input_word)?,
        output_digital_bits: one(output_digital)?,
        input_digital_bits: one(input_digital)?,
    })
}

/// The image sizes in words, from the size registers.
pub fn sizes(client: &mut Client, profile: &Profile) -> io::Result<Sizes> {
    Sizes::of(&image_bits(client, profile)?)
}

impl Sizes {
    fn of(bits: &IoSizes) -> io::Result<Sizes> {
        let output_word_bits = bits.output_word_bits as usize;
        let input_word_bits = bits.input_word_bits as usize;
        let output_digital = bits.output_digital_bits as usize;
        let input_digital = bits.input_digital_bits as usize;
        let sizes = Sizes {
            inputs: (input_word_bits + input_digital).div_ceil(16),
            outputs: (output_word_bits + output_digital).div_ceil(16),
        };
        if sizes.inputs > MAX_WORDS || sizes.outputs > MAX_WORDS {
            return Err(io::Error::other(format!(
                "process image of {} / {} words is larger than {MAX_WORDS}",
                sizes.inputs, sizes.outputs
            )));
        }
        Ok(sizes)
    }
}

/// Reads the module list from `start` (0x2030 on a 750-362), then the next three registers
/// while it is full.
pub fn module_codes(client: &mut Client, start: u16) -> io::Result<Vec<u16>> {
    let mut codes = Vec::new();
    for (address, count) in [
        (start, 65u16),
        (start + 1, 64),
        (start + 2, 64),
        (start + 3, 63),
    ] {
        let words = client.read_holding(address, count)?;
        let full = words.iter().all(|&w| w != 0);
        codes.extend(words);
        if !full {
            break;
        }
    }
    Ok(codes)
}

/// The module table for the status from the module list (the coupler's own number first)
/// and the size registers. Word modules (analog and complex ones) come first in the image,
/// but the coupler does not say how much each uses: their offsets and sizes are 0. The
/// digital modules follow, from the next register after the word modules.
pub fn coupler_bus(address: &str, codes: &[u16], bits: IoSizes) -> IoBus {
    let mut input = bits.input_word_bits.div_ceil(16) * 16;
    let mut output = bits.output_word_bits.div_ceil(16) * 16;
    let modules = codes
        .iter()
        .skip(1)
        .take_while(|&&code| code != 0)
        .take(255)
        .enumerate()
        .map(|(index, &code)| {
            let position = index as u16 + 1;
            if code & 0x8000 == 0 {
                // Only these numbers exist in the 753 series alone.
                let series = if matches!(code, 646 | 647 | 1646) {
                    753
                } else {
                    750
                };
                return IoModule {
                    position,
                    label: format!("{series}-{code}"),
                    number: Some(code),
                    input_offset_bits: 0,
                    output_offset_bits: 0,
                    input_bits: 0,
                    output_bits: 0,
                };
            }
            let channels = (code >> 8) & 0x7f;
            let input_bits = if code & 1 != 0 { channels } else { 0 };
            let output_bits = if code & 2 != 0 { channels } else { 0 };
            let label = match (input_bits > 0, output_bits > 0) {
                (true, true) => format!("{channels}DI/{channels}DO"),
                (true, false) => format!("{channels}DI"),
                (false, true) => format!("{channels}DO"),
                (false, false) => format!("{channels}ch"),
            };
            let module = IoModule {
                position,
                label,
                number: None,
                input_offset_bits: input,
                output_offset_bits: output,
                input_bits,
                output_bits,
            };
            input = input.saturating_add(input_bits);
            output = output.saturating_add(output_bits);
            module
        })
        .collect();
    IoBus {
        kind: "modbus".into(),
        modules,
        address: Some(address.to_owned()),
        sizes: Some(bits),
        name: None,
        // Only a coupler that has answered is listed.
        state: Some("online".into()),
        message: None,
    }
}

/// One module of an identifier list: its identifier and the bit offsets of its outputs and its
/// inputs in the image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identified {
    pub id: u32,
    pub output_offset: Option<u16>,
    pub input_offset: Option<u16>,
}

/// Reads an identifier list (Weidmüller UR20: count 0x27FE, identifiers 0x2A00, offsets 0x2B00).
pub fn module_identifiers(client: &mut Client, list: &IdentifierList) -> io::Result<Vec<Identified>> {
    let count = client.read_holding(list.count, 1)?[0].min(MAX_IDENTIFIED);
    if count == 0 {
        return Ok(Vec::new());
    }
    let ids = client.read_holding(list.start, 2 * count)?;
    let offsets = match list.offsets {
        Some(start) => client.read_holding(start, 2 * count)?,
        None => vec![0xFFFF; 2 * count as usize],
    };
    let offset = |value: u16, base: u16| (value != 0xFFFF).then(|| value.wrapping_sub(base));
    Ok((0..count as usize)
        .map(|i| Identified {
            id: (u32::from(ids[2 * i]) << 16) | u32::from(ids[2 * i + 1]),
            output_offset: offset(offsets[2 * i], list.output_base),
            input_offset: offset(offsets[2 * i + 1], 0),
        })
        .collect())
}

/// The module table for the status from an identifier list: each module's label is its
/// identifier (`0x00091F84`), its offsets the coupler's. The coupler gives no sizes: a module's
/// is the distance to the next module's data (or to the end of the image), padding included.
pub fn identifier_bus(address: &str, modules: &[Identified], bits: IoSizes) -> IoBus {
    let total_out = bits.output_word_bits.saturating_add(bits.output_digital_bits);
    let total_in = bits.input_word_bits.saturating_add(bits.input_digital_bits);
    let size = |offset: Option<u16>, all: &dyn Fn(&Identified) -> Option<u16>, total: u16| {
        offset.map_or(0, |at| {
            let next = modules.iter().filter_map(all).filter(|&o| o > at).min().unwrap_or(total.max(at));
            next - at
        })
    };
    let outputs = |m: &Identified| m.output_offset;
    let inputs = |m: &Identified| m.input_offset;
    IoBus {
        kind: "modbus".into(),
        modules: modules
            .iter()
            .enumerate()
            .map(|(index, m)| IoModule {
                position: index as u16 + 1,
                label: format!("0x{:08X}", m.id),
                number: None,
                input_offset_bits: m.input_offset.unwrap_or(0),
                output_offset_bits: m.output_offset.unwrap_or(0),
                input_bits: size(m.input_offset, &inputs, total_in),
                output_bits: size(m.output_offset, &outputs, total_out),
            })
            .collect(),
        address: Some(address.to_owned()),
        sizes: Some(bits),
        name: None,
        state: Some("online".into()),
        message: None,
    }
}

/// The module table of a coupler, as its profile says to read it; none without a list.
fn read_modules(client: &mut Client, profile: &Profile, address: &str, bits: IoSizes) -> io::Result<Option<IoBus>> {
    if let Some(list) = &profile.module_ids {
        return Ok(Some(identifier_bus(address, &module_identifiers(client, list)?, bits)));
    }
    match profile.module_list {
        Some(start) => Ok(Some(coupler_bus(address, &module_codes(client, start)?, bits))),
        None => Ok(None),
    }
}

/// `bus.scan` for Modbus (plugin API v1.14): the coupler at `request.address`, its identity
/// (the module list register and its own number, the list's first word) and its modules, read
/// as its description's profile says (the 750-362's without one). One device; a Modbus network
/// is not searched.
pub fn scan(request: &plc_runtime_client::bus::ScanRequest) -> Result<plc_runtime_client::bus::ScanResult, String> {
    let address = request.address.as_deref().ok_or("Modbus scan needs the coupler's address")?;
    let profile = if request.communication.get("profile").is_some() {
        Profile::from_description(&request.communication)?
    } else {
        Profile::default()
    };
    let socket = resolve(address)?;
    let mut client = Client::connect(socket, request.unit.unwrap_or(1), Duration::from_secs(2))
        .map_err(|e| format!("{address}: {e}"))?;
    let bits = image_bits(&mut client, &profile).map_err(|e| format!("{address}: image sizes: {e}"))?;
    let mut identity = std::collections::BTreeMap::new();
    // The image sizes, so a host can check the modules it expects against them.
    identity.insert("sizes".into(), serde_json::to_value(bits).map_err(|e| e.to_string())?);
    let mut modules = Vec::new();
    if let Some(start) = profile.module_list {
        let codes = module_codes(&mut client, start).map_err(|e| format!("{address}: module list: {e}"))?;
        identity.insert("module_list".into(), format!("0x{start:04x}").into());
        if let Some(own) = codes.first() {
            identity.insert("number".into(), (*own).into());
        }
        modules = coupler_bus(&socket.to_string(), &codes, bits).modules;
    } else if let Some(list) = &profile.module_ids {
        let found = module_identifiers(&mut client, list).map_err(|e| format!("{address}: module list: {e}"))?;
        identity.insert("module_list".into(), format!("0x{:04x}", list.start).into());
        modules = identifier_bus(&socket.to_string(), &found, bits).modules;
    }
    Ok(plc_runtime_client::bus::ScanResult {
        protocol: "modbus".into(),
        devices: vec![plc_runtime_client::bus::ScannedDevice {
            position: 1,
            address: Some(socket.to_string()),
            identity,
            label: None,
            modules,
        }],
    })
}

struct Shared {
    /// Latest inputs from the coupler, two bytes per register, low byte first.
    inputs: Vec<u8>,
    /// Outputs the scan left for the next exchange.
    outputs: Vec<u8>,
    /// Emergency off: zeros until the loop starts again.
    halted: bool,
    /// Counts output updates from the scan, and the last one the coupler has taken.
    requested: u64,
    written: u64,
    sizes: Option<Sizes>,
    /// The module table read at the last connection.
    modules: Option<IoBus>,
}

pub struct ModbusIo {
    name: String,
    shared: Arc<Mutex<Shared>>,
    errors: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    inputs: Vec<u8>,
}

impl ModbusIo {
    /// Starts the exchange thread; the coupler need not answer yet.
    pub fn open(config: &ModbusConfig) -> Result<Self, String> {
        let address = resolve(&config.address)?;
        if config.cycle_ms == 0 || config.timeout_ms == 0 {
            return Err("Modbus cycle_ms and timeout_ms must be above 0".into());
        }
        let shared = Arc::new(Mutex::new(Shared {
            inputs: Vec::new(),
            outputs: Vec::new(),
            halted: false,
            requested: 0,
            written: 0,
            sizes: None,
            modules: None,
        }));
        let errors = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let exchange = Exchange {
            address,
            config: config.clone(),
            shared: shared.clone(),
            errors: errors.clone(),
            stop: stop.clone(),
            trigger: 0,
            edge: false,
            checked: Instant::now(),
        };
        let thread = std::thread::Builder::new()
            .name("modbus-io".into())
            .spawn(move || exchange.run())
            .map_err(|e| e.to_string())?;
        Ok(Self {
            name: format!("modbus {address}"),
            shared,
            errors,
            stop,
            thread: Some(thread),
            inputs: Vec::new(),
        })
    }

    /// The coupler's image sizes once connected.
    pub fn sizes(&self) -> Option<Sizes> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner()).sizes
    }

    /// Waits until the coupler has taken the last outputs, at most `limit`.
    fn flush(&self, limit: Duration) -> bool {
        let deadline = Instant::now() + limit;
        loop {
            {
                let shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
                if shared.written >= shared.requested {
                    return true;
                }
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

impl Drop for ModbusIo {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl IoAdapter for ModbusIo {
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
        let n = outputs.len().min(MAX_WORDS * 2);
        shared.outputs.clear();
        shared.outputs.extend_from_slice(&outputs[..n]);
        shared.requested += 1;
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn started(&mut self, _watchdog_ns: u64) {
        self.shared.lock().unwrap_or_else(|e| e.into_inner()).halted = false;
    }

    fn emergency_off(&mut self) -> Option<EmergencyOff> {
        let shared = self.shared.clone();
        Some(Box::new(move || {
            let mut shared = shared.lock().unwrap_or_else(|e| e.into_inner());
            shared.halted = true;
            shared.outputs.fill(0);
            shared.requested += 1;
            Ok(())
        }))
    }

    fn stopped(&mut self) {
        // The loop has written zeros; let them reach the coupler.
        self.flush(Duration::from_millis(500));
    }

    fn errors(&self) -> u64 {
        self.errors.load(Ordering::Relaxed)
    }

    fn modules(&self) -> Option<IoBus> {
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .modules
            .clone()
    }

    fn module_source(&self) -> Option<ModuleSource> {
        let shared = self.shared.clone();
        Some(Arc::new(move || {
            shared
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .modules
                .clone()
        }))
    }
}

struct Exchange {
    address: SocketAddr,
    config: ModbusConfig,
    shared: Arc<Mutex<Shared>>,
    errors: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    /// Last value written to the watchdog trigger register (must change each time).
    trigger: u16,
    /// A timer watchdog: bit 0 last written to its reset register, and when it was last read.
    edge: bool,
    checked: Instant,
}

impl Exchange {
    fn run(mut self) {
        let cycle = Duration::from_millis(self.config.cycle_ms);
        let mut client: Option<(Client, Sizes)> = None;
        let mut backoff = Duration::from_millis(100);
        // Log the first error of a run of errors, and the connection when it comes back.
        let mut failing = false;
        while !self.stop.load(Ordering::SeqCst) {
            let started = Instant::now();
            if client.is_none() {
                match self.connect() {
                    Ok(connected) => {
                        backoff = Duration::from_millis(100);
                        failing = false;
                        eprintln!(
                            "procerion-runtime: modbus {}: connected, {} input and {} output words",
                            self.address, connected.1.inputs, connected.1.outputs
                        );
                        let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
                        shared.sizes = Some(connected.1);
                        shared.modules = connected.2;
                        drop(shared);
                        client = Some((connected.0, connected.1));
                    }
                    Err(e) => {
                        self.errors.fetch_add(1, Ordering::Relaxed);
                        if !failing {
                            eprintln!("procerion-runtime: modbus {}: {}", self.address, describe(&e, self.config.timeout_ms));
                            failing = true;
                        }
                        self.pause(backoff);
                        backoff = (backoff * 2).min(Duration::from_secs(2));
                        continue;
                    }
                }
            }
            if let Some((c, sizes)) = &mut client {
                // One answer that does not come in time is tried again on the same
                // connection (a late answer to it is skipped by its transaction number);
                // only a second time-out, or another error, connects again.
                let mut result = self.exchange(c, *sizes);
                if result.as_ref().is_err_and(timed_out) && !self.stop.load(Ordering::SeqCst) {
                    result = self.exchange(c, *sizes);
                }
                if let Err(e) = result {
                    self.errors.fetch_add(1, Ordering::Relaxed);
                    if !failing {
                        eprintln!("procerion-runtime: modbus {}: {}", self.address, describe(&e, self.config.timeout_ms));
                        failing = true;
                    }
                    client = None;
                }
            }
            if let Some(rest) = cycle.checked_sub(started.elapsed()) {
                self.pause(rest);
            }
        }
        if let Some((mut c, sizes)) = client {
            // Outputs off, then leave the coupler without our watchdog.
            if let Err(e) = c.write_multiple_chunked(self.config.profile.output_start, &vec![0; sizes.outputs]) {
                eprintln!(
                    "procerion-runtime: modbus {}: outputs off: {e}",
                    self.address
                );
            }
            if let Some([_, _, _, stop]) = self.config.profile.watchdog.filter(|_| self.config.watchdog_ms > 0 && sizes.outputs > 0) {
                let _ = c.write_single(stop, 0xAA55);
            }
            if let Some(timer) = self.config.profile.watchdog_timer.filter(|_| self.config.watchdog_ms > 0 && sizes.outputs > 0) {
                let _ = c.write_single(timer.time, 0);
            }
        }
    }

    fn pause(&self, duration: Duration) {
        let deadline = Instant::now() + duration;
        while !self.stop.load(Ordering::SeqCst) {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                return;
            };
            std::thread::sleep(left.min(Duration::from_millis(20)));
        }
    }

    fn connect(&mut self) -> io::Result<(Client, Sizes, Option<IoBus>)> {
        let timeout = Duration::from_millis(self.config.timeout_ms);
        let mut client = Client::connect(self.address, self.config.unit, timeout)?;
        let bits = image_bits(&mut client, &self.config.profile)?;
        let sizes = Sizes::of(&bits)?;
        // The module list is for the status only; a coupler that does not answer it still
        // runs.
        let modules = match read_modules(&mut client, &self.config.profile, &self.address.to_string(), bits) {
            Ok(modules) => modules,
            Err(e) => {
                eprintln!(
                    "procerion-runtime: modbus {}: no module list: {e}",
                    self.address
                );
                None
            }
        };
        if let Some(timer) = self.config.profile.watchdog_timer.filter(|_| self.config.watchdog_ms > 0 && sizes.outputs > 0) {
            // An expired watchdog only starts again on a rising edge of bit 8; then the time,
            // whose writing starts it. The exchange gives a rising edge on bit 0 every second
            // time, so the time is at least three exchanges.
            client.write_single(timer.reset, 0)?;
            self.edge = false;
            self.restart_expired(&mut client, &timer)?;
            let ms = self.config.watchdog_ms.max(3 * self.config.cycle_ms);
            let ticks = ms.div_ceil(timer.unit_ms as u64).clamp(1, 0xFFFE) as u16;
            client.write_single(timer.time, ticks)?;
            self.checked = Instant::now();
        }
        if let Some([time, mask, trigger, stop]) = self.config.profile.watchdog.filter(|_| self.config.watchdog_ms > 0 && sizes.outputs > 0) {
            // Stop (also clears an earlier time-out), set time and mask, start. The trigger
            // must differ from the value written last, also by an earlier process.
            self.trigger = client.read_holding(trigger, 1)?[0];
            client.write_single(stop, 0xAA55)?;
            let ticks = self
                .config
                .watchdog_ms
                .div_ceil(100)
                .clamp(1, u16::MAX as u64) as u16;
            client.write_single(time, ticks)?;
            // Only FC16, the output writes, keeps it alive.
            client.write_single(mask, 1 << 15)?;
            self.restart_watchdog(&mut client)?;
        }
        Ok((client, sizes, modules))
    }

    fn restart_watchdog(&mut self, client: &mut Client) -> io::Result<()> {
        self.trigger = if self.trigger == u16::MAX {
            1
        } else {
            self.trigger + 1
        };
        let trigger = self.config.profile.watchdog.map_or(reg::WATCHDOG_TRIGGER, |[_, _, trigger, _]| trigger);
        client.write_single(trigger, self.trigger)
    }

    /// Starts a timer watchdog that has expired (its remaining time is 0) with a rising edge on
    /// bit 8 of the reset register.
    fn restart_expired(&mut self, client: &mut Client, timer: &TimerWatchdog) -> io::Result<bool> {
        let Some(remaining) = timer.remaining else { return Ok(false) };
        if client.read_holding(remaining, 1)?[0] != 0 {
            return Ok(false);
        }
        client.write_single(timer.reset, 0x0100)?;
        client.write_single(timer.reset, 0)?;
        self.edge = false;
        Ok(true)
    }

    fn exchange(&mut self, client: &mut Client, sizes: Sizes) -> io::Result<()> {
        let timer = self.config.profile.watchdog_timer.filter(|_| self.config.watchdog_ms > 0 && sizes.outputs > 0);
        if let Some(timer) = &timer {
            // A rising edge on bit 0 every second exchange keeps it running; once a second its
            // remaining time is read, and an expired one is started again.
            if self.checked.elapsed() >= Duration::from_secs(1) {
                self.checked = Instant::now();
                self.restart_expired(client, timer)?;
            }
            self.edge = !self.edge;
            client.write_single(timer.reset, u16::from(self.edge))?;
        }
        if sizes.outputs > 0 {
            let (bytes, request) = {
                let shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
                let mut bytes = vec![0u8; sizes.outputs * 2];
                if !shared.halted {
                    let n = shared.outputs.len().min(bytes.len());
                    bytes[..n].copy_from_slice(&shared.outputs[..n]);
                }
                (bytes, shared.requested)
            };
            let words: Vec<u16> = bytes
                .chunks(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect();
            let start = self.config.profile.output_start;
            match client.write_multiple_chunked(start, &words) {
                Err(e) if exception_code(&e) == Some(4) && self.config.watchdog_ms > 0 && self.config.profile.watchdog.is_some() => {
                    // The watchdog has timed out: restart it, write again.
                    self.restart_watchdog(client)?;
                    client.write_multiple_chunked(start, &words)?;
                }
                Err(e) if exception_code(&e).is_some() && timer.is_some() => {
                    // Refused while the watchdog had expired: start it, write again.
                    let Some(timer) = timer else { return Err(e) };
                    if !self.restart_expired(client, &timer)? {
                        return Err(e);
                    }
                    client.write_multiple_chunked(start, &words)?;
                }
                other => other?,
            }
            let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            shared.written = shared.written.max(request);
        } else {
            let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            shared.written = shared.requested;
        }
        let mut inputs = Vec::with_capacity(sizes.inputs * 2);
        let mut address = 0;
        let start = self.config.profile.input_start as usize;
        while address < sizes.inputs {
            let count = (sizes.inputs - address).min(READ_CHUNK);
            for word in client.read_input((start + address) as u16, count as u16)? {
                inputs.extend_from_slice(&word.to_le_bytes());
            }
            address += count;
        }
        self.shared.lock().unwrap_or_else(|e| e.into_inner()).inputs = inputs;
        Ok(())
    }
}

impl Client {
    fn write_multiple_chunked(&mut self, start: u16, words: &[u16]) -> io::Result<()> {
        let mut address = 0;
        while address < words.len() {
            let count = (words.len() - address).min(WRITE_CHUNK);
            self.write_multiple(start + address as u16, &words[address..address + count])?;
            address += count;
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::net::TcpListener;

    /// A 750-362 as the manual describes it, seen over Modbus TCP: process image, size
    /// registers and the watchdog in "Standard" mode (time-out: outputs off, writes answered
    /// with exception 4 until the trigger register gets a new value).
    #[derive(Default)]
    pub struct Coupler {
        pub inputs: Vec<u16>,
        pub outputs: Vec<u16>,
        pub sizes: [u16; 4],
        pub watchdog_ticks: u16,
        pub watchdog_mask: u16,
        pub watchdog_running: bool,
        pub watchdog_expired: bool,
        pub last_trigger: u16,
        pub last_write: Option<Instant>,
        pub writes: u64,
        pub register_log: Vec<(u16, u16)>,
        /// The module list (0x2030…): the coupler's own number first. Empty: the coupler
        /// does not answer it (exception 2).
        pub modules: Vec<u16>,
        /// How many of the next requests get no answer.
        pub silent: u32,
        /// How many connections were accepted.
        pub connections: u32,
    }

    impl Coupler {
        fn tick(&mut self) {
            if self.watchdog_running && !self.watchdog_expired {
                let limit = Duration::from_millis(self.watchdog_ticks as u64 * 100);
                if self.last_write.is_some_and(|t| t.elapsed() > limit) {
                    self.watchdog_expired = true;
                    self.outputs.iter_mut().for_each(|w| *w = 0);
                }
            }
        }

        fn handle(&mut self, pdu: &[u8]) -> Vec<u8> {
            self.tick();
            let word = |i: usize| u16::from_be_bytes([pdu[i], pdu[i + 1]]);
            let function = pdu[0];
            let exception = |code: u8| vec![function | 0x80, code];
            match function {
                3 if (0x2030..=0x2033).contains(&word(1)) => {
                    if self.modules.is_empty() {
                        return exception(2);
                    }
                    let (address, count) = (word(1), word(3) as usize);
                    let start = match address {
                        0x2030 => 0,
                        other => 65 + (other as usize - 0x2031) * 64,
                    };
                    let mut answer = vec![function, (count * 2) as u8];
                    for i in start..start + count {
                        let v = self.modules.get(i).copied().unwrap_or(0);
                        answer.extend_from_slice(&v.to_be_bytes());
                    }
                    answer
                }
                3 | 4 => {
                    let (address, count) = (word(1), word(3) as usize);
                    let mut values = Vec::new();
                    for a in address as usize..address as usize + count {
                        values.push(match (function, a) {
                            (4, a) if a < 0x100 => self.inputs.get(a).copied().unwrap_or(0),
                            (3, a) if a < 0x100 => self.inputs.get(a).copied().unwrap_or(0),
                            (3, 0x1022..=0x1025) if count == 1 => self.sizes[a - 0x1022],
                            (3, 0x1003) => self.last_trigger,
                            (3, 0x1006) => {
                                if self.watchdog_expired {
                                    2
                                } else {
                                    self.watchdog_running as u16
                                }
                            }
                            _ => return exception(2),
                        });
                    }
                    let mut answer = vec![function, (count * 2) as u8];
                    for v in values {
                        answer.extend_from_slice(&v.to_be_bytes());
                    }
                    answer
                }
                6 => {
                    let (address, value) = (word(1), word(3));
                    self.register_log.push((address, value));
                    match address {
                        0x1000 if !self.watchdog_running => self.watchdog_ticks = value,
                        0x1001 if !self.watchdog_running => self.watchdog_mask = value,
                        0x1003 if value != 0 && value != self.last_trigger => {
                            self.last_trigger = value;
                            self.watchdog_running = self.watchdog_ticks > 0;
                            self.watchdog_expired = false;
                            self.last_write = Some(Instant::now());
                        }
                        0x1008 if value == 0xAA55 || value == 0x55AA => {
                            self.watchdog_running = false;
                            self.watchdog_expired = false;
                        }
                        _ => return exception(4),
                    }
                    pdu[..5].to_vec()
                }
                16 => {
                    if self.watchdog_expired {
                        return exception(4);
                    }
                    let (address, count) = (word(1) as usize, word(3) as usize);
                    for i in 0..count {
                        let a = address + i;
                        if self.outputs.len() <= a {
                            self.outputs.resize(a + 1, 0);
                        }
                        self.outputs[a] = word(6 + 2 * i);
                    }
                    self.writes += 1;
                    if self.watchdog_mask & (1 << 15) != 0 {
                        self.last_write = Some(Instant::now());
                    }
                    pdu[..5].to_vec()
                }
                _ => exception(1),
            }
        }
    }

    /// A simulated Modbus TCP server for [`serve`].
    pub trait Simulated: Send + 'static {
        fn handle(&mut self, pdu: &[u8]) -> Vec<u8>;
        fn tick(&mut self) {}
        /// Whether the next request gets no answer.
        fn silenced(&mut self) -> bool {
            false
        }
        fn connected(&mut self) {}
    }

    impl Simulated for Coupler {
        fn handle(&mut self, pdu: &[u8]) -> Vec<u8> {
            Coupler::handle(self, pdu)
        }
        fn tick(&mut self) {
            Coupler::tick(self)
        }
        fn silenced(&mut self) -> bool {
            if self.silent > 0 {
                self.silent -= 1;
                return true;
            }
            false
        }
        fn connected(&mut self) {
            self.connections += 1;
        }
    }

    /// Serves `coupler` on a local port until `stop`; one connection at a time.
    pub fn serve<T: Simulated>(coupler: Arc<Mutex<T>>, stop: Arc<AtomicBool>) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let Ok((mut stream, _)) = listener.accept() else {
                    coupler.lock().unwrap().tick();
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                stream.set_nonblocking(false).unwrap();
                coupler.lock().unwrap().connected();
                stream
                    .set_read_timeout(Some(Duration::from_millis(20)))
                    .unwrap();
                while !stop.load(Ordering::SeqCst) {
                    let mut header = [0u8; 7];
                    match stream.read_exact(&mut header) {
                        Ok(()) => {}
                        Err(e)
                            if matches!(
                                e.kind(),
                                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                            ) =>
                        {
                            coupler.lock().unwrap().tick();
                            continue;
                        }
                        Err(_) => break,
                    }
                    let length = u16::from_be_bytes([header[4], header[5]]) as usize;
                    let mut pdu = vec![0u8; length - 1];
                    stream
                        .set_read_timeout(Some(Duration::from_secs(1)))
                        .unwrap();
                    if stream.read_exact(&mut pdu).is_err() {
                        break;
                    }
                    stream
                        .set_read_timeout(Some(Duration::from_millis(20)))
                        .unwrap();
                    let answer = {
                        let mut coupler = coupler.lock().unwrap();
                        if coupler.silenced() {
                            continue;
                        }
                        coupler.handle(&pdu)
                    };
                    let mut frame = header[..4].to_vec();
                    frame.extend_from_slice(&((answer.len() + 1) as u16).to_be_bytes());
                    frame.push(header[6]);
                    frame.extend_from_slice(&answer);
                    if stream.write_all(&frame).is_err() {
                        break;
                    }
                }
            }
        });
        address
    }

    pub fn lab_rack() -> Coupler {
        // The lab rack: 6 analog input words, 12 digital inputs, 12 digital outputs. An
        // earlier master left 7 in the watchdog trigger.
        Coupler {
            inputs: vec![3, 3, 3, 3, 3, 3, 0b0000_0000_0000_0101],
            outputs: vec![0],
            sizes: [0, 96, 12, 12],
            last_trigger: 7,
            // The coupler, 750-466 three times (2 words each), then 4DI, 4DI/4DO … as the
            // codes of the digital modules: 12 inputs, 12 outputs.
            modules: vec![362, 466, 466, 466, 0x8401, 0x8403, 0x8402, 0x8401, 0x8402],
            ..Default::default()
        }
    }

    #[test]
    fn a_coupler_profile_comes_from_its_device_description() {
        // The catalog's 750-362 (procerion-devices v3.0.0) gives exactly the registers above.
        let wago = serde_json::json!({
            "profile": "process-image",
            "inputs": {"function": "input", "start": 0},
            "outputs": {"function": "holding", "start": 0},
            "image_sizes": {"analog_out_bits": "0x1022", "analog_in_bits": "0x1023", "digital_out_bits": "0x1024", "digital_in_bits": "0x1025"},
            "watchdog": {"time": "0x1000", "restart": "0x1003", "unit_ms": 100},
            "module_list": {"start": "0x2030", "count": 4}
        });
        assert_eq!(Profile::from_description(&wago).unwrap(), Profile::default());
        // Another coupler: its image elsewhere, no watchdog, no module list.
        let other = serde_json::json!({
            "profile": "process-image",
            "inputs": {"start": 0},
            "outputs": {"start": "0x0800"},
            "image_sizes": {"analog_out_bits": 4096, "analog_in_bits": 4097, "digital_out_bits": 4098, "digital_in_bits": 4099},
            "watchdog": false,
            "module_list": false
        });
        let profile = Profile::from_description(&other).unwrap();
        assert_eq!(profile.output_start, 0x0800);
        assert_eq!(profile.image_sizes, [4096, 4097, 4098, 4099]);
        assert_eq!((profile.watchdog, profile.module_list), (None, None));
        // Kept in the runtime configuration and io.json, left out when it is the 750-362's.
        let mut config = config("127.0.0.1:502".parse().unwrap(), 500);
        assert!(!serde_json::to_string(&config).unwrap().contains("profile"));
        config.profile = profile.clone();
        let back: ModbusConfig = serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        assert_eq!(back.profile, profile);
        for bad in [serde_json::json!({"profile": "points"}), serde_json::json!({"profile": "process-image", "outputs": {"start": "0x1FFFF"}}), serde_json::json!({"profile": "process-image", "inputs": {"start": "x"}})] {
            assert!(Profile::from_description(&bad).is_err(), "{bad}");
        }
    }

    fn config(address: SocketAddr, watchdog_ms: u64) -> ModbusConfig {
        ModbusConfig {
            address: address.to_string(),
            unit: 1,
            cycle_ms: 5,
            timeout_ms: 200,
            watchdog_ms,
            profile: Profile::default(),
        }
    }

    fn wait(mut what: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if what() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn the_config_reads_with_defaults() {
        let io: crate::config::IoConfig =
            serde_json::from_str(r#"{"kind":"modbus","address":"192.168.10.225"}"#).unwrap();
        assert_eq!(
            io,
            crate::config::IoConfig::Modbus(ModbusConfig {
                address: "192.168.10.225".into(),
                unit: 1,
                cycle_ms: 10,
                timeout_ms: 200,
                watchdog_ms: 500,
                profile: Profile::default(),
            })
        );
        assert!(serde_json::from_str::<crate::config::IoConfig>(
            r#"{"kind":"modbus","address":"x","speed":1}"#
        )
        .is_err());
        assert_eq!(resolve("127.0.0.1").unwrap().port(), 502);
        assert_eq!(resolve("127.0.0.1:1502").unwrap().port(), 1502);
    }

    #[test]
    fn inputs_and_outputs_follow_the_coupler_image() {
        let coupler = Arc::new(Mutex::new(lab_rack()));
        let stop = Arc::new(AtomicBool::new(false));
        let address = serve(coupler.clone(), stop.clone());
        let mut io = ModbusIo::open(&config(address, 500)).unwrap();
        assert!(wait(|| io.sizes().is_some()));
        assert_eq!(
            io.sizes(),
            Some(Sizes {
                inputs: 7,
                outputs: 1
            })
        );

        // Inputs: register n is bytes 2n (low) and 2n+1; digital inputs after the 6 words.
        let mut inputs = vec![0u8; 16];
        assert!(wait(|| {
            io.read_inputs(&mut inputs);
            inputs[12] == 0b101
        }));
        assert_eq!(&inputs[..2], &[3, 0]);
        assert_eq!(&inputs[14..], &[0, 0]);

        // Outputs: %QX0.0 and %QX1.1 are register 0, bits 0 and 9.
        io.started(0);
        io.write_outputs(&[0b01, 0b10]);
        assert!(io.flush(Duration::from_secs(1)));
        assert_eq!(coupler.lock().unwrap().outputs[0], 0x0201);

        // The watchdog was stopped, set to 5 × 100 ms with only FC16 counted, and started.
        let log = coupler.lock().unwrap().register_log.clone();
        assert_eq!(
            &log[..4],
            &[(0x1008, 0xAA55), (0x1000, 5), (0x1001, 0x8000), (0x1003, 8)]
        );
        assert!(coupler.lock().unwrap().watchdog_running);

        // Emergency off: zeros at the next exchange, until started again.
        let off = io.emergency_off().unwrap();
        off().unwrap();
        assert!(wait(|| coupler.lock().unwrap().outputs[0] == 0));
        io.write_outputs(&[0xFF, 0xFF]);
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(coupler.lock().unwrap().outputs[0], 0);
        io.started(0);
        io.write_outputs(&[0x04, 0]);
        assert!(wait(|| coupler.lock().unwrap().outputs[0] == 4));

        // Dropping the adapter writes zeros and stops the watchdog.
        drop(io);
        let c = coupler.lock().unwrap();
        assert_eq!(c.outputs[0], 0);
        assert!(!c.watchdog_running);
        assert_eq!(c.register_log.last(), Some(&(0x1008, 0xAA55)));
        stop.store(true, Ordering::SeqCst);
    }

    #[test]
    fn a_lost_connection_turns_the_outputs_off_and_is_restored() {
        let coupler = Arc::new(Mutex::new(lab_rack()));
        let stop = Arc::new(AtomicBool::new(false));
        let address = serve(coupler.clone(), stop.clone());
        let mut io = ModbusIo::open(&config(address, 200)).unwrap();
        io.started(0);
        io.write_outputs(&[0x03, 0]);
        assert!(wait(|| coupler.lock().unwrap().outputs.first() == Some(&3)));

        // The server stops answering: the coupler's watchdog turns the outputs off.
        stop.store(true, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(100));
        let errors = io.errors();
        assert!(wait(|| {
            let mut c = coupler.lock().unwrap();
            c.tick();
            c.watchdog_expired && c.outputs[0] == 0
        }));

        // The coupler comes back on a new port (as after a restart of the server here): a
        // new adapter restarts the expired watchdog and writes again.
        let stop2 = Arc::new(AtomicBool::new(false));
        let address2 = serve(coupler.clone(), stop2.clone());
        drop(io);
        let mut io = ModbusIo::open(&config(address2, 200)).unwrap();
        io.started(0);
        io.write_outputs(&[0x03, 0]);
        assert!(wait(|| coupler.lock().unwrap().outputs[0] == 3));
        assert!(!coupler.lock().unwrap().watchdog_expired);
        assert!(errors > 0 || io.errors() == 0);
        drop(io);
        stop2.store(true, Ordering::SeqCst);
    }

    #[test]
    fn an_expired_watchdog_is_restarted_by_the_exchange() {
        let coupler = Arc::new(Mutex::new(lab_rack()));
        let stop = Arc::new(AtomicBool::new(false));
        let address = serve(coupler.clone(), stop.clone());
        let mut io = ModbusIo::open(&config(address, 100)).unwrap();
        io.started(0);
        io.write_outputs(&[0x01, 0]);
        assert!(wait(|| coupler.lock().unwrap().outputs[0] == 1));
        // Time-out while connected (as after a long network hiccup).
        {
            let mut c = coupler.lock().unwrap();
            c.watchdog_expired = true;
            c.outputs[0] = 0;
        }
        assert!(wait(|| {
            let c = coupler.lock().unwrap();
            !c.watchdog_expired && c.outputs[0] == 1
        }));
        let triggers: Vec<u16> = coupler
            .lock()
            .unwrap()
            .register_log
            .iter()
            .filter(|(a, _)| *a == 0x1003)
            .map(|(_, v)| *v)
            .collect();
        assert_eq!(&triggers[..2], &[8, 9]);
        drop(io);
        stop.store(true, Ordering::SeqCst);
    }

    #[test]
    fn without_a_coupler_the_inputs_stay_zero_and_errors_count() {
        // Nothing listens on this port.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let mut io = ModbusIo::open(&config(address, 500)).unwrap();
        assert!(wait(|| io.errors() > 0));
        let mut inputs = vec![0xAAu8; 4];
        io.read_inputs(&mut inputs);
        assert_eq!(inputs, [0, 0, 0, 0]);
        io.write_outputs(&[1]);
        io.stopped();
        assert_eq!(io.name(), format!("modbus {address}"));
    }

    #[test]
    fn a_bus_scan_reports_the_couplers_identity_and_modules() {
        let coupler = Arc::new(Mutex::new(lab_rack()));
        let stop = Arc::new(AtomicBool::new(false));
        let address = serve(coupler.clone(), stop.clone());
        let request = plc_runtime_client::bus::ScanRequest {
            protocol: "modbus".into(),
            address: Some(address.to_string()),
            unit: Some(1),
            interface: None,
            communication: serde_json::Value::Null,
        };
        let result = scan(&request).unwrap();
        result.check(&request).unwrap();
        assert_eq!(result.devices.len(), 1);
        let device = &result.devices[0];
        assert_eq!(device.address, Some(address.to_string()));
        assert_eq!(device.identity["module_list"], "0x2030");
        assert_eq!(device.identity["number"], coupler.lock().unwrap().modules[0]);
        assert_eq!(device.modules.len(), 8, "the same modules as the status lists");
        assert!(device.identity["sizes"]["input_word_bits"].is_u64());
        // A description without a module list gives only the image sizes.
        let quiet = plc_runtime_client::bus::ScanRequest {
            communication: serde_json::json!({"profile": "process-image", "module_list": false}),
            ..request.clone()
        };
        let result = scan(&quiet).unwrap();
        let keys: Vec<&String> = result.devices[0].identity.keys().collect();
        assert!(keys == ["sizes"] && result.devices[0].modules.is_empty());
        stop.store(true, Ordering::SeqCst);
        assert!(scan(&plc_runtime_client::bus::ScanRequest { address: None, ..request }).unwrap_err().contains("address"));
    }

    #[test]
    fn the_module_list_is_read_at_the_connection() {
        let coupler = Arc::new(Mutex::new(lab_rack()));
        let stop = Arc::new(AtomicBool::new(false));
        let address = serve(coupler.clone(), stop.clone());
        let io = ModbusIo::open(&config(address, 0)).unwrap();
        let source = io.module_source().unwrap();
        assert!(wait(|| source().is_some()));
        let bus = io.modules().unwrap();
        assert_eq!(bus, source().unwrap());
        assert_eq!(bus.kind, "modbus");
        assert_eq!(bus.address, Some(address.to_string()));
        assert_eq!(
            bus.sizes,
            Some(IoSizes {
                input_word_bits: 96,
                output_word_bits: 0,
                input_digital_bits: 12,
                output_digital_bits: 12,
            })
        );
        let labels: Vec<&str> = bus.modules.iter().map(|m| m.label.as_str()).collect();
        assert_eq!(
            labels,
            ["750-466", "750-466", "750-466", "4DI", "4DI/4DO", "4DO", "4DI", "4DO"]
        );
        // Word modules: the coupler gives no sizes. Digital ones: after the six words.
        assert_eq!(bus.modules[0].number, Some(466));
        assert_eq!(bus.modules[0].input_bits, 0);
        let places: Vec<(u16, u16, u16, u16)> = bus.modules[3..]
            .iter()
            .map(|m| {
                (
                    m.input_offset_bits,
                    m.input_bits,
                    m.output_offset_bits,
                    m.output_bits,
                )
            })
            .collect();
        assert_eq!(
            places,
            [
                (96, 4, 0, 0),
                (100, 4, 0, 4),
                (104, 0, 4, 4),
                (104, 4, 8, 0),
                (108, 0, 8, 4)
            ]
        );
        assert_eq!(
            serde_json::from_str::<IoBus>(&serde_json::to_string(&bus).unwrap()).unwrap(),
            bus
        );
        stop.store(true, Ordering::SeqCst);
    }

    #[test]
    fn one_late_answer_is_tried_again_without_connecting_again() {
        let coupler = Arc::new(Mutex::new(lab_rack()));
        let stop = Arc::new(AtomicBool::new(false));
        let address = serve(coupler.clone(), stop.clone());
        let mut io = ModbusIo::open(&ModbusConfig { timeout_ms: 50, ..config(address, 0) }).unwrap();
        let mut inputs = vec![0u8; 14];
        assert!(wait(|| {
            io.read_inputs(&mut inputs);
            inputs[0] == 3
        }));
        // One request without an answer: tried again on the same connection.
        let writes = coupler.lock().unwrap().writes;
        coupler.lock().unwrap().silent = 1;
        assert!(wait(|| {
            let coupler = coupler.lock().unwrap();
            coupler.silent == 0 && coupler.writes > writes + 3
        }));
        assert_eq!(coupler.lock().unwrap().connections, 1, "no new connection");
        assert_eq!(io.errors(), 0, "a time-out answered on the second try is no error");
        // Two in a row: it connects again and counts one error.
        coupler.lock().unwrap().silent = 2;
        assert!(wait(|| coupler.lock().unwrap().connections == 2));
        assert!(wait(|| io.errors() >= 1));
        assert_eq!(io.errors(), 1);
        assert_eq!(describe(&io::Error::from(io::ErrorKind::WouldBlock), 50), "no answer within 50 ms");
        assert_eq!(describe(&io::Error::from(io::ErrorKind::ConnectionRefused), 50), io::Error::from(io::ErrorKind::ConnectionRefused).to_string());
        stop.store(true, Ordering::SeqCst);
    }

    #[test]
    fn a_coupler_without_a_module_list_still_runs() {
        let coupler = Arc::new(Mutex::new(Coupler {
            modules: Vec::new(),
            ..lab_rack()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let address = serve(coupler.clone(), stop.clone());
        let mut io = ModbusIo::open(&config(address, 0)).unwrap();
        assert!(wait(|| io.sizes().is_some()));
        let mut inputs = vec![0u8; 14];
        assert!(wait(|| {
            io.read_inputs(&mut inputs);
            inputs[0] == 3
        }));
        assert_eq!(io.modules(), None);
        stop.store(true, Ordering::SeqCst);
    }

    /// A Weidmüller UR20-FBC-MOD-TCP as its manual describes it (1432790000/33, Modbus register
    /// table): inputs from register 0, outputs from 0x0800, image lengths in bits in 0x1010
    /// (outputs) and 0x1011 (inputs), the watchdog in 0x1120 (10 ms), 0x1121 (rising edge on bit 0
    /// reloads, on bit 8 starts an expired one) and 0x1030 (time left, 0 expired, 0xFFFF off), the
    /// module count in 0x27FE, identifiers from 0x2A00 and offsets from 0x2B00. What an expired
    /// watchdog answers to an output write is not in the manual; exception 4 is assumed.
    #[derive(Default)]
    pub struct Ur20 {
        pub inputs: Vec<u16>,
        pub outputs: Vec<u16>,
        pub bits: (u16, u16),
        pub modules: Vec<(u32, u16, u16)>,
        pub preset: u16,
        pub expired: bool,
        pub reloaded: Option<Instant>,
        pub reset: u16,
        pub edges: u32,
        pub restarts: u32,
    }

    impl Ur20 {
        /// Coupler, 4DI-P, 4AI-UI-16, 8DI-P-2W, 4DO-P, 16DO-P: inputs at bytes 0, 2–9 (a module
        /// of two bytes or more starts on a register) and 10; outputs at bytes 0 and 2–3.
        pub fn station() -> Ur20 {
            Ur20 {
                inputs: vec![0x0005, 1000, 2000, 3000, 4000, 0x00A5],
                outputs: vec![0; 2],
                bits: (32, 88),
                modules: vec![
                    (0x0009_1F84, 0xFFFF, 0),
                    (0x0401_15C4, 0xFFFF, 16),
                    (0x0013_1FC1, 0xFFFF, 80),
                    (0x0101_2FA0, 0x8000, 0xFFFF),
                    (0x0103_AFD0, 0x8010, 0xFFFF),
                ],
                ..Default::default()
            }
        }

        fn running(&self) -> bool {
            self.preset > 0 && !self.expired
        }
    }

    impl Simulated for Ur20 {
        fn tick(&mut self) {
            if self.running() && self.reloaded.is_some_and(|t| t.elapsed() > Duration::from_millis(self.preset as u64 * 10)) {
                self.expired = true;
                self.outputs.iter_mut().for_each(|w| *w = 0);
            }
        }

        fn handle(&mut self, pdu: &[u8]) -> Vec<u8> {
            self.tick();
            let word = |i: usize| u16::from_be_bytes([pdu[i], pdu[i + 1]]);
            let function = pdu[0];
            let exception = |code: u8| vec![function | 0x80, code];
            match function {
                3 | 4 => {
                    let (address, count) = (word(1) as usize, word(3) as usize);
                    let mut answer = vec![function, (count * 2) as u8];
                    for a in address..address + count {
                        let value = match a {
                            0..=0x01FF => self.inputs.get(a).copied().unwrap_or(0),
                            0x0800..=0x09FF if function == 3 => self.outputs.get(a - 0x0800).copied().unwrap_or(0),
                            0x1010 if function == 3 => self.bits.0,
                            0x1011 if function == 3 => self.bits.1,
                            0x1030 if function == 3 => match (self.preset, self.expired) {
                                (_, true) => 0,
                                (0, false) => 0xFFFF,
                                (preset, false) => preset,
                            },
                            0x1120 if function == 3 => self.preset,
                            0x27FE if function == 3 => self.modules.len() as u16,
                            0x2A00..=0x2A7F if function == 3 => {
                                let i = a - 0x2A00;
                                self.modules.get(i / 2).map_or(0, |m| if i % 2 == 0 { (m.0 >> 16) as u16 } else { m.0 as u16 })
                            }
                            0x2B00..=0x2B7F if function == 3 => {
                                let i = a - 0x2B00;
                                self.modules.get(i / 2).map_or(0xFFFF, |m| if i % 2 == 0 { m.1 } else { m.2 })
                            }
                            _ => return exception(2),
                        };
                        answer.extend_from_slice(&value.to_be_bytes());
                    }
                    answer
                }
                6 => {
                    let (address, value) = (word(1), word(3));
                    match address {
                        0x1120 => {
                            if !self.expired {
                                self.preset = value;
                                self.reloaded = Some(Instant::now());
                            }
                        }
                        0x1121 => {
                            let rising = value & !self.reset;
                            if rising & 1 != 0 && self.running() {
                                self.edges += 1;
                                self.reloaded = Some(Instant::now());
                            }
                            if rising & 0x0100 != 0 && self.expired {
                                self.expired = false;
                                self.restarts += 1;
                                self.reloaded = Some(Instant::now());
                            }
                            self.reset = value;
                        }
                        _ => return exception(2),
                    }
                    pdu[..5].to_vec()
                }
                16 => {
                    let (address, count) = (word(1) as usize, word(3) as usize);
                    if !(0x0800..0x0A00).contains(&address) {
                        return exception(2);
                    }
                    if self.expired {
                        return exception(4);
                    }
                    for i in 0..count {
                        let a = address - 0x0800 + i;
                        if self.outputs.len() <= a {
                            self.outputs.resize(a + 1, 0);
                        }
                        self.outputs[a] = word(6 + 2 * i);
                    }
                    pdu[..5].to_vec()
                }
                _ => exception(1),
            }
        }
    }

    /// The catalog's UR20-FBC-MOD-TCP (`[communication.modbus]`).
    pub fn ur20_description() -> serde_json::Value {
        serde_json::json!({
            "profile": "process-image",
            "packing": "slot-order",
            "inputs": {"function": "input", "start": 0},
            "outputs": {"function": "holding", "start": "0x0800"},
            "image_sizes": {"out_bits": "0x1010", "in_bits": "0x1011"},
            "watchdog": {"kind": "timer", "time": "0x1120", "reset": "0x1121", "remaining": "0x1030", "unit_ms": 10},
            "module_list": {"kind": "identifiers", "count": "0x27FE", "start": "0x2A00", "offsets": "0x2B00", "output_base": "0x8000"}
        })
    }

    #[test]
    fn a_ur20_profile_comes_from_its_description() {
        let profile = Profile::from_description(&ur20_description()).unwrap();
        assert_eq!((profile.input_start, profile.output_start), (0, 0x0800));
        assert_eq!(profile.image_sizes, [0x1010, 0x1011, 0, 0]);
        assert_eq!((profile.watchdog, profile.module_list), (None, None));
        assert_eq!(profile.watchdog_timer, Some(TimerWatchdog { time: 0x1120, unit_ms: 10, reset: 0x1121, remaining: Some(0x1030) }));
        assert_eq!(profile.module_ids, Some(IdentifierList { count: 0x27FE, start: 0x2A00, offsets: Some(0x2B00), output_base: 0x8000 }));
        let back: Profile = serde_json::from_str(&serde_json::to_string(&profile).unwrap()).unwrap();
        assert_eq!(back, profile);
        let mut half = ur20_description();
        half["image_sizes"] = serde_json::json!({"out_bits": "0x1010"});
        assert!(Profile::from_description(&half).is_err());
        let mut no_reset = ur20_description();
        no_reset["watchdog"] = serde_json::json!({"kind": "timer", "time": "0x1120"});
        assert!(Profile::from_description(&no_reset).is_err());
    }

    #[test]
    fn a_ur20_station_exchanges_its_image_and_reports_its_modules() {
        let coupler = Arc::new(Mutex::new(Ur20::station()));
        let stop = Arc::new(AtomicBool::new(false));
        let address = serve(coupler.clone(), stop.clone());
        let mut config = config(address, 100);
        config.profile = Profile::from_description(&ur20_description()).unwrap();
        let mut io = ModbusIo::open(&config).unwrap();
        assert!(wait(|| io.sizes().is_some()));
        // 88 input bits are 6 registers, 32 output bits 2.
        assert_eq!(io.sizes(), Some(Sizes { inputs: 6, outputs: 2 }));
        let mut inputs = vec![0u8; 12];
        assert!(wait(|| {
            io.read_inputs(&mut inputs);
            inputs[10] == 0xA5
        }));
        // 4DI-P in byte 0, the 4AI-UI-16 channels from register 1.
        assert_eq!(inputs[0], 5);
        assert_eq!(u16::from_le_bytes([inputs[2], inputs[3]]), 1000);
        io.write_outputs(&[0x0F, 0, 0x34, 0x12]);
        assert!(wait(|| coupler.lock().unwrap().outputs == [0x000F, 0x1234]));

        let bus = io.modules().unwrap();
        let labels: Vec<&str> = bus.modules.iter().map(|m| m.label.as_str()).collect();
        assert_eq!(labels, ["0x00091F84", "0x040115C4", "0x00131FC1", "0x01012FA0", "0x0103AFD0"]);
        let places: Vec<(u16, u16, u16, u16)> = bus
            .modules
            .iter()
            .map(|m| (m.input_offset_bits, m.input_bits, m.output_offset_bits, m.output_bits))
            .collect();
        // The 4DI-P's size runs to the next module's data, the padding byte included.
        assert_eq!(places, [(0, 16, 0, 0), (16, 64, 0, 0), (80, 8, 0, 0), (0, 0, 0, 16), (0, 0, 16, 16)]);

        // The watchdog: 100 ms, kept alive by the edges.
        assert_eq!(coupler.lock().unwrap().preset, 10);
        std::thread::sleep(Duration::from_millis(400));
        {
            let coupler = coupler.lock().unwrap();
            assert!(!coupler.expired && coupler.edges > 10, "{} edges", coupler.edges);
        }
        // Expired (the network was away): started again with bit 8, outputs written again.
        {
            let mut coupler = coupler.lock().unwrap();
            coupler.expired = true;
            coupler.outputs = vec![0, 0];
        }
        assert!(wait(|| coupler.lock().unwrap().outputs == [0x000F, 0x1234]));
        assert_eq!(coupler.lock().unwrap().restarts, 1);

        // Stopped: outputs off, the watchdog off.
        drop(io);
        let coupler = coupler.lock().unwrap();
        assert_eq!((coupler.outputs.clone(), coupler.preset), (vec![0, 0], 0));
        stop.store(true, Ordering::SeqCst);
    }

    #[test]
    fn a_long_module_list_continues_in_the_next_registers() {
        let mut codes = vec![362];
        codes.extend(std::iter::repeat_n(0x8401u16, 70));
        let coupler = Arc::new(Mutex::new(Coupler {
            modules: codes,
            ..lab_rack()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let address = serve(coupler, stop.clone());
        let io = ModbusIo::open(&config(address, 0)).unwrap();
        assert!(wait(|| io.modules().is_some()));
        let bus = io.modules().unwrap();
        assert_eq!(bus.modules.len(), 70);
        assert_eq!(bus.modules[69].position, 70);
        assert_eq!(bus.modules[69].input_offset_bits, 96 + 69 * 4);
        stop.store(true, Ordering::SeqCst);
    }
}
