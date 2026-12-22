//! The debugger (runtime v0.91.0): a program built with `// procerion:debug` stops at a
//! breakpoint, shows its call stack, steps over, into and out, and its values can be read and
//! written while it waits; the watchdog leaves it alone and a stop lets it go.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use plc_runtime_client::debug::{Breakpoints, DebugState, Resume};
use procerion_runtime::control::Controller;
use procerion_runtime::io::SimulatedIo;
use procerion_runtime::native::NativeProgram;
use procerion_runtime::program::{Program, Variable};
use procerion_runtime::scan::{Scanner, WriteJob, WriteKind};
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

// Line numbers matter: the breakpoints below are on them.
const SOURCE: &str = "FUNCTION_BLOCK FB_Add
VAR_INPUT X : DINT; END_VAR
VAR_OUTPUT Y : DINT; END_VAR
Y := X + 1;
Y := Y * 2;
END_FUNCTION_BLOCK

PROGRAM Main
VAR Count : DINT; Adder : FB_Add; Out : DINT; END_VAR
Count := Count + 1;
Adder(X := Count);
Out := Adder.Y;
END_PROGRAM

// procerion:debug
CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#10ms, PRIORITY := 0);
PROGRAM Main_1 WITH MainTask : Main;
END_RESOURCE
END_CONFIGURATION
";

fn number(controller: &Controller, variable: &Variable) -> i64 {
    let bytes = controller.read(vec![variable.clone()]).unwrap().remove(0);
    i32::from_le_bytes(bytes[..4].try_into().unwrap()) as i64
}

fn wait_for(controller: &Controller, what: &str, done: impl Fn(&DebugState) -> bool) -> DebugState {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let state = controller.debug_state();
        if done(&state) {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}: {state:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn stack(state: &DebugState) -> Vec<(String, u32)> {
    state
        .stack
        .iter()
        .map(|f| (f.pou.to_ascii_uppercase(), f.line))
        .collect()
}

#[test]
fn a_breakpoint_stops_the_task_and_it_steps_over_into_and_out() {
    let Some(toolchain) = toolchain() else {
        eprintln!(
            "skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
        );
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(&path, SOURCE).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    let debugger = program.debugger().expect("built for the debugger");
    assert_eq!(debugger.info().names.len(), 2, "{:?}", debugger.info());
    let find = |path: &str| {
        program
            .variable(path)
            .unwrap_or_else(|| panic!("{path}"))
            .clone()
    };
    let count = find("MAIN_1.COUNT");

    let (io, _) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let controller = Controller::new(scanner, None, true);
    let deadline = Instant::now() + Duration::from_secs(10);
    while number(&controller, &count) < 3 {
        assert!(Instant::now() < deadline, "the program does not run");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!controller.debug_state().paused);

    // A breakpoint on the declarations of Main takes its first statement.
    let set = controller
        .debug_set(&Breakpoints {
            lines: vec![9],
            ..Default::default()
        })
        .unwrap();
    assert_eq!(set.breakpoints, [10]);
    let state = wait_for(&controller, "the breakpoint", |s| s.paused);
    assert_eq!(state.line, 10);
    assert_eq!(stack(&state), [("MAIN".to_owned(), 10)]);
    assert!(state.task.eq_ignore_ascii_case("MainTask"), "{state:?}");

    // It stands: longer than the watchdog's 100 ms, and Count does not change.
    let stood = number(&controller, &count);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(number(&controller, &count), stood);
    assert!(controller.fault().is_none(), "{:?}", controller.fault());
    // A value is written at once; a force waits for the loop.
    let bytes = 100i32.to_le_bytes().to_vec();
    controller
        .write(vec![WriteJob {
            variable: count.clone(),
            kind: WriteKind::Write,
            bytes: bytes.clone(),
        }])
        .unwrap();
    assert_eq!(number(&controller, &count), 100);
    assert!(controller
        .write(vec![WriteJob {
            variable: count.clone(),
            kind: WriteKind::Force,
            bytes
        }])
        .is_err());

    // Over: the next line of Main.
    let pauses = state.pauses;
    controller.debug_resume(Resume::Over).unwrap();
    let state = wait_for(&controller, "line 11", |s| s.paused && s.pauses > pauses);
    assert_eq!(stack(&state), [("MAIN".to_owned(), 11)]);
    assert_eq!(number(&controller, &count), 101);
    // Into: the block.
    controller.debug_resume(Resume::Into).unwrap();
    let state = wait_for(&controller, "the block", |s| s.paused && s.line == 4);
    assert_eq!(
        stack(&state),
        [("MAIN".to_owned(), 11), ("FB_ADD".to_owned(), 4)]
    );
    // Out: back in Main after the call.
    controller.debug_resume(Resume::Out).unwrap();
    let state = wait_for(&controller, "line 12", |s| s.paused && s.line == 12);
    assert_eq!(stack(&state), [("MAIN".to_owned(), 12)]);

    // A breakpoint after the last statement of the block takes none; without any it goes on.
    let set = controller
        .debug_set(&Breakpoints {
            lines: vec![6],
            ..Default::default()
        })
        .unwrap();
    assert!(set.breakpoints.is_empty());
    controller.debug_resume(Resume::Continue).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while number(&controller, &count) < 110 {
        assert!(Instant::now() < deadline, "the program did not go on");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(controller.fault().is_none(), "{:?}", controller.fault());

    // A stop lets a waiting task go.
    controller
        .debug_set(&Breakpoints {
            lines: vec![5],
            ..Default::default()
        })
        .unwrap();
    let state = wait_for(&controller, "the breakpoint in the block", |s| s.paused);
    assert_eq!(
        stack(&state),
        [("MAIN".to_owned(), 11), ("FB_ADD".to_owned(), 5)]
    );
    let stopping = Instant::now();
    controller.stop().unwrap();
    assert!(stopping.elapsed() < Duration::from_secs(2));
    assert!(!controller.debug_state().paused);
    assert!(controller.debug_state().breakpoints.is_empty());
}

#[test]
fn a_program_built_without_it_says_so() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and a C++ compiler");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(&path, SOURCE.replace("// procerion:debug", "")).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    assert!(program.debugger().is_none());
    let (io, _) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let controller = Controller::new(scanner, None, false);
    assert!(!controller.debug_state().available);
    assert!(controller
        .debug_set(&Breakpoints {
            lines: vec![10],
            ..Default::default()
        })
        .is_err());
}

#[test]
fn with_a_thread_per_task_only_the_task_at_the_breakpoint_waits() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and a C++ compiler");
        return;
    };
    let source = "PROGRAM Slow
VAR Count : DINT; END_VAR
Count := Count + 1;
END_PROGRAM

PROGRAM Fast
VAR Count : DINT; END_VAR
Count := Count + 1;
END_PROGRAM

// procerion:debug
CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK SlowTask(INTERVAL := T#20ms, PRIORITY := 2);
TASK FastTask(INTERVAL := T#5ms, PRIORITY := 1);
PROGRAM Slow_1 WITH SlowTask : Slow;
PROGRAM Fast_1 WITH FastTask : Fast;
END_RESOURCE
END_CONFIGURATION
";
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(&path, source).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    assert!(program.parallel().is_some(), "built for a thread per task");
    let slow = program.variable("SLOW_1.COUNT").unwrap().clone();
    let fast = program.variable("FAST_1.COUNT").unwrap().clone();
    let (io, _) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let controller = Controller::new(scanner, None, true);

    controller
        .debug_set(&Breakpoints {
            lines: vec![3],
            ..Default::default()
        })
        .unwrap();
    let state = wait_for(&controller, "the slow task", |s| s.paused);
    assert!(state.task.eq_ignore_ascii_case("SlowTask"), "{state:?}");
    let (slow_then, fast_then) = (number(&controller, &slow), number(&controller, &fast));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(number(&controller, &slow), slow_then, "the slow task waits");
    assert!(
        number(&controller, &fast) > fast_then + 10,
        "the fast task goes on"
    );
    assert!(controller.fault().is_none(), "{:?}", controller.fault());
    controller.stop().unwrap();
}

#[test]
fn a_condition_and_a_hit_count_choose_the_passes_that_stop() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and a C++ compiler");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(&path, SOURCE).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    let count = program.variable("MAIN_1.COUNT").unwrap().clone();
    let (io, _) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let controller = Controller::new(scanner, None, true);
    let rule = |when: &str, hits: u32| plc_runtime_client::debug::Rule {
        line: 10,
        when: when.into(),
        hits,
    };
    // An unknown variable, or one that is no number, is refused.
    for when in ["MAIN_1.NOTHING > 1", "MAIN_1.ADDER > 1"] {
        assert!(controller
            .debug_set(&Breakpoints {
                lines: vec![10],
                conditions: vec![rule(when, 0)],
            })
            .is_err());
    }
    // Wait until Count is low enough that the condition is ahead.
    let deadline = Instant::now() + Duration::from_secs(10);
    while number(&controller, &count) < 2 {
        assert!(Instant::now() < deadline, "the program does not run");
        std::thread::sleep(Duration::from_millis(5));
    }
    let low = number(&controller, &count);
    let from = low + 20;
    let set = controller
        .debug_set(&Breakpoints {
            lines: vec![10],
            conditions: vec![rule(&format!("main_1.count >= {from} AND NOT FALSE"), 3)],
        })
        .unwrap();
    assert_eq!(set.breakpoints, [10]);
    // The third pass where it holds: Count is from + 2 before line 10 adds one.
    let state = wait_for(&controller, "the conditional breakpoint", |s| s.paused);
    assert_eq!(state.line, 10);
    assert_eq!(number(&controller, &count), from + 2);
    controller.debug_resume(Resume::Continue).unwrap();
    let state = wait_for(&controller, "the next third pass", |s| {
        s.paused && s.pauses == 2
    });
    assert_eq!(state.line, 10);
    assert_eq!(number(&controller, &count), from + 5);
    // Plain again: the next pass stops.
    controller
        .debug_set(&Breakpoints {
            lines: vec![10],
            ..Default::default()
        })
        .unwrap();
    controller.debug_resume(Resume::Continue).unwrap();
    wait_for(&controller, "a plain breakpoint", |s| {
        s.paused && s.pauses == 3
    });
    assert_eq!(number(&controller, &count), from + 6);
    assert!(controller.fault().is_none(), "{:?}", controller.fault());
    controller.stop().unwrap();
}
