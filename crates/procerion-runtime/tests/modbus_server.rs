//! The Modbus TCP server (runtime v0.22.0) against a running scan loop: a client reads the
//! inputs and outputs, a holding register at 1024+ reaches the program as a marker, and a
//! written output the program does not assign itself stays and reaches the I/O.
use procerion_runtime::io::SimulatedIo;
use procerion_runtime::modbus_server::{respond, SlaveImage};
use procerion_runtime::program::fake::FakeProgram;
use procerion_runtime::program::{Area, Task, Width};
use procerion_runtime::scan::Scanner;
use std::sync::Arc;

/// Lamp := Button; Out := Setpoint. Level is an output the program never assigns.
fn program() -> FakeProgram {
    FakeProgram::new(
        vec![Task { name: "Main".into(), interval_ns: 10_000_000 }],
        vec![
            ("Main.Button", "BOOL", Some((Area::Input, Width::Bit, 0, 0))),
            ("Main.Lamp", "BOOL", Some((Area::Output, Width::Bit, 0, 0))),
            ("Main.Setpoint", "INT", Some((Area::Memory, Width::Word, 0, 0))),
            ("Main.Out", "INT", Some((Area::Output, Width::Word, 2, 0))),
            ("Main.Level", "INT", Some((Area::Output, Width::Word, 3, 0))),
        ],
        Box::new(|_, cells| {
            let (button, lamp) = (FakeProgram::cell(cells, "Main.Button"), FakeProgram::cell(cells, "Main.Lamp"));
            cells[lamp].bytes[0] = cells[button].bytes[0];
            let (setpoint, out) = (FakeProgram::cell(cells, "Main.Setpoint"), FakeProgram::cell(cells, "Main.Out"));
            let value = [cells[setpoint].bytes[0], cells[setpoint].bytes[1]];
            cells[out].bytes[..2].copy_from_slice(&value);
        }),
    )
}

#[test]
fn a_client_reads_and_writes_the_image_of_a_running_program() {
    let (io, handle) = SimulatedIo::new(64);
    let mut scanner = Scanner::new(Box::new(program()), Box::new(io), None, None).unwrap();
    let slave = Arc::new(SlaveImage::default());
    scanner.set_slave(Some(slave.clone()));

    handle.set_input_bit(0, 0, true);
    scanner.scan();
    assert_eq!(respond(&slave, true, &[2, 0, 0, 0, 1]), [2, 1, 1], "discrete input 0 = %IX0.0");
    assert_eq!(respond(&slave, true, &[1, 0, 0, 0, 1]), [1, 1, 1], "coil 0 = %QX0.0, the lamp");

    // Holding 1024 = %MW0 = Setpoint; the program copies it to Out = %QW2 = holding 2.
    assert_eq!(respond(&slave, true, &[6, 0x04, 0x00, 0x01, 0x2c]), [6, 0x04, 0x00, 0x01, 0x2c]);
    // Holding 3 = %QW3 = Level, which the program never assigns.
    assert_eq!(respond(&slave, true, &[6, 0, 3, 0, 77]), [6, 0, 3, 0, 77]);
    scanner.scan();
    scanner.scan();
    assert_eq!(respond(&slave, true, &[3, 0, 2, 0, 2]), [3, 4, 0x01, 0x2c, 0, 77], "Out = 300, Level = 77");
    assert_eq!(handle.output_bytes(4, 4), [0x2c, 0x01, 77, 0], "both reach the I/O");

    // A write to the lamp is overwritten by the program, as in OpenPLC.
    assert_eq!(respond(&slave, true, &[5, 0, 0, 0, 0]), [5, 0, 0, 0, 0]);
    scanner.scan();
    assert!(handle.output_bit(0, 0), "Lamp := Button wins");
}

fn toolchain() -> Option<procerion_runtime::toolchain::Toolchain> {
    use procerion_runtime::toolchain::{Cxx, Toolchain};
    let strucpp = std::path::PathBuf::from(std::env::var_os("PROCERION_COMPILER")?);
    let cxx = Cxx::from_environment()?;
    Some(Toolchain {
        node: "node".into(),
        strucpp,
        scripts: std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts"),
        cxx,
    })
}

/// With a thread per task: the bus cycle task takes the writes in and publishes the copy, and
/// each task gets a written output of its own while it waits for the lock.
#[test]
fn with_a_thread_per_task_writes_reach_each_task() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let source = "
PROGRAM Fast
VAR Setpoint AT %MW0 : INT; Out AT %QW2 : INT; END_VAR
Out := Setpoint;
END_PROGRAM
PROGRAM Slow
VAR Level AT %QW3 : INT; Count : DINT; END_VAR
Count := Count + 1;
END_PROGRAM
CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK FastTask(INTERVAL := T#10ms, PRIORITY := 0);
TASK SlowTask(INTERVAL := T#50ms, PRIORITY := 5);
PROGRAM Fast_1 WITH FastTask : Fast;
PROGRAM Slow_1 WITH SlowTask : Slow;
END_RESOURCE
END_CONFIGURATION
";
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(&path, source).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &procerion_runtime::toolchain::TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = procerion_runtime::native::NativeProgram::load(&built.library, &built.debug_map).unwrap();
    let (io, handle) = SimulatedIo::new(64);
    let mut scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let slave = Arc::new(SlaveImage::default());
    scanner.set_slave(Some(slave.clone()));
    let controller = procerion_runtime::control::Controller::new(scanner, None, true);
    assert_eq!(respond(&slave, true, &[16, 0x04, 0x00, 0, 1, 2, 0x01, 0x2c]), [16, 0x04, 0x00, 0, 1]);
    assert_eq!(respond(&slave, true, &[6, 0, 3, 0, 77]), [6, 0, 3, 0, 77]);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while handle.output_bytes(4, 4) != [0x2c, 0x01, 77, 0] {
        assert!(std::time::Instant::now() < deadline, "outputs: {:?}", handle.output_bytes(4, 4));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(respond(&slave, true, &[3, 0, 2, 0, 2]), [3, 4, 0x01, 0x2c, 0, 77]);
    drop(controller.into_scanner());
}
