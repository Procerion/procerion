//! The watchdog: scans that overrun their cycle without a pause, and a scan that hangs. On a
//! device the stuck scan thread would also lose its real-time priority; here it only matters
//! that the runtime notices, refuses what it cannot do and remembers it over a restart.
use plc_runtime_client::{ErrorKind, RunState};
use procerion_runtime::control::Controller;
use procerion_runtime::io::{SimulatedHandle, SimulatedIo};
use procerion_runtime::program::fake::FakeProgram;
use procerion_runtime::program::{Area, Task, Width};
use procerion_runtime::scan::{Guard, Running, Scanner};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A 10 ms task that sets %QX0.0 and then waits `scan` or, while `hang` is set, forever.
fn program(scan: Duration, hang: Arc<AtomicBool>) -> FakeProgram {
    FakeProgram::new(
        vec![Task {
            name: "Main".into(),
            interval_ns: 10_000_000,
        }],
        vec![("Main.Lamp", "BOOL", Some((Area::Output, Width::Bit, 0, 0)))],
        Box::new(move |_, cells| {
            let lamp = FakeProgram::cell(cells, "Main.Lamp");
            cells[lamp].bytes[0] = 1;
            std::thread::sleep(scan);
            while hang.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(1));
            }
        }),
    )
}

fn scanner(program: FakeProgram) -> (Scanner, SimulatedHandle) {
    let (io, handle) = SimulatedIo::new(64);
    (
        Scanner::new(Box::new(program), Box::new(io), None, None).unwrap(),
        handle,
    )
}

fn guard(halt_file: &Path) -> Guard {
    Guard {
        priority: None,
        watchdog_ns: Some(100_000_000),
        halt_file: Some(halt_file.to_path_buf()),
    }
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_default_limit_is_ten_cycles_and_at_least_100_ms() {
    let (scanner, _) = scanner(program(Duration::ZERO, Arc::default()));
    let running = Running::start(scanner, None);
    assert_eq!(running.status().watchdog_ns, 100_000_000);
    assert_eq!(running.status().fault, None);
    drop(running.stop());
    assert_eq!(
        procerion_runtime::scan::default_watchdog_ns(50_000_000),
        500_000_000
    );
}

#[test]
fn overload_stops_the_program_turns_outputs_off_and_is_remembered() {
    let dir = tempfile::tempdir().unwrap();
    let halt_file = dir.path().join("halted.txt");
    // 15 ms scans in a 10 ms cycle: never a pause.
    let (scanner, handle) = scanner(program(Duration::from_millis(15), Arc::default()));
    let controller = Controller::guarded(scanner, guard(&halt_file), true);
    wait_for("the lamp", || handle.output_bit(0, 0));
    wait_for("the watchdog", || controller.run_state() == RunState::Error);
    let fault = controller.fault().unwrap();
    assert!(fault.contains("overloaded"), "{fault}");
    assert_eq!(std::fs::read_to_string(&halt_file).unwrap(), fault);
    // The scan thread ends by itself; the outputs are off and the program can still be read.
    wait_for("the loop to end", || controller.stop().is_ok());
    assert!(!handle.output_bit(0, 0), "outputs are off");
    assert!(controller.read(vec![]).is_ok());
    assert_eq!(controller.run_state(), RunState::Error);

    // After a restart the program is not started again.
    let (scanner2, _) = self::scanner(program(Duration::ZERO, Arc::default()));
    drop(controller.into_scanner());
    let restarted = Controller::guarded(scanner2, guard(&halt_file), true);
    assert_eq!(restarted.run_state(), RunState::Error);
    assert_eq!(restarted.fault().as_deref(), Some(fault.as_str()));

    // A manual start clears the fault.
    restarted.start().unwrap();
    assert_eq!(restarted.run_state(), RunState::Running);
    assert_eq!(restarted.fault(), None);
    assert!(!halt_file.exists());
    drop(restarted.into_scanner());
}

#[test]
fn a_hanging_scan_is_reported_and_refuses_what_cannot_be_done() {
    let dir = tempfile::tempdir().unwrap();
    let halt_file = dir.path().join("halted.txt");
    let hang = Arc::new(AtomicBool::new(false));
    let (scanner, handle) = scanner(program(Duration::ZERO, hang.clone()));
    let controller = Controller::guarded(scanner, guard(&halt_file), true);
    wait_for("a scan", || {
        controller.scan_status().is_some_and(|s| s.scans > 2)
    });
    assert!(handle.output_bit(0, 0));
    hang.store(true, Ordering::Relaxed);
    wait_for("the watchdog", || controller.run_state() == RunState::Error);
    let fault = controller.fault().unwrap();
    assert!(fault.contains("loop"), "{fault}");
    // The scan thread cannot write while it hangs; the watchdog turned the outputs off.
    assert!(fault.contains("The outputs are off"), "{fault}");
    assert!(!handle.output_bit(0, 0), "outputs are off");
    assert!(halt_file.exists());
    assert_eq!(
        controller.scan_status().unwrap().fault.as_deref(),
        Some(fault.as_str())
    );

    // Nothing that needs the scan thread can be done while it hangs.
    for refused in [
        controller.stop(),
        controller.start(),
        controller.read(vec![]).map(|_| ()),
        controller.replace(Box::new(program(Duration::ZERO, Arc::default()))),
    ] {
        assert_eq!(refused.unwrap_err().kind, Some(ErrorKind::InvalidState));
    }

    // If the scan comes back after all, the loop ends and the program can be started again.
    // Its last scan writes no outputs; they come back only with a new start.
    hang.store(false, Ordering::Relaxed);
    wait_for("the scan thread", || controller.stop().is_ok());
    assert!(!handle.output_bit(0, 0), "outputs stay off");
    assert_eq!(controller.run_state(), RunState::Error);
    controller.start().unwrap();
    assert_eq!(controller.run_state(), RunState::Running);
    wait_for("the lamp again", || handle.output_bit(0, 0));
    assert!(!halt_file.exists());
    drop(controller.into_scanner());
}
