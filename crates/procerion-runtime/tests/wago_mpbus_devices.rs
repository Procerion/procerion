//! The WAGO MP-Bus library 0.4.0 (`libraries/wago-mpbus/0.4.0`): FB_MPBUS_MASTER with the
//! VAV, CAV, damper and command blocks against a simulated 750-643 with simulated Belimo
//! devices behind it. The module side follows `wago_mpbus.rs` (toggle handshake, two packets
//! per message, shared transaction number); a COM_T2 reply carries the command byte sent in
//! R[0], the device's start byte in R[1] (bit 7: device error, number in R[2]) and the values
//! from R[2], high byte first.
//!
//! The command fields the blocks send are checked against the examples in the library README.
//! Needs the tools like `tests/strucpp.rs`, so it is
//! skipped unless `PROCERION_COMPILER` and `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::io::{SimulatedHandle, SimulatedIo};
use procerion_runtime::native::NativeProgram;
use procerion_runtime::program::Program;
use procerion_runtime::scan::Scanner;
use procerion_runtime::toolchain::{Cxx, TaskSettings, Toolchain};
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};

const LIBRARY: &str = "../../libraries/wago-mpbus/0.4.0";
const FILES: [&str; 7] = [
    "FB_MPBUS.st",
    "FB_MPBUS_MASTER.st",
    "FB_MPBUS_COMMAND.st",
    "FB_MPBUS_VAV.st",
    "FB_MPBUS_CAV.st",
    "FB_MPBUS_DAMPER.st",
    "FB_MPBUS_ADDRESS.st",
];

/// Module at %IB0/%QB0. SetLimits %IX40.0, ManualOpen %IX40.1, command Execute %IX40.2,
/// command address %IB41, VAV Reset %IX40.3; addressing Execute %IX40.4, mode %IB42,
/// address %IB43.
const MAIN: &str = "PROGRAM Main
VAR
    MpIn AT %IB0 : ARRAY[0..7] OF BYTE;
    MpOut AT %QB0 : ARRAY[0..7] OF BYTE;
    SetLimits AT %IX40.0 : BOOL;
    Open AT %IX40.1 : BOOL;
    Go AT %IX40.2 : BOOL;
    ResetVav AT %IX40.3 : BOOL;
    CommandAddress AT %IB41 : BYTE;
    Learn AT %IX40.4 : BOOL;
    AddrMode AT %IB42 : BYTE;
    AddrTarget AT %IB43 : BYTE;
    A : FB_MPBUS_ADDRESS;
    Sn : ARRAY[0..6] OF BYTE;
    AddrDone : INT := 0;
    M : FB_MPBUS_MASTER;
    V : FB_MPBUS_VAV;
    C : FB_MPBUS_CAV;
    D : FB_MPBUS_DAMPER;
    K : FB_MPBUS_COMMAND;
    Done : INT := 0;
END_VAR
M(Inputs := MpIn, Outputs := MpOut, Enable := TRUE, Timeout := T#1s, CycleTime := T#10ms);
V(Master := M, Enable := TRUE, Address := 1, PollTime := T#1s, AirVolume := 50.0,
    MinAirVolume := 20.0, MaxAirVolume := 60.0, SetLimits := SetLimits, ManualOpen := Open,
    Reset := ResetVav);
D(Master := M, Enable := TRUE, Address := 3, PollTime := T#1s, Setpoint := 25.0);
C(Master := M, Enable := TRUE, Address := 5, PollTime := T#1s, Step := 2);
K(Master := M, Execute := Go, Address := BYTE_TO_INT(CommandAddress), Command := 16#32);
IF K.Done THEN
    Done := Done + 1;
END_IF;
Sn[0] := 16#11; Sn[1] := 16#22; Sn[2] := 16#33; Sn[3] := 16#44; Sn[4] := 16#55; Sn[5] := 16#66; Sn[6] := 16#77;
A(Master := M, Execute := Learn, Mode := BYTE_TO_INT(AddrMode), Address := BYTE_TO_INT(AddrTarget),
    LearnTime := T#2m, SerialNumber := Sn);
IF A.Done THEN
    AddrDone := AddrDone + 1;
END_IF;
END_PROGRAM
";

#[derive(Clone, Debug, PartialEq)]
struct Packet {
    dpid: bool,
    code: u8,
    err: bool,
    data: [u8; 6],
}

/// A Belimo device as the blocks see it: answers by command number.
#[derive(Default)]
struct Device {
    position: u16,
    flow: u16,
    vnom: u16,
    limits: [u16; 3],
    flags: u8,
    setpoint: Option<u16>,
    override_mode: Option<u8>,
    resets: u32,
    /// Answer every command with a device error (start byte bit 7) and this number.
    fault: Option<u8>,
}

struct Module {
    da: bool,
    dr: bool,
    received: Vec<Packet>,
    outgoing: VecDeque<Packet>,
    current: Option<Packet>,
    pending: Option<(u32, Vec<Packet>)>,
    tno: u8,
    devices: BTreeMap<u8, Device>,
    /// Every command field sent, as the module received it (start byte first).
    fields: Vec<Vec<u8>>,
    /// Every function macro request (message code 6), all ten bytes.
    macros: Vec<Vec<u8>>,
}

fn word(value: u16) -> [u8; 2] {
    value.to_be_bytes()
}

impl Module {
    fn new() -> Self {
        let mut devices = BTreeMap::new();
        devices.insert(
            1,
            Device {
                position: 4250,
                flow: 4000,
                vnom: 1000,
                limits: [2000, 5000, 8000],
                flags: 0b101,
                ..Default::default()
            },
        );
        devices.insert(
            3,
            Device {
                position: 2500,
                ..Default::default()
            },
        );
        devices.insert(
            5,
            Device {
                position: 5000,
                flow: 5000,
                vnom: 600,
                limits: [3000, 4500, 6000],
                ..Default::default()
            },
        );
        devices.insert(
            7,
            Device {
                fault: Some(12),
                ..Default::default()
            },
        );
        Self {
            da: false,
            dr: false,
            received: Vec::new(),
            outgoing: VecDeque::new(),
            current: None,
            pending: None,
            tno: 100,
            devices,
            fields: Vec::new(),
            macros: Vec::new(),
        }
    }

    fn reply(&mut self, code: u8, err: bool, payload: [u8; 10]) -> Vec<Packet> {
        self.tno = if self.tno == 255 { 1 } else { self.tno + 1 };
        let packet = |dpid: bool, part: &[u8]| {
            let mut data = [0; 6];
            data[..5].copy_from_slice(part);
            data[5] = self.tno;
            Packet { dpid, code, err, data }
        };
        vec![packet(false, &payload[..5]), packet(true, &payload[5..])]
    }

    /// The device's answer to a command field (COM_T2).
    fn device_answer(&mut self, field: &[u8]) -> (bool, [u8; 10]) {
        let start = field[0];
        let length = (start >> 4) & 7;
        let address = (((start >> 2) & 3) | ((start >> 7) & 1) << 2) + 1;
        let command = field[1];
        let params = &field[2..1 + length as usize];
        let mut r = [0u8; 10];
        r[0] = command;
        r[1] = 0x10 | ((address - 1) & 3) << 2;
        let Some(device) = self.devices.get_mut(&address) else {
            // No device at this address: the module's error 254.
            r[0] = 254;
            return (true, r);
        };
        if let Some(number) = device.fault {
            r[1] |= 0x80;
            r[2] = number;
            return (false, r);
        }
        let read = |value: u16, r: &mut [u8; 10]| r[2..4].copy_from_slice(&word(value));
        match command {
            37 => device.setpoint = Some(u16::from_be_bytes([params[0], params[1]])),
            41 => read(device.position, &mut r),
            57 => read(device.flow, &mut r),
            30 => read(device.vnom, &mut r),
            59 => {
                for (i, value) in device.limits.iter().enumerate() {
                    r[2 + 2 * i..4 + 2 * i].copy_from_slice(&word(*value));
                }
            }
            61 => {
                for i in 0..3 {
                    device.limits[i] = u16::from_be_bytes([params[2 * i], params[2 * i + 1]]);
                }
            }
            14 => device.override_mode = Some(params[0]),
            26 => r[2] = device.flags,
            29 => {
                device.resets += 1;
                device.flags = 0;
            }
            50 => r[2..6].copy_from_slice(&[0x12, 0x34, 0x56, 0x78]),
            _ => {}
        }
        (false, r)
    }

    fn answer(&mut self, first: &Packet, second: &Packet) -> Vec<Packet> {
        let mut request = [0; 10];
        request[..5].copy_from_slice(&first.data[..5]);
        request[5..].copy_from_slice(&second.data[..5]);
        match first.code {
            1 => self.reply(1, false, [0; 10]),
            5 => {
                self.fields.push(request[..8].to_vec());
                let (err, payload) = self.device_answer(&request[..8]);
                self.reply(5, err, payload)
            }
            6 => {
                // Addressing macros: 1 learn (a device "presses its button"), 2 by serial
                // number. The addressed device then answers on its new address.
                self.macros.push(request.to_vec());
                let address = request[1];
                let a = address.wrapping_sub(1);
                let start = ((a & 3) << 2) | ((a & 4) << 5);
                let serial: [u8; 7] = if request[0] == 2 {
                    request[2..9].try_into().unwrap()
                } else {
                    [1, 2, 3, 4, 5, 6, 7]
                };
                self.devices.insert(address, Device { position: 1234, ..Default::default() });
                let mut payload = [0; 10];
                payload[0] = request[0];
                payload[1] = start;
                payload[2..9].copy_from_slice(&serial);
                self.reply(6, false, payload)
            }
            code => self.reply(code, false, [0; 10]),
        }
    }

    fn cycle(&mut self, io: &SimulatedHandle) {
        let out = io.output_bytes(0, 8);
        let (c0, c1) = (out[0], out[1]);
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
                    self.pending = Some((3, answer));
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
        if (c1 & 2 != 0) == self.dr {
            if let Some(next) = self.outgoing.pop_front() {
                self.current = Some(next);
                self.dr = !self.dr;
            }
        }
        let mut image = [0u8; 8];
        let mut s0 = 0u8;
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

    /// The command fields sent to `address` with `command`.
    fn sent(&self, address: u8, command: u8) -> Vec<&Vec<u8>> {
        self.fields
            .iter()
            .filter(|f| {
                (((f[0] >> 2) & 3) | ((f[0] >> 7) & 1) << 2) + 1 == address && f[1] == command
            })
            .collect()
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

fn real(program: &dyn Program, path: &str) -> f32 {
    f32::from_le_bytes(read(program, path)[..4].try_into().unwrap())
}

fn flag(program: &dyn Program, path: &str) -> bool {
    read(program, path)[0] != 0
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
    fn program(&self) -> &dyn Program {
        self.scanner.program()
    }
}

#[test]
fn vav_cav_damper_and_command_blocks_share_one_master() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(LIBRARY);
    let mut source = String::new();
    for file in FILES {
        source += &std::fs::read_to_string(root.join(file)).unwrap();
        source.push('\n');
    }
    source += MAIN;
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

    // Two seconds: INIT, the first reads and one full poll cycle of every block.
    rig.scan(200);
    let p = rig.program();
    assert!(flag(p, "MAININSTANCE.M.READY"));
    assert!(flag(p, "MAININSTANCE.V.READY"), "VAV error {}", int(p, "MAININSTANCE.V.ERRORID"));
    assert_eq!(real(p, "MAININSTANCE.V.POSITION"), 42.5);
    assert_eq!(real(p, "MAININSTANCE.V.AIRVOLUMEPCT"), 40.0);
    assert_eq!(real(p, "MAININSTANCE.V.VNOM"), 1000.0);
    assert_eq!(real(p, "MAININSTANCE.V.AIRVOLUMEM3H"), 400.0);
    assert_eq!(real(p, "MAININSTANCE.V.VMIN"), 20.0);
    assert_eq!(real(p, "MAININSTANCE.V.VMAX"), 80.0);
    assert!(flag(p, "MAININSTANCE.V.HUNTING"));
    assert!(!flag(p, "MAININSTANCE.V.CONTROLRANGEINCREASED"));
    assert!(flag(p, "MAININSTANCE.V.MECHANICALOVERLOAD"));
    // Command fields as in the reference: set 50 % at address 1 is 30 25 13 88.
    let m = &rig.module;
    assert_eq!(m.sent(1, 37)[0][..4], [0x30, 0x25, 0x13, 0x88]);
    assert_eq!(m.sent(1, 41)[0][..2], [0x10, 0x29]);
    assert_eq!(m.sent(1, 57)[0][..2], [0x10, 0x39]);
    assert_eq!(m.sent(1, 30)[0][..2], [0x10, 0x1E]);
    assert_eq!(m.sent(1, 59)[0][..2], [0x10, 0x3B]);
    assert_eq!(m.sent(1, 26)[0][..2], [0x10, 0x1A]);
    assert_eq!(m.sent(1, 14)[0][..3], [0x20, 0x0E, 0x00]);
    assert_eq!(m.devices[&1].setpoint, Some(5000));
    // The damper at address 3 (start byte 18/38) and the CAV at address 5 (bit 7: 90/B0).
    assert!(flag(p, "MAININSTANCE.D.READY"));
    assert_eq!(real(p, "MAININSTANCE.D.POSITION"), 25.0);
    assert_eq!(m.sent(3, 37)[0][..4], [0x38, 0x25, 0x09, 0xC4]);
    assert_eq!(m.sent(3, 41)[0][..2], [0x18, 0x29]);
    assert!(m.sent(3, 57).is_empty() && m.sent(3, 30).is_empty());
    assert!(flag(p, "MAININSTANCE.C.READY"));
    assert_eq!(m.sent(5, 37)[0][..4], [0xB0, 0x25, 0x13, 0x88]);
    assert_eq!(m.sent(5, 41)[0][..2], [0x90, 0x29]);
    assert_eq!(real(p, "MAININSTANCE.C.AIRVOLUMEM3H"), 300.0);

    // Limits 20/60 %: 70 3D 07 D0 0F A0 17 70, then read back.
    rig.io.set_input_bit(40, 0, true);
    rig.scan(150);
    rig.io.set_input_bit(40, 0, false);
    assert_eq!(
        rig.module.sent(1, 61)[0][..],
        [0x70, 0x3D, 0x07, 0xD0, 0x0F, 0xA0, 0x17, 0x70]
    );
    assert_eq!(rig.module.devices[&1].limits, [2000, 4000, 6000]);
    assert_eq!(real(rig.program(), "MAININSTANCE.V.VMAX"), 60.0);

    // Override open: 20 0E 01; reset error state: 20 1D FF.
    rig.io.set_input_bit(40, 1, true);
    rig.io.set_input_bit(40, 3, true);
    rig.scan(150);
    assert_eq!(rig.module.devices[&1].override_mode, Some(1));
    assert_eq!(rig.module.sent(1, 29)[0][..3], [0x20, 0x1D, 0xFF]);
    assert_eq!(rig.module.devices[&1].resets, 1);
    rig.scan(150);
    assert!(!flag(rig.program(), "MAININSTANCE.V.HUNTING"));

    // The command block: serial number from address 1; no device at 6 (module error 254);
    // a device error at 7 (ErrorId 7, number 12); address 9 refused.
    let command = |rig: &mut Rig, address: u8| {
        rig.io.set_input_bytes(41, &[address]);
        let before = int(rig.program(), "MAININSTANCE.DONE");
        rig.io.set_input_bit(40, 2, true);
        for _ in 0..300 {
            rig.scan(1);
            if int(rig.program(), "MAININSTANCE.DONE") > before {
                break;
            }
        }
        rig.io.set_input_bit(40, 2, false);
        rig.scan(1);
    };
    command(&mut rig, 1);
    let p = rig.program();
    assert!(!flag(p, "MAININSTANCE.K.ERROR"));
    assert_eq!(read(p, "MAININSTANCE.K.REPLY[2]")[0], 0x12);
    assert_eq!(rig.module.sent(1, 0x32)[0][..2], [0x10, 0x32]);
    command(&mut rig, 6);
    let p = rig.program();
    assert_eq!(int(p, "MAININSTANCE.K.ERRORID"), 3);
    assert_eq!(int(p, "MAININSTANCE.K.ERRORCODE"), 254);
    command(&mut rig, 7);
    let p = rig.program();
    assert_eq!(int(p, "MAININSTANCE.K.ERRORID"), 7);
    assert_eq!(int(p, "MAININSTANCE.K.ERRORCODE"), 12);
    rig.io.set_input_bytes(41, &[9]);
    rig.io.set_input_bit(40, 2, true);
    rig.scan(2);
    assert_eq!(int(rig.program(), "MAININSTANCE.K.ERRORID"), 10);
    rig.io.set_input_bit(40, 2, false);
    rig.scan(1);

    // Addressing: learn mode gives the silent address 6 a device. The request is macro 1,
    // address 6, 120 s high byte first; the reply start byte 84 has bit 7 set, which is not a
    // device error for a macro.
    let address = |rig: &mut Rig, mode: u8, target: u8| {
        rig.io.set_input_bytes(42, &[mode, target]);
        let before = int(rig.program(), "MAININSTANCE.ADDRDONE");
        rig.io.set_input_bit(40, 4, true);
        for _ in 0..300 {
            rig.scan(1);
            if int(rig.program(), "MAININSTANCE.ADDRDONE") > before {
                break;
            }
        }
        rig.io.set_input_bit(40, 4, false);
        rig.scan(1);
    };
    address(&mut rig, 1, 6);
    let p = rig.program();
    assert!(!flag(p, "MAININSTANCE.A.ERROR"), "addressing error {}", int(p, "MAININSTANCE.A.ERRORID"));
    assert_eq!(rig.module.macros[0], [1, 6, 0x00, 0x78, 0, 0, 0, 0, 0, 0]);
    assert_eq!(read(p, "MAININSTANCE.A.STARTBYTE")[0], 0x84);
    assert_eq!(read(p, "MAININSTANCE.A.SERIAL[6]")[0], 7);
    command(&mut rig, 6);
    assert!(!flag(rig.program(), "MAININSTANCE.K.ERROR"));
    assert_eq!(rig.module.sent(6, 0x32)[0][..2], [0x94, 0x32]);

    // By serial number: macro 2, address 8, the seven bytes of Sn.
    address(&mut rig, 2, 8);
    let p = rig.program();
    assert!(!flag(p, "MAININSTANCE.A.ERROR"));
    assert_eq!(rig.module.macros[1], [2, 8, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0]);
    assert_eq!(read(p, "MAININSTANCE.A.STARTBYTE")[0], 0x8C);
    assert_eq!(read(p, "MAININSTANCE.A.SERIAL[0]")[0], 0x11);

    // Mode 3 and address 0 are refused; COM_T2 jobs still work afterwards.
    address(&mut rig, 3, 1);
    assert_eq!(int(rig.program(), "MAININSTANCE.A.ERRORID"), 11);
    address(&mut rig, 1, 0);
    assert_eq!(int(rig.program(), "MAININSTANCE.A.ERRORID"), 10);
    command(&mut rig, 1);
    assert!(!flag(rig.program(), "MAININSTANCE.K.ERROR"));
}
