//! Modbus TCP server (slave): the process image for SCADA and building management systems
//! (runtime v0.22.0, `"modbus_server"` in the runtime configuration).
//!
//! The addresses follow OpenPLC's table, so a SCADA set up for OpenPLC reads the same:
//!
//! | Modbus                        | Function codes | Process image                         |
//! |-------------------------------|----------------|---------------------------------------|
//! | Coils 0–65535                 | 1, 5, 15       | `%QX0.0`… (coil = byte × 8 + bit)     |
//! | Discrete inputs 0–65535       | 2              | `%IX0.0`… (read only)                 |
//! | Input registers 0–32767       | 4              | `%IW0`… (read only)                   |
//! | Holding registers 0–1023      | 3, 6, 16       | `%QW0`–`%QW1023`                      |
//! | Holding registers 1024–65535  | 3, 6, 16       | `%MW0`… (`%MD n` is `%MW 2n`, `2n+1`) |
//!
//! Words are little-endian in the image and big-endian on the wire, as Modbus has them.
//!
//! The server reads a copy of the image that the bus cycle task refreshes after it has written
//! the outputs (the areas the program uses). Writes wait in a queue and go into the image when
//! the bus cycle task next reads the inputs, so a task sees them from its next run; a write is
//! in the copy at once, so a read right after it sees it. A write to an output the program
//! assigns itself is overwritten by the program, as in OpenPLC; outputs beyond those the
//! program uses do not reach the I/O.
//!
//! Modbus has no login: the server is off unless configured, writes are refused unless
//! `writable` is set, and `allow` can name the clients that may connect.
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Holding registers from here are markers (`%MW`), below it outputs (`%QW`).
pub const MARKER_BASE: u16 = 1024;
/// Writes waiting for the bus cycle task; more are refused with "server busy".
const MAX_PENDING: usize = 4096;
const MAX_CONNECTIONS: usize = 16;

/// `modbus_server` in the runtime configuration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModbusServerConfig {
    /// Address and port, for example `0.0.0.0:502`.
    pub listen: String,
    /// Allow writes (coils and holding registers). Default off.
    #[serde(default)]
    pub writable: bool,
    /// Only answer this unit id; default: any.
    #[serde(default)]
    pub unit: Option<u8>,
    /// The client addresses that may connect; empty (default): any.
    #[serde(default)]
    pub allow: Vec<IpAddr>,
    /// Connections at the same time (default 8, at most 16).
    #[serde(default = "default_connections")]
    pub max_connections: usize,
    /// A connection without a request for this long is closed (default 60 s).
    #[serde(default = "default_idle")]
    pub idle_s: u64,
}

fn default_connections() -> usize {
    8
}

fn default_idle() -> u64 {
    60
}

impl ModbusServerConfig {
    pub fn check(&self) -> Result<(), String> {
        if !(1..=MAX_CONNECTIONS).contains(&self.max_connections) {
            return Err(format!("modbus_server.max_connections must be 1–{MAX_CONNECTIONS}"));
        }
        if self.idle_s == 0 {
            return Err("modbus_server.idle_s must be at least 1".into());
        }
        Ok(())
    }
}

/// Where a write goes in the image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Area {
    Output,
    Memory,
}

/// A write from a client, applied by the bus cycle task.
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    Bit { byte: usize, bit: u8, value: bool },
    Word { area: Area, offset: usize, value: u16 },
}

#[derive(Default)]
struct Copy {
    inputs: Vec<u8>,
    outputs: Vec<u8>,
    memory: Vec<u8>,
    pending: Vec<Pending>,
}

/// The image as the server sees it, shared with the scan loop.
#[derive(Default)]
pub struct SlaveImage {
    copy: Mutex<Copy>,
}

impl SlaveImage {
    fn lock(&self) -> std::sync::MutexGuard<'_, Copy> {
        self.copy.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// After the outputs were written: the areas the program uses, for the next reads.
    pub fn publish(&self, inputs: &[u8], outputs: &[u8], memory: &[u8]) {
        let mut copy = self.lock();
        let Copy { inputs: i, outputs: o, memory: m, pending } = &mut *copy;
        for (to, from) in [(i, inputs), (o, outputs), (m, memory)] {
            to.clear();
            to.extend_from_slice(from);
        }
        // Writes not taken in yet stay visible in the copy.
        for write in pending.iter() {
            apply(write, o, m);
        }
    }

    /// Before the inputs are taken: the clients' writes into the image areas. Returns the
    /// output bytes written, `[start, end)`, so the program's own outputs there can follow.
    pub fn take_writes(&self, outputs: &mut [u8], memory: &mut [u8]) -> Vec<(usize, usize)> {
        let pending = std::mem::take(&mut self.lock().pending);
        let mut written = Vec::new();
        for write in &pending {
            apply_fixed(write, outputs, memory);
            match *write {
                Pending::Bit { byte, .. } => written.push((byte, byte + 1)),
                Pending::Word { area: Area::Output, offset, .. } => written.push((offset, offset + 2)),
                Pending::Word { area: Area::Memory, .. } => {}
            }
        }
        written
    }
}

/// Applies a write to an area that grows as needed (the copy).
fn apply(write: &Pending, outputs: &mut Vec<u8>, memory: &mut Vec<u8>) {
    let (area, end) = match write {
        Pending::Bit { byte, .. } => (&mut *outputs, byte + 1),
        Pending::Word { area: Area::Output, offset, .. } => (&mut *outputs, offset + 2),
        Pending::Word { area: Area::Memory, offset, .. } => (&mut *memory, offset + 2),
    };
    if area.len() < end {
        area.resize(end, 0);
    }
    apply_fixed(write, outputs, memory);
}

/// Applies a write inside the areas; a write beyond them is dropped.
fn apply_fixed(write: &Pending, outputs: &mut [u8], memory: &mut [u8]) {
    match *write {
        Pending::Bit { byte, bit, value } => {
            if byte < outputs.len() {
                crate::image::set_bit(outputs, byte, bit, value);
            }
        }
        Pending::Word { area, offset, value } => {
            let area = match area {
                Area::Output => outputs,
                Area::Memory => memory,
            };
            if let Some(slot) = area.get_mut(offset..offset + 2) {
                slot.copy_from_slice(&value.to_le_bytes());
            }
        }
    }
}

// Exception codes.
const ILLEGAL_FUNCTION: u8 = 1;
const ILLEGAL_ADDRESS: u8 = 2;
const ILLEGAL_VALUE: u8 = 3;
const BUSY: u8 = 6;

fn exception(function: u8, code: u8) -> Vec<u8> {
    vec![function | 0x80, code]
}

fn word(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]))
}

/// A register's place: (area, byte offset) for a holding register, or the input register's.
fn holding(address: u32) -> (Area, usize) {
    if address < MARKER_BASE as u32 {
        (Area::Output, address as usize * 2)
    } else {
        (Area::Memory, (address - MARKER_BASE as u32) as usize * 2)
    }
}

fn read_bit(area: &[u8], index: u32) -> bool {
    let byte = (index / 8) as usize;
    byte < area.len() && crate::image::bit(area, byte, (index % 8) as u8)
}

fn read_word(area: &[u8], offset: usize) -> u16 {
    match area.get(offset..offset + 2) {
        Some(bytes) => u16::from_le_bytes([bytes[0], bytes[1]]),
        None => 0,
    }
}

/// Answers one request PDU (function code and data); the answer PDU, or an exception.
pub fn respond(image: &SlaveImage, writable: bool, pdu: &[u8]) -> Vec<u8> {
    let Some(&function) = pdu.first() else {
        return exception(0, ILLEGAL_FUNCTION);
    };
    let (Some(start), Some(count)) = (word(pdu, 1), word(pdu, 3)) else {
        return exception(function, ILLEGAL_VALUE);
    };
    let (start32, count32) = (start as u32, count as u32);
    match function {
        // Read coils / discrete inputs.
        1 | 2 => {
            if !(1..=2000).contains(&count) {
                return exception(function, ILLEGAL_VALUE);
            }
            if start32 + count32 > 65536 {
                return exception(function, ILLEGAL_ADDRESS);
            }
            let copy = image.lock();
            let area = if function == 1 { &copy.outputs } else { &copy.inputs };
            let mut bytes = vec![0u8; count.div_ceil(8) as usize];
            for i in 0..count32 {
                if read_bit(area, start32 + i) {
                    bytes[(i / 8) as usize] |= 1 << (i % 8);
                }
            }
            let mut answer = vec![function, bytes.len() as u8];
            answer.extend(bytes);
            answer
        }
        // Read holding / input registers.
        3 | 4 => {
            if !(1..=125).contains(&count) {
                return exception(function, ILLEGAL_VALUE);
            }
            let limit = if function == 4 { 32768 } else { 65536 };
            if start32 + count32 > limit {
                return exception(function, ILLEGAL_ADDRESS);
            }
            let copy = image.lock();
            let mut answer = vec![function, (count * 2) as u8];
            for i in 0..count32 {
                let value = if function == 4 {
                    read_word(&copy.inputs, (start32 + i) as usize * 2)
                } else {
                    let (area, offset) = holding(start32 + i);
                    read_word(if area == Area::Output { &copy.outputs } else { &copy.memory }, offset)
                };
                answer.extend(value.to_be_bytes());
            }
            answer
        }
        5 | 6 | 15 | 16 if !writable => exception(function, ILLEGAL_FUNCTION),
        // Write single coil: FF00 on, 0000 off.
        5 => {
            let value = match count {
                0xff00 => true,
                0x0000 => false,
                _ => return exception(function, ILLEGAL_VALUE),
            };
            let write = Pending::Bit { byte: (start / 8) as usize, bit: (start % 8) as u8, value };
            queue(image, function, vec![write]).unwrap_or_else(|| pdu[..5].to_vec())
        }
        // Write single register.
        6 => {
            let (area, offset) = holding(start32);
            queue(image, function, vec![Pending::Word { area, offset, value: count }])
                .unwrap_or_else(|| pdu[..5].to_vec())
        }
        // Write multiple coils.
        15 => {
            let bytes = pdu.get(6..).unwrap_or(&[]);
            if !(1..=1968).contains(&count) || pdu.get(5).copied() != Some(count.div_ceil(8) as u8)
                || bytes.len() < count.div_ceil(8) as usize
            {
                return exception(function, ILLEGAL_VALUE);
            }
            if start32 + count32 > 65536 {
                return exception(function, ILLEGAL_ADDRESS);
            }
            let writes = (0..count32)
                .map(|i| {
                    let index = start32 + i;
                    Pending::Bit {
                        byte: (index / 8) as usize,
                        bit: (index % 8) as u8,
                        value: bytes[(i / 8) as usize] >> (i % 8) & 1 == 1,
                    }
                })
                .collect();
            queue(image, function, writes).unwrap_or_else(|| pdu[..5].to_vec())
        }
        // Write multiple registers.
        16 => {
            if !(1..=123).contains(&count) || pdu.get(5).copied() != Some((count * 2) as u8)
                || pdu.len() < 6 + count as usize * 2
            {
                return exception(function, ILLEGAL_VALUE);
            }
            if start32 + count32 > 65536 {
                return exception(function, ILLEGAL_ADDRESS);
            }
            let writes = (0..count32)
                .map(|i| {
                    let (area, offset) = holding(start32 + i);
                    Pending::Word { area, offset, value: word(pdu, 6 + i as usize * 2).unwrap_or(0) }
                })
                .collect();
            queue(image, function, writes).unwrap_or_else(|| pdu[..5].to_vec())
        }
        _ => exception(function, ILLEGAL_FUNCTION),
    }
}

/// Queues writes and puts them in the copy; `Some(exception)` when the queue is full.
fn queue(image: &SlaveImage, function: u8, writes: Vec<Pending>) -> Option<Vec<u8>> {
    let mut copy = image.lock();
    if copy.pending.len() + writes.len() > MAX_PENDING {
        return Some(exception(function, BUSY));
    }
    let Copy { outputs, memory, pending, .. } = &mut *copy;
    for write in &writes {
        apply(write, outputs, memory);
    }
    pending.extend(writes);
    None
}

/// A running server; dropping it stops it and ends its connections (runtime v0.24.0: a deploy
/// may change the settings).
pub struct Server {
    pub address: SocketAddr,
    pub config: ModbusServerConfig,
    stop: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Listens and serves until the handle is dropped. Each connection has a thread of its own.
pub fn start(config: ModbusServerConfig, image: Arc<SlaveImage>) -> Result<Server, String> {
    let listener = TcpListener::bind(&config.listen).map_err(|e| format!("modbus_server {}: {e}", config.listen))?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let open = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let settings = config.clone();
    let stopped = stop.clone();
    let thread = std::thread::Builder::new()
        .name("procerion-modbus-server".into())
        .spawn(move || {
            let stop = stopped;
            while !stop.load(Ordering::SeqCst) {
                let stream = match listener.accept() {
                    Ok((stream, _)) => stream,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(50));
                        continue;
                    }
                    Err(_) => continue,
                };
                let _ = stream.set_nonblocking(false);
                let peer = stream.peer_addr().ok();
                if !config.allow.is_empty() && !peer.is_some_and(|p| config.allow.contains(&p.ip())) {
                    eprintln!("modbus server: {peer:?} is not in modbus_server.allow; closed");
                    continue;
                }
                if open.load(Ordering::SeqCst) >= config.max_connections {
                    eprintln!("modbus server: {peer:?} refused, {} connections open", config.max_connections);
                    continue;
                }
                open.fetch_add(1, Ordering::SeqCst);
                let (image, open, config, stop) = (image.clone(), open.clone(), config.clone(), stop.clone());
                let _ = std::thread::Builder::new().name("procerion-modbus-client".into()).spawn(move || {
                    let _ = serve(stream, &image, &config, &stop);
                    open.fetch_sub(1, Ordering::SeqCst);
                });
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Server { address, config: settings, stop, thread: Some(thread) })
}

/// One connection: MBAP header (transaction, protocol 0, length, unit) and a PDU per request.
fn serve(mut stream: TcpStream, image: &SlaveImage, config: &ModbusServerConfig, stop: &std::sync::atomic::AtomicBool) -> std::io::Result<()> {
    // Short read timeouts, so a stopped server ends its connections within a second.
    stream.set_read_timeout(Some(Duration::from_secs(1)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    stream.set_nodelay(true)?;
    let mut idle = std::time::Instant::now();
    loop {
        let mut header = [0u8; 7];
        let mut got = 0;
        while got < header.len() {
            if stop.load(Ordering::SeqCst) || idle.elapsed() > Duration::from_secs(config.idle_s) {
                return Ok(());
            }
            match stream.read(&mut header[got..]) {
                Ok(0) => return Ok(()),
                Ok(n) => got += n,
                Err(error) if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(error) => return Err(error),
            }
        }
        idle = std::time::Instant::now();
        let length = u16::from_be_bytes([header[4], header[5]]) as usize;
        if header[2..4] != [0, 0] || !(2..=254).contains(&length) {
            return Ok(());
        }
        let mut pdu = vec![0u8; length - 1];
        stream.read_exact(&mut pdu)?;
        let unit = header[6];
        if config.unit.is_some_and(|wanted| wanted != unit) {
            // Another unit's request: no answer, as a gateway without that unit would do.
            continue;
        }
        let answer = respond(image, config.writable, &pdu);
        let mut frame = Vec::with_capacity(7 + answer.len());
        frame.extend_from_slice(&header[0..4]);
        frame.extend_from_slice(&((answer.len() + 1) as u16).to_be_bytes());
        frame.push(unit);
        frame.extend(answer);
        stream.write_all(&frame)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image() -> SlaveImage {
        let image = SlaveImage::default();
        let mut inputs = vec![0u8; 16];
        inputs[0] = 0b0000_0101; // %IX0.0, %IX0.2
        inputs[4..6].copy_from_slice(&1234u16.to_le_bytes()); // %IW2
        let mut outputs = vec![0u8; 16];
        outputs[1] = 0b1000_0000; // %QX1.7 = coil 15
        outputs[6..8].copy_from_slice(&500u16.to_le_bytes()); // %QW3
        let mut memory = vec![0u8; 16];
        memory[2..4].copy_from_slice(&42u16.to_le_bytes()); // %MW1
        image.publish(&inputs, &outputs, &memory);
        image
    }

    #[test]
    fn reads_follow_openplcs_address_table() {
        let image = image();
        assert_eq!(respond(&image, false, &[2, 0, 0, 0, 3]), [2, 1, 0b101]);
        assert_eq!(respond(&image, false, &[1, 0, 14, 0, 2]), [1, 1, 0b10]);
        assert_eq!(respond(&image, false, &[4, 0, 2, 0, 1]), [4, 2, 0x04, 0xd2]);
        assert_eq!(respond(&image, false, &[3, 0, 3, 0, 1]), [3, 2, 0x01, 0xf4]);
        assert_eq!(respond(&image, false, &[3, 0x04, 0x01, 0, 1]), [3, 2, 0, 42], "1025 is %MW1");
        // Beyond what the program uses: zeros.
        assert_eq!(respond(&image, false, &[3, 0, 100, 0, 1]), [3, 2, 0, 0]);
        // Too many, past the end, unknown function.
        assert_eq!(respond(&image, false, &[3, 0, 0, 0, 200]), [0x83, ILLEGAL_VALUE]);
        assert_eq!(respond(&image, false, &[4, 0x7f, 0xff, 0, 2]), [0x84, ILLEGAL_ADDRESS]);
        assert_eq!(respond(&image, false, &[43, 0, 0, 0, 0]), [43 | 0x80, ILLEGAL_FUNCTION]);
    }

    #[test]
    fn writes_need_writable_and_reach_the_image_through_the_bus_cycle_task() {
        let image = image();
        assert_eq!(respond(&image, false, &[5, 0, 3, 0xff, 0]), [0x85, ILLEGAL_FUNCTION]);
        assert_eq!(respond(&image, true, &[5, 0, 3, 0xff, 0]), [5, 0, 3, 0xff, 0]);
        assert_eq!(respond(&image, true, &[5, 0, 3, 0x12, 0]), [0x85, ILLEGAL_VALUE]);
        // Seen at once in reads: %QX0.3.
        assert_eq!(respond(&image, false, &[1, 0, 3, 0, 1]), [1, 1, 1]);
        // Holding 1024 = %MW0.
        assert_eq!(respond(&image, true, &[6, 0x04, 0x00, 0x01, 0x00]), [6, 0x04, 0x00, 0x01, 0x00]);
        assert_eq!(respond(&image, false, &[3, 0x04, 0x00, 0, 1]), [3, 2, 1, 0]);
        // %QW4 and %QW5, then coils 8–10 (%QX1.0–%QX1.2).
        assert_eq!(respond(&image, true, &[16, 0, 4, 0, 2, 4, 0, 7, 0, 8]), [16, 0, 4, 0, 2]);
        assert_eq!(respond(&image, true, &[15, 0, 8, 0, 3, 1, 0b101]), [15, 0, 8, 0, 3]);
        // Taken into the image by the bus cycle task, in order.
        let (mut outputs, mut memory) = (vec![0u8; 16], vec![0u8; 16]);
        image.take_writes(&mut outputs, &mut memory);
        assert_eq!(outputs[0], 0b1000, "%QX0.3");
        assert_eq!(outputs[1], 0b101, "%QX1.0 and %QX1.2");
        assert_eq!(&outputs[8..12], &[7, 0, 8, 0], "%QW4, %QW5");
        assert_eq!(u16::from_le_bytes([memory[0], memory[1]]), 256, "%MW0");
        let mut fresh = (vec![0u8; 16], vec![0u8; 16]);
        image.take_writes(&mut fresh.0, &mut fresh.1);
        assert_eq!(fresh.0, vec![0u8; 16], "the queue is empty after it was taken");
    }

    #[test]
    fn a_server_answers_over_tcp_with_the_mbap_header() {
        let image = Arc::new(image());
        let config = ModbusServerConfig {
            listen: "127.0.0.1:0".into(),
            writable: false,
            unit: Some(1),
            allow: Vec::new(),
            max_connections: 2,
            idle_s: 5,
        };
        let server = start(config, image).unwrap();
        let mut stream = TcpStream::connect(server.address).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        // Transaction 7, unit 1, read input register 2.
        stream.write_all(&[0, 7, 0, 0, 0, 6, 1, 4, 0, 2, 0, 1]).unwrap();
        let mut answer = [0u8; 11];
        stream.read_exact(&mut answer).unwrap();
        assert_eq!(answer, [0, 7, 0, 0, 0, 5, 1, 4, 2, 0x04, 0xd2]);
    }
}
