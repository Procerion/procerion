//! A fault in the program's code (runtime v0.38.0): an array index out of its bounds or a call
//! through a NULL interface throws a C++ exception in the program. The glue catches it, so the
//! runtime lives on: the loop stops with the outputs off, the fault is the reason, and the halt
//! file keeps the program from starting by itself.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::io::SimulatedIo;
use procerion_runtime::native::NativeProgram;
use procerion_runtime::scan::{Guard, Running, Scanner};
use procerion_runtime::toolchain::{Cxx, TaskSettings, Toolchain};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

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

/// Builds and runs `source` until the loop stops by itself; returns the fault, the halt file's
/// text and whether %QX0.0 was on before the fault.
fn run_until_fault(toolchain: &Toolchain, source: &str) -> (String, String, bool, bool) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(&path, source).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    let (io, handle) = SimulatedIo::new(16);
    let scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let halt_file = dir.path().join("halted.txt");
    let running = Running::start_guarded(
        scanner,
        Guard {
            halt_file: Some(halt_file.clone()),
            ..Guard::default()
        },
    );
    let mut lamp_seen = false;
    let until = Instant::now() + Duration::from_secs(10);
    while running.fault().is_none() {
        lamp_seen |= handle.output_bit(0, 0);
        assert!(
            Instant::now() < until,
            "the fault never stopped the program"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    let fault = running.fault().unwrap();
    let scanner = running.stop();
    // The program is still loaded and readable: the runtime did not abort.
    let count = scanner
        .program()
        .variable("MAIN_1.COUNT")
        .map(|v| scanner.program().read(v));
    assert!(count.is_some_and(|bytes| !bytes.is_empty()));
    let lamp_after = handle.output_bit(0, 0);
    (
        fault,
        std::fs::read_to_string(&halt_file).unwrap_or_default(),
        lamp_seen,
        lamp_after,
    )
}

#[test]
fn an_array_index_out_of_bounds_stops_the_program_not_the_runtime() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let source = "
PROGRAM Main
VAR
    Count : DINT;
    Index : INT;
    Values : ARRAY [0..3] OF INT;
    Value : INT;
    Lamp AT %QX0.0 : BOOL;
END_VAR
Count := Count + 1;
Lamp := TRUE;
IF Count > 20 THEN
    Index := 7;
END_IF;
Value := Values[Index];
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#2ms, PRIORITY := 1);
PROGRAM Main_1 WITH MainTask : Main;
END_RESOURCE
END_CONFIGURATION
";
    let (fault, halted, lamp_seen, lamp_after) = run_until_fault(&toolchain, source);
    assert!(
        fault.starts_with("program fault in task MAINTASK"),
        "{fault}"
    );
    assert!(
        fault.to_ascii_lowercase().contains("out of bounds"),
        "{fault}"
    );
    assert_eq!(halted, fault);
    assert!(lamp_seen, "the lamp was on while the program ran");
    assert!(!lamp_after, "the outputs are off after the fault");
}

#[test]
fn a_call_through_a_null_interface_stops_every_task() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let source = "
INTERFACE I_Motor
METHOD Start : BOOL
END_METHOD
END_INTERFACE

FUNCTION_BLOCK FB_Motor IMPLEMENTS I_Motor
VAR Running : BOOL; END_VAR
METHOD PUBLIC Start : BOOL
    Running := TRUE;
    Start := TRUE;
END_METHOD
END_FUNCTION_BLOCK

PROGRAM Main
VAR
    Count : DINT;
    Pump : FB_Motor;
    Motor : I_Motor;
    Started : BOOL;
    Lamp AT %QX0.0 : BOOL;
END_VAR
Count := Count + 1;
Lamp := TRUE;
IF Count < 20 THEN
    Motor := Pump;
ELSE
    Motor := 0;
END_IF;
Started := Motor.Start();
END_PROGRAM

PROGRAM Other
VAR Count : DINT; END_VAR
Count := Count + 1;
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#2ms, PRIORITY := 1);
TASK Slow(INTERVAL := T#10ms, PRIORITY := 5);
PROGRAM Main_1 WITH MainTask : Main;
PROGRAM Other_1 WITH Slow : Other;
END_RESOURCE
END_CONFIGURATION
";
    let (fault, halted, lamp_seen, lamp_after) = run_until_fault(&toolchain, source);
    assert!(
        fault.starts_with("program fault in task MAINTASK"),
        "{fault}"
    );
    assert_eq!(halted, fault);
    assert!(lamp_seen, "the lamp was on while the program ran");
    assert!(!lamp_after, "the outputs are off after the fault");
}

#[test]
fn an_integer_division_by_zero_stops_the_program_not_the_runtime() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let source = "
PROGRAM Main
VAR
    Count : DINT;
    Divisor : DINT := 1;
    Value : DINT;
    Lamp AT %QX0.0 : BOOL;
END_VAR
Count := Count + 1;
Lamp := TRUE;
IF Count > 20 THEN
    Divisor := 0;
END_IF;
Value := 1000 / Divisor;
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#2ms, PRIORITY := 1);
PROGRAM Main_1 WITH MainTask : Main;
END_RESOURCE
END_CONFIGURATION
";
    let (fault, halted, lamp_seen, lamp_after) = run_until_fault(&toolchain, source);
    assert!(
        fault.starts_with("program fault in task MAINTASK"),
        "{fault}"
    );
    assert!(fault.contains("division by zero"), "{fault}");
    assert_eq!(halted, fault);
    assert!(lamp_seen, "the lamp was on while the program ran");
    assert!(!lamp_after, "the outputs are off after the fault");
}
