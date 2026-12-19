//! Write, force and release (plugin API v1.5) in the scan loop and over the controller.
use plc_runtime_client::{
    ErrorKind, IecValue, Symbol, WriteMode, WriteRequest, WriteTarget, WRITE_METHOD,
};
use procerion_runtime::control::Controller;
use procerion_runtime::io::SimulatedIo;
use procerion_runtime::program::fake::FakeProgram;
use procerion_runtime::program::{Area, Program, Task, Width};
use procerion_runtime::scan::{Scanner, WriteJob, WriteKind};
use std::time::{Duration, Instant};

/// `Lamp := Start; IF Start THEN Count := Count + 1; END_IF; Setpoint` is never assigned.
fn program() -> FakeProgram {
    FakeProgram::new(
        vec![Task {
            name: "Main".into(),
            interval_ns: 10_000_000,
        }],
        vec![
            ("Main.Start", "BOOL", Some((Area::Input, Width::Bit, 0, 0))),
            ("Main.Lamp", "BOOL", Some((Area::Output, Width::Bit, 0, 0))),
            ("Main.Count", "INT", None),
            ("Main.Setpoint", "REAL", None),
        ],
        Box::new(|_, cells| {
            let at = |cells: &mut [_], path| FakeProgram::cell(cells, path);
            let start = cells[at(cells, "Main.Start")].bytes[0];
            let lamp = at(cells, "Main.Lamp");
            cells[lamp].bytes[0] = start;
            if start != 0 {
                let i = at(cells, "Main.Count");
                let n = i16::from_le_bytes([cells[i].bytes[0], cells[i].bytes[1]]) + 1;
                cells[i].bytes[..2].copy_from_slice(&n.to_le_bytes());
            }
        }),
    )
}

fn job(scanner: &Scanner, path: &str, kind: WriteKind, bytes: &[u8]) -> WriteJob {
    WriteJob {
        variable: scanner.program().variable(path).unwrap().clone(),
        kind,
        bytes: bytes.to_vec(),
    }
}

fn read(scanner: &Scanner, path: &str) -> Vec<u8> {
    let program = scanner.program();
    program.read(program.variable(path).unwrap())
}

#[test]
fn a_force_holds_against_the_program_and_the_inputs_until_released() {
    let (io, handle) = SimulatedIo::new(8);
    let mut scanner = Scanner::new(Box::new(program()), Box::new(io), None, None).unwrap();
    scanner.scan();
    assert!(!handle.output_bit(0, 0));
    // The program assigns Lamp := Start (FALSE); the force wins, also at the output.
    scanner
        .apply(&[job(&scanner, "Main.Lamp", WriteKind::Force, &[1])])
        .unwrap();
    for _ in 0..3 {
        scanner.scan();
        assert_eq!(read(&scanner, "Main.Lamp"), [1]);
        assert!(handle.output_bit(0, 0));
    }
    assert_eq!(scanner.forced(), ["MAIN.LAMP"]);
    // A forced input wins over the I/O: the program sees Start = TRUE and counts.
    scanner
        .apply(&[job(&scanner, "Main.Start", WriteKind::Force, &[1])])
        .unwrap();
    scanner.scan();
    scanner.scan();
    assert_eq!(read(&scanner, "Main.Start"), [1]);
    assert_eq!(read(&scanner, "Main.Count"), 2i16.to_le_bytes());
    // Released: the program and the inputs own the variables again.
    scanner
        .apply(&[
            job(&scanner, "Main.Lamp", WriteKind::Release, &[]),
            job(&scanner, "Main.Start", WriteKind::Release, &[]),
        ])
        .unwrap();
    scanner.scan();
    assert_eq!(read(&scanner, "Main.Lamp"), [0]);
    assert!(!handle.output_bit(0, 0));
    assert!(scanner.forced().is_empty());
}

#[test]
fn a_write_lasts_until_the_program_assigns_the_variable() {
    let (io, _handle) = SimulatedIo::new(8);
    let mut scanner = Scanner::new(Box::new(program()), Box::new(io), None, None).unwrap();
    scanner
        .apply(&[
            job(
                &scanner,
                "Main.Setpoint",
                WriteKind::Write,
                &21.5f32.to_le_bytes(),
            ),
            job(&scanner, "Main.Lamp", WriteKind::Write, &[1]),
        ])
        .unwrap();
    // Read at once, before any scan (the loop may be stopped).
    assert_eq!(read(&scanner, "Main.Lamp"), [1]);
    scanner.scan();
    // Setpoint is never assigned and keeps the value; Lamp is assigned every scan.
    assert_eq!(read(&scanner, "Main.Setpoint"), 21.5f32.to_le_bytes());
    assert_eq!(read(&scanner, "Main.Lamp"), [0]);
}

#[test]
fn a_wrong_length_changes_nothing_and_a_new_program_drops_the_forces() {
    let (io, _handle) = SimulatedIo::new(8);
    let mut scanner = Scanner::new(Box::new(program()), Box::new(io), None, None).unwrap();
    let error = scanner
        .apply(&[
            job(&scanner, "Main.Lamp", WriteKind::Force, &[1]),
            job(&scanner, "Main.Count", WriteKind::Force, &[1, 2, 3]),
        ])
        .unwrap_err();
    assert!(error.contains("MAIN.COUNT"), "{error}");
    assert!(scanner.forced().is_empty());
    scanner
        .apply(&[job(&scanner, "Main.Lamp", WriteKind::Force, &[1])])
        .unwrap();
    assert!(scanner.swap_program(Box::new(program())).is_ok());
    assert!(scanner.forced().is_empty());
    scanner.scan();
    assert_eq!(read(&scanner, "Main.Lamp"), [0]);
}

fn symbol(scanner_program: &dyn Program, path: &str) -> Symbol {
    let variable = scanner_program.variable(path).unwrap();
    Symbol {
        path: variable.path.clone(),
        kind: variable.kind.clone(),
        address: serde_json::json!({"array": variable.array, "element": variable.element}),
    }
}

fn request(mode: WriteMode, targets: Vec<WriteTarget>) -> WriteRequest {
    WriteRequest {
        program: "fake".into(),
        mode,
        targets,
    }
}

#[test]
fn the_controller_forces_while_running_and_stopped_and_checks_the_program() {
    let fake = program();
    let lamp = symbol(&fake, "Main.Lamp");
    let setpoint = symbol(&fake, "Main.Setpoint");
    let (io, handle) = SimulatedIo::new(8);
    let scanner = Scanner::new(Box::new(fake), Box::new(io), None, None).unwrap();
    let controller = Controller::new(scanner, None, true);
    let caps = controller.snapshot().capabilities.variables;
    assert!(caps.write && caps.write_modes.contains(&WriteMode::Force));
    assert_eq!(WRITE_METHOD, "runtime.write");

    let force = request(
        WriteMode::Force,
        vec![WriteTarget::with_value(lamp.clone(), IecValue::Bool(true)).unwrap()],
    );
    controller.write_symbols(&force).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !handle.output_bit(0, 0) {
        assert!(Instant::now() < deadline, "the forced output never came");
        std::thread::sleep(Duration::from_millis(10));
    }
    // Stopped: the force stays and a write applies at once.
    controller.stop().unwrap();
    let write = request(
        WriteMode::Write,
        vec![WriteTarget::with_value(setpoint.clone(), IecValue::Real(7.25)).unwrap()],
    );
    controller.write_symbols(&write).unwrap();
    let values = controller
        .read(vec![variable(&setpoint), variable(&lamp)])
        .unwrap();
    assert_eq!(values[0], 7.25f32.to_le_bytes());
    assert_eq!(values[1], [1]);
    controller.start().unwrap();
    controller
        .write_symbols(&request(
            WriteMode::Release,
            vec![WriteTarget::release(lamp.clone())],
        ))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while handle.output_bit(0, 0) {
        assert!(Instant::now() < deadline, "the released output stayed on");
        std::thread::sleep(Duration::from_millis(10));
    }
    // Another program's symbols are refused before anything changes.
    let mut other = force.clone();
    other.program = "other".into();
    assert_eq!(
        controller.write_symbols(&other).unwrap_err().kind,
        Some(ErrorKind::IdentityMismatch)
    );
    // An address the program does not have is refused.
    let mut unknown = lamp.clone();
    unknown.address = serde_json::json!({"array": 0, "element": 99});
    let bad = request(
        WriteMode::Force,
        vec![WriteTarget::with_value(unknown, IecValue::Bool(true)).unwrap()],
    );
    assert_eq!(
        controller.write_symbols(&bad).unwrap_err().kind,
        Some(ErrorKind::InvalidRequest)
    );
    controller.into_scanner();
}

fn variable(symbol: &Symbol) -> procerion_runtime::program::Variable {
    procerion_runtime::program::Variable {
        path: symbol.path.clone(),
        kind: symbol.kind.clone(),
        array: symbol.address["array"].as_u64().unwrap() as u8,
        element: symbol.address["element"].as_u64().unwrap() as u16,
    }
}
