//! Modbus RTU master on a serial port (runtime v0.23.0): slaves on RS-485 (or RS-232) as a
//! remote I/O source of kind `modbus_rtu`, beside the runtime's own I/O.
//!
//! ```json
//! "remote_io": [{
//!   "kind": "modbus_rtu", "address": "/dev/ttyO0", "input_offset": 3000, "output_offset": 3000,
//!   "cycle_ms": 100, "timeout_ms": 200,
//!   "bus": { "baud": 19200, "parity": "even", "stop_bits": 1,
//!            "slaves": [{ "unit": 1,
//!                         "read":  [{ "function": 3, "start": 0, "count": 4 }],
//!                         "write": [{ "function": 16, "start": 10, "count": 2 }] }] }
//! }]
//! ```
//!
//! The read blocks fill the source's input area in order, the write blocks take the output
//! area in order: coils and discrete inputs (functions 1, 2, 5, 15) as packed bits, a byte per
//! eight, registers (3, 4, 6, 16) as words, little-endian as the image has them. With
//! `input_offset` 3000 the first block above is `%IW1500`–`%IW1503`; the write block takes
//! `%QW1500`–`%QW1501`.
//!
//! A thread polls the slaves every `cycle_ms`, one request at a time, and writes a block when
//! its outputs changed or a second has passed. A slave that does not answer is counted in the
//! I/O errors, keeps its last inputs and is asked again next cycle. When the program stops,
//! the write blocks get zeros.
use crate::io::{EmergencyOff, IoAdapter};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_SLAVES: usize = 32;
const MAX_BLOCKS: usize = 16;
/// How often an unchanged write block is sent again.
const REFRESH: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Parity {
    None,
    #[default]
    Even,
    Odd,
}

/// The port settings and slaves (`bus` of the remote I/O source).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RtuBus {
    #[serde(default = "default_baud")]
    pub baud: u32,
    #[serde(default)]
    pub parity: Parity,
    #[serde(default = "one")]
    pub stop_bits: u8,
    pub slaves: Vec<Slave>,
}

fn default_baud() -> u32 {
    19200
}

fn one() -> u8 {
    1
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slave {
    pub unit: u8,
    #[serde(default)]
    pub read: Vec<Block>,
    #[serde(default)]
    pub write: Vec<Block>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Block {
    pub function: u8,
    pub start: u16,
    pub count: u16,
}

impl Block {
    fn bits(&self) -> bool {
        matches!(self.function, 1 | 2 | 5 | 15)
    }

    /// Its bytes in the image.
    pub fn bytes(&self) -> usize {
        if self.bits() {
            self.count.div_ceil(8) as usize
        } else {
            self.count as usize * 2
        }
    }
}

impl RtuBus {
    pub fn parse(value: &serde_json::Value) -> Result<Self, String> {
        let bus: Self = serde_json::from_value(value.clone()).map_err(|e| format!("modbus_rtu: {e}"))?;
        bus.check()?;
        Ok(bus)
    }

    pub fn check(&self) -> Result<(), String> {
        if ![1200, 2400, 4800, 9600, 19200, 38400, 57600, 115200].contains(&self.baud) {
            return Err(format!("modbus_rtu: baud {} (1200–115200)", self.baud));
        }
        if !(1..=2).contains(&self.stop_bits) {
            return Err("modbus_rtu: stop_bits must be 1 or 2".into());
        }
        if self.slaves.is_empty() || self.slaves.len() > MAX_SLAVES {
            return Err(format!("modbus_rtu: 1–{MAX_SLAVES} slaves"));
        }
        for slave in &self.slaves {
            if !(1..=247).contains(&slave.unit) {
                return Err(format!("modbus_rtu: unit {} (1–247)", slave.unit));
            }
            if slave.read.len() + slave.write.len() > MAX_BLOCKS {
                return Err(format!("modbus_rtu: unit {}: at most {MAX_BLOCKS} blocks", slave.unit));
            }
            for block in &slave.read {
                let limit = match block.function {
                    1 | 2 => 2000,
                    3 | 4 => 125,
                    other => return Err(format!("modbus_rtu: unit {}: read function {other} (1–4)", slave.unit)),
                };
                if !(1..=limit).contains(&block.count) {
                    return Err(format!("modbus_rtu: unit {}: read count 1–{limit}", slave.unit));
                }
            }
            for block in &slave.write {
                let limit = match block.function {
                    5 | 6 => 1,
                    15 => 1968,
                    16 => 123,
                    other => return Err(format!("modbus_rtu: unit {}: write function {other} (5, 6, 15, 16)", slave.unit)),
                };
                if !(1..=limit).contains(&block.count) {
                    return Err(format!("modbus_rtu: unit {}: write count 1–{limit} for function {}", slave.unit, block.function));
                }
            }
        }
        Ok(())
    }

    /// Bytes of the input and the output area the slaves take.
    pub fn sizes(&self) -> (usize, usize) {
        let sum = |blocks: &mut dyn Iterator<Item = &Block>| blocks.map(Block::bytes).sum();
        (
            sum(&mut self.slaves.iter().flat_map(|s| &s.read)),
            sum(&mut self.slaves.iter().flat_map(|s| &s.write)),
        )
    }
}

/// CRC-16/MODBUS.
pub fn crc16(bytes: &[u8]) -> u16 {
    let mut crc = 0xffffu16;
    for &byte in bytes {
        crc ^= byte as u16;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xa001 } else { crc >> 1 };
        }
    }
    crc
}

fn frame(unit: u8, pdu: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pdu.len() + 3);
    out.push(unit);
    out.extend_from_slice(pdu);
    let crc = crc16(&out);
    out.extend_from_slice(&crc.to_le_bytes());
    out
}

/// The request for a read block.
pub fn read_request(unit: u8, block: &Block) -> Vec<u8> {
    let mut pdu = vec![block.function];
    pdu.extend(block.start.to_be_bytes());
    pdu.extend(block.count.to_be_bytes());
    frame(unit, &pdu)
}

/// The request for a write block with its image bytes.
pub fn write_request(unit: u8, block: &Block, data: &[u8]) -> Vec<u8> {
    let mut pdu = vec![block.function];
    pdu.extend(block.start.to_be_bytes());
    match block.function {
        5 => pdu.extend(if data.first().is_some_and(|b| b & 1 == 1) { [0xff, 0] } else { [0, 0] }),
        6 => pdu.extend(u16::from_le_bytes([data[0], data[1]]).to_be_bytes()),
        15 => {
            pdu.extend(block.count.to_be_bytes());
            pdu.push(block.bytes() as u8);
            pdu.extend_from_slice(&data[..block.bytes()]);
        }
        _ => {
            pdu.extend(block.count.to_be_bytes());
            pdu.push(block.bytes() as u8);
            for word in data[..block.bytes()].chunks(2) {
                pdu.extend(u16::from_le_bytes([word[0], word[1]]).to_be_bytes());
            }
        }
    }
    frame(unit, &pdu)
}

/// How long the answer to `function` is: known after its first three bytes for reads.
fn answer_length(function: u8, head: &[u8]) -> Option<usize> {
    if head.len() < 3 {
        return None;
    }
    if head[1] & 0x80 != 0 {
        return Some(5);
    }
    Some(match function {
        1..=4 => 5 + head[2] as usize,
        _ => 8,
    })
}

/// Checks an answer and returns a read block's image bytes (empty for a write).
pub fn decode(unit: u8, block: &Block, answer: &[u8]) -> Result<Vec<u8>, String> {
    if answer.len() < 5 {
        return Err("answer too short".into());
    }
    let (body, crc) = answer.split_at(answer.len() - 2);
    if crc16(body).to_le_bytes() != [crc[0], crc[1]] {
        return Err("CRC error".into());
    }
    if body[0] != unit {
        return Err(format!("answer from unit {}", body[0]));
    }
    if body[1] == block.function | 0x80 {
        return Err(format!("exception {}", body[2]));
    }
    if body[1] != block.function {
        return Err(format!("answer to function {}", body[1]));
    }
    match block.function {
        1 | 2 => {
            let bytes = &body[3..];
            if bytes.len() != block.bytes() {
                return Err("wrong length".into());
            }
            Ok(bytes.to_vec())
        }
        3 | 4 => {
            let bytes = &body[3..];
            if bytes.len() != block.count as usize * 2 {
                return Err("wrong length".into());
            }
            Ok(bytes.chunks(2).flat_map(|w| [w[1], w[0]]).collect())
        }
        _ => Ok(Vec::new()),
    }
}

/// A serial port, or a stand-in in tests.
pub trait Port: Send {
    /// Sends a frame (after the silent interval before it).
    fn send(&mut self, bytes: &[u8]) -> std::io::Result<()>;
    /// Reads what has arrived, waiting at most `timeout` for the first byte.
    fn receive(&mut self, buffer: &mut [u8], timeout: Duration) -> std::io::Result<usize>;
}

/// Why a request PDU over a serial line got no answer PDU.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RtuFailure {
    /// The device answered with a Modbus exception.
    Exception(u8),
    /// No answer, or a broken one (CRC, another unit): the port is fine.
    Silent(String),
    /// The port failed: open it again.
    Port(String),
}

/// One request PDU to `unit` and its answer PDU (function code first), for the field devices
/// with points (runtime v0.53.0).
pub fn pdu_request(port: &mut dyn Port, unit: u8, pdu: &[u8], timeout: Duration) -> Result<Vec<u8>, RtuFailure> {
    let function = *pdu.first().ok_or_else(|| RtuFailure::Silent("empty request".into()))?;
    port.send(&frame(unit, pdu)).map_err(|e| RtuFailure::Port(e.to_string()))?;
    let deadline = Instant::now() + timeout;
    let mut answer = Vec::new();
    let mut buffer = [0u8; 260];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(RtuFailure::Silent(if answer.is_empty() {
                format!("no answer within {} ms", timeout.as_millis())
            } else {
                "incomplete answer".into()
            }));
        }
        let n = port.receive(&mut buffer, left).map_err(|e| RtuFailure::Port(e.to_string()))?;
        answer.extend_from_slice(&buffer[..n]);
        if let Some(length) = answer_length(function, &answer) {
            if answer.len() >= length {
                answer.truncate(length);
                break;
            }
        }
    }
    let (body, crc) = answer.split_at(answer.len() - 2);
    if crc16(body).to_le_bytes() != [crc[0], crc[1]] {
        return Err(RtuFailure::Silent("CRC error".into()));
    }
    if body[0] != unit {
        return Err(RtuFailure::Silent(format!("answer from unit {}", body[0])));
    }
    if body[1] == function | 0x80 {
        return Err(RtuFailure::Exception(body[2]));
    }
    if body[1] != function {
        return Err(RtuFailure::Silent(format!("answer to function {}", body[1])));
    }
    Ok(body[1..].to_vec())
}

/// One request and its answer.
fn exchange(port: &mut dyn Port, request: &[u8], function: u8, timeout: Duration) -> Result<Vec<u8>, String> {
    port.send(request).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + timeout;
    let mut answer = Vec::new();
    let mut buffer = [0u8; 260];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(if answer.is_empty() { "no answer".into() } else { "incomplete answer".into() });
        }
        let n = port.receive(&mut buffer, left).map_err(|e| e.to_string())?;
        answer.extend_from_slice(&buffer[..n]);
        if let Some(length) = answer_length(function, &answer) {
            if answer.len() >= length {
                answer.truncate(length);
                return Ok(answer);
            }
        }
    }
}

#[derive(Default)]
struct Shared {
    inputs: Vec<u8>,
    outputs: Vec<u8>,
    halted: bool,
    /// The outputs were zeroed by an emergency off or a stop: send them at once.
    urgent: bool,
}

/// The adapter for the scan loop; the polling runs on its own thread.
pub struct ModbusRtuIo {
    shared: Arc<Mutex<Shared>>,
    errors: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    name: String,
    inputs: Vec<u8>,
}

impl ModbusRtuIo {
    /// Opens `port` (for example `/dev/ttyO0` or `COM3`) and starts polling.
    pub fn open(port_name: &str, bus: &serde_json::Value, cycle_ms: u64, timeout_ms: u64) -> Result<Self, String> {
        let bus = RtuBus::parse(bus)?;
        let port = crate::serial::SerialPort::open(port_name, bus.baud, bus.parity, bus.stop_bits)
            .map_err(|e| format!("modbus_rtu {port_name}: {e}"))?;
        Ok(Self::with_port(format!("modbus_rtu {port_name}"), bus, Box::new(port), cycle_ms, timeout_ms))
    }

    /// With any port (tests).
    pub fn with_port(name: String, bus: RtuBus, mut port: Box<dyn Port>, cycle_ms: u64, timeout_ms: u64) -> Self {
        let (inputs, outputs) = bus.sizes();
        let shared = Arc::new(Mutex::new(Shared { inputs: vec![0; inputs], outputs: vec![0; outputs], ..Default::default() }));
        let errors = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (shared, errors, stop) = (shared.clone(), errors.clone(), stop.clone());
            let cycle = Duration::from_millis(cycle_ms.max(10));
            let timeout = Duration::from_millis(timeout_ms.clamp(20, 5000));
            std::thread::Builder::new()
                .name("procerion-modbus-rtu".into())
                .spawn(move || poll(&bus, port.as_mut(), &shared, &errors, &stop, cycle, timeout))
                .ok()
        };
        Self { shared, errors, stop, thread, name, inputs: vec![0; inputs] }
    }
}

/// The polling loop: reads, then the writes that changed or are due.
fn poll(bus: &RtuBus, port: &mut dyn Port, shared: &Mutex<Shared>, errors: &AtomicU64, stop: &AtomicBool, cycle: Duration, timeout: Duration) {
    let writes: usize = bus.slaves.iter().map(|s| s.write.len()).sum();
    let mut sent: Vec<Option<(Vec<u8>, Instant)>> = vec![None; writes];
    let mut reported = Instant::now() - Duration::from_secs(60);
    while !stop.load(Ordering::SeqCst) {
        let began = Instant::now();
        let mut fail = |what: String| {
            errors.fetch_add(1, Ordering::Relaxed);
            // At most one line a minute in the log.
            if reported.elapsed() > Duration::from_secs(60) {
                eprintln!("modbus_rtu: {what}");
                reported = Instant::now();
            }
        };
        let mut offset = 0;
        for slave in &bus.slaves {
            for block in &slave.read {
                match exchange(port, &read_request(slave.unit, block), block.function, timeout)
                    .and_then(|answer| decode(slave.unit, block, &answer))
                {
                    Ok(bytes) => {
                        let mut shared = shared.lock().unwrap_or_else(|e| e.into_inner());
                        shared.inputs[offset..offset + bytes.len()].copy_from_slice(&bytes);
                    }
                    Err(error) => fail(format!("unit {} function {} at {}: {error}", slave.unit, block.function, block.start)),
                }
                offset += block.bytes();
            }
        }
        let (outputs, urgent) = {
            let mut shared = shared.lock().unwrap_or_else(|e| e.into_inner());
            let outputs = if shared.halted { vec![0; shared.outputs.len()] } else { shared.outputs.clone() };
            (outputs, std::mem::take(&mut shared.urgent))
        };
        let (mut offset, mut index) = (0, 0);
        for slave in &bus.slaves {
            for block in &slave.write {
                let data = &outputs[offset..offset + block.bytes()];
                let due = urgent || sent[index].as_ref().is_none_or(|(last, at)| last != data || at.elapsed() >= REFRESH);
                if due {
                    match exchange(port, &write_request(slave.unit, block, data), block.function, timeout)
                        .and_then(|answer| decode(slave.unit, block, &answer))
                    {
                        Ok(_) => sent[index] = Some((data.to_vec(), Instant::now())),
                        Err(error) => fail(format!("unit {} function {} at {}: {error}", slave.unit, block.function, block.start)),
                    }
                }
                offset += block.bytes();
                index += 1;
            }
        }
        if let Some(rest) = cycle.checked_sub(began.elapsed()) {
            std::thread::sleep(rest);
        }
    }
}

impl Drop for ModbusRtuIo {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl IoAdapter for ModbusRtuIo {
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
        let n = shared.outputs.len().min(outputs.len());
        shared.outputs[..n].copy_from_slice(&outputs[..n]);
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
            shared.urgent = true;
            Ok(())
        }))
    }

    fn stopped(&mut self) {
        let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        shared.outputs.fill(0);
        shared.urgent = true;
    }

    fn errors(&self) -> u64 {
        self.errors.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_and_frames_match_the_modbus_specification() {
        // The specification's example: read holding registers 0x006B–0x006D of unit 0x11.
        let request = read_request(0x11, &Block { function: 3, start: 0x6b, count: 3 });
        assert_eq!(request, [0x11, 0x03, 0x00, 0x6b, 0x00, 0x03, 0x76, 0x87]);
        let words = write_request(1, &Block { function: 16, start: 1, count: 2 }, &[0x0a, 0x00, 0x02, 0x01]);
        assert_eq!(&words[..11], &[1, 16, 0, 1, 0, 2, 4, 0x00, 0x0a, 0x01, 0x02]);
        let coil = write_request(1, &Block { function: 5, start: 172, count: 1 }, &[1]);
        assert_eq!(&coil[..6], &[1, 5, 0, 172, 0xff, 0]);
        let coils = write_request(1, &Block { function: 15, start: 19, count: 10 }, &[0xcd, 0x01]);
        assert_eq!(&coils[..9], &[1, 15, 0, 19, 0, 10, 2, 0xcd, 0x01]);
    }

    #[test]
    fn answers_are_checked_and_turned_into_image_bytes() {
        let block = Block { function: 3, start: 0x6b, count: 3 };
        let answer = frame(0x11, &[0x03, 0x06, 0x02, 0x2b, 0x00, 0x00, 0x00, 0x64]);
        assert_eq!(decode(0x11, &block, &answer).unwrap(), [0x2b, 0x02, 0, 0, 0x64, 0]);
        let mut broken = answer.clone();
        broken[4] ^= 1;
        assert_eq!(decode(0x11, &block, &broken).unwrap_err(), "CRC error");
        let exception = frame(0x11, &[0x83, 0x02]);
        assert_eq!(decode(0x11, &block, &exception).unwrap_err(), "exception 2");
        assert_eq!(answer_length(3, &answer[..3]), Some(11));
        assert_eq!(answer_length(16, &[1, 16, 0]), Some(8));
        assert_eq!(answer_length(3, &[1, 0x83, 2]), Some(5));
    }

    #[test]
    fn the_configuration_is_checked() {
        let good = serde_json::json!({"baud": 9600, "parity": "none", "slaves": [
            {"unit": 1, "read": [{"function": 2, "start": 0, "count": 12}], "write": [{"function": 16, "start": 0, "count": 3}]},
            {"unit": 2, "read": [{"function": 4, "start": 0, "count": 2}]}]});
        let bus = RtuBus::parse(&good).unwrap();
        assert_eq!(bus.sizes(), (2 + 4, 6));
        for bad in [
            serde_json::json!({"baud": 1000, "slaves": [{"unit": 1}]}),
            serde_json::json!({"slaves": []}),
            serde_json::json!({"slaves": [{"unit": 0}]}),
            serde_json::json!({"slaves": [{"unit": 1, "read": [{"function": 6, "start": 0, "count": 1}]}]}),
            serde_json::json!({"slaves": [{"unit": 1, "write": [{"function": 6, "start": 0, "count": 2}]}]}),
            serde_json::json!({"slaves": [{"unit": 1, "read": [{"function": 3, "start": 0, "count": 200}]}]}),
        ] {
            assert!(RtuBus::parse(&bad).is_err(), "{bad}");
        }
    }

    /// A bus with two slaves in memory: unit 1 has holding registers, unit 2 discrete inputs
    /// and coils; unit 3 never answers.
    struct FakeBus {
        registers: Arc<Mutex<[u16; 8]>>,
        coils: Arc<Mutex<u16>>,
        answer: Vec<u8>,
    }

    impl Port for FakeBus {
        fn send(&mut self, request: &[u8]) -> std::io::Result<()> {
            let (unit, function) = (request[0], request[1]);
            let start = u16::from_be_bytes([request[2], request[3]]) as usize;
            let value = u16::from_be_bytes([request[4], request[5]]);
            self.answer = match (unit, function) {
                (1, 3) => {
                    let registers = self.registers.lock().unwrap();
                    let mut pdu = vec![3, value as u8 * 2];
                    for r in &registers[start..start + value as usize] {
                        pdu.extend(r.to_be_bytes());
                    }
                    frame(1, &pdu)
                }
                (1, 16) => {
                    let mut registers = self.registers.lock().unwrap();
                    for i in 0..value as usize {
                        registers[start + i] = u16::from_be_bytes([request[7 + 2 * i], request[8 + 2 * i]]);
                    }
                    frame(1, &request[1..6])
                }
                (2, 2) => frame(2, &[2, 1, 0b0000_0101]),
                (2, 15) => {
                    *self.coils.lock().unwrap() = request[7] as u16;
                    frame(2, &request[1..6])
                }
                _ => Vec::new(),
            };
            Ok(())
        }

        fn receive(&mut self, buffer: &mut [u8], timeout: Duration) -> std::io::Result<usize> {
            if self.answer.is_empty() {
                std::thread::sleep(timeout);
                return Ok(0);
            }
            let n = self.answer.len().min(buffer.len());
            buffer[..n].copy_from_slice(&self.answer[..n]);
            self.answer.drain(..n);
            Ok(n)
        }
    }

    #[test]
    fn slaves_are_polled_into_the_image_and_outputs_are_written() {
        let registers = Arc::new(Mutex::new([10u16, 20, 30, 40, 0, 0, 0, 0]));
        let coils = Arc::new(Mutex::new(0u16));
        let bus = RtuBus::parse(&serde_json::json!({"slaves": [
            {"unit": 1, "read": [{"function": 3, "start": 0, "count": 2}], "write": [{"function": 16, "start": 4, "count": 2}]},
            {"unit": 2, "read": [{"function": 2, "start": 0, "count": 3}], "write": [{"function": 15, "start": 0, "count": 4}]},
            {"unit": 3, "read": [{"function": 4, "start": 0, "count": 1}]}]}))
        .unwrap();
        let port = FakeBus { registers: registers.clone(), coils: coils.clone(), answer: Vec::new() };
        let mut io = ModbusRtuIo::with_port("test".into(), bus, Box::new(port), 10, 20);
        io.started(0);
        // %IW0 %IW1 from unit 1, then a byte of unit 2's inputs, then unit 3's register.
        io.write_outputs(&[0x34, 0x12, 0x78, 0x56, 0b1010]);
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut inputs = [0u8; 5];
        loop {
            io.read_inputs(&mut inputs);
            let written = registers.lock().unwrap()[4..6] == [0x1234, 0x5678] && *coils.lock().unwrap() == 0b1010;
            if inputs[..5] == [10, 0, 20, 0, 0b101] && written {
                break;
            }
            assert!(Instant::now() < deadline, "inputs {inputs:?}, registers {:?}", registers.lock().unwrap());
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(io.errors() > 0, "unit 3 does not answer");
        // A stop sends zeros.
        io.stopped();
        let deadline = Instant::now() + Duration::from_secs(5);
        while registers.lock().unwrap()[4..6] != [0, 0] {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
