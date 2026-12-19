//! Mutexes and semaphores from the `sync` library (IEC 61131-3:2025, 6.9; runtime v0.32.0): the
//! lock lives in the program's glue, shared by the instances with the same name.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::io::SimulatedIo;
use procerion_runtime::native::NativeProgram;
use procerion_runtime::program::Program;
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

/// Version 0.2.0 (Studio 0.999.178) has the functions as well.
const EXPORTS: [&str; 8] = [
    "MUTEX",
    "SEMA",
    "LOCK",
    "TRYLOCK",
    "UNLOCK",
    "ACQUIRE",
    "TRY_ACQUIRE",
    "RELEASE",
];

/// The library's sources, as Studio puts them before the program.
fn library() -> String {
    sources("0.1.0", &EXPORTS[..2])
}

fn sources(version: &str, exports: &[&str]) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../libraries/sync")
        .join(version);
    exports
        .iter()
        .map(|name| std::fs::read_to_string(dir.join(format!("{name}.st"))).unwrap())
        .collect::<Vec<_>>()
        .join("\n")
}

fn build(toolchain: &Toolchain, program: &str) -> (tempfile::TempDir, NativeProgram) {
    build_with(toolchain, &library(), program)
}

fn build_with(
    toolchain: &Toolchain,
    library: &str,
    program: &str,
) -> (tempfile::TempDir, NativeProgram) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(&path, format!("{library}\n{program}")).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    (dir, program)
}

fn dint(program: &dyn Program, path: &str) -> i32 {
    let variable = program
        .variable(path)
        .unwrap_or_else(|| panic!("no variable {path}"));
    i32::from_le_bytes(program.read(variable)[..4].try_into().unwrap())
}

fn bools(program: &dyn Program, path: &str, count: usize) -> Vec<bool> {
    (0..count)
        .map(|i| {
            let variable = program
                .variable(&format!("{path}[{i}]"))
                .unwrap_or_else(|| panic!("no {path}[{i}]"));
            program.read(variable)[0] != 0
        })
        .collect()
}

const ONE_THREAD: &str = "
PROGRAM Check
VAR
    First : MUTEX := (NAME := 'A');
    Second : MUTEX := (NAME := 'A');
    Other : MUTEX := (NAME := 'Free');
    Pool : SEMA := (NAME := 'Pool', INIT := 2);
    Wrong : SEMA := (NAME := 'A');
    R : ARRAY [0..13] OF BOOL;
    Done : BOOL;
END_VAR
IF NOT Done THEN
    R[0] := First.TRYLOCK();      (* TRUE: free *)
    R[1] := Second.TRYLOCK();     (* FALSE: First holds it *)
    R[2] := Second.UNLOCK();      (* FALSE: Second does not hold it *)
    R[3] := First.LOCK();         (* FALSE: First holds it already *)
    R[4] := First.UNLOCK();       (* TRUE *)
    R[5] := Second.LOCK();       (* TRUE: one thread, so no waiting, and it is free *)
    R[6] := Other.TRYLOCK();       (* TRUE: another name *)
    R[7] := Second.UNLOCK();
    R[7] := R[7] AND Other.UNLOCK();
    R[8] := Pool.TRY_ACQUIRE();   (* TRUE: 2 -> 1 *)
    R[9] := Pool.ACQUIRE();        (* TRUE: 1 -> 0 *)
    R[10] := Pool.TRY_ACQUIRE();   (* FALSE: 0 *)
    (* Two statements: STruC++ evaluates both sides of AND, in no set order. *)
    R[11] := Pool.RELEASE();
    R[11] := R[11] AND Pool.TRY_ACQUIRE();
    R[12] := Wrong.TRY_ACQUIRE(); (* FALSE: A is a MUTEX *)
    R[13] := Pool.ACQUIRE();      (* FALSE: 0, and one thread cannot wait *)
    Done := TRUE;
END_IF;
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#10ms, PRIORITY := 1);
PROGRAM Check_1 WITH MainTask : Check;
END_RESOURCE
END_CONFIGURATION
";

#[test]
fn instances_with_the_same_name_share_one_lock() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let (_dir, program) = build(&toolchain, ONE_THREAD);
    let (io, _handle) = SimulatedIo::new(64);
    let mut scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    scanner.scan();
    let r = bools(scanner.program(), "CHECK_1.R", 14);
    let want = [
        true, false, false, false, true, true, true, true, true, true, false, true, false, false,
    ];
    assert_eq!(r, want);
}

/// Two tasks on their own threads add one to a global in many small steps: without the mutex
/// some additions are lost, with it every one counts.
const RACE: &str = "
PROGRAM Adder
VAR
    Guard : MUTEX := (NAME := 'Counter');
    Copy : DINT;
    I : DINT;
    Work : LREAL;
    Done : DINT;
    Missed : DINT;
END_VAR
VAR_EXTERNAL Guarded : DINT; Unguarded : DINT; END_VAR
Copy := Unguarded;
FOR I := 1 TO 20000 DO Work := Work * 0.5 + 1.0; END_FOR;
Unguarded := Copy + 1;
IF Guard.LOCK() THEN
    Copy := Guarded;
    FOR I := 1 TO 20000 DO Work := Work * 0.5 + 1.0; END_FOR;
    Guarded := Copy + 1;
    Guard.UNLOCK();
    Done := Done + 1;
ELSE
    Missed := Missed + 1;
END_IF;
END_PROGRAM

CONFIGURATION Config0
VAR_GLOBAL Guarded : DINT; Unguarded : DINT; END_VAR
RESOURCE Res0 ON PLC
TASK First(INTERVAL := T#1ms, PRIORITY := 1);
TASK Second(INTERVAL := T#1ms, PRIORITY := 2);
PROGRAM Adder_1 WITH First : Adder;
PROGRAM Adder_2 WITH Second : Adder;
END_RESOURCE
END_CONFIGURATION
";

#[test]
fn a_mutex_keeps_two_tasks_from_losing_updates() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let (_dir, program) = build(&toolchain, RACE);
    let (io, _handle) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let guard = Guard {
        watchdog_ns: Some(10_000_000_000),
        ..Guard::default()
    };
    let running = Running::start_guarded(scanner, guard);
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(running.status().threads, 2);
    let scanner = running.stop();
    let p = scanner.program();
    let (one, two) = (dint(p, "ADDER_1.DONE"), dint(p, "ADDER_2.DONE"));
    let (guarded, unguarded) = (dint(p, "GUARDED"), dint(p, "UNGUARDED"));
    eprintln!("done {one} + {two}, guarded {guarded}, unguarded {unguarded}");
    assert!(one > 10 && two > 10, "both tasks ran");
    // LOCK waits; only a wait under way when the runtime stops ends with FALSE.
    let missed = dint(p, "ADDER_1.MISSED") + dint(p, "ADDER_2.MISSED");
    assert!(missed <= 2, "LOCK waits: {missed} refused");
    assert_eq!(guarded, one + two, "no update lost under the mutex");
    assert!(unguarded <= one + two);
}

/// A task waits for a lock another task never gives back; stopping ends the wait, and so does
/// the watchdog when the wait runs past it.
const STUCK: &str = "
PROGRAM Holder
VAR Guard : MUTEX := (NAME := 'Held'); Got : BOOL; END_VAR
IF NOT Got THEN Got := Guard.LOCK(); END_IF;
END_PROGRAM
PROGRAM Waiter
VAR Guard : MUTEX := (NAME := 'Held'); Got : DINT; Refused : DINT; Runs : DINT; Pool : SEMA := (NAME := 'Empty', INIT := 0); END_VAR
Runs := Runs + 1;
IF Guard.LOCK() THEN Got := Got + 1; Guard.UNLOCK(); ELSE Refused := Refused + 1; END_IF;
IF Pool.ACQUIRE() THEN Got := Got + 1; ELSE Refused := Refused + 1; END_IF;
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK Fast(INTERVAL := T#5ms, PRIORITY := 1);
TASK Slow(INTERVAL := T#10ms, PRIORITY := 2);
PROGRAM Holder_1 WITH Fast : Holder;
PROGRAM Waiter_1 WITH Slow : Waiter;
END_RESOURCE
END_CONFIGURATION
";

#[test]
fn stopping_or_the_watchdog_ends_a_wait() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    // Stopping: the waiter is in LOCK when the runtime stops.
    let (_dir, program) = build(&toolchain, STUCK);
    let (io, _handle) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let guard = Guard {
        watchdog_ns: Some(10_000_000_000),
        ..Guard::default()
    };
    let running = Running::start_guarded(scanner, guard);
    std::thread::sleep(Duration::from_millis(400));
    let asked = Instant::now();
    let scanner = running.stop();
    assert!(
        asked.elapsed() < Duration::from_secs(2),
        "the wait ended: {:?}",
        asked.elapsed()
    );
    let p = scanner.program();
    assert_eq!(
        (dint(p, "WAITER_1.GOT"), dint(p, "WAITER_1.RUNS")),
        (0, 1),
        "it waited all along"
    );

    // The watchdog: a wait of more than 300 ms is a hung task; the wait ends, so the thread does.
    let (_dir, program) = build(&toolchain, STUCK);
    let (io, _handle) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let guard = Guard {
        watchdog_ns: Some(300_000_000),
        ..Guard::default()
    };
    let running = Running::start_guarded(scanner, guard);
    let started = Instant::now();
    while running.fault().is_none() && started.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(running.fault().is_some(), "the watchdog tripped");
    let waited = Instant::now();
    while running.is_stuck() && waited.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!running.is_stuck(), "the waiting thread ended");
    let scanner = running.stop();
    assert_eq!(dint(scanner.program(), "WAITER_1.GOT"), 0);
}

/// Version 0.2.0 on one thread: a global instance used through the functions, the lock owned by
/// the task (here: the thread) that took it, an instance without NAME a lock of its own.
const ONE_THREAD_SHARED: &str = "
VAR_GLOBAL
    Shared : MUTEX;
    Pool : SEMA := (INIT := 1);
END_VAR

PROGRAM Check
VAR_EXTERNAL Shared : MUTEX; Pool : SEMA; END_VAR
VAR
    Named : MUTEX := (NAME := 'A');
    Same : MUTEX := (NAME := 'A');
    Own : MUTEX;
    R : ARRAY [0..13] OF BOOL;
    Done : BOOL;
END_VAR
IF NOT Done THEN
    R[0] := LOCK(Shared);         (* TRUE: free *)
    R[1] := Shared.HELD;          (* TRUE *)
    R[2] := TRYLOCK(Shared);      (* FALSE: this task holds it already *)
    R[3] := UNLOCK(Shared);       (* TRUE *)
    R[4] := Shared.HELD;          (* FALSE *)
    R[5] := UNLOCK(Shared);       (* FALSE: not held *)
    R[6] := TRYLOCK(Named);       (* TRUE *)
    R[7] := TRYLOCK(Same);        (* FALSE: the same name, held *)
    R[8] := TRYLOCK(Own);         (* TRUE: no name, its own lock *)
    R[9] := Shared.TRYLOCK();     (* TRUE: the methods still work *)
    UNLOCK(Named); UNLOCK(Own); UNLOCK(Shared);
    R[10] := TRY_ACQUIRE(Pool);   (* TRUE: 1 -> 0 *)
    R[11] := ACQUIRE(Pool);       (* FALSE: 0, and one thread cannot wait *)
    R[12] := RELEASE(Pool);       (* TRUE: 0 -> 1 *)
    R[13] := Pool.TRY_ACQUIRE();  (* TRUE *)
    Done := TRUE;
END_IF;
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#10ms, PRIORITY := 1);
PROGRAM Check_1 WITH MainTask : Check;
END_RESOURCE
END_CONFIGURATION
";

#[test]
fn a_global_instance_is_one_lock_used_through_the_functions() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let (_dir, program) = build_with(&toolchain, &sources("0.2.0", &EXPORTS), ONE_THREAD_SHARED);
    let (io, _handle) = SimulatedIo::new(64);
    let mut scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    scanner.scan();
    let r = bools(scanner.program(), "CHECK_1.R", 14);
    let want = [
        true, true, false, true, false, false, true, false, true, true, true, false, true, true,
    ];
    assert_eq!(r, want);
}

/// Version 0.2.0: two tasks on their own threads share one global MUTEX through LOCK and UNLOCK,
/// as the standard has it, and no update is lost.
const RACE_SHARED: &str = "
VAR_GLOBAL
    Guard : MUTEX;
END_VAR

PROGRAM Adder
VAR
    Copy : DINT;
    I : DINT;
    Work : LREAL;
    Done : DINT;
    Missed : DINT;
END_VAR
VAR_EXTERNAL Guard : MUTEX; Guarded : DINT; END_VAR
IF LOCK(Guard) THEN
    Copy := Guarded;
    FOR I := 1 TO 20000 DO Work := Work * 0.5 + 1.0; END_FOR;
    Guarded := Copy + 1;
    UNLOCK(Guard);
    Done := Done + 1;
ELSE
    Missed := Missed + 1;
END_IF;
END_PROGRAM

CONFIGURATION Config0
VAR_GLOBAL Guarded : DINT; END_VAR
RESOURCE Res0 ON PLC
TASK First(INTERVAL := T#1ms, PRIORITY := 1);
TASK Second(INTERVAL := T#1ms, PRIORITY := 2);
PROGRAM Adder_1 WITH First : Adder;
PROGRAM Adder_2 WITH Second : Adder;
END_RESOURCE
END_CONFIGURATION
";

#[test]
fn two_tasks_share_one_global_mutex() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let (_dir, program) = build_with(&toolchain, &sources("0.2.0", &EXPORTS), RACE_SHARED);
    let (io, _handle) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let guard = Guard {
        watchdog_ns: Some(10_000_000_000),
        ..Guard::default()
    };
    let running = Running::start_guarded(scanner, guard);
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(running.status().threads, 2);
    let scanner = running.stop();
    let p = scanner.program();
    let (one, two) = (dint(p, "ADDER_1.DONE"), dint(p, "ADDER_2.DONE"));
    let guarded = dint(p, "GUARDED");
    eprintln!("done {one} + {two}, guarded {guarded}");
    assert!(one > 10 && two > 10, "both tasks ran");
    let missed = dint(p, "ADDER_1.MISSED") + dint(p, "ADDER_2.MISSED");
    assert!(missed <= 2, "LOCK waits: {missed} refused");
    assert_eq!(guarded, one + two, "no update lost under the shared mutex");
}
