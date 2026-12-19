//! Running the line: from INIT through PREOP and SAFEOP to OP with the slaves' process data
//! mapped into one logical image, then one LRW datagram per cycle that writes the outputs and
//! reads the inputs of every slave on its way round.
//!
//! The logical image holds every slave's outputs first, in line order, then every slave's
//! inputs. The bus's process image (what the runtime sees) is the same: inputs and outputs in
//! line order, a slave without process data (an EK1100) taking no room. A terminal the project
//! describes (from its ESI) starts on a multiple of its alignment, so its words and double
//! words lie on addresses a program can name (%IW, %ID); the gap before it is padding.

use crate::frame::{Command, Datagram};
use crate::link::Link;
use crate::master::{self, Master, Slave, SyncManager, OP, PREOP, SAFEOP};
use std::time::Duration;

/// A device the project expects on the line, in order: its identity from the device catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expected {
    pub name: String,
    pub vendor_id: u32,
    pub product_code: u32,
    /// The terminals right after it on the line, in order (an EK1100's EL terminals), when the
    /// project lists them; empty: not checked, no alignment.
    pub terminals: Vec<Terminal>,
}

/// A terminal the project expects behind a coupler: its identity, the bytes of process data
/// its description gives, and where its data may start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Terminal {
    pub name: String,
    pub vendor_id: u32,
    pub product_code: u32,
    pub input_bytes: usize,
    pub output_bytes: usize,
    pub input_align: usize,
    pub output_align: usize,
}

/// The configured line, in OP.
pub struct Line {
    master: Master,
    pub slaves: Vec<Slave>,
    pub output_bytes: usize,
    pub input_bytes: usize,
    expected_wkc: u16,
    index: u8,
}

/// Checks that the expected devices are on the line in their order (other slaves, such as
/// EL terminals behind an EK1100, may sit between them), and the terminals a device lists right
/// after it. Gives each device's index in `slaves`.
pub fn check_line(slaves: &[Slave], expected: &[Expected]) -> Result<Vec<usize>, String> {
    let mut found_at = Vec::new();
    let mut from = 0;
    for device in expected {
        let found = slaves[from.min(slaves.len())..]
            .iter()
            .position(|s| s.vendor_id == device.vendor_id && s.product_code == device.product_code)
            .map(|k| from + k);
        if let Some(at) = found {
            for (n, terminal) in device.terminals.iter().enumerate() {
                match slaves.get(at + 1 + n) {
                    Some(s) if s.vendor_id == terminal.vendor_id && s.product_code == terminal.product_code => {}
                    Some(s) => {
                        return Err(format!(
                            "position {} behind {} should be {} (vendor 0x{:x}, product 0x{:08x}) but is 0x{:08x}/0x{:08x}",
                            n + 1,
                            device.name,
                            terminal.name,
                            terminal.vendor_id,
                            terminal.product_code,
                            s.vendor_id,
                            s.product_code
                        ))
                    }
                    None => {
                        return Err(format!(
                            "{} should have {} terminals behind it, the line ends after {}",
                            device.name,
                            device.terminals.len(),
                            n
                        ))
                    }
                }
            }
            found_at.push(at);
            from = at + 1 + device.terminals.len();
        }
        if found.is_none() {
            let line: Vec<String> = slaves
                .iter()
                .map(|s| format!("{}: 0x{:08x}/0x{:08x}", s.position, s.vendor_id, s.product_code))
                .collect();
            return Err(format!(
                "{} (vendor 0x{:x}, product 0x{:08x}) is not on the line in the project's order; the line has {}",
                device.name,
                device.vendor_id,
                device.product_code,
                if line.is_empty() { "no slaves".into() } else { line.join(", ") }
            ));
        }
    }
    Ok(found_at)
}

/// Where each slave's data lies in the bus's output and input images: in line order, each one
/// with data starting on a multiple of its alignment. Gives the images' sizes.
pub fn place(slaves: &mut [Slave]) -> (usize, usize) {
    let (mut out, mut inp) = (0usize, 0usize);
    let up = |at: usize, align: usize| at.div_ceil(align.max(1)) * align.max(1);
    let mut offsets = Vec::with_capacity(slaves.len());
    for slave in slaves.iter() {
        let o = if slave.output_bytes > 0 { up(out, slave.output_align) } else { out };
        let i = if slave.input_bytes > 0 { up(inp, slave.input_align) } else { inp };
        out = o + slave.output_bytes;
        inp = i + slave.input_bytes;
        offsets.push((o, i));
    }
    // Inputs follow the outputs in the logical image.
    for (slave, (o, i)) in slaves.iter_mut().zip(offsets) {
        slave.output_at = o;
        slave.input_at = out + i;
    }
    (out, inp)
}

fn fmmu(logical: usize, length: usize, physical: u16, write: bool) -> Vec<u8> {
    let mut bytes = (logical as u32).to_le_bytes().to_vec();
    bytes.extend_from_slice(&(length as u16).to_le_bytes());
    bytes.extend_from_slice(&[0, 7]);
    bytes.extend_from_slice(&physical.to_le_bytes());
    bytes.extend_from_slice(&[0, if write { 2 } else { 1 }, 1, 0, 0, 0]);
    bytes
}

fn sm(sm: &SyncManager, length: usize, default_control: u8) -> Vec<u8> {
    let control = if sm.control != 0 { sm.control } else { default_control };
    let mut bytes = sm.start.to_le_bytes().to_vec();
    bytes.extend_from_slice(&(length as u16).to_le_bytes());
    bytes.extend_from_slice(&[control, 0, u8::from(length > 0), 0]);
    bytes
}

impl Line {
    /// Finds the slaves, checks them against the project, maps their process data and takes
    /// them to OP.
    pub fn start(link: Box<dyn Link>, expected: &[Expected]) -> Result<Self, String> {
        let mut master = Master::new(link);
        let mut slaves = master.discover()?;
        let at = check_line(&slaves, expected)?;
        for slave in &mut slaves {
            master.request(slave.station, master::INIT, Duration::from_secs(3))?;
            master.prepare(slave)?;
            master.request(slave.station, PREOP, Duration::from_secs(3))?;
            // The PDO assignment over CoE; the SII's sync manager lengths otherwise.
            let (outputs, inputs) = if slave.coe {
                match (master.pdo_bytes(slave, 0x1c12), master.pdo_bytes(slave, 0x1c13)) {
                    (Ok(o), Ok(i)) => (o, i),
                    _ => sii_lengths(slave),
                }
            } else {
                sii_lengths(slave)
            };
            slave.output_bytes = if slave.sm_outputs.is_some() { outputs } else { 0 };
            slave.input_bytes = if slave.sm_inputs.is_some() { inputs } else { 0 };
        }
        // The terminals the project describes: the same amount of data, and their alignment.
        for (device, &index) in expected.iter().zip(&at) {
            for (n, terminal) in device.terminals.iter().enumerate() {
                let slave = &mut slaves[index + 1 + n];
                if (slave.input_bytes, slave.output_bytes) != (terminal.input_bytes, terminal.output_bytes) {
                    return Err(format!(
                        "{} (position {} behind {}) has {} input and {} output bytes, the project expects {} and {}",
                        terminal.name,
                        n + 1,
                        device.name,
                        slave.input_bytes,
                        slave.output_bytes,
                        terminal.input_bytes,
                        terminal.output_bytes
                    ));
                }
                slave.input_align = terminal.input_align.max(1);
                slave.output_align = terminal.output_align.max(1);
            }
        }
        let (output_bytes, input_bytes) = place(&mut slaves);
        if output_bytes + input_bytes > crate::frame::MAX_DATA {
            return Err(format!(
                "{output_bytes} + {input_bytes} bytes of process data do not fit one frame"
            ));
        }
        let mut expected_wkc = 0;
        for slave in &mut slaves {
            let mut sms = Vec::new();
            let mut fmmus = Vec::new();
            if let Some(out) = slave.sm_outputs.filter(|_| slave.output_bytes > 0) {
                sms.push((out.number, sm(&out, slave.output_bytes, 0x64)));
                fmmus.extend(fmmu(slave.output_at, slave.output_bytes, out.start, true));
                expected_wkc += 2;
            }
            if let Some(inp) = slave.sm_inputs.filter(|_| slave.input_bytes > 0) {
                sms.push((inp.number, sm(&inp, slave.input_bytes, 0x20)));
                fmmus.extend(fmmu(slave.input_at, slave.input_bytes, inp.start, false));
                expected_wkc += 1;
            }
            for (number, bytes) in sms {
                master.write(slave.station, 0x0800 + number * 8, bytes)?;
            }
            if !fmmus.is_empty() {
                master.write(slave.station, 0x0600, fmmus)?;
            }
        }
        let mut line = Self {
            master,
            slaves,
            output_bytes,
            input_bytes,
            expected_wkc,
            index: 0x80,
        };
        let stations: Vec<u16> = line.slaves.iter().map(|s| s.station).collect();
        for station in &stations {
            line.master.request(*station, SAFEOP, Duration::from_secs(5))?;
        }
        // Valid outputs before OP: the slaves' watchdogs must see process data first.
        let zeros = vec![0u8; line.output_bytes];
        for _ in 0..10 {
            line.exchange(&zeros)?;
        }
        for station in &stations {
            line.master.write(*station, 0x0120, vec![OP, 0])?;
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            line.exchange(&zeros)?;
            let mut all = true;
            for station in &stations {
                let status = line.master.state(*station)?;
                if status & 0x10 != 0 {
                    return Err(format!(
                        "slave 0x{station:04x} refused OP ({})",
                        master::state_name(status)
                    ));
                }
                all &= status & 0x0f == OP;
            }
            if all {
                return Ok(line);
            }
            if std::time::Instant::now() > deadline {
                return Err("the line did not reach OP".into());
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// One cycle: writes `outputs` (the bus's output image) and returns the inputs, with
    /// whether every slave took part (the working counter).
    pub fn exchange(&mut self, outputs: &[u8]) -> Result<(Vec<u8>, bool), String> {
        let mut data = vec![0u8; self.output_bytes + self.input_bytes];
        let n = outputs.len().min(self.output_bytes);
        data[..n].copy_from_slice(&outputs[..n]);
        self.index = if self.index == 0xff { 0x80 } else { self.index + 1 };
        let datagram = Datagram {
            command: Command::Lrw,
            index: self.index,
            address: 0,
            data,
            working_counter: 0,
        };
        let back = self.master.send(vec![datagram])?.remove(0);
        Ok((
            back.data[self.output_bytes..].to_vec(),
            back.working_counter == self.expected_wkc,
        ))
    }

    /// Every slave's state.
    #[cfg(test)]
    pub fn states(&mut self) -> Result<Vec<(u16, u8)>, String> {
        let stations: Vec<u16> = self.slaves.iter().map(|s| s.station).collect();
        stations
            .into_iter()
            .map(|station| Ok((station, self.master.state(station)?)))
            .collect()
    }

    /// Back to INIT (outputs off: the slaves leave OP), at the end.
    pub fn stop(&mut self) {
        let stations: Vec<u16> = self.slaves.iter().map(|s| s.station).collect();
        for station in stations {
            let _ = self.master.request(station, master::INIT, Duration::from_millis(500));
        }
    }
}

fn sii_lengths(slave: &Slave) -> (usize, usize) {
    (
        slave.sm_outputs.map_or(0, |s| s.length as usize),
        slave.sm_inputs.map_or(0, |s| s.length as usize),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim;

    fn bk1120() -> Expected {
        Expected { name: "BK1".into(), vendor_id: 2, product_code: 0x0460_2c22, terminals: vec![] }
    }

    #[test]
    fn the_line_reaches_op_and_exchanges_process_data() {
        let mut line = Line::start(Box::new(sim::Line::lab()), &[bk1120()]).unwrap();
        assert_eq!((line.output_bytes, line.input_bytes), (4, 6));
        assert_eq!(line.slaves[1].output_bytes + line.slaves[1].input_bytes, 0, "EK1100 has none");
        assert!(line.states().unwrap().iter().all(|(_, s)| *s == OP));
        // The simulated BK1120 echoes its outputs into its inputs after a status word.
        let (inputs, complete) = line.exchange(&[1, 2, 3, 4]).unwrap();
        assert!(complete);
        assert_eq!(inputs, [0, 0, 1, 2, 3, 4]);
        line.stop();
        assert!(line.states().unwrap().iter().all(|(_, s)| *s == master::INIT));
    }

    fn terminal(name: &str, product_code: u32, inputs: usize, outputs: usize, align: usize) -> Terminal {
        Terminal {
            name: name.into(),
            vendor_id: 2,
            product_code,
            input_bytes: inputs,
            output_bytes: outputs,
            input_align: align,
            output_align: align,
        }
    }

    /// Driver 0.2.0: EL terminals behind an EK1100, as the project describes them from their ESI:
    /// a terminal without a mailbox has its data on SM0/SM1, each starts on its alignment, and a
    /// line that differs is refused with what is where.
    #[test]
    fn terminals_behind_a_coupler_are_checked_and_aligned() {
        let line = || {
            let mut line = sim::Line::lab();
            line.slaves.push(sim::Slave::terminal(2, 0x03f0_3052, 1, 0, 0x10)); // EL1008
            line.slaves.push(sim::Slave::terminal(2, 0x0bf6_3052, 8, 0, 0x20)); // like an EL3062
            line.slaves.push(sim::Slave::terminal(2, 0x07d8_3052, 0, 1, 0)); // EL2008
            line.slaves.push(sim::Slave::terminal(2, 0x1234_3052, 2, 2, 0)); // in and out
            Box::new(line)
        };
        let ek1100 = |terminals| Expected { name: "EK1".into(), vendor_id: 2, product_code: 0x044c_2c52, terminals };
        let described = vec![
            terminal("EL1008", 0x03f0_3052, 1, 0, 1),
            terminal("EL3062", 0x0bf6_3052, 8, 0, 2),
            terminal("EL2008", 0x07d8_3052, 0, 1, 1),
            terminal("EL9999", 0x1234_3052, 2, 2, 2),
        ];
        let mut started = Line::start(line(), &[bk1120(), ek1100(described.clone())]).unwrap();
        // Inputs: BK1120 0..6, EL1008 6, EL3062 from 8 (7 is padding), the last one from 16.
        // Outputs: BK1120 0..4, EL2008 4, the last one from 6 (5 is padding).
        assert_eq!((started.output_bytes, started.input_bytes), (8, 18));
        let (inputs, complete) = started.exchange(&[1, 2, 3, 4, 0x55, 0, 7, 8]).unwrap();
        assert!(complete, "every slave took part");
        assert_eq!(inputs[6], 0x10);
        assert_eq!(inputs[7], 0, "padding");
        assert_eq!(&inputs[8..16], &[0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27]);
        assert_eq!(&inputs[16..18], &[7, 8], "its outputs from byte 6 came back");
        started.stop();
        // Another terminal where the project has the EL3062, or one with other data, is refused.
        let mut wrong = described.clone();
        wrong[1].product_code = 0x0bf4_3052;
        let error = Line::start(line(), &[bk1120(), ek1100(wrong)]).err().unwrap();
        assert!(error.contains("position 2 behind EK1") && error.contains("EL3062"), "{error}");
        let mut bigger = described.clone();
        bigger[0].input_bytes = 2;
        let error = Line::start(line(), &[bk1120(), ek1100(bigger)]).err().unwrap();
        assert!(error.contains("EL1008") && error.contains("expects 2"), "{error}");
        let mut more = described;
        more.push(terminal("EL1008", 0x03f0_3052, 1, 0, 1));
        let error = Line::start(line(), &[bk1120(), ek1100(more)]).err().unwrap();
        assert!(error.contains("should have 5 terminals"), "{error}");
    }

    #[test]
    fn a_line_that_differs_from_the_project_is_refused_before_anything_starts() {
        let ek1100 = Expected { name: "EK1".into(), vendor_id: 2, product_code: 0x044c_2c52, terminals: vec![] };
        // In order (other slaves between are fine), but not the other way round.
        assert!(Line::start(Box::new(sim::Line::lab()), &[bk1120(), ek1100.clone()]).is_ok());
        let error = Line::start(Box::new(sim::Line::lab()), &[ek1100, bk1120()]).err().unwrap();
        assert!(error.contains("BK1 ") && error.contains("0x04602c22"), "{error}");
    }
}
