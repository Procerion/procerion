//! The program follows the RUN/STOP switch (runtime v0.16.0).
use plc_runtime_client::{ErrorKind, RunState};
use procerion_runtime::control::Controller;
use procerion_runtime::io::{SimulatedHandle, SimulatedIo};
use procerion_runtime::program::fake::FakeProgram;
use procerion_runtime::program::{Area, Task, Width};
use procerion_runtime::run_switch::Position;
use procerion_runtime::scan::Scanner;
use std::time::{Duration, Instant};

/// A 10 ms task that sets %QX0.0.
fn program() -> FakeProgram {
    FakeProgram::new(
        vec![Task {
            name: "Main".into(),
            interval_ns: 10_000_000,
        }],
        vec![("Main.Lamp", "BOOL", Some((Area::Output, Width::Bit, 0, 0)))],
        Box::new(|_, cells| {
            let lamp = FakeProgram::cell(cells, "Main.Lamp");
            cells[lamp].bytes[0] = 1;
        }),
    )
}

fn controller(start: bool) -> (Controller, SimulatedHandle) {
    let (io, handle) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(program()), Box::new(io), None, None).unwrap();
    (Controller::new(scanner, None, start), handle)
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn stop_stops_the_program_and_run_starts_it_again() {
    let (controller, handle) = controller(true);
    // The first position only records it.
    controller.set_switch(Position::Run);
    assert_eq!(controller.run_state(), RunState::Running);
    wait_for("the lamp", || handle.output_bit(0, 0));

    controller.set_switch(Position::Stop);
    assert_eq!(controller.run_state(), RunState::Stopped);
    assert!(!handle.output_bit(0, 0), "outputs are off at STOP");
    let refused = controller.start().unwrap_err();
    assert_eq!(refused.kind, Some(ErrorKind::InvalidState));
    assert!(refused.message.contains("RUN/STOP"), "{}", refused.message);

    // A deploy at STOP keeps the new program stopped.
    controller.replace(Box::new(program())).unwrap();
    assert_eq!(controller.run_state(), RunState::Stopped);

    controller.set_switch(Position::Run);
    assert_eq!(controller.run_state(), RunState::Running);
    wait_for("the lamp again", || handle.output_bit(0, 0));
    drop(controller.into_scanner());
}

/// I/O that says when it is closed, as the K-bus is when dropped.
struct Closable(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl procerion_runtime::io::IoAdapter for Closable {
    fn read_inputs(&mut self, _inputs: &mut [u8]) {}
    fn write_outputs(&mut self, _outputs: &[u8]) {}
    fn name(&self) -> &str {
        "closable"
    }
}

impl Drop for Closable {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Before an update replaces the runtime, the program stops and its I/O is closed: the new
/// runtime opens the K-bus itself (runtime v0.20.1).
#[test]
fn an_update_lets_go_of_the_program_and_its_io() {
    let closed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let scanner = Scanner::new(Box::new(program()), Box::new(Closable(closed.clone())), None, None).unwrap();
    let controller = Controller::new(scanner, None, true);
    assert_eq!(controller.run_state(), RunState::Running);
    controller.release().unwrap();
    assert!(closed.load(std::sync::atomic::Ordering::SeqCst), "the I/O is closed");
    assert!(controller.start().is_err() || controller.run_state() != RunState::Running);
}

#[test]
fn a_first_run_does_not_start_a_program_that_waits() {
    // autostart off, or the switch was at STOP when the runtime started.
    let (controller, _) = controller(false);
    controller.set_switch(Position::Run);
    assert_eq!(controller.run_state(), RunState::Stopped);
    controller.start().unwrap();
    assert_eq!(controller.run_state(), RunState::Running);
    drop(controller.into_scanner());
}
