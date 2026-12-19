//! Several tasks with their own intervals in one program, the CONFIGURATION as Studio writes it
//! (Studio 0.999.115): the base cycle is the shortest interval and each task runs every n-th
//! scan, in the order the tasks are declared (Studio declares them by priority).
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::io::SimulatedIo;
use procerion_runtime::native::NativeProgram;
use procerion_runtime::program::Program;
use procerion_runtime::scan::Scanner;
use procerion_runtime::toolchain::{Cxx, TaskSettings, Toolchain};
use std::path::{Path, PathBuf};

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

fn dint(program: &dyn Program, path: &str) -> i32 {
    let variable = program.variable(path).unwrap_or_else(|| panic!("no variable {path}"));
    i32::from_le_bytes(program.read(variable)[..4].try_into().unwrap())
}

const SOURCE: &str = "
PROGRAM Quick
VAR Count : DINT; END_VAR
Count := Count + 1;
END_PROGRAM
PROGRAM Slow
VAR Count : DINT; END_VAR
Count := Count + 1;
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK Fast(INTERVAL := T#10ms, PRIORITY := 0);
TASK MainTask(INTERVAL := T#100ms, PRIORITY := 5);
PROGRAM Quick_1 WITH Fast : Quick;
PROGRAM Quick_2 WITH Fast : Quick;
PROGRAM Slow_1 WITH MainTask : Slow;
END_RESOURCE
END_CONFIGURATION
";

#[test]
fn two_tasks_run_on_their_own_intervals() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(&path, SOURCE).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    let (io, _handle) = SimulatedIo::new(64);
    let mut scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let tasks = scanner.tasks();
    let names: Vec<_> = tasks.iter().map(|task| (task.name.to_ascii_uppercase(), task.every)).collect();
    assert_eq!(names, vec![("FAST".into(), 1), ("MAINTASK".into(), 10)]);
    for _ in 0..100 {
        scanner.scan();
    }
    let p = scanner.program();
    assert_eq!(dint(p, "QUICK_1.COUNT"), 100);
    assert_eq!(dint(p, "QUICK_2.COUNT"), 100);
    assert_eq!(dint(p, "SLOW_1.COUNT"), 10);
}

/// A thread per task (runtime v0.18.0): Fast keeps its 10 ms while Slow runs long, TIME()
/// advances so TON works, a VAR_GLOBAL is shared through STruC++'s lock, and each task
/// exchanges its own located I/O.
const THREADED: &str = "
PROGRAM Quick
VAR
    Count : DINT;
    Seen : DINT;
    Lamp AT %QX0.0 : BOOL;
    Button AT %IX0.0 : BOOL;
END_VAR
VAR_EXTERNAL Shared : DINT; END_VAR
Count := Count + 1;
Seen := Shared;
Lamp := Button;
END_PROGRAM
PROGRAM Slow
VAR
    Count : DINT;
    Work : LREAL;
    I : DINT;
    Timer : TON;
    Done : BOOL;
    Level AT %QW1 : INT;
END_VAR
VAR_EXTERNAL Shared : DINT; END_VAR
Count := Count + 1;
Shared := Shared + 1;
FOR I := 1 TO 2000000 DO
    Work := Work * 0.999999 + 1.0;
END_FOR;
Timer(IN := TRUE, PT := T#200ms);
Done := Timer.Q;
Level := DINT_TO_INT(Count);
END_PROGRAM

CONFIGURATION Config0
VAR_GLOBAL Shared : DINT; END_VAR
RESOURCE Res0 ON PLC
TASK Fast(INTERVAL := T#10ms, PRIORITY := 0);
TASK MainTask(INTERVAL := T#100ms, PRIORITY := 5);
PROGRAM Quick_1 WITH Fast : Quick;
PROGRAM Slow_1 WITH MainTask : Slow;
END_RESOURCE
END_CONFIGURATION
";

#[test]
fn each_task_runs_on_its_own_thread() {
    use procerion_runtime::scan::Running;
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(&path, THREADED).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    let parallel = program.parallel().expect("built for several threads");
    assert_eq!(parallel.priorities, vec![0, 5]);
    assert_eq!(parallel.located.iter().map(Vec::len).collect::<Vec<_>>(), vec![2, 1]);
    let (io, handle) = SimulatedIo::new(64);
    handle.set_input_bit(0, 0, true);
    let scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let running = Running::start(scanner, None);
    std::thread::sleep(std::time::Duration::from_millis(1000));
    let status = running.status();
    let scanner = running.stop();
    eprintln!("{status:#?}");
    assert_eq!(status.threads, 2);
    assert_eq!(status.bus_task.as_deref().map(str::to_ascii_uppercase).as_deref(), Some("FAST"));
    let (fast, slow) = (&status.tasks[0], &status.tasks[1]);
    assert_eq!((fast.period_ns, slow.period_ns), (10_000_000, 100_000_000));
    assert!((60..=110).contains(&fast.runs), "Fast keeps its interval: {fast:?}");
    assert!((6..=11).contains(&slow.runs), "{slow:?}");
    let p = scanner.program();
    assert!(p.read(p.variable("SLOW_1.DONE").unwrap())[0] != 0, "TON ran out after 200 ms");
    let seen = dint(p, "QUICK_1.SEEN");
    let shared = dint(p, "SHARED");
    assert!(seen > 0 && seen <= shared, "Fast sees Slow's global: {seen} of {shared}");
    assert!(handle.output_bit(0, 0), "Fast's lamp follows its button");
    let level = i16::from_le_bytes(handle.output_bytes(2, 2).try_into().unwrap());
    assert!(level > 0, "Slow's output reaches the I/O through the bus task: {level}");
}

/// The bus cycle task Studio chose (runtime v0.19.0): the slow task exchanges the I/O while
/// the fast one keeps its own interval.
#[test]
fn the_chosen_bus_cycle_task_exchanges_the_io() {
    use procerion_runtime::scan::Running;
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let source = THREADED.replace(
        "\nCONFIGURATION Config0",
        "\n// procerion:bus_task MainTask\nCONFIGURATION Config0",
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(&path, source).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    assert_eq!(program.parallel().expect("several threads").bus, Some(1));
    let (io, handle) = SimulatedIo::new(64);
    handle.set_input_bit(0, 0, true);
    let scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let running = Running::start(scanner, None);
    std::thread::sleep(std::time::Duration::from_millis(600));
    let status = running.status();
    let _scanner = running.stop();
    assert_eq!(
        status
            .bus_task
            .as_deref()
            .map(str::to_ascii_uppercase)
            .as_deref(),
        Some("MAINTASK")
    );
    assert!(
        status.tasks[0].runs >= 35,
        "Fast keeps its interval: {:?}",
        status.tasks[0]
    );
    assert!(handle.output_bit(0, 0), "Fast's lamp still reaches the I/O");
    let level = i16::from_le_bytes(handle.output_bytes(2, 2).try_into().unwrap());
    assert!(level > 0, "{level}");
}

#[test]
fn the_bus_cycle_task_line_is_read_from_the_configuration() {
    use procerion_runtime::toolchain::bus_task;
    assert_eq!(
        bus_task("// procerion:bus_task POU_MPBUS\nCONFIGURATION C"),
        Some("POU_MPBUS".into())
    );
    assert_eq!(
        bus_task("  // procerion:bus_task  Fast  "),
        Some("Fast".into())
    );
    assert_eq!(bus_task("CONFIGURATION C"), None);
    for bad in [
        "// procerion:bus_task",
        "// procerion:bus_task 1x",
        "// procerion:bus_task a\"b",
        "// procerion:bus_task a b",
    ] {
        assert_eq!(bus_task(bad), None, "{bad}");
    }
}

/// Event and freewheeling tasks (runtime v0.20.0): `SINGLE := Go` runs on each rising edge of
/// Go, a task without INTERVAL runs again after a short pause, and an event that never comes
/// never runs its task.
const EVENTS: &str = "
PROGRAM Quick
VAR Count : DINT; Start : BOOL; END_VAR
VAR_EXTERNAL Go : BOOL; END_VAR
Count := Count + 1;
Go := (Count MOD 20) < 10;
END_PROGRAM
PROGRAM OnEvent
VAR Count : DINT; END_VAR
Count := Count + 1;
END_PROGRAM
PROGRAM Free
VAR Count : DINT; END_VAR
Count := Count + 1;
END_PROGRAM

CONFIGURATION Config0
VAR_GLOBAL Go : BOOL; END_VAR
RESOURCE Res0 ON PLC
TASK Fast(INTERVAL := T#10ms, PRIORITY := 0);
TASK Ev(SINGLE := Go, PRIORITY := 2);
TASK Never(SINGLE := Quick_1.Start, PRIORITY := 3);
TASK Wheel(PRIORITY := 9);
PROGRAM Quick_1 WITH Fast : Quick;
PROGRAM OnEvent_1 WITH Ev : OnEvent;
PROGRAM OnEvent_2 WITH Never : OnEvent;
PROGRAM Free_1 WITH Wheel : Free;
END_RESOURCE
END_CONFIGURATION
";

#[test]
fn event_and_freewheeling_tasks_run_when_they_should() {
    use procerion_runtime::scan::Running;
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(&path, EVENTS).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    let parallel = program.parallel().expect("several threads");
    assert_eq!(
        parallel.events,
        vec![None, Some("GO".into()), Some("QUICK_1.START".into()), None]
    );
    let (io, _handle) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let running = Running::start(scanner, None);
    std::thread::sleep(std::time::Duration::from_millis(1000));
    let status = running.status();
    let scanner = running.stop();
    eprintln!("{status:#?}");
    assert_eq!(status.threads, 4);
    assert_eq!(status.bus_task.as_deref().map(str::to_ascii_uppercase).as_deref(), Some("FAST"));
    assert_eq!((status.tasks[1].period_ns, status.tasks[3].period_ns), (0, 0));
    let p = scanner.program();
    // Go is TRUE for 100 ms of every 200 ms: about five rising edges in a second.
    let events = dint(p, "ONEVENT_1.COUNT");
    assert!((3..=7).contains(&events), "one run per rising edge: {events}");
    assert_eq!(dint(p, "ONEVENT_2.COUNT"), 0, "no edge, no run");
    let free = dint(p, "FREE_1.COUNT");
    assert!(free > 100, "freewheeling runs again and again: {free}");
}

#[test]
fn an_event_variable_must_be_a_bool_in_the_program() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    for (single, expected) in [("Quick_1.Count", "not BOOL"), ("Nowhere", "not in the program")] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Main.st");
        std::fs::write(&path, EVENTS.replace("SINGLE := Go", &format!("SINGLE := {single}"))).unwrap();
        let error = toolchain
            .build(&path, dir.path(), &TaskSettings::default())
            .err()
            .unwrap_or_else(|| panic!("{single} was accepted"));
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn event_tasks_are_read_from_the_task_declarations() {
    use procerion_runtime::toolchain::event_tasks;
    let tasks = event_tasks(
        "(* TASK Old(SINGLE := Gone); *)\n// TASK Off(SINGLE := Off)\nVAR MainTask : BOOL; END_VAR\n\
         TASK Ev ( PRIORITY := 2, single := Main_1.Start );\ntask Cyc(INTERVAL := T#10ms);\n\
         s := 'TASK X(SINGLE := Y)';\nTASK Bad(SINGLE := 1x);",
    );
    assert_eq!(tasks, vec![("Ev".to_string(), "Main_1.Start".to_string())]);
}
