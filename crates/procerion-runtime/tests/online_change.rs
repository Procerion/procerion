//! Online change (runtime v0.87.0): an upload that keeps the values carries every variable of the
//! running program over to the new one by path and type, so counters, timers and steps go on.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::control::Controller;
use procerion_runtime::io::SimulatedIo;
use procerion_runtime::native::NativeProgram;
use procerion_runtime::program::{Program, Variable};
use procerion_runtime::retain::Carry;
use procerion_runtime::scan::Scanner;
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

/// `extra`: one more line in the body, so the second build is another program.
fn source(extra: &str) -> String {
    format!(
        "
PROGRAM Machine
VAR
    Count : DINT;
    Timer : TON;
    Running : BOOL;
    Step : INT;
    Extra : INT;
END_VAR
Count := Count + 1;
Timer(IN := TRUE, PT := T#1h);
Running := Timer.IN;
IF Count = 5 THEN
    Step := 3;
END_IF;
{extra}
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#10ms, PRIORITY := 0);
PROGRAM Machine_1 WITH MainTask : Machine;
END_RESOURCE
END_CONFIGURATION
"
    )
}

fn build(toolchain: &Toolchain, dir: &Path, source: &str) -> NativeProgram {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join("Main.st");
    std::fs::write(&path, source).unwrap();
    let built = toolchain
        .build(&path, dir, &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    NativeProgram::load(&built.library, &built.debug_map).unwrap()
}

fn number(controller: &Controller, variable: &Variable) -> i64 {
    let bytes = controller.read(vec![variable.clone()]).unwrap().remove(0);
    match bytes.len() {
        2 => i16::from_le_bytes(bytes[..2].try_into().unwrap()) as i64,
        4 => i32::from_le_bytes(bytes[..4].try_into().unwrap()) as i64,
        8 => i64::from_le_bytes(bytes[..8].try_into().unwrap()),
        _ => panic!("{} has {} bytes", variable.path, bytes.len()),
    }
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn an_upload_that_keeps_the_values_lets_counters_timers_and_steps_go_on() {
    let Some(toolchain) = toolchain() else {
        eprintln!(
            "skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
        );
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let first = build(&toolchain, &dir.path().join("a"), &source(""));
    let paths: Vec<String> = first
        .variables()
        .iter()
        .map(|v| format!("{} : {}", v.path, v.kind))
        .collect();
    eprintln!("variables of the program: {paths:?}");
    let find = |program: &NativeProgram, path: &str| {
        program
            .variable(path)
            .unwrap_or_else(|| panic!("{path} is not in {paths:?}"))
            .clone()
    };
    let count = find(&first, "MACHINE_1.COUNT");
    let step = find(&first, "MACHINE_1.STEP");
    let elapsed = find(&first, "MACHINE_1.TIMER.ET");

    let (io, _) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(first), Box::new(io), None, None).unwrap();
    let controller = Controller::new(scanner, None, true);
    wait_for("twenty scans", || number(&controller, &count) >= 20);
    wait_for("the timer to run", || number(&controller, &elapsed) > 0);
    assert_eq!(number(&controller, &step), 3);

    // Online change: a changed program goes on from the values of the old one.
    let second = build(&toolchain, &dir.path().join("b"), &source("Extra := 1;"));
    let before = (number(&controller, &count), number(&controller, &elapsed));
    let swapped = Instant::now();
    controller
        .replace_with_io(Box::new(second), None, None, Carry::All)
        .unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let after = number(&controller, &elapsed);
    let passed = swapped.elapsed().as_nanos() as i64;
    assert!(
        number(&controller, &count) >= before.0,
        "Count went on from {}",
        before.0
    );
    assert_eq!(number(&controller, &step), 3, "the step is kept");
    // The program's clock goes on too, so the timer neither stands nor jumps: it has gone on
    // by about the time that passed (TIME is in nanoseconds).
    eprintln!(
        "timer: {} ns before, {} ns after, {} ns passed",
        before.1, after, passed
    );
    assert!(
        after > before.1 + passed / 2,
        "the timer stood still: {} then {after}",
        before.1
    );
    assert!(
        after <= before.1 + passed + 50_000_000,
        "the timer jumped: {} then {after}",
        before.1
    );

    // A plain upload starts from the initial values.
    let third = build(&toolchain, &dir.path().join("c"), &source("Extra := 2;"));
    let counted = number(&controller, &count);
    controller
        .replace_with_io(Box::new(third), None, None, Carry::Retained)
        .unwrap();
    assert!(number(&controller, &count) < counted, "Count starts over");
    assert_eq!(number(&controller, &step), 0, "Step starts over");
    controller.stop().unwrap();
    drop(controller.into_scanner());
}
