//! Modbus field devices with points (runtime v0.52.0, F1): a heat pump, an air handling unit
//! or an energy meter whose registers the device description lists as `[[point]]`. Each point
//! has its place in the device's part of the process image (Studio lays them out), so the
//! program reads `SupplyTemp AT %ID1000 : REAL` like any other input.
//!
//! The bus in `fieldbus.json` names the device with `points`; this runtime drives it itself
//! (Modbus TCP needs no privileges), as it drives the Modbus couplers:
//!
//! ```json
//! { "name": "HP1", "vendor": "nibe", "article": "S1255", "address": "192.168.1.20:502",
//!   "unit": 1, "input_offset": 1000, "output_offset": 1000,
//!   "communication": { "max_registers": 60, "max_gap": 0 },
//!   "points": [ { "name": "SupplyTemp", "direction": "input", "type": "REAL", "byte": 0,
//!                 "scale": 0.1, "modbus": { "function": "input", "address": 5, "format": "int16" } } ] }
//! ```
//!
//! Inputs are read every cycle in blocks of neighbouring registers of one function
//! (`max_registers`, at most 120 registers or 1968 bits a request, and `max_gap` unused
//! registers read between two points, default 0, since many devices answer unused registers
//! with an exception). Raw value × scale + offset is written to the image as the point's IEC
//! type. A failed block keeps its points' last values.
//!
//! Outputs are written when the program's value differs from what the device holds: read back
//! at each connection, then what was last written. They are not written again periodically:
//! many devices keep holding registers in EEPROM. When the program stops (or the watchdog stops
//! it) the outputs are held, not set to zero: a heat pump should not get set point 0 because the
//! program stopped. The writes lag one scan behind the program, so the zeros the scan loop
//! writes when it stops are never sent.
use crate::io::{EmergencyOff, IoAdapter};
use crate::modbus_io::{resolve, Client};
use serde::Deserialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Most points one device has.
pub const MAX_POINTS: usize = 1024;
/// Most registers and bits in one read request (Modbus allows 125 and 2000).
pub const MAX_REGISTERS: u16 = 120;
pub const MAX_BITS: u16 = 1968;
/// Most bytes of a device's part of the image.
pub const MAX_BYTES: u32 = 8192;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Input,
    Output,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Function {
    Coil,
    Discrete,
    Input,
    Holding,
}

impl Function {
    fn bits(self) -> bool {
        matches!(self, Self::Coil | Self::Discrete)
    }
    fn read_code(self) -> u8 {
        match self {
            Self::Coil => 1,
            Self::Discrete => 2,
            Self::Holding => 3,
            Self::Input => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Bool,
    Int16,
    Uint16,
    Int32,
    Uint32,
    Float32,
}

impl Format {
    fn words(self) -> u16 {
        match self {
            Self::Bool | Self::Int16 | Self::Uint16 => 1,
            Self::Int32 | Self::Uint32 | Self::Float32 => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WordOrder {
    /// High word first, as most devices send 32-bit values.
    #[default]
    Big,
    Little,
}

/// Where a point is on the device (the description's `[point.modbus]`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Register {
    pub function: Function,
    pub address: u16,
    #[serde(default)]
    pub format: Option<Format>,
    #[serde(default)]
    pub word_order: Option<WordOrder>,
    /// A BOOL point that is one bit of an input or holding register (0 = least significant).
    #[serde(default)]
    pub bit: Option<u8>,
}

/// One point and its place in the device's part of the image.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub name: String,
    pub direction: Direction,
    #[serde(rename = "type")]
    pub kind: String,
    /// Byte from the device's input or output offset.
    pub byte: u32,
    /// Bit of a BOOL.
    #[serde(default)]
    pub bit: u8,
    #[serde(default)]
    pub scale: Option<f64>,
    #[serde(default)]
    pub offset: Option<f64>,
    pub modbus: Register,
}

/// What the description's `[communication.modbus]` says about reading the device.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Communication {
    #[serde(default = "max_registers")]
    pub max_registers: u16,
    #[serde(default)]
    pub max_gap: u16,
    /// The word order of 32-bit values unless a point says otherwise.
    #[serde(default)]
    pub word_order: WordOrder,
    /// Writes one register with FC16 instead of FC06 (some devices know only FC16).
    #[serde(default)]
    pub write_multiple: bool,
}

fn max_registers() -> u16 {
    MAX_REGISTERS
}

impl Default for Communication {
    fn default() -> Self {
        Self {
            max_registers: MAX_REGISTERS,
            max_gap: 0,
            word_order: WordOrder::Big,
            write_multiple: false,
        }
    }
}

/// A device's points and how to read them, checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    pub communication: Communication,
    pub points: Vec<Point>,
}

/// The image bytes an IEC type takes (BOOL: a bit).
pub fn type_bytes(kind: &str) -> Option<u32> {
    Some(match kind {
        "BOOL" => 0,
        "SINT" | "USINT" | "BYTE" => 1,
        "INT" | "UINT" | "WORD" => 2,
        "DINT" | "UDINT" | "DWORD" | "REAL" => 4,
        "LINT" | "ULINT" | "LWORD" | "LREAL" => 8,
        _ => return None,
    })
}

impl Point {
    /// The format, with the default for its function and type.
    pub fn format(&self) -> Format {
        match self.modbus.format {
            Some(format) => format,
            None if self.modbus.function.bits() => Format::Bool,
            None if self.modbus.bit.is_some() => Format::Uint16,
            None => Format::Int16,
        }
    }
    fn words(&self) -> u16 {
        if self.modbus.function.bits() {
            1
        } else {
            self.format().words()
        }
    }
    fn scale(&self) -> f64 {
        self.scale.unwrap_or(1.0)
    }
    fn offset(&self) -> f64 {
        self.offset.unwrap_or(0.0)
    }
}

impl Setup {
    /// From the bus a device brings: `{"communication": {...}, "points": [...]}`.
    pub fn parse(value: &serde_json::Value) -> Result<Self, String> {
        let communication = match value.get("communication") {
            Some(c) if !c.is_null() => {
                serde_json::from_value(c.clone()).map_err(|e| format!("communication: {e}"))?
            }
            _ => Communication::default(),
        };
        let points: Vec<Point> =
            serde_json::from_value(value.get("points").cloned().unwrap_or_default())
                .map_err(|e| format!("points: {e}"))?;
        let setup = Self {
            communication,
            points,
        };
        setup.check()?;
        Ok(setup)
    }

    pub fn check(&self) -> Result<(), String> {
        let c = &self.communication;
        if !(1..=MAX_REGISTERS).contains(&c.max_registers) {
            return Err(format!("max_registers must be 1–{MAX_REGISTERS}"));
        }
        if c.max_gap > 64 {
            return Err("max_gap must be at most 64".into());
        }
        if self.points.is_empty() || self.points.len() > MAX_POINTS {
            return Err(format!("a device has 1–{MAX_POINTS} points"));
        }
        let mut names = std::collections::BTreeSet::new();
        for point in &self.points {
            let at = format!("point {}", point.name);
            if point.name.is_empty()
                || !names.insert((point.name.to_ascii_uppercase(), point.direction as u8))
            {
                return Err(format!("{at}: every point needs its own name"));
            }
            let size = type_bytes(&point.kind)
                .ok_or_else(|| format!("{at}: type {} is not supported", point.kind))?;
            if point.bit > 7 || (size > 0 && point.bit != 0) {
                return Err(format!("{at}: bit must be 0–7, and only for a BOOL"));
            }
            if point.byte + size.max(1) > MAX_BYTES {
                return Err(format!(
                    "{at}: byte {} is outside the device's {MAX_BYTES} bytes",
                    point.byte
                ));
            }
            if size > 1 && point.byte % size != 0 {
                return Err(format!(
                    "{at}: a {} must start on a multiple of {size} bytes",
                    point.kind
                ));
            }
            if point.scale.is_some_and(|s| !s.is_finite() || s == 0.0)
                || point.offset.is_some_and(|o| !o.is_finite())
            {
                return Err(format!(
                    "{at}: scale and offset must be finite (scale not 0)"
                ));
            }
            let register = &point.modbus;
            let format = point.format();
            if register.function.bits() {
                if format != Format::Bool || point.kind != "BOOL" || register.bit.is_some() {
                    return Err(format!("{at}: a coil or discrete input is a BOOL"));
                }
            } else if format == Format::Bool {
                return Err(format!(
                    "{at}: format bool is for coils and discrete inputs"
                ));
            }
            if let Some(bit) = register.bit {
                if bit > 15 || point.kind != "BOOL" || format.words() != 1 {
                    return Err(format!(
                        "{at}: a register bit (0–15) is a BOOL of a 16-bit register"
                    ));
                }
                if point.direction == Direction::Output {
                    return Err(format!(
                        "{at}: one bit of a register cannot be written alone"
                    ));
                }
            }
            if point.direction == Direction::Output
                && matches!(register.function, Function::Discrete | Function::Input)
            {
                return Err(format!(
                    "{at}: discrete inputs and input registers cannot be written"
                ));
            }
            if u32::from(register.address) + u32::from(point.words()) > 0x1_0000 {
                return Err(format!(
                    "{at}: address {} is outside the device",
                    register.address
                ));
            }
        }
        Ok(())
    }

    /// The bytes of the device's input and output parts.
    pub fn sizes(&self) -> (usize, usize) {
        let mut sizes = (0usize, 0usize);
        for point in &self.points {
            let end = (point.byte + type_bytes(&point.kind).unwrap_or(0).max(1)) as usize;
            let size = match point.direction {
                Direction::Input => &mut sizes.0,
                Direction::Output => &mut sizes.1,
            };
            *size = (*size).max(end);
        }
        sizes
    }

    /// The read requests for the input points: neighbouring registers of one function.
    pub fn blocks(&self) -> Vec<Block> {
        let mut inputs: Vec<(usize, &Point)> = self
            .points
            .iter()
            .enumerate()
            .filter(|(_, p)| p.direction == Direction::Input)
            .collect();
        inputs.sort_by_key(|(_, p)| (p.modbus.function, p.modbus.address));
        let mut blocks: Vec<Block> = Vec::new();
        for (index, point) in inputs {
            let (function, start, end) = (
                point.modbus.function,
                point.modbus.address,
                point.modbus.address + point.words(),
            );
            let limit = if function.bits() {
                MAX_BITS
            } else {
                self.communication.max_registers
            };
            if let Some(block) = blocks.last_mut() {
                let gap = start.saturating_sub(block.start + block.count);
                let new_end = (block.start + block.count).max(end);
                if block.function == function
                    && start <= block.start + block.count + self.communication.max_gap
                    && gap <= self.communication.max_gap
                    && new_end - block.start <= limit
                {
                    block.count = new_end - block.start;
                    block.points.push(index);
                    continue;
                }
            }
            blocks.push(Block {
                function,
                start,
                count: end - start,
                points: vec![index],
            });
        }
        blocks
    }
}

/// One read request and the points it serves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub function: Function,
    pub start: u16,
    pub count: u16,
    pub points: Vec<usize>,
}

impl Block {
    pub fn request(&self) -> Vec<u8> {
        let mut pdu = vec![self.function.read_code()];
        pdu.extend_from_slice(&self.start.to_be_bytes());
        pdu.extend_from_slice(&self.count.to_be_bytes());
        pdu
    }

    /// The answer as one value per register or bit.
    pub fn decode(&self, answer: &[u8]) -> Result<Vec<u16>, String> {
        let bytes = if self.function.bits() {
            self.count.div_ceil(8)
        } else {
            self.count * 2
        } as usize;
        if answer.len() != 2 + bytes
            || answer[0] != self.function.read_code()
            || answer[1] as usize != bytes
        {
            return Err(format!(
                "wrong answer length to function {} at {}",
                self.function.read_code(),
                self.start
            ));
        }
        let data = &answer[2..];
        Ok(if self.function.bits() {
            (0..self.count as usize)
                .map(|i| u16::from(data[i / 8] >> (i % 8) & 1))
                .collect()
        } else {
            data.chunks(2)
                .map(|w| u16::from_be_bytes([w[0], w[1]]))
                .collect()
        })
    }
}

/// The raw value of a point from its registers (or bit), before scale and offset.
pub fn raw_value(point: &Point, words: &[u16], word_order: WordOrder) -> f64 {
    let order = point.modbus.word_order.unwrap_or(word_order);
    let pair = || {
        let (high, low) = match order {
            WordOrder::Big => (words[0], words[1]),
            WordOrder::Little => (words[1], words[0]),
        };
        (u32::from(high) << 16) | u32::from(low)
    };
    if let Some(bit) = point.modbus.bit {
        return f64::from(words[0] >> bit & 1);
    }
    match point.format() {
        Format::Bool | Format::Uint16 => f64::from(words[0]),
        Format::Int16 => f64::from(words[0] as i16),
        Format::Int32 => f64::from(pair() as i32),
        Format::Uint32 => f64::from(pair()),
        Format::Float32 => f64::from(f32::from_bits(pair())),
    }
}

/// Puts the program's value (raw × scale + offset) into the image as the point's type.
pub fn store(point: &Point, raw: f64, image: &mut [u8]) {
    put(
        &point.kind,
        point.byte,
        point.bit,
        raw * point.scale() + point.offset(),
        image,
    );
}

/// Puts a value into the image as an IEC type at `byte` (and `bit` of a BOOL); also for the
/// BACnet points (runtime v0.55.0).
pub fn put(kind: &str, byte: u32, bit: u8, value: f64, image: &mut [u8]) {
    let at = byte as usize;
    let put = |image: &mut [u8], bytes: &[u8]| image[at..at + bytes.len()].copy_from_slice(bytes);
    let int = |min: f64, max: f64| {
        if value.is_nan() {
            0.0
        } else {
            value.round().clamp(min, max)
        }
    };
    match kind {
        "BOOL" => {
            let mask = 1u8 << bit;
            if value != 0.0 && !value.is_nan() {
                image[at] |= mask;
            } else {
                image[at] &= !mask;
            }
        }
        "SINT" => put(image, &(int(-128.0, 127.0) as i8).to_le_bytes()),
        "USINT" | "BYTE" => put(image, &(int(0.0, 255.0) as u8).to_le_bytes()),
        "INT" => put(image, &(int(-32768.0, 32767.0) as i16).to_le_bytes()),
        "UINT" | "WORD" => put(image, &(int(0.0, 65535.0) as u16).to_le_bytes()),
        "DINT" => put(
            image,
            &(int(-2147483648.0, 2147483647.0) as i32).to_le_bytes(),
        ),
        "UDINT" | "DWORD" => put(image, &(int(0.0, 4294967295.0) as u32).to_le_bytes()),
        "LINT" => put(image, &(int(-9.2e18, 9.2e18) as i64).to_le_bytes()),
        "ULINT" | "LWORD" => put(image, &(int(0.0, 1.8e19) as u64).to_le_bytes()),
        "REAL" => put(image, &(value as f32).to_le_bytes()),
        "LREAL" => put(image, &value.to_le_bytes()),
        _ => {}
    }
}

/// The program's value of an output point from the image.
pub fn load(point: &Point, image: &[u8]) -> f64 {
    get(&point.kind, point.byte, point.bit, image)
}

/// A value of an IEC type from the image at `byte` (and `bit` of a BOOL).
pub fn get(kind: &str, byte: u32, bit: u8, image: &[u8]) -> f64 {
    let at = byte as usize;
    let bytes = |n: usize| -> [u8; 8] {
        let mut out = [0u8; 8];
        if let Some(part) = image.get(at..at + n) {
            out[..n].copy_from_slice(part);
        }
        out
    };
    match kind {
        "BOOL" => f64::from(image.get(at).copied().unwrap_or(0) >> bit & 1),
        "SINT" => f64::from(bytes(1)[0] as i8),
        "USINT" | "BYTE" => f64::from(bytes(1)[0]),
        "INT" => f64::from(i16::from_le_bytes(bytes(2)[..2].try_into().unwrap())),
        "UINT" | "WORD" => f64::from(u16::from_le_bytes(bytes(2)[..2].try_into().unwrap())),
        "DINT" => f64::from(i32::from_le_bytes(bytes(4)[..4].try_into().unwrap())),
        "UDINT" | "DWORD" => f64::from(u32::from_le_bytes(bytes(4)[..4].try_into().unwrap())),
        "LINT" => i64::from_le_bytes(bytes(8)) as f64,
        "ULINT" | "LWORD" => u64::from_le_bytes(bytes(8)) as f64,
        "REAL" => f64::from(f32::from_le_bytes(bytes(4)[..4].try_into().unwrap())),
        "LREAL" => f64::from_le_bytes(bytes(8)),
        _ => 0.0,
    }
}

/// The registers (or the coil) an output point's value becomes.
pub fn encode(point: &Point, value: f64, word_order: WordOrder) -> Vec<u16> {
    if point.modbus.function == Function::Coil {
        return vec![u16::from(value != 0.0)];
    }
    let raw = (value - point.offset()) / point.scale();
    let int = |min: f64, max: f64| {
        if raw.is_nan() {
            0.0
        } else {
            raw.round().clamp(min, max)
        }
    };
    let split = |bits: u32| {
        let (high, low) = ((bits >> 16) as u16, bits as u16);
        match point.modbus.word_order.unwrap_or(word_order) {
            WordOrder::Big => vec![high, low],
            WordOrder::Little => vec![low, high],
        }
    };
    match point.format() {
        Format::Bool | Format::Uint16 => vec![int(0.0, 65535.0) as u16],
        Format::Int16 => vec![int(-32768.0, 32767.0) as i16 as u16],
        Format::Int32 => split(int(-2147483648.0, 2147483647.0) as i32 as u32),
        Format::Uint32 => split(int(0.0, 4294967295.0) as u32),
        Format::Float32 => split((raw as f32).to_bits()),
    }
}

/// The write request for an output point.
pub fn write_request(point: &Point, words: &[u16], write_multiple: bool) -> Vec<u8> {
    let address = point.modbus.address.to_be_bytes();
    if point.modbus.function == Function::Coil {
        let on: u16 = if words[0] != 0 { 0xFF00 } else { 0 };
        let mut pdu = vec![5, address[0], address[1]];
        pdu.extend_from_slice(&on.to_be_bytes());
        return pdu;
    }
    if words.len() == 1 && !write_multiple {
        let mut pdu = vec![6, address[0], address[1]];
        pdu.extend_from_slice(&words[0].to_be_bytes());
        return pdu;
    }
    let mut pdu = vec![16, address[0], address[1]];
    pdu.extend_from_slice(&(words.len() as u16).to_be_bytes());
    pdu.push((words.len() * 2) as u8);
    for word in words {
        pdu.extend_from_slice(&word.to_be_bytes());
    }
    pdu
}

/// Sends a request PDU and returns the answer PDU (function code first); a Modbus exception or
/// a lost connection is an error.
pub trait Transport: Send {
    fn request(&mut self, pdu: &[u8]) -> Result<Vec<u8>, Failure>;
}

/// Why a request failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The device answered with a Modbus exception: the connection is fine.
    Exception(u8),
    /// No connection or no answer: connect again.
    Link(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Exception(code) => write!(f, "Modbus exception {code}"),
            Self::Link(text) => f.write_str(text),
        }
    }
}

/// Modbus TCP to one device, connecting again after a failure.
/// The settings of a serial line that field devices are on (`line` of a device's bus,
/// runtime v0.53.0).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line {
    #[serde(default = "default_baud")]
    pub baud: u32,
    #[serde(default)]
    pub parity: crate::modbus_rtu::Parity,
    #[serde(default = "one_stop_bit")]
    pub stop_bits: u8,
}

fn default_baud() -> u32 {
    19200
}
fn one_stop_bit() -> u8 {
    1
}

impl Default for Line {
    fn default() -> Self {
        Self {
            baud: default_baud(),
            parity: Default::default(),
            stop_bits: 1,
        }
    }
}

impl Line {
    pub fn parse(value: Option<&serde_json::Value>) -> Result<Self, String> {
        let line: Self = match value {
            Some(v) if !v.is_null() => {
                serde_json::from_value(v.clone()).map_err(|e| format!("line: {e}"))?
            }
            _ => Self::default(),
        };
        if !(1200..=115_200).contains(&line.baud) || !(1..=2).contains(&line.stop_bits) {
            return Err("line: baud must be 1200–115200 and stop_bits 1 or 2".into());
        }
        Ok(line)
    }
}

type Opener = Box<dyn FnMut() -> std::io::Result<Box<dyn crate::modbus_rtu::Port>> + Send>;

/// One serial port and the field devices on it: one request at a time, the port opened when
/// first used and again after it failed.
pub struct SharedLine {
    pub port_name: String,
    pub line: Line,
    port: Option<Box<dyn crate::modbus_rtu::Port>>,
    open: Opener,
}

impl SharedLine {
    /// A line on any port (tests).
    pub fn with_opener(port_name: &str, line: Line, open: Opener) -> Arc<Mutex<Self>> {
        Arc::new(Mutex::new(Self {
            port_name: port_name.to_owned(),
            line,
            port: None,
            open,
        }))
    }
}

/// The serial lines open in this runtime, by port.
static LINES: Mutex<Vec<(String, std::sync::Weak<Mutex<SharedLine>>)>> = Mutex::new(Vec::new());

/// The line on `port_name`, shared with the devices already on it; other settings than theirs
/// are an error.
pub fn shared_line(port_name: &str, line: Line) -> Result<Arc<Mutex<SharedLine>>, String> {
    let mut lines = LINES.lock().unwrap_or_else(|e| e.into_inner());
    lines.retain(|(_, weak)| weak.strong_count() > 0);
    if let Some(shared) = lines
        .iter()
        .find(|(name, _)| name == port_name)
        .and_then(|(_, weak)| weak.upgrade())
    {
        let have = shared.lock().unwrap_or_else(|e| e.into_inner()).line;
        if have != line {
            return Err(format!(
                "{port_name}: the devices on one serial line need the same settings ({} baud, {:?}, {} stop bits)",
                have.baud, have.parity, have.stop_bits
            ));
        }
        return Ok(shared);
    }
    let name = port_name.to_owned();
    let shared = SharedLine::with_opener(
        port_name,
        line,
        Box::new(move || {
            crate::serial::SerialPort::open(&name, line.baud, line.parity, line.stop_bits)
                .map(|p| Box::new(p) as Box<dyn crate::modbus_rtu::Port>)
        }),
    );
    lines.push((port_name.to_owned(), Arc::downgrade(&shared)));
    Ok(shared)
}

/// A field device on a serial line (Modbus RTU).
pub struct Rtu {
    line: Arc<Mutex<SharedLine>>,
    unit: u8,
    timeout: Duration,
}

impl Rtu {
    pub fn new(line: Arc<Mutex<SharedLine>>, unit: u8, timeout: Duration) -> Self {
        Self {
            line,
            unit,
            timeout,
        }
    }
}

impl Transport for Rtu {
    fn request(&mut self, pdu: &[u8]) -> Result<Vec<u8>, Failure> {
        use crate::modbus_rtu::RtuFailure;
        let mut line = self.line.lock().unwrap_or_else(|e| e.into_inner());
        if line.port.is_none() {
            let port =
                (line.open)().map_err(|e| Failure::Link(format!("{}: {e}", line.port_name)))?;
            line.port = Some(port);
        }
        let port = line.port.as_mut().expect("opened above");
        match crate::modbus_rtu::pdu_request(port.as_mut(), self.unit, pdu, self.timeout) {
            Ok(answer) => Ok(answer),
            Err(RtuFailure::Exception(code)) => Err(Failure::Exception(code)),
            Err(RtuFailure::Silent(text)) => Err(Failure::Link(text)),
            Err(RtuFailure::Port(text)) => {
                line.port = None;
                Err(Failure::Link(format!("{}: {text}", line.port_name)))
            }
        }
    }
}

pub struct Tcp {
    address: String,
    unit: u8,
    timeout: Duration,
    client: Option<Client>,
}

impl Tcp {
    pub fn new(address: &str, unit: u8, timeout: Duration) -> Self {
        Self {
            address: address.to_owned(),
            unit,
            timeout,
            client: None,
        }
    }
}

impl Transport for Tcp {
    fn request(&mut self, pdu: &[u8]) -> Result<Vec<u8>, Failure> {
        if self.client.is_none() {
            let address = resolve(&self.address).map_err(Failure::Link)?;
            let client = Client::connect(address, self.unit, self.timeout)
                .map_err(|e| Failure::Link(e.to_string()))?;
            self.client = Some(client);
        }
        let client = self.client.as_mut().expect("connected above");
        match client.request(pdu) {
            Ok(answer) => Ok(answer),
            Err(error) => {
                if let Some(code) = error
                    .get_ref()
                    .and_then(|e| e.downcast_ref::<crate::modbus_io::Exception>())
                {
                    return Err(Failure::Exception(code.0));
                }
                self.client = None;
                Err(Failure::Link(
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) {
                        format!("no answer within {} ms", self.timeout.as_millis())
                    } else {
                        error.to_string()
                    },
                ))
            }
        }
    }
}

#[derive(Default)]
struct Shared {
    inputs: Vec<u8>,
    /// The outputs of the scan before the last one: what is sent (see the module text).
    outputs: Vec<u8>,
    latest: Vec<u8>,
    /// The program does not run: the outputs are held.
    halted: bool,
    /// Scans since the program started: the outputs count from the second (before it they are
    /// the zeros the image had, runtime v0.55.0).
    fresh: u8,
    state: String,
    message: Option<String>,
}

/// The adapter for the scan loop; the exchange runs on its own thread.
pub struct ModbusPointsIo {
    shared: Arc<Mutex<Shared>>,
    errors: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    name: String,
    address: String,
    inputs: Vec<u8>,
}

impl ModbusPointsIo {
    /// A device over Modbus TCP at `address` (`host:port`).
    pub fn open(
        name: &str,
        address: &str,
        unit: u8,
        bus: &serde_json::Value,
        cycle_ms: u64,
        timeout_ms: u64,
    ) -> Result<Self, String> {
        let setup = Setup::parse(bus).map_err(|e| format!("{name}: {e}"))?;
        resolve(address).map_err(|e| format!("{name}: {e}"))?;
        let timeout = Duration::from_millis(timeout_ms.clamp(20, 5000));
        Ok(Self::with_transport(
            name,
            address,
            setup,
            Box::new(Tcp::new(address, unit, timeout)),
            cycle_ms,
        ))
    }

    /// A field device on a serial line (runtime v0.53.0): `port_name` is the port
    /// (`/dev/ttyO0`, `COM3`), the line settings are `line` of the bus. Devices on one port
    /// share it.
    pub fn open_rtu(
        name: &str,
        port_name: &str,
        unit: u8,
        bus: &serde_json::Value,
        cycle_ms: u64,
        timeout_ms: u64,
    ) -> Result<Self, String> {
        let setup = Setup::parse(bus).map_err(|e| format!("{name}: {e}"))?;
        let line = Line::parse(bus.get("line")).map_err(|e| format!("{name}: {e}"))?;
        if !(1..=247).contains(&unit) {
            return Err(format!("{name}: a serial device's unit is 1–247"));
        }
        let shared = shared_line(port_name, line).map_err(|e| format!("{name}: {e}"))?;
        let timeout = Duration::from_millis(timeout_ms.clamp(20, 5000));
        Ok(Self::with_transport(
            name,
            port_name,
            setup,
            Box::new(Rtu::new(shared, unit, timeout)),
            cycle_ms,
        ))
    }

    /// With any transport (tests).
    pub fn with_transport(
        name: &str,
        address: &str,
        setup: Setup,
        mut transport: Box<dyn Transport>,
        cycle_ms: u64,
    ) -> Self {
        let (inputs, outputs) = setup.sizes();
        let shared = Arc::new(Mutex::new(Shared {
            inputs: vec![0; inputs],
            outputs: vec![0; outputs],
            latest: vec![0; outputs],
            halted: true,
            fresh: 0,
            state: "lost".into(),
            message: Some("not connected yet".into()),
        }));
        let errors = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (shared, errors, stop) = (shared.clone(), errors.clone(), stop.clone());
            let cycle = Duration::from_millis(cycle_ms.max(10));
            let label = name.to_owned();
            std::thread::Builder::new()
                .name("procerion-modbus-points".into())
                .spawn(move || {
                    exchange(
                        &label,
                        &setup,
                        transport.as_mut(),
                        &shared,
                        &errors,
                        &stop,
                        cycle,
                    )
                })
                .ok()
        };
        Self {
            shared,
            errors,
            stop,
            thread,
            name: name.to_owned(),
            address: address.to_owned(),
            inputs: vec![0; inputs],
        }
    }
}

/// The exchange loop: the input blocks, then the outputs that differ from the device.
fn exchange(
    name: &str,
    setup: &Setup,
    transport: &mut dyn Transport,
    shared: &Mutex<Shared>,
    errors: &AtomicU64,
    stop: &AtomicBool,
    cycle: Duration,
) {
    let blocks = setup.blocks();
    let order = setup.communication.word_order;
    let outputs: Vec<&Point> = setup
        .points
        .iter()
        .filter(|p| p.direction == Direction::Output)
        .collect();
    // What the device holds for each output point; None until read back after a connection.
    let mut held: Vec<Option<Vec<u16>>> = vec![None; outputs.len()];
    let mut connected = false;
    let mut reported = Instant::now() - Duration::from_secs(60);
    let set_state = |state: &str, message: Option<String>| {
        let mut shared = shared.lock().unwrap_or_else(|e| e.into_inner());
        shared.state = state.into();
        shared.message = message;
    };
    while !stop.load(Ordering::SeqCst) {
        let began = Instant::now();
        let mut lost: Option<String> = None;
        let mut refused: Option<String> = None;
        let mut fail = |what: &str,
                        failure: &Failure,
                        lost: &mut Option<String>,
                        refused: &mut Option<String>| {
            errors.fetch_add(1, Ordering::Relaxed);
            let text = format!("{what}: {failure}");
            match failure {
                Failure::Link(_) => *lost = Some(text.clone()),
                Failure::Exception(_) => *refused = Some(text.clone()),
            }
            if reported.elapsed() > Duration::from_secs(60) {
                eprintln!("modbus {name}: {text}");
                reported = Instant::now();
            }
        };
        for block in &blocks {
            let what = format!("function {} at {}", block.function.read_code(), block.start);
            match transport.request(&block.request()) {
                Ok(answer) => match block.decode(&answer) {
                    Ok(words) => {
                        let mut shared = shared.lock().unwrap_or_else(|e| e.into_inner());
                        for &index in &block.points {
                            let point = &setup.points[index];
                            let at = (point.modbus.address - block.start) as usize;
                            let raw =
                                raw_value(point, &words[at..at + point.words() as usize], order);
                            store(point, raw, &mut shared.inputs);
                        }
                    }
                    Err(text) => fail(&what, &Failure::Link(text), &mut lost, &mut refused),
                },
                Err(failure) => fail(&what, &failure, &mut lost, &mut refused),
            }
            if lost.is_some() {
                break;
            }
        }
        if lost.is_none() && !connected {
            // Read back what the device holds for the outputs, so only differences are written.
            for (n, point) in outputs.iter().enumerate() {
                let block = Block {
                    function: point.modbus.function,
                    start: point.modbus.address,
                    count: point.words(),
                    points: Vec::new(),
                };
                match transport
                    .request(&block.request())
                    .and_then(|a| block.decode(&a).map_err(Failure::Link))
                {
                    Ok(words) => held[n] = Some(words),
                    Err(failure) => {
                        fail(
                            &format!("reading back {}", point.name),
                            &failure,
                            &mut lost,
                            &mut refused,
                        );
                        if lost.is_some() {
                            break;
                        }
                    }
                }
            }
            connected = lost.is_none();
        }
        if lost.is_none() {
            let (image, halted) = {
                let shared = shared.lock().unwrap_or_else(|e| e.into_inner());
                (shared.outputs.clone(), shared.halted || shared.fresh < 2)
            };
            if !halted {
                for (n, point) in outputs.iter().enumerate() {
                    let words = encode(point, load(point, &image), order);
                    if held[n].as_ref() == Some(&words) {
                        continue;
                    }
                    let request = write_request(point, &words, setup.communication.write_multiple);
                    match transport.request(&request) {
                        Ok(_) => held[n] = Some(words),
                        Err(failure) => {
                            fail(
                                &format!("writing {}", point.name),
                                &failure,
                                &mut lost,
                                &mut refused,
                            );
                            if lost.is_some() {
                                break;
                            }
                        }
                    }
                }
            }
        }
        match (&lost, &refused) {
            (Some(text), _) => {
                connected = false;
                held.iter_mut().for_each(|h| *h = None);
                set_state("lost", Some(text.clone()));
            }
            (None, Some(text)) => set_state("error", Some(text.clone())),
            (None, None) => set_state("online", None),
        }
        // After a lost connection, try again at most every second.
        let pause = if lost.is_some() {
            cycle.max(Duration::from_secs(1))
        } else {
            cycle
        };
        let end = began + pause;
        while !stop.load(Ordering::SeqCst) {
            let now = Instant::now();
            if now >= end {
                break;
            }
            std::thread::sleep((end - now).min(Duration::from_millis(50)));
        }
    }
}

impl Drop for ModbusPointsIo {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl IoAdapter for ModbusPointsIo {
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
        // A field device keeps its last values; only the writing stops.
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
            kind: "modbus".into(),
            modules: Vec::new(),
            address: Some(self.address.clone()),
            sizes: None,
            name: Some(self.name.clone()),
            state: Some(shared.state.clone()),
            message: shared.message.clone(),
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    fn point(value: serde_json::Value) -> Point {
        serde_json::from_value(value).unwrap()
    }

    fn setup(points: serde_json::Value) -> Setup {
        Setup::parse(&json!({ "points": points })).unwrap()
    }

    /// A device in memory: coils, discrete inputs, input and holding registers.
    #[derive(Default)]
    pub struct Device {
        pub coils: std::collections::BTreeMap<u16, bool>,
        pub discrete: std::collections::BTreeMap<u16, bool>,
        pub input: std::collections::BTreeMap<u16, u16>,
        pub holding: std::collections::BTreeMap<u16, u16>,
        /// Requests seen (PDUs).
        pub log: Vec<Vec<u8>>,
        /// Answers nothing (a lost device).
        pub down: bool,
    }

    impl Device {
        /// Answers a request PDU; unknown addresses give exception 2.
        pub fn answer(&mut self, pdu: &[u8]) -> Result<Vec<u8>, Failure> {
            if self.down {
                return Err(Failure::Link("no answer".into()));
            }
            self.log.push(pdu.to_vec());
            let address = u16::from_be_bytes([pdu[1], pdu[2]]);
            let word = u16::from_be_bytes([pdu[3], pdu[4]]);
            match pdu[0] {
                1 | 2 => {
                    let map = if pdu[0] == 1 {
                        &self.coils
                    } else {
                        &self.discrete
                    };
                    let mut bytes = vec![0u8; word.div_ceil(8) as usize];
                    for i in 0..word {
                        let bit = *map.get(&(address + i)).ok_or(Failure::Exception(2))?;
                        bytes[i as usize / 8] |= u8::from(bit) << (i % 8);
                    }
                    let mut answer = vec![pdu[0], bytes.len() as u8];
                    answer.extend(bytes);
                    Ok(answer)
                }
                3 | 4 => {
                    let map = if pdu[0] == 3 {
                        &self.holding
                    } else {
                        &self.input
                    };
                    let mut answer = vec![pdu[0], (word * 2) as u8];
                    for i in 0..word {
                        answer.extend(
                            map.get(&(address + i))
                                .ok_or(Failure::Exception(2))?
                                .to_be_bytes(),
                        );
                    }
                    Ok(answer)
                }
                5 => {
                    *self.coils.get_mut(&address).ok_or(Failure::Exception(2))? = word == 0xFF00;
                    Ok(pdu.to_vec())
                }
                6 => {
                    *self
                        .holding
                        .get_mut(&address)
                        .ok_or(Failure::Exception(2))? = word;
                    Ok(pdu.to_vec())
                }
                16 => {
                    for i in 0..word {
                        let at = 6 + i as usize * 2;
                        *self
                            .holding
                            .get_mut(&(address + i))
                            .ok_or(Failure::Exception(2))? =
                            u16::from_be_bytes([pdu[at], pdu[at + 1]]);
                    }
                    Ok(pdu[..5].to_vec())
                }
                _ => Err(Failure::Exception(1)),
            }
        }
    }

    pub struct Shared(pub Arc<Mutex<Device>>);
    impl Transport for Shared {
        fn request(&mut self, pdu: &[u8]) -> Result<Vec<u8>, Failure> {
            self.0.lock().unwrap().answer(pdu)
        }
    }

    fn wait(mut what: impl FnMut() -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            if what() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn points_are_checked() {
        let bad = |p: serde_json::Value| Setup::parse(&json!({ "points": [p] })).unwrap_err();
        let base = json!({"name": "T", "direction": "input", "type": "REAL", "byte": 0, "modbus": {"function": "input", "address": 1}});
        assert!(Setup::parse(&json!({ "points": [base.clone()] })).is_ok());
        let with = |key: &str, value: serde_json::Value| {
            let mut p = base.clone();
            p[key] = value;
            p
        };
        assert!(bad(with("type", json!("STRING"))).contains("type"));
        assert!(bad(with("byte", json!(2))).contains("multiple of 4"));
        assert!(bad(with("scale", json!(0.0))).contains("scale"));
        assert!(bad(json!({"name": "C", "direction": "input", "type": "INT", "byte": 0, "modbus": {"function": "coil", "address": 1}})).contains("BOOL"));
        assert!(bad(json!({"name": "C", "direction": "output", "type": "INT", "byte": 0, "modbus": {"function": "input", "address": 1}})).contains("cannot be written"));
        assert!(bad(json!({"name": "B", "direction": "output", "type": "BOOL", "byte": 0, "modbus": {"function": "holding", "address": 1, "bit": 3}})).contains("one bit"));
        assert!(bad(json!({"name": "B", "direction": "input", "type": "BOOL", "byte": 0, "modbus": {"function": "holding", "address": 1, "bit": 16}})).contains("register bit"));
        assert!(bad(json!({"name": "F", "direction": "input", "type": "REAL", "byte": 0, "modbus": {"function": "holding", "address": 65535, "format": "float32"}})).contains("outside"));
        assert!(Setup::parse(&json!({ "points": [base.clone(), base] }))
            .unwrap_err()
            .contains("own name"));
        assert!(Setup::parse(&json!({ "points": [] })).is_err());
        assert!(
            Setup::parse(&json!({ "communication": {"max_registers": 200}, "points": [] }))
                .unwrap_err()
                .contains("max_registers")
        );
    }

    #[test]
    fn neighbouring_registers_are_read_together() {
        let p = |name: &str, function: &str, address: u16, format: &str, byte: u32| json!({"name": name, "direction": "input", "type": "DINT", "byte": byte, "modbus": {"function": function, "address": address, "format": format}});
        let s = setup(json!([
            p("A", "input", 10, "int16", 0),
            p("B", "input", 11, "int32", 4),
            p("C", "input", 14, "int16", 8),
            p("D", "holding", 11, "int16", 12),
            p("E", "input", 1, "int16", 16),
        ]));
        let blocks = s.blocks();
        let spans: Vec<_> = blocks
            .iter()
            .map(|b| (b.function, b.start, b.count))
            .collect();
        assert_eq!(
            spans,
            [
                (Function::Input, 1, 1),
                (Function::Input, 10, 3),
                (Function::Input, 14, 1),
                (Function::Holding, 11, 1)
            ]
        );
        // With a gap allowed, 10..=14 is one request.
        let mut gap = s.clone();
        gap.communication.max_gap = 1;
        assert!(gap.blocks().iter().any(|b| (b.start, b.count) == (10, 5)));
        // And requests stay within max_registers.
        let mut small = gap.clone();
        small.communication.max_registers = 3;
        assert!(small.blocks().iter().all(|b| b.count <= 3));
        assert_eq!(s.sizes(), (20, 0));
    }

    #[test]
    fn values_are_converted_as_the_formats_say() {
        let p = |format: &str, kind: &str, order: &str| {
            point(
                json!({"name": "X", "direction": "input", "type": kind, "byte": 0, "scale": 0.1, "offset": 1.0,
                "modbus": {"function": "holding", "address": 0, "format": format, "word_order": order}}),
            )
        };
        let mut image = [0u8; 8];
        let f = p("int16", "REAL", "big");
        store(
            &f,
            raw_value(&f, &[(-215i16) as u16], WordOrder::Big),
            &mut image,
        );
        assert!((f32::from_le_bytes(image[..4].try_into().unwrap()) - -20.5).abs() < 1e-4);
        let f = p("uint32", "REAL", "little");
        assert_eq!(
            raw_value(&f, &[0x0001, 0x0002], WordOrder::Big),
            f64::from(0x0002_0001u32)
        );
        let f = p("float32", "LREAL", "big");
        let bits = 12.5f32.to_bits();
        assert_eq!(
            raw_value(&f, &[(bits >> 16) as u16, bits as u16], WordOrder::Big),
            12.5
        );
        // An integer type is rounded and clamped.
        let f = p("int32", "INT", "big");
        store(&f, 1_000_000.0, &mut image);
        assert_eq!(i16::from_le_bytes([image[0], image[1]]), i16::MAX);
        // A register bit.
        let b = point(
            json!({"name": "B", "direction": "input", "type": "BOOL", "byte": 1, "bit": 5,
            "modbus": {"function": "holding", "address": 0, "bit": 3}}),
        );
        let mut image = [0u8; 2];
        store(&b, raw_value(&b, &[0b1000], WordOrder::Big), &mut image);
        assert_eq!(image[1], 0b10_0000);
        store(&b, raw_value(&b, &[0b0111], WordOrder::Big), &mut image);
        assert_eq!(image[1], 0);
        // Outputs back: 21.5 °C with scale 0.1 is 215; float32 split by word order.
        let out = point(
            json!({"name": "S", "direction": "output", "type": "REAL", "byte": 0, "scale": 0.1,
            "modbus": {"function": "holding", "address": 40}}),
        );
        let mut image = [0u8; 4];
        image.copy_from_slice(&21.5f32.to_le_bytes());
        assert_eq!(encode(&out, load(&out, &image), WordOrder::Big), [215]);
        assert_eq!(write_request(&out, &[215], false), [6, 0, 40, 0, 215]);
        assert_eq!(
            write_request(&out, &[215], true),
            [16, 0, 40, 0, 1, 2, 0, 215]
        );
        let f = point(
            json!({"name": "F", "direction": "output", "type": "REAL", "byte": 0,
            "modbus": {"function": "holding", "address": 2, "format": "float32", "word_order": "little"}}),
        );
        let bits = 3.25f32.to_bits();
        assert_eq!(
            encode(&f, 3.25, WordOrder::Big),
            [bits as u16, (bits >> 16) as u16]
        );
        let coil = point(
            json!({"name": "C", "direction": "output", "type": "BOOL", "byte": 0, "bit": 2,
            "modbus": {"function": "coil", "address": 7}}),
        );
        assert_eq!(load(&coil, &[0b100]), 1.0);
        assert_eq!(
            write_request(&coil, &encode(&coil, 1.0, WordOrder::Big), false),
            [5, 0, 7, 0xFF, 0]
        );
    }

    fn pump() -> (Setup, Arc<Mutex<Device>>) {
        let s = setup(json!([
            {"name": "Supply", "direction": "input", "type": "REAL", "byte": 0, "scale": 0.1,
             "modbus": {"function": "input", "address": 5, "format": "int16"}},
            {"name": "Energy", "direction": "input", "type": "UDINT", "byte": 4,
             "modbus": {"function": "input", "address": 6, "format": "uint32"}},
            {"name": "Alarm", "direction": "input", "type": "BOOL", "byte": 8, "bit": 0,
             "modbus": {"function": "discrete", "address": 2}},
            {"name": "Setpoint", "direction": "output", "type": "REAL", "byte": 0, "scale": 0.1,
             "modbus": {"function": "holding", "address": 40, "format": "int16"}},
            {"name": "Run", "direction": "output", "type": "BOOL", "byte": 4, "bit": 0,
             "modbus": {"function": "coil", "address": 1}},
        ]));
        let mut device = Device::default();
        device.input.insert(5, 452);
        device.input.insert(6, 0x0001);
        device.input.insert(7, 0x0002);
        device.discrete.insert(2, true);
        device.holding.insert(40, 210);
        device.coils.insert(1, false);
        (s, Arc::new(Mutex::new(device)))
    }

    fn writes(device: &Arc<Mutex<Device>>) -> Vec<Vec<u8>> {
        device
            .lock()
            .unwrap()
            .log
            .iter()
            .filter(|p| matches!(p[0], 5 | 6 | 16))
            .cloned()
            .collect()
    }

    #[test]
    fn a_device_is_read_into_the_image_and_written_only_when_its_value_differs() {
        let (s, device) = pump();
        let mut io = ModbusPointsIo::with_transport(
            "HP1",
            "127.0.0.1:502",
            s,
            Box::new(Shared(device.clone())),
            10,
        );
        let mut inputs = [0u8; 16];
        assert!(wait(|| {
            io.read_inputs(&mut inputs);
            inputs[8] == 1
        }));
        assert!((f32::from_le_bytes(inputs[..4].try_into().unwrap()) - 45.2).abs() < 1e-4);
        assert_eq!(
            u32::from_le_bytes(inputs[4..8].try_into().unwrap()),
            0x0001_0002
        );
        assert_eq!(io.modules().unwrap().state.as_deref(), Some("online"));

        // Not started: nothing is written, though the image differs from the device.
        let mut outputs = [0u8; 8];
        outputs[..4].copy_from_slice(&22.0f32.to_le_bytes());
        io.write_outputs(&outputs);
        io.write_outputs(&outputs);
        std::thread::sleep(Duration::from_millis(60));
        assert!(writes(&device).is_empty());

        // Started: the set point that differs is written once, the coil that already holds 0 not.
        // The first scan after the start only fills the image; its outputs go out from the second.
        io.started(0);
        io.write_outputs(&outputs);
        std::thread::sleep(Duration::from_millis(40));
        assert!(writes(&device).is_empty());
        io.write_outputs(&outputs);
        assert!(wait(|| device.lock().unwrap().holding[&40] == 220));
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(writes(&device), [vec![6, 0, 40, 0, 220]]);

        // The same value again: nothing new. The coil on: FC05.
        outputs[4] = 1;
        io.write_outputs(&outputs);
        io.write_outputs(&outputs);
        assert!(wait(|| device.lock().unwrap().coils[&1]));

        // The loop stops: it writes zeros, then stopped(). The zeros never reach the device.
        io.write_outputs(&[0u8; 8]);
        io.stopped();
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(device.lock().unwrap().holding[&40], 220);
        assert!(device.lock().unwrap().coils[&1]);
    }

    #[test]
    fn a_lost_device_keeps_its_last_values_and_comes_back() {
        let (s, device) = pump();
        let mut io = ModbusPointsIo::with_transport(
            "HP1",
            "127.0.0.1:502",
            s,
            Box::new(Shared(device.clone())),
            10,
        );
        let mut inputs = [0u8; 16];
        assert!(wait(|| {
            io.read_inputs(&mut inputs);
            inputs[8] == 1
        }));
        device.lock().unwrap().down = true;
        assert!(wait(
            || io.modules().unwrap().state.as_deref() == Some("lost")
        ));
        io.read_inputs(&mut inputs);
        assert!((f32::from_le_bytes(inputs[..4].try_into().unwrap()) - 45.2).abs() < 1e-4);
        assert!(io.errors() > 0);
        // While it was away its set point changed; after it comes back the program's value is
        // written again because the read back differs.
        io.started(0);
        let mut outputs = [0u8; 8];
        outputs[..4].copy_from_slice(&21.0f32.to_le_bytes());
        io.write_outputs(&outputs);
        io.write_outputs(&outputs);
        {
            let mut d = device.lock().unwrap();
            d.holding.insert(40, 999);
            d.input.insert(5, 100);
            d.down = false;
        }
        assert!(wait(|| device.lock().unwrap().holding[&40] == 210));
        assert!(wait(|| {
            io.read_inputs(&mut inputs);
            (f32::from_le_bytes(inputs[..4].try_into().unwrap()) - 10.0).abs() < 1e-4
        }));
        assert_eq!(io.modules().unwrap().state.as_deref(), Some("online"));
    }

    #[test]
    fn an_exception_is_an_error_but_the_other_points_go_on() {
        let (s, device) = pump();
        device.lock().unwrap().discrete.clear();
        let mut io = ModbusPointsIo::with_transport(
            "HP1",
            "127.0.0.1:502",
            s,
            Box::new(Shared(device.clone())),
            10,
        );
        let mut inputs = [0u8; 16];
        assert!(wait(|| {
            io.read_inputs(&mut inputs);
            inputs[0] != 0
        }));
        assert!(wait(
            || io.modules().unwrap().state.as_deref() == Some("error")
        ));
        let message = io.modules().unwrap().message.unwrap();
        assert!(message.contains("exception 2"), "{message}");
    }

    #[test]
    fn modbus_tcp_reaches_a_device() {
        let (s, device) = pump();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let served = device.clone();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut stream, _) = listener.accept().unwrap();
            loop {
                let mut head = [0u8; 7];
                if stream.read_exact(&mut head).is_err() {
                    return;
                }
                let length = u16::from_be_bytes([head[4], head[5]]) as usize;
                let mut pdu = vec![0u8; length - 1];
                stream.read_exact(&mut pdu).unwrap();
                let answer = served
                    .lock()
                    .unwrap()
                    .answer(&pdu)
                    .unwrap_or_else(|f| match f {
                        Failure::Exception(code) => vec![pdu[0] | 0x80, code],
                        Failure::Link(_) => vec![pdu[0] | 0x80, 4],
                    });
                let mut frame = head[..4].to_vec();
                frame.extend(((answer.len() + 1) as u16).to_be_bytes());
                frame.push(head[6]);
                frame.extend(answer);
                stream.write_all(&frame).unwrap();
            }
        });
        let bus = json!({ "points": serde_json::to_value(
            s.points.iter().map(|p| json!({
                "name": p.name, "direction": if p.direction == Direction::Input { "input" } else { "output" },
                "type": p.kind, "byte": p.byte, "bit": p.bit, "scale": p.scale,
                "modbus": {"function": match p.modbus.function { Function::Coil => "coil", Function::Discrete => "discrete", Function::Input => "input", Function::Holding => "holding" },
                           "address": p.modbus.address, "format": p.modbus.format.map(|f| format!("{f:?}").to_lowercase())}
            })).collect::<Vec<_>>()).unwrap() });
        let mut io = ModbusPointsIo::open("HP1", &address, 1, &bus, 10, 500).unwrap();
        let mut inputs = [0u8; 16];
        assert!(wait(|| {
            io.read_inputs(&mut inputs);
            inputs[8] == 1
        }));
        assert!((f32::from_le_bytes(inputs[..4].try_into().unwrap()) - 45.2).abs() < 1e-4);
    }

    /// Devices behind one serial port: frames in, frames out, with their CRC.
    struct SerialBus {
        devices: std::collections::BTreeMap<u8, Arc<Mutex<Device>>>,
        pending: Vec<u8>,
        frames: Arc<AtomicU64>,
    }

    impl crate::modbus_rtu::Port for SerialBus {
        fn send(&mut self, bytes: &[u8]) -> std::io::Result<()> {
            use crate::modbus_rtu::crc16;
            self.frames.fetch_add(1, Ordering::Relaxed);
            let (body, crc) = bytes.split_at(bytes.len() - 2);
            assert_eq!(
                crc16(body).to_le_bytes(),
                [crc[0], crc[1]],
                "the request carries its CRC"
            );
            let unit = body[0];
            let Some(device) = self.devices.get(&unit) else {
                return Ok(());
            };
            let answer = match device.lock().unwrap().answer(&body[1..]) {
                Ok(pdu) => pdu,
                Err(Failure::Exception(code)) => vec![body[1] | 0x80, code],
                Err(Failure::Link(_)) => return Ok(()),
            };
            let mut framed = vec![unit];
            framed.extend(answer);
            let crc = crc16(&framed);
            framed.extend(crc.to_le_bytes());
            self.pending = framed;
            Ok(())
        }
        fn receive(&mut self, buffer: &mut [u8], timeout: Duration) -> std::io::Result<usize> {
            if self.pending.is_empty() {
                std::thread::sleep(timeout);
                return Ok(0);
            }
            let n = self.pending.len().min(buffer.len());
            buffer[..n].copy_from_slice(&self.pending[..n]);
            self.pending.drain(..n);
            Ok(n)
        }
    }

    #[test]
    fn field_devices_share_a_serial_line_and_a_silent_one_leaves_the_other_alone() {
        let (s, first) = pump();
        let (_, second) = pump();
        second.lock().unwrap().input.insert(5, 300);
        let frames = Arc::new(AtomicU64::new(0));
        let devices = std::collections::BTreeMap::from([(2, first.clone()), (3, second.clone())]);
        let opened = Arc::new(AtomicU64::new(0));
        let line = {
            let (frames, opened) = (frames.clone(), opened.clone());
            SharedLine::with_opener(
                "COM9",
                Line::default(),
                Box::new(move || {
                    opened.fetch_add(1, Ordering::Relaxed);
                    Ok(Box::new(SerialBus {
                        devices: devices.clone(),
                        pending: Vec::new(),
                        frames: frames.clone(),
                    }) as Box<dyn crate::modbus_rtu::Port>)
                }),
            )
        };
        let timeout = Duration::from_millis(30);
        let mut a = ModbusPointsIo::with_transport(
            "HP2",
            "COM9",
            s.clone(),
            Box::new(Rtu::new(line.clone(), 2, timeout)),
            10,
        );
        let mut b = ModbusPointsIo::with_transport(
            "HP3",
            "COM9",
            s,
            Box::new(Rtu::new(line.clone(), 3, timeout)),
            10,
        );
        let supply = |io: &mut ModbusPointsIo| {
            let mut inputs = [0u8; 16];
            io.read_inputs(&mut inputs);
            f32::from_le_bytes(inputs[..4].try_into().unwrap())
        };
        assert!(wait(
            || (supply(&mut a) - 45.2).abs() < 1e-4 && (supply(&mut b) - 30.0).abs() < 1e-4
        ));
        // A set point goes to its own device only.
        b.started(0);
        let mut outputs = [0u8; 8];
        outputs[..4].copy_from_slice(&19.5f32.to_le_bytes());
        b.write_outputs(&outputs);
        b.write_outputs(&outputs);
        assert!(wait(|| second.lock().unwrap().holding[&40] == 195));
        assert_eq!(first.lock().unwrap().holding[&40], 210);
        // The first device goes silent: it is lost, the second goes on, the port stays open.
        first.lock().unwrap().down = true;
        assert!(wait(
            || a.modules().unwrap().state.as_deref() == Some("lost")
        ));
        second.lock().unwrap().input.insert(5, 310);
        assert!(wait(|| (supply(&mut b) - 31.0).abs() < 1e-4));
        assert_eq!(b.modules().unwrap().state.as_deref(), Some("online"));
        assert_eq!(opened.load(Ordering::Relaxed), 1);
        assert!(frames.load(Ordering::Relaxed) > 4);
    }

    #[test]
    fn devices_on_one_port_need_the_same_line_settings() {
        let first = shared_line("procerion-test-port", Line::default()).unwrap();
        let again = shared_line("procerion-test-port", Line::default()).unwrap();
        assert!(Arc::ptr_eq(&first, &again));
        let other = Line {
            baud: 9600,
            ..Line::default()
        };
        assert!(shared_line("procerion-test-port", other)
            .err()
            .unwrap()
            .contains("same settings"));
        drop((first, again));
        // When no device uses the port any more, it can be set up again.
        assert!(shared_line("procerion-test-port", other).is_ok());
        assert!(Line::parse(Some(&json!({"baud": 300}))).is_err());
        assert_eq!(
            Line::parse(Some(&json!({"parity": "none", "stop_bits": 2})))
                .unwrap()
                .stop_bits,
            2
        );
    }
}
