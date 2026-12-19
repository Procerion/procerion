//! The WAGO DALI library (`libraries/wago-dali`), FB_DALI_EASY, against the 753-647 "Easy
//! mode" process image from the module manual: which output bit is pressed, for how long, and
//! how the status bits are read.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::io::{SimulatedHandle, SimulatedIo};
use procerion_runtime::native::NativeProgram;
use procerion_runtime::program::Program;
use procerion_runtime::scan::Scanner;
use procerion_runtime::toolchain::{Cxx, TaskSettings, Toolchain};
use std::path::{Path, PathBuf};

const LIBRARY: &str = "../../libraries/wago-dali/0.1.0/FB_DALI_EASY.st";

/// Module at %IB0/%QB0; command, target and scene in %IB32..34, Execute at %IX35.0.
/// 10 ms per scan.
const MAIN: &str = "PROGRAM Main
VAR
    DaliIn AT %IB0 : ARRAY[0..23] OF BYTE;
    DaliOut AT %QB0 : ARRAY[0..23] OF BYTE;
    CommandIn AT %IB32 : BYTE;
    TargetIn AT %IB33 : BYTE;
    SceneIn AT %IB34 : BYTE;
    Go AT %IX35.0 : BOOL;
    Dali : FB_DALI_EASY;
    DoneCount : INT := 0;
END_VAR
Dali(Inputs := DaliIn, Outputs := DaliOut, Execute := Go, Command := BYTE_TO_INT(CommandIn),
    Target := BYTE_TO_INT(TargetIn), Scene := BYTE_TO_INT(SceneIn), DimTimeS := 1.0,
    CycleTimeS := 0.01);
IF Dali.Done THEN
    DoneCount := DoneCount + 1;
END_IF;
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

fn done_count(program: &dyn Program) -> i16 {
    i16::from_le_bytes(
        read(program, "MAININSTANCE.DONECOUNT")[..2]
            .try_into()
            .unwrap(),
    )
}

struct Rig {
    scanner: Scanner,
    io: SimulatedHandle,
}

impl Rig {
    fn scan(&mut self, n: usize) {
        for _ in 0..n {
            self.scanner.scan();
        }
    }

    /// Starts a command and returns, per scan until Done, the pressed (byte, mask), if any.
    fn press(&mut self, command: u8, target: u8, scene: u8) -> Vec<Option<(usize, u8)>> {
        // One call with Execute FALSE first, so each command is a new rising edge.
        self.io.set_input_bit(35, 0, false);
        self.scanner.scan();
        self.io.set_input_bytes(32, &[command, target, scene]);
        self.io.set_input_bit(35, 0, true);
        let before = done_count(self.scanner.program());
        let mut trace = Vec::new();
        for _ in 0..500 {
            self.scanner.scan();
            self.io.set_input_bit(35, 0, false);
            let out = self.io.output_bytes(0, 24);
            let pressed: Vec<_> = out
                .iter()
                .enumerate()
                .filter(|(_, b)| **b != 0)
                .map(|(i, b)| (i, *b))
                .collect();
            assert!(pressed.len() <= 1, "one button at a time: {out:?}");
            trace.push(pressed.first().copied());
            if done_count(self.scanner.program()) > before {
                return trace;
            }
        }
        panic!("no Done");
    }
}

/// The one pressed button and for how many scans it was held.
fn held(trace: &[Option<(usize, u8)>]) -> (Option<(usize, u8)>, usize) {
    let pressed: Vec<_> = trace.iter().flatten().copied().collect();
    if let Some(first) = pressed.first() {
        assert!(pressed.iter().all(|p| p == first), "{trace:?}");
    }
    (pressed.first().copied(), pressed.len())
}

#[test]
fn easy_mode_presses_the_right_bits_and_reads_the_status() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let mut source =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(LIBRARY)).unwrap();
    source.push('\n');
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
    };

    // Status: two-button mode, broadcast on, addresses 0 and 1 on, address 1 failing, group 1 on.
    rig.io.set_input_bytes(0, &[0b101]);
    rig.io.set_input_bytes(2, &[0b1101]);
    rig.io.set_input_bytes(18, &[0b100]);
    rig.scan(2);
    let p = rig.scanner.program();
    assert!(flag(p, "MAININSTANCE.DALI.TWOBUTTONMODE"));
    assert!(flag(p, "MAININSTANCE.DALI.BROADCASTON"));
    assert!(flag(p, "MAININSTANCE.DALI.ON[0]"));
    assert!(!flag(p, "MAININSTANCE.DALI.FAILURE[0]"));
    assert!(flag(p, "MAININSTANCE.DALI.ON[1]"));
    assert!(flag(p, "MAININSTANCE.DALI.FAILURE[1]"));
    assert!(!flag(p, "MAININSTANCE.DALI.ON[2]"));
    assert!(flag(p, "MAININSTANCE.DALI.GROUPON[1]"));

    // Two-button mode. ON address 5: byte 3, bit 2, short press (0.1 s = 10 scans).
    let (button, scans) = held(&rig.press(1, 5, 0));
    assert_eq!((button, scans), (Some((3, 0x04)), 10));
    // OFF address 5: bit B.
    assert_eq!(held(&rig.press(2, 5, 0)).0, Some((3, 0x08)));
    // TOGGLE address 0 (on): OFF.
    assert_eq!(held(&rig.press(3, 0, 0)).0, Some((2, 0x02)));
    // DARKER group 2 (target 66): byte 18, bit 5, held for DimTimeS.
    assert_eq!(held(&rig.press(5, 66, 0)), (Some((18, 0x20)), 100));
    // Broadcast OFF: byte 0, bit 1.
    assert_eq!(held(&rig.press(2, 80, 0)).0, Some((0, 0x02)));
    // Scene 9: byte 23, bit 1.
    assert_eq!(held(&rig.press(6, 0, 9)).0, Some((23, 0x02)));

    // One-button mode: ON for an address already on presses nothing; OFF presses A.
    rig.io.set_input_bytes(0, &[0]);
    rig.scan(1);
    assert_eq!(held(&rig.press(1, 0, 0)).0, None);
    assert_eq!(held(&rig.press(2, 0, 0)).0, Some((2, 0x01)));
    // Group OFF in one-button mode uses B.
    assert_eq!(held(&rig.press(2, 65, 0)).0, Some((18, 0x08)));

    // Invalid target.
    rig.io.set_input_bytes(32, &[1, 81, 0]);
    rig.io.set_input_bit(35, 0, true);
    rig.scan(1);
    assert!(flag(rig.scanner.program(), "MAININSTANCE.DALI.ERROR"));
}
