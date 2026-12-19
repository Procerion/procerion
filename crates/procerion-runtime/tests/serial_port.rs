//! The `serial` library (runtime v0.82.0): FB_SERIAL_PORT reads and writes a port of the PLC
//! through the program's glue (`abi/procerion_serial.cpp`). The tests use tcp:// to a listener on
//! 127.0.0.1, which goes through the same block and the same calls as a serial port; a serial
//! port itself is tried on the PFC200 (docs/PFC200-TESTPLAN.md).
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::io::SimulatedIo;
use procerion_runtime::native::NativeProgram;
use procerion_runtime::program::Program;
use procerion_runtime::scan::Scanner;
use procerion_runtime::toolchain::{Cxx, TaskSettings, Toolchain};
use std::io::{Read, Write};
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

fn library() -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../libraries/serial/0.1.0/FB_SERIAL_PORT.st"),
    )
    .unwrap()
}

fn build(toolchain: &Toolchain, program: &str) -> (tempfile::TempDir, NativeProgram) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(&path, format!("{}\n{program}", library())).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    (dir, program)
}

fn read(program: &dyn Program, path: &str) -> Vec<u8> {
    let variable = program
        .variable(path)
        .unwrap_or_else(|| panic!("no variable {path}"));
    program.read(variable)
}

fn dint(program: &dyn Program, path: &str) -> i32 {
    i32::from_le_bytes(read(program, path)[..4].try_into().unwrap())
}

fn int(program: &dyn Program, path: &str) -> i16 {
    i16::from_le_bytes(read(program, path)[..2].try_into().unwrap())
}

fn flag(program: &dyn Program, path: &str) -> bool {
    read(program, path)[0] != 0
}

/// Takes what arrives; when five bytes are there, sends them back with one added to each.
fn echo(address: &str) -> String {
    format!(
        "PROGRAM Main
VAR
    Line : FB_SERIAL_PORT;
    Got : ARRAY[0..15] OF BYTE;
    GotCount : INT;
    Answer : ARRAY[0..255] OF BYTE;
    i : INT;
    Sent : BOOL;
    SentDone : BOOL;
END_VAR
Line(Enable := TRUE, Port := '{address}', Send := GotCount >= 5 AND NOT Sent, TxData := Answer, TxCount := 5);
IF Line.Done THEN
    Sent := TRUE;
    SentDone := TRUE;
END_IF;
FOR i := 0 TO Line.RxCount - 1 DO
    IF GotCount < 16 THEN
        Got[GotCount] := Line.RxData[i];
        GotCount := GotCount + 1;
    END_IF;
END_FOR;
FOR i := 0 TO 4 DO
    Answer[i] := Got[i] + 1;
END_FOR;
END_PROGRAM
"
    )
}

#[test]
fn a_program_reads_and_writes_a_line_without_waiting() {
    let Some(toolchain) = toolchain() else {
        eprintln!(
            "skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
        );
        return;
    };
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("tcp://{}", listener.local_addr().unwrap());
    let other = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.write_all(&[10, 20]).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        stream.write_all(&[30, 40, 50]).unwrap();
        let mut answer = [0u8; 5];
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        stream.read_exact(&mut answer).unwrap();
        answer
    });
    let (_dir, program) = build(&toolchain, &echo(&address));
    let (io, _handle) = SimulatedIo::new(64);
    let mut scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !flag(scanner.program(), "MAININSTANCE.SENTDONE") && Instant::now() < deadline {
        let started = Instant::now();
        scanner.scan();
        // A scan never waits for the line.
        assert!(started.elapsed() < Duration::from_millis(500));
        std::thread::sleep(Duration::from_millis(5));
    }
    let p = scanner.program();
    assert!(flag(p, "MAININSTANCE.LINE.READY"));
    assert!(!flag(p, "MAININSTANCE.LINE.ERROR"));
    assert_eq!(int(p, "MAININSTANCE.GOTCOUNT"), 5);
    assert_eq!(dint(p, "MAININSTANCE.LINE.TXTOTAL"), 5);
    assert_eq!(other.join().unwrap(), [11, 21, 31, 41, 51]);

    // The other side closes: the block says the line is lost and tries again later.
    for _ in 0..50 {
        scanner.scan();
        if flag(scanner.program(), "MAININSTANCE.LINE.ERROR") {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let p = scanner.program();
    assert!(flag(p, "MAININSTANCE.LINE.ERROR"));
    assert_eq!(dint(p, "MAININSTANCE.LINE.ERRORID"), -4);
    assert!(!flag(p, "MAININSTANCE.LINE.READY"));
}

#[test]
fn a_port_that_cannot_be_used_is_an_error_with_its_reason() {
    let Some(toolchain) = toolchain() else {
        eprintln!(
            "skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
        );
        return;
    };
    let missing = if cfg!(windows) {
        "COM250"
    } else {
        "/dev/procerion-no-such-port"
    };
    let program = format!(
        "PROGRAM Main
VAR
    Missing : FB_SERIAL_PORT;
    Name : FB_SERIAL_PORT;
    Settings : FB_SERIAL_PORT;
    Twice : FB_SERIAL_PORT;
    Off : FB_SERIAL_PORT;
END_VAR
Missing(Enable := TRUE, Port := '{missing}');
Name(Enable := TRUE, Port := 'tcp://plc.example:4001');
Settings(Enable := TRUE, Port := '{missing}', DataBits := 9);
Twice(Enable := TRUE, Port := '{missing}');
Off(Enable := FALSE, Port := '{missing}');
END_PROGRAM
"
    );
    let (_dir, program) = build(&toolchain, &program);
    let (io, _handle) = SimulatedIo::new(64);
    let mut scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    scanner.scan();
    let p = scanner.program();
    assert_eq!(dint(p, "MAININSTANCE.MISSING.ERRORID"), -3);
    assert_eq!(dint(p, "MAININSTANCE.NAME.ERRORID"), -1);
    assert_eq!(dint(p, "MAININSTANCE.SETTINGS.ERRORID"), -1);
    assert_eq!(dint(p, "MAININSTANCE.TWICE.ERRORID"), -3);
    assert!(!flag(p, "MAININSTANCE.OFF.ERROR"));
    let text = read(p, "MAININSTANCE.MISSING.ERRORTEXT");
    assert!(
        String::from_utf8_lossy(&text).contains(missing),
        "{}",
        String::from_utf8_lossy(&text)
    );
}

/// CRC-16/X.25, as the meter's HDLC frames have it.
fn crc16(bytes: &[u8]) -> u16 {
    let mut crc = 0xFFFFu16;
    for &b in bytes {
        crc ^= b as u16;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0x8408
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// An Aidon list 1 (active power import, 1234 W) in an HDLC frame.
fn aidon_power() -> Vec<u8> {
    let mut info = vec![0xE6, 0xE7, 0x00, 0x0F, 0x40, 0x00, 0x00, 0x00, 0x00];
    info.extend([0x01, 0x01, 0x02, 0x03, 0x09, 0x06, 1, 0, 1, 7, 0, 255]);
    info.extend([0x06, 0x00, 0x00, 0x04, 0xD2]);
    info.extend([0x02, 0x02, 0x0F, 0x00, 0x16, 27]);
    let length = 2 + 1 + 2 + 1 + 2 + info.len() + 2;
    let mut frame = vec![
        0xA0 | (length >> 8) as u8,
        length as u8,
        0x41,
        0x08,
        0x83,
        0x13,
    ];
    let hcs = crc16(&frame);
    frame.extend(hcs.to_le_bytes());
    frame.extend(info);
    let fcs = crc16(&frame);
    frame.extend(fcs.to_le_bytes());
    let mut out = vec![0x7E];
    out.extend(frame);
    out.push(0x7E);
    out
}

#[test]
fn a_meter_on_the_line_is_read_by_the_han_library() {
    let Some(toolchain) = toolchain() else {
        eprintln!(
            "skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
        );
        return;
    };
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("tcp://{}", listener.local_addr().unwrap());
    let meter = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        // A little noise first, then the frame in two pieces, as a slow line gives it.
        let frame = aidon_power();
        stream.write_all(&[0x00, 0x13]).unwrap();
        stream.write_all(&frame[..20]).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        stream.write_all(&frame[20..]).unwrap();
        std::thread::sleep(Duration::from_secs(3));
    });
    let mut han = String::new();
    for file in ["FB_HAN_FRAME.st", "FB_HAN_DECODE.st"] {
        han += &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../libraries/ams-han/0.2.0")
                .join(file),
        )
        .unwrap();
        han.push('\n');
    }
    let main = format!(
        "{han}
PROGRAM Main
VAR
    Line : FB_SERIAL_PORT;
    Frame : FB_HAN_FRAME;
    Meter : FB_HAN_DECODE;
    Power : REAL;
END_VAR
Line(Enable := TRUE, Port := '{address}', Baud := 2400, Parity := 2);
Frame(Data := Line.RxData, Count := Line.RxCount);
Meter(Execute := Frame.FrameReady, Info := Frame.Info, InfoLength := Frame.InfoLength);
IF Meter.Done THEN
    Power := Meter.ActivePowerImport;
END_IF;
END_PROGRAM
"
    );
    let (_dir, program) = build(&toolchain, &main);
    let (io, _handle) = SimulatedIo::new(64);
    let mut scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let power = |p: &dyn Program| {
        f32::from_le_bytes(read(p, "MAININSTANCE.POWER")[..4].try_into().unwrap())
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while power(scanner.program()) == 0.0 && Instant::now() < deadline {
        scanner.scan();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(power(scanner.program()), 1234.0);
    meter.join().unwrap();
}
