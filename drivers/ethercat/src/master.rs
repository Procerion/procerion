//! The EtherCAT master: find the slaves and their identities, talk to them through the CoE
//! mailbox, move them through their states, and set up and run the cyclic process data.
//!
//! Registers, SII words and mailbox formats are the ones in the EtherCAT specification
//! (IEC 61158) and the ETG's public slave controller documentation.

use crate::frame::{self, Command, Datagram};
use crate::link::Link;
use plc_runtime_client::bus::{ScanResult, ScannedDevice};
use plc_runtime_client::IoModule;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_millis(100);
/// Station addresses start here (slave 1 gets 0x1001).
const STATION_BASE: u16 = 0x1000;
const REG_TYPE: u16 = 0x0000;
const REG_STATION: u16 = 0x0010;
const REG_AL_CONTROL: u16 = 0x0120;
const REG_AL_STATUS: u16 = 0x0130;
const REG_AL_CODE: u16 = 0x0134;
const REG_EEPROM_CONFIG: u16 = 0x0500;
const REG_EEPROM_CONTROL: u16 = 0x0502;
const REG_EEPROM_DATA: u16 = 0x0508;
const REG_FMMU: u16 = 0x0600;
const REG_SM: u16 = 0x0800;
/// SII words.
const SII_VENDOR: u32 = 0x08;
const SII_PRODUCT: u32 = 0x0a;
const SII_REVISION: u32 = 0x0c;
const SII_SERIAL: u32 = 0x0e;
const SII_MAILBOX: u32 = 0x18;
const SII_PROTOCOLS: u32 = 0x1c;
const SII_CATEGORIES: u32 = 0x40;
const CATEGORY_SYNCM: u16 = 41;
/// The mailbox protocol bit for CoE.
const PROTOCOL_COE: u16 = 0x0004;

pub const INIT: u8 = 1;
pub const PREOP: u8 = 2;
pub const SAFEOP: u8 = 4;
pub const OP: u8 = 8;

/// A sync manager as the slave's SII describes it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncManager {
    pub start: u16,
    pub length: u16,
    pub control: u8,
    pub enable: bool,
    /// Its number (the register block 0x0800 + 8 × number it is set up in).
    pub number: u16,
    /// The SII's type: 1 mailbox out, 2 mailbox in, 3 outputs, 4 inputs, 0 unused.
    pub kind: u8,
}

/// One slave on the line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Slave {
    pub position: u16,
    pub station: u16,
    pub vendor_id: u32,
    pub product_code: u32,
    pub revision: u32,
    pub serial: u32,
    /// Mailbox out (master to slave, SM0) and in (SM1), when it has a mailbox.
    pub mailbox: Option<(SyncManager, SyncManager)>,
    pub coe: bool,
    /// SM2 (outputs) and SM3 (inputs) from the SII.
    pub sm_outputs: Option<SyncManager>,
    pub sm_inputs: Option<SyncManager>,
    /// Its process data, once known.
    pub output_bytes: usize,
    pub input_bytes: usize,
    /// Where its data lies in the logical image.
    pub output_at: usize,
    pub input_at: usize,
    /// Where its data may start in the bus's images: a multiple of this (from the project).
    pub output_align: usize,
    pub input_align: usize,
    counter: u8,
}

/// The sync managers of a slave's process data: by the SII's type (3 outputs, 4 inputs), so a
/// terminal without a mailbox has them on SM0 or SM1 (an EL1008's inputs on SM0); SM2 and SM3
/// when the SII gives no types.
pub fn process_managers(sms: &[SyncManager]) -> (Option<SyncManager>, Option<SyncManager>) {
    let typed = |kind| sms.iter().copied().find(|s| s.kind == kind && s.start != 0);
    if sms.iter().any(|s| s.kind != 0) {
        (typed(3), typed(4))
    } else {
        (
            sms.get(2).copied().filter(|s| s.start != 0),
            sms.get(3).copied().filter(|s| s.start != 0),
        )
    }
}

pub struct Master {
    link: Box<dyn Link>,
    index: u8,
}

/// The AL state's name, with `+ERROR` when the slave flags an error.
pub fn state_name(status: u8) -> String {
    let name = match status & 0x0f {
        1 => "INIT",
        2 => "PREOP",
        3 => "BOOT",
        4 => "SAFEOP",
        8 => "OP",
        _ => "UNKNOWN",
    };
    if status & 0x10 != 0 {
        format!("{name}+ERROR")
    } else {
        name.to_owned()
    }
}

/// A terminal behind a modular coupler as its module ident names it: a digital terminal's group
/// code (0x8000 + bits << 8 + 1 inputs / 2 outputs) as "DI 4 (0x8401)", others by number.
pub fn module_label(ident: u32) -> (String, Option<u16>) {
    let code = ident as u16;
    if ident <= 0xffff && code & 0x8000 != 0 {
        let bits = (code >> 8) & 0x7f;
        let kind = match code & 3 {
            1 => "DI",
            2 => "DO",
            3 => "DI/DO",
            _ => "Digital",
        };
        (format!("{kind} {bits} (0x{code:04X})"), None)
    } else if ident <= 0xffff {
        (format!("KL{code}"), Some(code))
    } else {
        (format!("0x{ident:08x}"), None)
    }
}

impl Master {
    pub fn new(link: Box<dyn Link>) -> Self {
        Self { link, index: 0 }
    }

    /// Sends datagrams in one frame and returns them as they came back.
    pub fn send(&mut self, datagrams: Vec<Datagram>) -> Result<Vec<Datagram>, String> {
        let sent = frame::encode(self.link.source(), &datagrams)?;
        let back = self.link.exchange(&sent, TIMEOUT)?;
        let back = frame::decode(&back).ok_or("the answer was not an EtherCAT frame")?;
        if back.len() != datagrams.len()
            || back.iter().zip(&datagrams).any(|(b, d)| b.index != d.index)
        {
            return Err("the answer did not match the request".into());
        }
        Ok(back)
    }

    fn next_index(&mut self) -> u8 {
        self.index = self.index.wrapping_add(1);
        self.index
    }

    /// Sends one datagram and returns it as it came back.
    fn one(&mut self, command: Command, adp: u16, ado: u16, data: Vec<u8>) -> Result<Datagram, String> {
        let index = self.next_index();
        let mut back = self.send(vec![Datagram::physical(command, index, adp, ado, data)])?;
        Ok(back.remove(0))
    }

    /// Reads a register of the slave with station address `station`.
    pub fn read(&mut self, station: u16, ado: u16, len: usize) -> Result<Vec<u8>, String> {
        let back = self.one(Command::Fprd, station, ado, vec![0; len])?;
        if back.working_counter != 1 {
            return Err(format!("slave 0x{station:04x} did not answer reading 0x{ado:04x}"));
        }
        Ok(back.data)
    }

    pub fn write(&mut self, station: u16, ado: u16, data: Vec<u8>) -> Result<(), String> {
        let back = self.one(Command::Fpwr, station, ado, data)?;
        if back.working_counter != 1 {
            return Err(format!("slave 0x{station:04x} did not answer writing 0x{ado:04x}"));
        }
        Ok(())
    }

    /// The number of slaves on the line: every slave answers a broadcast read.
    pub fn count(&mut self) -> Result<u16, String> {
        Ok(self.one(Command::Brd, 0, REG_TYPE, vec![0; 2])?.working_counter)
    }

    /// Gives slave `position` (0 first) its station address.
    fn address(&mut self, position: u16) -> Result<u16, String> {
        let station = STATION_BASE + position + 1;
        let back = self.one(
            Command::Apwr,
            0u16.wrapping_sub(position),
            REG_STATION,
            station.to_le_bytes().to_vec(),
        )?;
        if back.working_counter != 1 {
            return Err(format!("slave {} did not take its station address", position + 1));
        }
        Ok(station)
    }

    /// Reads two words from a slave's SII EEPROM.
    fn eeprom(&mut self, station: u16, word: u32) -> Result<u32, String> {
        // The master owns the EEPROM interface (not the slave's own processor).
        self.write(station, REG_EEPROM_CONFIG, vec![0x02])?;
        self.write(station, REG_EEPROM_CONFIG, vec![0x00])?;
        let mut command = 0x0100u16.to_le_bytes().to_vec();
        command.extend_from_slice(&word.to_le_bytes());
        self.write(station, REG_EEPROM_CONTROL, command)?;
        let deadline = Instant::now() + Duration::from_millis(50);
        loop {
            let status = self.read(station, REG_EEPROM_CONTROL, 2)?;
            let status = u16::from_le_bytes([status[0], status[1]]);
            if status & 0x8000 == 0 {
                if status & 0x7800 != 0 {
                    return Err(format!("slave 0x{station:04x}: EEPROM error 0x{status:04x}"));
                }
                break;
            }
            if Instant::now() > deadline {
                return Err(format!("slave 0x{station:04x}: EEPROM busy"));
            }
        }
        let data = self.read(station, REG_EEPROM_DATA, 4)?;
        Ok(u32::from_le_bytes(data.try_into().unwrap()))
    }

    /// The sync managers in the SII's SyncM category, by number.
    fn sync_managers(&mut self, station: u16) -> Result<Vec<SyncManager>, String> {
        let mut word = SII_CATEGORIES;
        // At most 64 categories, at most 4096 words: a broken EEPROM cannot loop forever.
        for _ in 0..64 {
            let head = self.eeprom(station, word)?;
            let (kind, size) = (head as u16, head >> 16);
            if kind == 0xffff || word > 0x1000 {
                break;
            }
            if kind == CATEGORY_SYNCM {
                let mut bytes = Vec::new();
                let mut at = word + 2;
                while (bytes.len() as u32) < size * 2 {
                    bytes.extend_from_slice(&self.eeprom(station, at)?.to_le_bytes());
                    at += 2;
                }
                bytes.truncate(size as usize * 2);
                return Ok(bytes
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .enumerate()
                    .map(|(number, c)| SyncManager {
                        start: u16::from_le_bytes([c[0], c[1]]),
                        length: u16::from_le_bytes([c[2], c[3]]),
                        control: c[4],
                        enable: c[6] & 1 != 0,
                        number: number as u16,
                        kind: c[7],
                    })
                    .collect());
            }
            word += 2 + size;
        }
        Ok(Vec::new())
    }

    /// Every slave on the line with its identity, mailbox and sync managers. Gives the station
    /// addresses; changes no slave's state.
    pub fn discover(&mut self) -> Result<Vec<Slave>, String> {
        let count = self.count()?;
        if usize::from(count) > plc_runtime_client::bus::MAX_SCANNED {
            return Err(format!("{count} slaves answered, more than a line may have"));
        }
        let mut slaves = Vec::new();
        for position in 0..count {
            let station = self.address(position)?;
            let mut slave = Slave {
                position: position + 1,
                station,
                vendor_id: self.eeprom(station, SII_VENDOR)?,
                product_code: self.eeprom(station, SII_PRODUCT)?,
                revision: self.eeprom(station, SII_REVISION)?,
                serial: self.eeprom(station, SII_SERIAL)?,
                ..Slave::default()
            };
            let rx = self.eeprom(station, SII_MAILBOX)?;
            let tx = self.eeprom(station, SII_MAILBOX + 2)?;
            let protocols = self.eeprom(station, SII_PROTOCOLS)? as u16;
            let (rx_start, rx_len) = (rx as u16, (rx >> 16) as u16);
            let (tx_start, tx_len) = (tx as u16, (tx >> 16) as u16);
            if rx_len >= 16 && tx_len >= 16 {
                slave.mailbox = Some((
                    SyncManager { start: rx_start, length: rx_len, control: 0x26, enable: true, number: 0, kind: 1 },
                    SyncManager { start: tx_start, length: tx_len, control: 0x22, enable: true, number: 1, kind: 2 },
                ));
                slave.coe = protocols & PROTOCOL_COE != 0;
            }
            let sms = self.sync_managers(station)?;
            let (outputs, inputs) = process_managers(&sms);
            slave.sm_outputs = outputs;
            slave.sm_inputs = inputs;
            slaves.push(slave);
        }
        Ok(slaves)
    }

    /// The slave's AL status byte.
    pub fn state(&mut self, station: u16) -> Result<u8, String> {
        Ok(self.read(station, REG_AL_STATUS, 2)?[0])
    }

    /// Asks a slave for a state and waits for it; a refusal names the slave's AL status code.
    pub fn request(&mut self, station: u16, state: u8, timeout: Duration) -> Result<(), String> {
        let status = self.state(station)?;
        if status & 0x10 != 0 {
            // Acknowledge an earlier error first.
            self.write(station, REG_AL_CONTROL, vec![(status & 0x0f) | 0x10, 0])?;
        }
        self.write(station, REG_AL_CONTROL, vec![state, 0])?;
        let deadline = Instant::now() + timeout;
        loop {
            let status = self.state(station)?;
            if status & 0x1f == state {
                return Ok(());
            }
            if status & 0x10 != 0 {
                let code = self.read(station, REG_AL_CODE, 2)?;
                return Err(format!(
                    "slave 0x{station:04x} refused {}: AL status code 0x{:04x}",
                    state_name(state),
                    u16::from_le_bytes([code[0], code[1]])
                ));
            }
            if Instant::now() > deadline {
                return Err(format!(
                    "slave 0x{station:04x} did not reach {} (it is in {})",
                    state_name(state),
                    state_name(status)
                ));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn sm_bytes(sm: &SyncManager, length: u16, activate: bool) -> Vec<u8> {
        let mut bytes = sm.start.to_le_bytes().to_vec();
        bytes.extend_from_slice(&length.to_le_bytes());
        bytes.extend_from_slice(&[sm.control, 0, u8::from(activate && length > 0), 0]);
        bytes
    }

    /// In INIT: clears the slave's FMMUs and sync managers and sets up its mailbox.
    pub fn prepare(&mut self, slave: &Slave) -> Result<(), String> {
        self.write(slave.station, REG_FMMU, vec![0; 48])?;
        self.write(slave.station, REG_SM, vec![0; 32])?;
        if let Some((out, inp)) = &slave.mailbox {
            let mut bytes = Self::sm_bytes(out, out.length, true);
            bytes.extend(Self::sm_bytes(inp, inp.length, true));
            self.write(slave.station, REG_SM, bytes)?;
        }
        Ok(())
    }

    /// Reads an object from the slave's dictionary over CoE (SDO upload; expedited or normal).
    pub fn sdo_upload(&mut self, slave: &mut Slave, index: u16, sub: u8) -> Result<Vec<u8>, String> {
        let (out, inp) = slave.mailbox.ok_or("the slave has no mailbox")?;
        if !slave.coe {
            return Err("the slave has no CoE".into());
        }
        slave.counter = slave.counter % 7 + 1;
        let mut request = vec![0u8; out.length as usize];
        // Mailbox header: length, address, channel/priority, type 3 (CoE) and counter.
        request[0..2].copy_from_slice(&10u16.to_le_bytes());
        request[5] = 0x03 | (slave.counter << 4);
        // CoE header: SDO request; SDO: initiate upload.
        request[6..8].copy_from_slice(&(2u16 << 12).to_le_bytes());
        request[8] = 0x40;
        request[9..11].copy_from_slice(&index.to_le_bytes());
        request[11] = sub;
        self.write(slave.station, out.start, request)?;
        let deadline = Instant::now() + Duration::from_millis(500);
        // SM1's status register: bit 3 says the slave has put an answer in the mailbox.
        let status_at = REG_SM + 8 + 5;
        loop {
            if self.read(slave.station, status_at, 1)?[0] & 0x08 != 0 {
                break;
            }
            if Instant::now() > deadline {
                return Err(format!("0x{index:04x}:{sub}: no answer from the mailbox"));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let answer = self.read(slave.station, inp.start, inp.length as usize)?;
        let length = u16::from_le_bytes([answer[0], answer[1]]) as usize;
        if answer[5] & 0x0f != 0x03 || length < 10 || 6 + length > answer.len() {
            return Err(format!("0x{index:04x}:{sub}: not a CoE answer"));
        }
        let service = u16::from_le_bytes([answer[6], answer[7]]) >> 12;
        let command = answer[8];
        let code = u32::from_le_bytes(answer[12..16].try_into().unwrap());
        if command == 0x80 || service != 3 {
            return Err(format!("0x{index:04x}:{sub}: SDO abort 0x{code:08x}"));
        }
        if command & 0xe0 != 0x40 {
            return Err(format!("0x{index:04x}:{sub}: unexpected SDO answer 0x{command:02x}"));
        }
        if command & 0x02 != 0 {
            // Expedited: up to 4 bytes in the answer itself.
            let unused = if command & 0x01 != 0 { ((command >> 2) & 3) as usize } else { 0 };
            return Ok(answer[12..16 - unused].to_vec());
        }
        // Normal: the size, then the data, which must fit in this mailbox answer.
        let size = code as usize;
        if 16 + size > 6 + length {
            return Err(format!("0x{index:04x}:{sub}: {size} bytes need a segmented transfer"));
        }
        Ok(answer[16..16 + size].to_vec())
    }

    fn sdo_u32(&mut self, slave: &mut Slave, index: u16, sub: u8) -> Result<u32, String> {
        let mut bytes = self.sdo_upload(slave, index, sub)?;
        bytes.resize(4, 0);
        Ok(u32::from_le_bytes(bytes[..4].try_into().unwrap()))
    }

    /// The bytes the PDOs assigned in `assign` (0x1C12 outputs, 0x1C13 inputs) take.
    pub fn pdo_bytes(&mut self, slave: &mut Slave, assign: u16) -> Result<usize, String> {
        let pdos = self.sdo_u32(slave, assign, 0)? as u8;
        let mut bits = 0usize;
        for i in 1..=pdos {
            let pdo = self.sdo_u32(slave, assign, i)? as u16;
            let entries = self.sdo_u32(slave, pdo, 0)? as u8;
            for j in 1..=entries {
                bits += (self.sdo_u32(slave, pdo, j)? & 0xff) as usize;
            }
        }
        Ok(bits.div_ceil(8))
    }

    /// The terminals a modular coupler found behind it (CoE 0xF050, the detected module idents).
    pub fn modules(&mut self, slave: &mut Slave) -> Result<Vec<u32>, String> {
        let count = self.sdo_u32(slave, 0xf050, 0)? as u8;
        (1..=count).map(|i| self.sdo_u32(slave, 0xf050, i)).collect()
    }

    /// Every slave on the line with its identity, and the terminals of a modular coupler, as
    /// `bus.scan` answers. Slaves with a mailbox go to PREOP to be asked and back to INIT.
    pub fn scan(&mut self) -> Result<ScanResult, String> {
        let mut slaves = self.discover()?;
        let mut devices = Vec::new();
        for slave in &mut slaves {
            let mut identity = BTreeMap::new();
            identity.insert("vendor_id".into(), slave.vendor_id.into());
            identity.insert("product_code".into(), slave.product_code.into());
            identity.insert("revision".into(), slave.revision.into());
            identity.insert("serial".into(), slave.serial.into());
            let status = self.state(slave.station)?;
            identity.insert("state".into(), state_name(status).into());
            if status & 0x10 != 0 {
                let code = self.read(slave.station, REG_AL_CODE, 2)?;
                identity.insert("al_status_code".into(), format!("0x{:04x}", u16::from_le_bytes([code[0], code[1]])).into());
            }
            let mut modules = Vec::new();
            if slave.coe && status & 0x0f == INIT {
                let listed = self
                    .prepare(slave)
                    .and_then(|_| self.request(slave.station, PREOP, Duration::from_secs(3)))
                    .and_then(|_| self.modules(slave));
                // A slave without 0xF050 is not modular; that is no error.
                if let Ok(idents) = listed {
                    for (i, ident) in idents.into_iter().enumerate() {
                        let (label, number) = module_label(ident);
                        modules.push(IoModule {
                            position: i as u16 + 1,
                            label,
                            number,
                            input_offset_bits: 0,
                            output_offset_bits: 0,
                            input_bits: 0,
                            output_bits: 0,
                        });
                    }
                }
                let _ = self.request(slave.station, INIT, Duration::from_secs(3));
            }
            devices.push(ScannedDevice {
                position: slave.position,
                address: Some(format!("0x{:04x}", slave.station)),
                identity,
                label: None,
                modules,
            });
        }
        Ok(ScanResult { protocol: "ethercat".into(), devices })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::{Line, Slave as SimSlave};

    #[test]
    fn a_scan_finds_each_slave_with_its_identity_and_terminals() {
        let mut master = Master::new(Box::new(Line::lab()));
        assert_eq!(master.count().unwrap(), 2);
        let result = master.scan().unwrap();
        assert_eq!(result.protocol, "ethercat");
        assert_eq!(result.devices.len(), 2);
        let bk = &result.devices[0];
        assert_eq!(bk.position, 1);
        assert_eq!(bk.address.as_deref(), Some("0x1001"));
        assert_eq!(bk.identity["vendor_id"], 2);
        assert_eq!(bk.identity["product_code"], 0x0460_2c22, "BK1120");
        assert_eq!(bk.identity["state"], "INIT");
        // The terminals behind it, from CoE 0xF050.
        let labels: Vec<&str> = bk.modules.iter().map(|m| m.label.as_str()).collect();
        assert_eq!(labels, ["DI 4 (0x8401)", "KL3062", "DO 4 (0x8402)"]);
        assert_eq!(bk.modules[1].number, Some(3062));
        let ek = &result.devices[1];
        assert_eq!(ek.identity["product_code"], 0x044c_2c52, "EK1100");
        assert!(ek.modules.is_empty(), "no mailbox, no terminals listed");
        // A plugin API host accepts it.
        let request = plc_runtime_client::bus::ScanRequest {
            protocol: "ethercat".into(),
            address: None,
            unit: None,
            interface: Some("simulated".into()),
            communication: serde_json::Value::Null,
        };
        result.check(&request).unwrap();
    }

    #[test]
    fn coe_reads_the_pdo_assignment_and_aborts_cleanly() {
        let mut master = Master::new(Box::new(Line::lab()));
        let mut slaves = master.discover().unwrap();
        let bk = &mut slaves[0];
        assert!(bk.coe && bk.mailbox.is_some());
        assert_eq!(bk.sm_outputs.map(|s| s.start), Some(0x1100));
        master.prepare(bk).unwrap();
        master.request(bk.station, PREOP, Duration::from_secs(1)).unwrap();
        assert_eq!(master.pdo_bytes(bk, 0x1c12).unwrap(), 4);
        assert_eq!(master.pdo_bytes(bk, 0x1c13).unwrap(), 6);
        assert!(master.sdo_upload(bk, 0x6000, 1).unwrap_err().contains("abort"));
    }

    #[test]
    fn an_empty_or_faulty_line_is_an_error_not_a_hang() {
        let mut master = Master::new(Box::new(Line { slaves: Vec::new() }));
        assert!(master.scan().unwrap_err().contains("no EtherCAT answer"));
        // A slave in an error state says so.
        let mut slave = SimSlave::coupler(2, 0x044c_2c52, 1);
        slave.set_register(0x0130, &[0x14, 0]);
        slave.set_register(0x0134, &[0x1d, 0]);
        let result = Master::new(Box::new(Line { slaves: vec![slave] })).scan().unwrap();
        assert_eq!(result.devices[0].identity["state"], "SAFEOP+ERROR");
        assert_eq!(result.devices[0].identity["al_status_code"], "0x001d");
    }

    #[test]
    fn terminals_are_named_from_their_module_idents() {
        assert_eq!(module_label(0x8401).0, "DI 4 (0x8401)");
        assert_eq!(module_label(0x8202).0, "DO 2 (0x8202)");
        assert_eq!(module_label(0x0fa4), ("KL4004".into(), Some(4004)));
    }
}
