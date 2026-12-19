//! The WAGO MP-Bus library (`libraries/wago-mpbus`), FB_MPBUS, against a simulated 750-643
//! that follows the module manual: toggle handshake with DR/DA in C1/S1, every message split
//! into two packets (DPID 0 and 1) with a shared transaction number in the last byte, and
//! replies with the message code of the request. Each test scan is followed by one simulated
//! bus cycle.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::io::{SimulatedHandle, SimulatedIo};
use procerion_runtime::native::NativeProgram;
use procerion_runtime::program::Program;
use procerion_runtime::scan::Scanner;
use procerion_runtime::toolchain::{Cxx, TaskSettings, Toolchain};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

const LIBRARY: &str = "../../libraries/wago-mpbus/0.1.0/FB_MPBUS.st";
/// 0.3.0 takes its times as TIME (Timeout, CycleTime) instead of REAL seconds.
const LIBRARY_0_3_0: &str = "../../libraries/wago-mpbus/0.3.0/FB_MPBUS.st";
const TIMES_0_1_0: &str = "TimeoutS := 1.0, CycleTimeS := 0.01";
const TIMES_0_3_0: &str = "Timeout := T#1s, CycleTime := T#10ms";

/// Module at %IB0/%QB0. Message code in %IB16, request bytes in %IB17..26, Execute at %IX27.0.
const MAIN: &str = "PROGRAM Main
VAR
    MpIn AT %IB0 : ARRAY[0..7] OF BYTE;
    MpOut AT %QB0 : ARRAY[0..7] OF BYTE;
    CodeIn AT %IB16 : BYTE;
    DataIn AT %IB17 : ARRAY[0..9] OF BYTE;
    Go AT %IX27.0 : BOOL;
    Mp : FB_MPBUS;
    DoneCount : INT := 0;
END_VAR
Mp(Inputs := MpIn, Outputs := MpOut, Enable := TRUE, Execute := Go,
    MsgCode := BYTE_TO_INT(CodeIn), TxData := DataIn, TimeoutS := 1.0, CycleTimeS := 0.01);
IF Mp.Done THEN
    DoneCount := DoneCount + 1;
END_IF;
END_PROGRAM
";

/// One packet the module has received or will send: DPID, message code, ERR, D0..D5.
#[derive(Clone, Debug, PartialEq)]
struct Packet {
    dpid: bool,
    code: u8,
    err: bool,
    data: [u8; 6],
}

/// A 750-643 as the manual describes it, seen from the K-bus.
struct Module {
    /// S1.DA: copy of the last C1.DR taken.
    da: bool,
    /// S1.DR: toggled for each new input packet.
    dr: bool,
    received: Vec<Packet>,
    outgoing: VecDeque<Packet>,
    current: Option<Packet>,
    /// Reply delay in bus cycles (MP-Bus is slow).
    delay: u32,
    pending: Option<(u32, Vec<Packet>)>,
    supply_missing: bool,
    /// A TNO the module uses for its replies.
    tno: u8,
}

impl Module {
    fn new() -> Self {
        Self {
            da: false,
            dr: false,
            received: Vec::new(),
            outgoing: VecDeque::new(),
            current: None,
            delay: 3,
            pending: None,
            supply_missing: true,
            tno: 100,
        }
    }

    fn reply(&mut self, code: u8, err: bool, payload: [u8; 10]) -> Vec<Packet> {
        self.tno = if self.tno == 255 { 1 } else { self.tno + 1 };
        let packet = |dpid: bool, part: &[u8]| {
            let mut data = [0; 6];
            data[..5].copy_from_slice(part);
            data[5] = self.tno;
            Packet {
                dpid,
                code,
                err,
                data,
            }
        };
        vec![packet(false, &payload[..5]), packet(true, &payload[5..])]
    }

    /// A complete request (both packets) and the module's answer.
    fn answer(&mut self, first: &Packet, second: &Packet) -> Vec<Packet> {
        let mut request = [0; 10];
        request[..5].copy_from_slice(&first.data[..5]);
        request[5..].copy_from_slice(&second.data[..5]);
        match first.code {
            1 => self.reply(1, false, [0; 10]),
            2 => {
                // Module test: the bytes come back.
                let mut payload = [0; 10];
                payload[0] = request[0];
                payload[1..5].copy_from_slice(&request[1..5]);
                payload[5..9].copy_from_slice(&request[5..9]);
                self.reply(2, false, payload)
            }
            3 => self.reply(3, false, [0; 10]),
            4 => {
                // No device answers at start byte 0x05: error 7, extended status 1.
                let mut payload = [0; 10];
                payload[0] = 7;
                payload[1] = 1;
                self.reply(4, true, payload)
            }
            5 => {
                let mut payload = [0; 10];
                payload[0] = request[1];
                payload[1..5].copy_from_slice(&[0xA1, 0xA2, 0xA3, 0xA4]);
                payload[5..8].copy_from_slice(&[0xB1, 0xB2, 0xB3]);
                self.reply(5, false, payload)
            }
            code => self.reply(code, false, [0; 10]),
        }
    }

    fn cycle(&mut self, io: &SimulatedHandle) {
        let out = io.output_bytes(0, 8);
        let (c0, c1) = (out[0], out[1]);
        // Output packet taken when C1.DR differs from S1.DA.
        if (c1 & 1 != 0) != self.da {
            let mut data = [0; 6];
            data.copy_from_slice(&out[2..8]);
            let packet = Packet {
                dpid: c0 & 0x10 != 0,
                code: c1 >> 4,
                err: false,
                data,
            };
            self.da = !self.da;
            if packet.dpid {
                let first = self.received.last().cloned();
                if let Some(first) = first.filter(|f| !f.dpid && f.data[5] == packet.data[5]) {
                    let answer = self.answer(&first, &packet);
                    self.pending = Some((self.delay, answer));
                }
            }
            self.received.push(packet);
        }
        if let Some((left, answer)) = self.pending.take() {
            if left == 0 {
                self.outgoing.extend(answer);
            } else {
                self.pending = Some((left - 1, answer));
            }
        }
        // Next input packet once the controller has taken the current one (C1.DA = S1.DR).
        if (c1 & 2 != 0) == self.dr {
            if let Some(next) = self.outgoing.pop_front() {
                self.current = Some(next);
                self.dr = !self.dr;
            }
        }
        let mut image = [0u8; 8];
        let mut s0 = (self.supply_missing as u8) << 2;
        let mut s1 = (self.da as u8) | (self.dr as u8) << 1;
        if let Some(p) = &self.current {
            s0 |= (p.dpid as u8) << 4;
            s1 |= (p.err as u8) << 3 | p.code << 4;
            image[2..8].copy_from_slice(&p.data);
        }
        image[0] = s0;
        image[1] = s1;
        io.set_input_bytes(0, &image);
    }
}

fn toolchain() -> Option<Toolchain> {
    let strucpp = PathBuf::from(std::env::var_os("PROCERION_COMPILER")?);
    let cxx = Cxx::from_environment()?;
    Some(Toolchain {
        node: "node".into(),
        strucpp,
        scripts: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts"),
        cxx,
    })
}

fn read(program: &dyn Program, path: &str) -> Vec<u8> {
    let variable = program
        .variable(path)
        .unwrap_or_else(|| panic!("no variable {path}"));
    program.read(variable)
}

fn int(program: &dyn Program, path: &str) -> i16 {
    i16::from_le_bytes(read(program, path)[..2].try_into().unwrap())
}

fn flag(program: &dyn Program, path: &str) -> bool {
    read(program, path)[0] != 0
}

fn rx(program: &dyn Program) -> Vec<u8> {
    (0..10)
        .map(|i| read(program, &format!("MAININSTANCE.MP.RXDATA[{i}]"))[0])
        .collect()
}

struct Rig {
    scanner: Scanner,
    io: SimulatedHandle,
    module: Module,
}

impl Rig {
    fn scan(&mut self, n: usize) {
        for _ in 0..n {
            self.scanner.scan();
            self.module.cycle(&self.io);
        }
    }

    /// Sends one request; returns after Done or after `limit` scans.
    fn request(&mut self, code: u8, data: &[u8], limit: usize) -> bool {
        self.io.set_input_bit(27, 0, false);
        self.scan(1);
        let mut bytes = [0u8; 11];
        bytes[0] = code;
        bytes[1..1 + data.len()].copy_from_slice(data);
        self.io.set_input_bytes(16, &bytes);
        self.io.set_input_bit(27, 0, true);
        let before = int(self.scanner.program(), "MAININSTANCE.DONECOUNT");
        for _ in 0..limit {
            self.scan(1);
            self.io.set_input_bit(27, 0, false);
            if int(self.scanner.program(), "MAININSTANCE.DONECOUNT") > before {
                return true;
            }
        }
        false
    }
}

#[test]
fn the_mpbus_block_initializes_and_exchanges_split_messages() {
    exchange(LIBRARY, TIMES_0_1_0);
}

#[test]
fn the_mpbus_block_0_3_0_with_time_inputs_behaves_the_same() {
    exchange(LIBRARY_0_3_0, TIMES_0_3_0);
}

fn exchange(library: &str, times: &str) {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let mut source =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(library)).unwrap();
    source.push('\n');
    let main = MAIN.replace(TIMES_0_1_0, times);
    assert!(main.contains(times));
    source += &main;
    let path = dir.path().join("Main.st");
    std::fs::write(&path, source).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap();
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    let (io, handle) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let mut rig = Rig {
        scanner,
        io: handle,
        module: Module::new(),
    };

    // Not ready before INIT is confirmed; executing then reports ErrorId 4.
    rig.scan(1);
    assert!(!flag(rig.scanner.program(), "MAININSTANCE.MP.READY"));
    rig.scan(20);
    let p = rig.scanner.program();
    assert!(flag(p, "MAININSTANCE.MP.READY"));
    assert_eq!(int(p, "MAININSTANCE.MP.STATE"), 2);
    assert!(flag(p, "MAININSTANCE.MP.SUPPLYMISSING"));
    // INIT: two packets, code 1, DPID 0 then 1, the same TNO 1.
    let init = &rig.module.received;
    assert_eq!(init.len(), 2);
    assert_eq!((init[0].code, init[0].dpid, init[0].data[5]), (1, false, 1));
    assert_eq!((init[1].code, init[1].dpid, init[1].data[5]), (1, true, 1));

    // Module test with 8 bytes: split 4 + 4, echoed back.
    assert!(rig.request(2, &[8, 1, 2, 3, 4, 5, 6, 7, 8], 100));
    let p = rig.scanner.program();
    assert!(!flag(p, "MAININSTANCE.MP.ERROR"));
    assert_eq!(int(p, "MAININSTANCE.MP.RESPONSECODE"), 2);
    assert_eq!(rx(p), vec![8, 1, 2, 3, 4, 5, 6, 7, 8, 0]);
    let sent = &rig.module.received[2..4];
    assert_eq!(&sent[0].data, &[8, 1, 2, 3, 4, 2]);
    assert_eq!(&sent[1].data, &[5, 6, 7, 8, 0, 2]);

    // COM_T2: the reply starts with the command byte sent.
    assert!(rig.request(5, &[0x05, 0x29, 0x10], 100));
    let p = rig.scanner.program();
    assert_eq!(
        rx(p),
        vec![0x29, 0xA1, 0xA2, 0xA3, 0xA4, 0xB1, 0xB2, 0xB3, 0, 0]
    );
    assert_eq!(rig.module.received[4].data[5], 3);

    // COM_T1 with an error reply: ErrorId 3, error number and extended status in RxData.
    assert!(rig.request(4, &[0x05, 0x01], 100));
    let p = rig.scanner.program();
    assert!(flag(p, "MAININSTANCE.MP.ERROR"));
    assert!(flag(p, "MAININSTANCE.MP.RESPONSEERROR"));
    assert_eq!(int(p, "MAININSTANCE.MP.ERRORID"), 3);
    assert_eq!(&rx(p)[..2], &[7, 1]);

    // Invalid message code and invalid test length.
    assert!(!rig.request(1, &[], 3));
    assert_eq!(int(rig.scanner.program(), "MAININSTANCE.MP.ERRORID"), 1);
    assert!(!rig.request(2, &[9], 3));
    assert_eq!(int(rig.scanner.program(), "MAININSTANCE.MP.ERRORID"), 6);

    // No reply: timeout after TimeoutS (1 s = 100 scans), then Ready again.
    rig.module.delay = 10_000;
    assert!(!rig.request(3, &[0x00, 0x01], 150));
    let p = rig.scanner.program();
    assert_eq!(int(p, "MAININSTANCE.MP.ERRORID"), 2);
    assert_eq!(int(p, "MAININSTANCE.MP.STATE"), 2);
    assert!(!flag(p, "MAININSTANCE.MP.BUSY"));
}
