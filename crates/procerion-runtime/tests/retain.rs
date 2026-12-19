//! RETAIN and PERSISTENT variables (runtime v0.21.0): STruC++ marks them in the variable
//! table, the runtime keeps their values in a file and writes them back at a start and a
//! deploy, by path and type.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::control::Controller;
use procerion_runtime::io::SimulatedIo;
use procerion_runtime::native::NativeProgram;
use procerion_runtime::program::Program;
use procerion_runtime::retain::{self, RetainStore};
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

const CONFIGURATION: &str = "
CONFIGURATION Config0
VAR_GLOBAL RETAIN Total : DINT; END_VAR
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#10ms, PRIORITY := 0);
PROGRAM Counter_1 WITH MainTask : Counter;
END_RESOURCE
END_CONFIGURATION
";

/// `hours`: the type of Hours, to change it between two builds.
fn source(hours: &str) -> String {
    format!(
        "
PROGRAM Counter
VAR RETAIN
    Count : DINT;
    Hours : {hours};
END_VAR
VAR PERSISTENT
    Kept : INT;
END_VAR
VAR
    Plain : DINT;
END_VAR
VAR_EXTERNAL Total : DINT; END_VAR
Count := Count + 1;
Total := Total + 1;
Plain := Plain + 1;
Kept := 7;
END_PROGRAM
{CONFIGURATION}"
    )
}

fn build(toolchain: &Toolchain, dir: &Path, source: &str) -> NativeProgram {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join("Main.st");
    std::fs::write(&path, source).unwrap();
    let built = toolchain
        .build(&path, dir, &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    // The symbol table names the same variables for Studio (plugin API v1.31).
    let table = procerion_runtime::toolchain::symbol_table(&built.debug_map).unwrap();
    let mut listed = table.retained.expect("the symbol table lists the retained variables");
    let mut kept: Vec<String> = program.retained().iter().map(|v| v.path.clone()).collect();
    listed.sort();
    kept.sort();
    assert_eq!(listed, kept);
    program
}

fn dint(controller: &Controller, program_variable: &procerion_runtime::program::Variable) -> i32 {
    let bytes = controller.read(vec![program_variable.clone()]).unwrap().remove(0);
    i32::from_le_bytes(bytes[..4].try_into().unwrap())
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn retained_values_survive_a_restart_and_a_deploy() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let first = build(&toolchain, &dir.path().join("a"), &source("REAL"));
    let mut retained: Vec<String> = first.retained().iter().map(|v| v.path.clone()).collect();
    retained.sort();
    assert!(retained.iter().any(|p| p.ends_with("TOTAL")), "VAR_GLOBAL RETAIN: {retained:?}");
    retained.retain(|p| p.starts_with("COUNTER_1."));
    assert_eq!(retained, ["COUNTER_1.COUNT", "COUNTER_1.HOURS", "COUNTER_1.KEPT"], "PERSISTENT is RETAIN, Plain is not");
    let count = first.variable("COUNTER_1.COUNT").unwrap().clone();
    let plain = first.variable("COUNTER_1.PLAIN").unwrap().clone();
    let file = dir.path().join("retain.json");
    let store = || Some(RetainStore::new(file.clone(), Duration::ZERO));

    // Runs, and a stop saves.
    let (io, _) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(first), Box::new(io), None, None).unwrap();
    let controller = Controller::new(scanner, None, true).with_retain(store());
    wait_for("ten scans", || dint(&controller, &count) >= 10);
    controller.stop().unwrap();
    let stopped_at = dint(&controller, &count);
    assert!(file.is_file(), "a stop writes the retain file");
    drop(controller.into_scanner());

    // A restart: the same build loaded again, the values written back before it runs.
    let mut again = build(&toolchain, &dir.path().join("a"), &source("REAL"));
    let saved = RetainStore::new(file.clone(), Duration::ZERO).load().unwrap();
    let (restored, skipped) = retain::restore(&mut again, &saved);
    assert_eq!((restored, skipped.len()), (4, 0), "{skipped:?}");
    let (io, _) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(again), Box::new(io), None, None).unwrap();
    let controller = Controller::new(scanner, None, false).with_retain(store());
    assert_eq!(dint(&controller, &count), stopped_at, "Count goes on from where it stopped");
    assert_eq!(dint(&controller, &plain), 0, "Plain starts over");
    controller.start().unwrap();
    wait_for("Count to go on", || dint(&controller, &count) > stopped_at);

    // A deploy of a changed program: Count kept, Hours changed type and starts over.
    let changed = build(&toolchain, &dir.path().join("b"), &source("INT"));
    controller.replace(Box::new(changed)).unwrap();
    let carried = dint(&controller, &count);
    assert!(carried > stopped_at, "Count carried into the new program: {carried}");
    controller.stop().unwrap();

    // A reset (runtime v0.59.0): the same build from a fresh copy of its library has the
    // initial values, RETAIN and PERSISTENT too, and the file is gone.
    let again = dir.path().join("c");
    std::fs::create_dir_all(&again).unwrap();
    std::fs::write(again.join("Main.st"), source("INT")).unwrap();
    let built = toolchain.build(&again.join("Main.st"), &again, &TaskSettings::default()).unwrap();
    let copy = again.join("reset-copy.dll");
    std::fs::copy(&built.library, &copy).unwrap();
    let fresh = NativeProgram::load(&copy, &built.debug_map).unwrap();
    assert!(dint(&controller, &count) > 0);
    let result = controller.retain_reset_with(Box::new(fresh), "lab").unwrap();
    assert_eq!(result.retained, 4);
    assert_eq!(dint(&controller, &count), 0, "Count starts over");
    assert!(!file.exists(), "the saved values are deleted");
    controller.start().unwrap();
    wait_for("Count to count from 0", || dint(&controller, &count) > 0);
    controller.stop().unwrap();
    drop(controller.into_scanner());
}
