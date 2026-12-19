//! A simulated EtherCAT line: slaves with the registers, SII EEPROM, state machine, CoE
//! mailbox and FMMUs a master uses, acting on datagrams as real slaves do (auto-increment
//! positions, station addresses, broadcasts, logical addressing and working counters). The
//! tests use it, and the interface `simulated` lets Studio and the runtime try the driver
//! without hardware.

use crate::frame::{self, Command, Datagram};
use crate::link::Link;
use std::collections::BTreeMap;
use std::time::Duration;

const MEMORY: usize = 0x2000;

/// One slave: its register and process memory, its EEPROM (16-bit words) and its object
/// dictionary (index, subindex → value).
pub struct Slave {
    registers: Vec<u8>,
    eeprom: Vec<u16>,
    objects: BTreeMap<(u16, u8), u32>,
    mailbox: Option<(u16, u16, u16, u16)>,
    /// Process data: SM2 (outputs) and SM3 (inputs) start addresses.
    process: Option<(u16, u16)>,
    /// A simple terminal's process data: outputs and inputs (start, bytes) and the first byte
    /// of its input pattern.
    terminal: Option<(Area, Area, u8)>,
}

/// A sync manager's process data: its start address and bytes, none without one.
type Area = Option<(u16, usize)>;

impl Slave {
    fn base(vendor_id: u32, product_code: u32, revision: u32) -> Self {
        let mut eeprom = vec![0u16; 128];
        for (word, value) in [(0x08, vendor_id), (0x0a, product_code), (0x0c, revision), (0x0e, 1)] {
            eeprom[word] = value as u16;
            eeprom[word + 1] = (value >> 16) as u16;
        }
        eeprom[0x40] = 0xffff; // no categories
        let mut registers = vec![0u8; MEMORY];
        registers[0x0000] = 0x11; // ESC type
        registers[0x0130] = 0x01; // AL status: INIT
        Self { registers, eeprom, objects: BTreeMap::new(), mailbox: None, process: None, terminal: None }
    }

    /// A coupler without mailbox or process data (an EK1100).
    pub fn coupler(vendor_id: u32, product_code: u32, revision: u32) -> Self {
        Self::base(vendor_id, product_code, revision)
    }

    /// A modular coupler with a CoE mailbox, 4 output and 6 input bytes, and three terminals in
    /// 0xF050 (a BK1120 with KL1114, KL3062, KL2114). Its inputs are a status word and then its
    /// outputs echoed, so a test sees the data go round.
    pub fn modular(vendor_id: u32, product_code: u32, revision: u32) -> Self {
        let mut slave = Self::base(vendor_id, product_code, revision);
        let (rx, tx) = (0x1000u16, 0x1080u16);
        slave.mailbox = Some((rx, 128, tx, 128));
        slave.process = Some((0x1100, 0x1180));
        let words = &mut slave.eeprom;
        words[0x18] = rx;
        words[0x19] = 128;
        words[0x1a] = tx;
        words[0x1b] = 128;
        words[0x1c] = 0x0004; // CoE
        // SyncM category: SM0–SM3 (start, length, control, status, enable, type).
        let sms: [(u16, u16, u8, u8); 4] =
            [(rx, 128, 0x26, 1), (tx, 128, 0x22, 2), (0x1100, 0, 0x64, 3), (0x1180, 0, 0x20, 4)];
        words[0x40] = 41;
        words[0x41] = 16;
        for (i, (start, length, control, kind)) in sms.iter().enumerate() {
            let at = 0x42 + i * 4;
            words[at] = *start;
            words[at + 1] = *length;
            words[at + 2] = u16::from(*control);
            words[at + 3] = 1 | (u16::from(*kind) << 8);
        }
        words[0x52] = 0xffff;
        for (key, value) in [
            ((0x1c12, 0), 1),
            ((0x1c12, 1), 0x1600),
            ((0x1600, 0), 2),
            ((0x1600, 1), 0x7000_0110),
            ((0x1600, 2), 0x7010_0110),
            ((0x1c13, 0), 1),
            ((0x1c13, 1), 0x1a00),
            ((0x1a00, 0), 3),
            ((0x1a00, 1), 0x6000_0110),
            ((0x1a00, 2), 0x6010_0110),
            ((0x1a00, 3), 0x6020_0110),
            ((0xf050, 0), 3),
            ((0xf050, 1), 0x8401),
            ((0xf050, 2), 0x0bf6),
            ((0xf050, 3), 0x8402),
        ] {
            slave.objects.insert(key, value);
        }
        slave
    }

    /// A terminal without a mailbox (an EL1008, EL2008): its process data on SM0 (and SM1 when it
    /// has both), as the SII's types say. Its inputs are `pattern`, `pattern + 1` …, or its
    /// outputs echoed when it has both.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn terminal(vendor_id: u32, product_code: u32, input_bytes: usize, output_bytes: usize, pattern: u8) -> Self {
        let mut slave = Self::base(vendor_id, product_code, 0x0010_0000);
        let outputs = (output_bytes > 0).then_some((0x0f00u16, output_bytes));
        let inputs = (input_bytes > 0).then_some((0x1000u16, input_bytes));
        slave.terminal = Some((outputs, inputs, pattern));
        let mut sms: Vec<(u16, u16, u8, u8)> = Vec::new();
        if let Some((start, bytes)) = outputs {
            sms.push((start, bytes as u16, 0x44, 3));
        }
        if let Some((start, bytes)) = inputs {
            sms.push((start, bytes as u16, 0x00, 4));
        }
        let words = &mut slave.eeprom;
        words[0x40] = 41;
        words[0x41] = 4 * sms.len() as u16;
        for (i, (start, length, control, kind)) in sms.iter().enumerate() {
            let at = 0x42 + i * 4;
            words[at] = *start;
            words[at + 1] = *length;
            words[at + 2] = u16::from(*control);
            words[at + 3] = 1 | (u16::from(*kind) << 8);
        }
        words[0x42 + sms.len() * 4] = 0xffff;
        slave
    }

    /// Sets registers directly (a test's fault).
    #[cfg(test)]
    pub fn set_register(&mut self, at: usize, bytes: &[u8]) {
        self.registers[at..at + bytes.len()].copy_from_slice(bytes);
    }

    fn station(&self) -> u16 {
        u16::from_le_bytes([self.registers[0x0010], self.registers[0x0011]])
    }

    fn word(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.registers[at], self.registers[at + 1]])
    }

    fn read(&mut self, at: u16, out: &mut [u8]) {
        let at = at as usize;
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = self.registers.get(at + i).copied().unwrap_or(0);
        }
        // Reading the whole answer empties the mailbox (SM1 status bit 3).
        if let Some((_, _, tx, _)) = self.mailbox {
            if at == tx as usize {
                self.registers[0x080d] &= !0x08;
            }
        }
    }

    fn write(&mut self, at: u16, data: &[u8]) {
        let at = at as usize;
        for (i, byte) in data.iter().enumerate() {
            if let Some(register) = self.registers.get_mut(at + i) {
                *register = *byte;
            }
        }
        let touches = |register: usize| at <= register && at + data.len() > register;
        // The EEPROM interface: a read command loads two words into 0x0508 at once.
        if touches(0x0502) && self.word(0x0502) & 0x0100 != 0 {
            let word = u32::from_le_bytes(self.registers[0x0504..0x0508].try_into().unwrap()) as usize;
            for i in 0..2 {
                let value = self.eeprom.get(word + i).copied().unwrap_or(0xffff);
                self.registers[0x0508 + i * 2..0x050a + i * 2].copy_from_slice(&value.to_le_bytes());
            }
            self.registers[0x0502] = 0;
            self.registers[0x0503] = 0;
        }
        // The state machine: a requested state is taken at once, OP only with process data
        // set up when the slave has any.
        if touches(0x0120) {
            let requested = self.registers[0x0120] & 0x0f;
            let ready = requested != 8
                || (self.process.is_none() && self.terminal.is_none())
                || self.registers[0x0600 + 12] & 1 != 0;
            self.registers[0x0130] = if ready { requested } else { (self.registers[0x0130] & 0x0f) | 0x10 };
        }
        // A request in the mailbox: answer it.
        if let Some((rx, _, tx, tx_len)) = self.mailbox {
            if at == rx as usize {
                self.answer(tx, tx_len);
            }
        }
    }

    /// Answers a CoE SDO upload with the object, or an abort.
    fn answer(&mut self, tx: u16, tx_len: u16) {
        let (rx, ..) = self.mailbox.unwrap();
        let request = &self.registers[rx as usize..rx as usize + 16];
        let (index, sub) = (u16::from_le_bytes([request[9], request[10]]), request[11]);
        let counter = request[5] & 0x70;
        let mut answer = vec![0u8; tx_len as usize];
        answer[0..2].copy_from_slice(&10u16.to_le_bytes());
        answer[5] = 0x03 | counter;
        answer[6..8].copy_from_slice(&(3u16 << 12).to_le_bytes());
        answer[9..11].copy_from_slice(&index.to_le_bytes());
        answer[11] = sub;
        match (request[8], self.objects.get(&(index, sub))) {
            (0x40, Some(value)) => {
                answer[8] = 0x43; // expedited, size given, 4 bytes
                answer[12..16].copy_from_slice(&value.to_le_bytes());
            }
            _ => {
                answer[8] = 0x80;
                answer[12..16].copy_from_slice(&0x0602_0000u32.to_le_bytes());
            }
        }
        self.registers[tx as usize..(tx + tx_len) as usize].copy_from_slice(&answer);
        self.registers[0x080d] |= 0x08;
    }

    /// The FMMUs that are on: logical start, length, physical start, write.
    fn fmmus(&self) -> Vec<(u32, usize, usize, bool)> {
        (0..3)
            .map(|i| &self.registers[0x0600 + i * 16..0x0610 + i * 16])
            .filter(|f| f[12] & 1 != 0)
            .map(|f| {
                (
                    u32::from_le_bytes(f[0..4].try_into().unwrap()),
                    u16::from_le_bytes([f[4], f[5]]) as usize,
                    u16::from_le_bytes([f[8], f[9]]) as usize,
                    f[11] == 2,
                )
            })
            .collect()
    }

    /// A logical read/write: outputs from the datagram, the slave's own work, inputs back.
    fn logical(&mut self, datagram: &mut Datagram) -> u16 {
        let start = datagram.address;
        let end = start + datagram.data.len() as u32;
        let fmmus = self.fmmus();
        let mut counter = 0;
        for &(logical, length, physical, _) in fmmus.iter().filter(|f| f.3) {
            let (from, to) = (logical.max(start), (logical + length as u32).min(end));
            if from < to {
                for l in from..to {
                    self.registers[physical + (l - logical) as usize] = datagram.data[(l - start) as usize];
                }
                counter += 2;
            }
        }
        // The slave's work: inputs are a status word and then the outputs echoed.
        if let Some((outputs, inputs)) = self.process {
            if self.registers[0x0130] & 0x0f >= 4 {
                let echoed: Vec<u8> = self.registers[outputs as usize..outputs as usize + 4].to_vec();
                self.registers[inputs as usize..inputs as usize + 2].copy_from_slice(&[0, 0]);
                self.registers[inputs as usize + 2..inputs as usize + 6].copy_from_slice(&echoed);
            }
        }
        if let Some((outputs, Some((inputs, bytes)), pattern)) = self.terminal {
            if self.registers[0x0130] & 0x0f >= 4 {
                for k in 0..bytes {
                    self.registers[inputs as usize + k] = match outputs {
                        Some((start, length)) if k < length => self.registers[start as usize + k],
                        _ => pattern.wrapping_add(k as u8),
                    };
                }
            }
        }
        for &(logical, length, physical, _) in fmmus.iter().filter(|f| !f.3) {
            let (from, to) = (logical.max(start), (logical + length as u32).min(end));
            if from < to {
                for l in from..to {
                    datagram.data[(l - start) as usize] = self.registers[physical + (l - logical) as usize];
                }
                counter += 1;
            }
        }
        counter
    }
}

/// The slaves in line order.
pub struct Line {
    pub slaves: Vec<Slave>,
}

impl Line {
    /// The lab's line: a BK1120 with KL terminals and an EK1100 (identities from Beckhoff's
    /// ESI files).
    pub fn lab() -> Self {
        Self {
            slaves: vec![
                Slave::modular(0x0000_0002, 0x0460_2c22, 0x0014_0001),
                Slave::coupler(0x0000_0002, 0x044c_2c52, 0x0011_0000),
            ],
        }
    }

    /// Passes one datagram along the line.
    fn pass(&mut self, datagram: &mut Datagram) {
        let mut adp = datagram.adp();
        let ado = datagram.ado();
        for slave in &mut self.slaves {
            if datagram.command == Command::Lrw {
                datagram.working_counter += slave.logical(datagram);
                continue;
            }
            let addressed = match datagram.command {
                Command::Aprd | Command::Apwr => {
                    let hit = adp == 0;
                    adp = adp.wrapping_add(1);
                    hit
                }
                Command::Fprd | Command::Fpwr => slave.station() == datagram.adp(),
                Command::Brd | Command::Bwr => true,
                Command::Lrw => false,
            };
            if !addressed {
                continue;
            }
            match datagram.command {
                Command::Aprd | Command::Fprd => slave.read(ado, &mut datagram.data),
                Command::Brd => {
                    // Every slave ORs its registers into the data.
                    let mut mine = vec![0u8; datagram.data.len()];
                    slave.read(ado, &mut mine);
                    for (d, m) in datagram.data.iter_mut().zip(mine) {
                        *d |= m;
                    }
                }
                Command::Apwr | Command::Fpwr | Command::Bwr => slave.write(ado, &datagram.data),
                Command::Lrw => {}
            }
            datagram.working_counter += 1;
        }
        if matches!(datagram.command, Command::Aprd | Command::Apwr) {
            datagram.address = u32::from(adp) | (u32::from(ado) << 16);
        }
    }
}

impl Link for Line {
    fn exchange(&mut self, sent: &[u8], _timeout: Duration) -> Result<Vec<u8>, String> {
        if self.slaves.is_empty() {
            return Err("no EtherCAT answer (is the line connected to this interface?)".into());
        }
        let mut datagrams = frame::decode(sent).ok_or("not an EtherCAT frame")?;
        for datagram in &mut datagrams {
            self.pass(datagram);
        }
        frame::encode(self.source(), &datagrams)
    }
}
