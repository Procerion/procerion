//! The WAGO power measurement library (`libraries/wago-power`), FB_POWER_495 and
//! FB_POWER_495_VALUES, against a simulated 750-495 that answers as the module manual describes
//! the 24-byte process image: the collection and four measured value IDs echoed in bytes 3..7,
//! the status chosen with STAT in byte 2, and four 32-bit values (least significant byte first)
//! in bytes 8..23.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::io::{SimulatedHandle, SimulatedIo};
use procerion_runtime::native::NativeProgram;
use procerion_runtime::program::Program;
use procerion_runtime::scan::Scanner;
use procerion_runtime::toolchain::{Cxx, TaskSettings, Toolchain};
use std::path::{Path, PathBuf};

const LIBRARY: [&str; 2] = [
    "../../libraries/wago-power/0.1.0/FB_POWER_495.st",
    "../../libraries/wago-power/0.1.0/FB_POWER_495_VALUES.st",
];

/// The block's module at %IB0/%QB0, the raw block's at %IB24/%QB24; Variant in %IB48.
/// 10 ms per scan.
const MAIN: &str = "PROGRAM Main
VAR
    PowerIn AT %IB0 : ARRAY[0..23] OF BYTE;
    PowerOut AT %QB0 : ARRAY[0..23] OF BYTE;
    RawIn AT %IB24 : ARRAY[0..23] OF BYTE;
    RawOut AT %QB24 : ARRAY[0..23] OF BYTE;
    VariantIn AT %IB48 : BYTE;
    Power : FB_POWER_495;
    Values : FB_POWER_495_VALUES;
END_VAR
Power(Inputs := PowerIn, Outputs := PowerOut, Variant := BYTE_TO_INT(VariantIn),
    Timeout := T#500ms, CycleTime := T#10ms);
Values(Inputs := RawIn, Outputs := RawOut, Collection := 10, Id1 := 73, Id2 := 74,
    Id3 := 75, Id4 := 19, Timeout := T#500ms, CycleTime := T#10ms);
END_PROGRAM
";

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

fn flag(program: &dyn Program, path: &str) -> bool {
    read(program, path)[0] != 0
}

fn real(program: &dyn Program, path: &str) -> f32 {
    f32::from_le_bytes(read(program, path)[..4].try_into().unwrap())
}

fn word(program: &dyn Program, path: &str) -> u32 {
    u32::from_le_bytes(read(program, path)[..4].try_into().unwrap())
}

fn int(program: &dyn Program, path: &str) -> i16 {
    i16::from_le_bytes(read(program, path)[..2].try_into().unwrap())
}

fn close(program: &dyn Program, path: &str, expected: f32) {
    let value = real(program, path);
    assert!(
        (value - expected).abs() <= expected.abs() * 1e-5 + 1e-4,
        "{path} = {value}, expected {expected}"
    );
}

/// A simulated 750-495 at one place in the image.
struct Module {
    at: usize,
    /// Answers only after this many requests, to show the block waits for the confirmation.
    delay: usize,
    pending: Option<([u8; 8], usize)>,
    /// ERROR bit and group errors in status byte 0.
    status: u8,
    /// The status of L1, L2, L3 and the module, answered in byte 2 by STAT.
    stat: [u8; 4],
    /// Answer nothing (a module that does not confirm).
    silent: bool,
}

/// The raw words of the simulated module: measured value ID -> 32-bit word.
fn raw(id: u8) -> u32 {
    match id {
        // RMS voltage L1-N..L3-N, 0.01 V: 230.12, 231.00, 229.50 V.
        4 => 23012,
        5 => 23100,
        6 => 22950,
        // Line voltages, 0.01 V.
        31 => 39860,
        32 => 39900,
        33 => 39750,
        // RMS current L1..L3 and N: 0.5, 0.25, invalid, 0.01 (units of 0.1 mA at 1 A).
        1 => 5000,
        2 => 2500,
        3 => 0xFFFF_FFFF,
        97 => 100,
        // Active power, signed 0.01 W: 100.00 W, -50.50 W (feeding in), 0.
        7 => 10000,
        8 => (-5050i32) as u32,
        9 => 0,
        // Reactive power, signed: 20 var, -10 var, invalid.
        10 => 2000,
        11 => (-1000i32) as u32,
        12 => 0x7FFF_FFFF,
        // Apparent power, 0.01 VA.
        13 => 11000,
        14 => 6000,
        15 => 0,
        // Frequency 0.001 Hz.
        16 => 50012,
        18 => 49990,
        // cos phi, signed 0.01.
        22 => 98,
        23 => (-87i32) as u32,
        24 => 100,
        // Energy and phase angle for the raw block.
        73 => 123_456,
        74 => 200_000,
        75 => 76_544,
        19 => 1234,
        _ => 0xDEAD_BEEF,
    }
}

impl Module {
    fn new(at: usize) -> Self {
        Module {
            at,
            delay: 0,
            pending: None,
            status: 0,
            stat: [0; 4],
            silent: false,
        }
    }

    /// One bus cycle: the module looks at its outputs and answers in its inputs.
    fn cycle(&mut self, io: &SimulatedHandle) {
        let out = io.output_bytes(self.at, 8);
        let mut request = [0u8; 8];
        request.copy_from_slice(&out);
        assert_eq!(request[0] & 0x80, 0, "process data communication");
        if self.silent {
            return;
        }
        let ready = match &mut self.pending {
            Some((pending, left)) if *pending == request => {
                if *left > 0 {
                    *left -= 1;
                    false
                } else {
                    true
                }
            }
            _ => {
                self.pending = Some((request, self.delay));
                self.delay == 0
            }
        };
        let stat = request[1] & 0x03;
        let mut image = [0u8; 24];
        image[0] = self.status;
        image[1] = stat;
        image[2] = self.stat[stat as usize];
        if ready {
            image[3] = request[3];
            image[4..8].copy_from_slice(&request[4..8]);
            for i in 0..4 {
                let id = request[4 + i];
                image[8 + i * 4..12 + i * 4].copy_from_slice(&raw(id).to_le_bytes());
            }
        }
        io.set_input_bytes(self.at, &image);
    }
}

struct Rig {
    scanner: Scanner,
    io: SimulatedHandle,
    power: Module,
    values: Module,
}

impl Rig {
    fn scan(&mut self, n: usize) {
        for _ in 0..n {
            self.scanner.scan();
            self.power.cycle(&self.io);
            self.values.cycle(&self.io);
        }
    }

    fn program(&self) -> &dyn Program {
        self.scanner.program()
    }
}

fn rig() -> Option<Rig> {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return None;
    };
    let dir = tempfile::tempdir().unwrap();
    let mut source = String::new();
    for file in LIBRARY {
        source +=
            &std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap();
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
    // Keep the build folder for the life of the test process (the library is loaded from it).
    std::mem::forget(dir);
    Some(Rig {
        scanner,
        io: handle,
        power: Module::new(0),
        values: Module::new(24),
    })
}

#[test]
fn the_power_block_reads_every_value_in_rounds_of_four_and_scales_them() {
    let Some(mut rig) = rig() else { return };
    rig.power.delay = 2;
    rig.power.stat = [0x80, 0x40 | 0x20, 0x00, 0x40];

    // Six rounds, each answered after two waiting cycles, plus one cycle to see the answer.
    rig.scan(1);
    assert!(!flag(rig.program(), "MAININSTANCE.POWER.VALID"));
    rig.scan(40);
    let p = rig.program();
    assert!(flag(p, "MAININSTANCE.POWER.VALID"));
    assert!(!flag(p, "MAININSTANCE.POWER.ERROR"));
    assert!(int(p, "MAININSTANCE.POWER.ERRORID") == 0);

    close(p, "MAININSTANCE.POWER.VOLTAGE[1]", 230.12);
    close(p, "MAININSTANCE.POWER.VOLTAGE[2]", 231.0);
    close(p, "MAININSTANCE.POWER.VOLTAGE[3]", 229.5);
    close(p, "MAININSTANCE.POWER.LINEVOLTAGE[1]", 398.6);
    close(p, "MAININSTANCE.POWER.LINEVOLTAGE[3]", 397.5);
    close(p, "MAININSTANCE.POWER.CURRENT[1]", 0.5);
    close(p, "MAININSTANCE.POWER.CURRENT[2]", 0.25);
    close(p, "MAININSTANCE.POWER.CURRENT[3]", 0.0);
    close(p, "MAININSTANCE.POWER.CURRENTN", 0.01);
    close(p, "MAININSTANCE.POWER.ACTIVEPOWER[1]", 100.0);
    close(p, "MAININSTANCE.POWER.ACTIVEPOWER[2]", -50.5);
    close(p, "MAININSTANCE.POWER.TOTALACTIVEPOWER", 49.5);
    close(p, "MAININSTANCE.POWER.REACTIVEPOWER[2]", -10.0);
    close(p, "MAININSTANCE.POWER.REACTIVEPOWER[3]", 0.0);
    close(p, "MAININSTANCE.POWER.TOTALREACTIVEPOWER", 10.0);
    close(p, "MAININSTANCE.POWER.APPARENTPOWER[1]", 110.0);
    close(p, "MAININSTANCE.POWER.TOTALAPPARENTPOWER", 170.0);
    close(p, "MAININSTANCE.POWER.COSPHI[1]", 0.98);
    close(p, "MAININSTANCE.POWER.COSPHI[2]", -0.87);
    close(p, "MAININSTANCE.POWER.COSPHI[3]", 1.0);
    // The first round reads frequency L1 (50.012 Hz), the last L3 (49.990 Hz).
    let frequency = real(p, "MAININSTANCE.POWER.FREQUENCY");
    assert!(
        (frequency - 50.012).abs() < 1e-3 || (frequency - 49.99).abs() < 1e-3,
        "frequency {frequency}"
    );

    // Status by STAT: undervoltage L1, overvoltage and overcurrent L2, rotary field.
    assert!(flag(p, "MAININSTANCE.POWER.UNDERVOLTAGE[1]"));
    assert!(!flag(p, "MAININSTANCE.POWER.OVERVOLTAGE[1]"));
    assert!(flag(p, "MAININSTANCE.POWER.OVERVOLTAGE[2]"));
    assert!(flag(p, "MAININSTANCE.POWER.OVERCURRENT[2]"));
    assert!(!flag(p, "MAININSTANCE.POWER.UNDERVOLTAGE[3]"));
    assert!(flag(p, "MAININSTANCE.POWER.COUNTERCLOCKWISE"));
    let rounds = i32::from_le_bytes(
        read(p, "MAININSTANCE.POWER.ROUNDS")[..4]
            .try_into()
            .unwrap(),
    );
    assert!(rounds >= 1, "rounds {rounds}");

    // 5 A variant: current and power five times the step.
    rig.io.set_input_bytes(48, &[1]);
    rig.scan(40);
    let p = rig.program();
    close(p, "MAININSTANCE.POWER.CURRENT[1]", 2.5);
    close(p, "MAININSTANCE.POWER.ACTIVEPOWER[1]", 500.0);
    close(p, "MAININSTANCE.POWER.VOLTAGE[1]", 230.12);

    // A variant the block does not know.
    rig.io.set_input_bytes(48, &[7]);
    rig.scan(2);
    assert_eq!(int(rig.program(), "MAININSTANCE.POWER.ERRORID"), 3);
    rig.io.set_input_bytes(48, &[0]);
    rig.scan(2);

    // The module's ERROR bit with the group error of L3.
    rig.power.status = 0x40 | 0x04;
    rig.scan(2);
    let p = rig.program();
    assert_eq!(int(p, "MAININSTANCE.POWER.ERRORID"), 1);
    assert!(flag(p, "MAININSTANCE.POWER.ERRORL3"));
    assert!(!flag(p, "MAININSTANCE.POWER.ERRORL1"));
    assert!(!flag(p, "MAININSTANCE.POWER.VALID"));
    rig.power.status = 0;

    // A module that stops confirming: error 2 after the timeout (500 ms = 50 scans).
    rig.power.silent = true;
    rig.io.set_input_bytes(0, &[0; 24]);
    rig.scan(45);
    assert_eq!(int(rig.program(), "MAININSTANCE.POWER.ERRORID"), 0);
    rig.scan(10);
    assert_eq!(int(rig.program(), "MAININSTANCE.POWER.ERRORID"), 2);
    rig.power.silent = false;
    rig.scan(3);
    assert_eq!(int(rig.program(), "MAININSTANCE.POWER.ERRORID"), 0);
}

#[test]
fn the_values_block_gives_the_raw_words_of_the_ids_it_asks_for() {
    let Some(mut rig) = rig() else { return };
    rig.values.delay = 3;
    rig.scan(2);
    assert!(!flag(rig.program(), "MAININSTANCE.VALUES.READY"));
    rig.scan(4);
    let p = rig.program();
    assert!(flag(p, "MAININSTANCE.VALUES.READY"));
    assert_eq!(word(p, "MAININSTANCE.VALUES.RAW[1]"), 123_456);
    assert_eq!(word(p, "MAININSTANCE.VALUES.RAW[2]"), 200_000);
    assert_eq!(word(p, "MAININSTANCE.VALUES.RAW[3]"), 76_544);
    assert_eq!(word(p, "MAININSTANCE.VALUES.RAW[4]"), 1234);
    // What the block asks for: collection 10 and the four IDs, process data communication.
    assert_eq!(
        rig.io.output_bytes(24, 8),
        vec![0, 0, 0, 10, 73, 74, 75, 19]
    );
}
