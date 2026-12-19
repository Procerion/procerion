//! The `ev-chargers` library: FB_VESTEL_EVC04 talks to a simulated Vestel EVC04 over Modbus TCP on
//! 127.0.0.1 with the register map of Vestel's EVC04 Modbus TCP/IP specification (unit 255): it
//! writes the failsafe settings after each connection, the charging current and the alive
//! register every round, reads the state, the power and the meter, falls back to holding
//! registers for a charger that refuses function 4, and connects again after the charger closes
//! the connection. With ReadOnly it only reads, as beside an OCPP central system, and renews the
//! connection itself before the charger closes it.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::io::SimulatedIo;
use procerion_runtime::native::NativeProgram;
use procerion_runtime::program::Program;
use procerion_runtime::scan::Scanner;
use procerion_runtime::toolchain::{Cxx, TaskSettings, Toolchain};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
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

const LIBRARY: [&str; 3] = [
    "../../libraries/serial/0.1.0/FB_SERIAL_PORT.st",
    "../../libraries/modbus/0.3.0/FB_MODBUS_MASTER.st",
    "../../libraries/ev-chargers/0.2.0/FB_VESTEL_EVC04.st",
];

const MAIN: &str = "PROGRAM Main
VAR
    Charger : FB_VESTEL_EVC04;
    Enable : BOOL := TRUE;
    Current : REAL := 10.0;
    Failsafe : INT := 6;
    ReadOnly : BOOL := FALSE;
    Renew : TIME := T#15s;
END_VAR
Charger(Enable := Enable, Address := 'ADDRESS', CurrentA := Current, FailsafeCurrentA := Failsafe,
        FailsafeTimeout := T#20s, Interval := T#100ms, Timeout := T#500ms, ReadOnly := ReadOnly,
        RenewAfter := Renew);
END_PROGRAM
";

/// The simulated charger.
#[derive(Default)]
struct Charger {
    /// Read-only registers (function 4, or 3 when `holding_only`).
    input: BTreeMap<u16, u16>,
    /// Holding registers (function 3 and 6).
    holding: BTreeMap<u16, u16>,
    /// Refuse function 4 with exception 1, as a charger that keeps everything in holding registers.
    holding_only: bool,
    /// Every write: (register, value).
    writes: Vec<(u16, u16)>,
    /// Units seen in the requests.
    units: Vec<u8>,
    /// Close the connection after this many more requests.
    close_after: Option<usize>,
    /// With OCPP on: writes are refused with exception 2.
    ocpp: bool,
    /// Close each connection this long after it was made (the charger's failsafe time).
    close_idle: Option<Duration>,
    connections: usize,
}

impl Charger {
    fn vestel() -> Self {
        let mut c = Charger::default();
        let input = [
            (1000, 2), // Charging
            (1001, 1), // charging state C2
            (1002, 1), // running
            (1004, 3), // vehicle connected, cable locked
            (1006, 0),
            (1007, 0),
            (1008, 15500), // 15.5 A
            (1010, 0),
            (1012, 0),
            (1014, 231),
            (1016, 0),
            (1018, 0),
            (1020, 0),
            (1021, 3565), // 3565 W
            (1036, 0),
            (1037, 12345), // 1234.5 kWh
            (1100, 32),
            (1102, 6),
            (1104, 32),
            (1106, 20),
            (1502, 0),
            (1503, 4321), // Wh
            (1508, 0),
            (1509, 3600), // s
        ];
        c.input.extend(input);
        c
    }

    fn answer(&mut self, pdu: &[u8]) -> Vec<u8> {
        let function = pdu[0];
        let address = u16::from_be_bytes([pdu[1], pdu[2]]);
        let value = u16::from_be_bytes([pdu[3], pdu[4]]);
        match function {
            3 | 4 => {
                if function == 4 && self.holding_only {
                    return vec![0x84, 1];
                }
                let mut answer = vec![function, (value * 2) as u8];
                for register in address..address + value {
                    let word = if function == 3 && !self.holding_only {
                        self.holding.get(&register)
                    } else {
                        self.input.get(&register).or(self.holding.get(&register))
                    };
                    let Some(word) = word else {
                        return vec![function | 0x80, 2];
                    };
                    answer.extend(word.to_be_bytes());
                }
                answer
            }
            6 if self.ocpp => vec![0x86, 2],
            6 => {
                self.holding.insert(address, value);
                self.writes.push((address, value));
                if address == 6000 {
                    // The charger takes the alive value and sets it back to 0.
                    self.holding.insert(6000, 0);
                }
                pdu[..5].to_vec()
            }
            _ => vec![function | 0x80, 1],
        }
    }

    fn written(&self, register: u16) -> Vec<u16> {
        self.writes
            .iter()
            .filter(|(r, _)| *r == register)
            .map(|(_, v)| *v)
            .collect()
    }
}

fn serve(mut stream: TcpStream, charger: Arc<Mutex<Charger>>) {
    stream
        .set_read_timeout(Some(Duration::from_millis(20)))
        .unwrap();
    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 512];
    let opened = Instant::now();
    loop {
        if let Some(idle) = charger.lock().unwrap().close_idle {
            if opened.elapsed() > idle {
                return;
            }
        }
        match stream.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                continue
            }
            Err(_) => return,
        }
        while buffer.len() >= 6 {
            let length = 6 + u16::from_be_bytes([buffer[4], buffer[5]]) as usize;
            if buffer.len() < length {
                break;
            }
            let frame: Vec<u8> = buffer.drain(..length).collect();
            let mut c = charger.lock().unwrap();
            if let Some(left) = c.close_after {
                if left == 0 {
                    c.close_after = None;
                    return;
                }
                c.close_after = Some(left - 1);
            }
            c.units.push(frame[6]);
            let pdu = c.answer(&frame[7..]);
            drop(c);
            let mut answer = frame[..4].to_vec();
            answer.extend(((pdu.len() + 1) as u16).to_be_bytes());
            answer.push(frame[6]);
            answer.extend(pdu);
            stream.write_all(&answer).unwrap();
        }
    }
}

/// Takes connections one after the other, as the charger (one master at a time).
fn listen(charger: Arc<Mutex<Charger>>) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("tcp://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            charger.lock().unwrap().connections += 1;
            serve(stream, charger.clone());
        }
    });
    address
}

fn build(toolchain: &Toolchain, address: &str) -> (tempfile::TempDir, Scanner) {
    let dir = tempfile::tempdir().unwrap();
    let mut source = String::new();
    for file in LIBRARY {
        source +=
            &std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap();
        source.push('\n');
    }
    source += &MAIN.replace("ADDRESS", address);
    let path = dir.path().join("Main.st");
    std::fs::write(&path, source).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    let (io, _handle) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    (dir, scanner)
}

fn read(program: &dyn Program, name: &str) -> Vec<u8> {
    let path = format!("MAININSTANCE.{name}");
    let variable = program
        .variable(&path)
        .unwrap_or_else(|| panic!("no variable {path}"));
    program.read(variable)
}

fn int(program: &dyn Program, name: &str) -> i64 {
    let bytes = read(program, name);
    let mut wide = [0u8; 8];
    wide[..bytes.len().min(8)].copy_from_slice(&bytes[..bytes.len().min(8)]);
    i64::from_le_bytes(wide)
}

fn real(program: &dyn Program, name: &str) -> f32 {
    f32::from_le_bytes(read(program, name)[..4].try_into().unwrap())
}

fn lreal(program: &dyn Program, name: &str) -> f64 {
    f64::from_le_bytes(read(program, name)[..8].try_into().unwrap())
}

fn write(program: &mut dyn Program, name: &str, bytes: &[u8]) {
    let path = format!("MAININSTANCE.{name}");
    let variable = program.variable(&path).unwrap().clone();
    program.write(&variable, bytes).unwrap();
}

/// Scans every millisecond until `done` holds or the time is out.
fn scan_until(scanner: &mut Scanner, seconds: u64, done: impl Fn(&dyn Program) -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < deadline {
        scanner.scan();
        if done(scanner.program()) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    false
}

fn skipped() -> Option<Toolchain> {
    let toolchain = toolchain();
    if toolchain.is_none() {
        eprintln!(
            "skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
        );
    }
    toolchain
}

#[test]
fn the_charger_gets_its_current_and_alive_and_tells_its_state() {
    let Some(toolchain) = skipped() else { return };
    let charger = Arc::new(Mutex::new(Charger::vestel()));
    let address = listen(charger.clone());
    let (_dir, mut scanner) = build(&toolchain, &address);

    // The slow readings come in the first round, so everything is there after one round.
    assert!(scan_until(&mut scanner, 10, |p| int(p, "CHARGER.ROUNDS") >= 2));
    let p = scanner.program();
    assert_eq!(int(p, "CHARGER.ONLINE"), 1);
    assert_eq!(int(p, "CHARGER.ERROR"), 0);
    assert_eq!(int(p, "CHARGER.FAILURES"), 0);
    assert_eq!(int(p, "CHARGER.STATE"), 2);
    assert_eq!(int(p, "CHARGER.CHARGING"), 1);
    assert_eq!(int(p, "CHARGER.EQUIPMENTSTATE"), 1);
    assert_eq!(int(p, "CHARGER.CABLESTATE"), 3);
    assert_eq!(int(p, "CHARGER.CARCONNECTED"), 1);
    assert_eq!(real(p, "CHARGER.CURRENTL1"), 15.5);
    assert_eq!(real(p, "CHARGER.VOLTAGEL1"), 231.0);
    assert_eq!(real(p, "CHARGER.POWERKW"), 3.565);
    assert!((lreal(p, "CHARGER.METERKWH") - 1234.5).abs() < 1e-9);
    assert_eq!(real(p, "CHARGER.SESSIONKWH"), 4.321);
    assert_eq!(int(p, "CHARGER.SESSIONDURATION"), 3_600_000_000_000);
    assert_eq!(int(p, "CHARGER.EVSEMINA"), 6);
    assert_eq!(int(p, "CHARGER.EVSEMAXA"), 32);
    assert_eq!(int(p, "CHARGER.CABLEMAXA"), 20);
    assert_eq!(int(p, "CHARGER.WRITTENA"), 10);
    assert_eq!(int(p, "CHARGER.READFUNCTIONUSED"), 4);
    {
        let c = charger.lock().unwrap();
        assert!(
            c.units.iter().all(|&u| u == 255),
            "unit 255 in every request"
        );
        assert_eq!(c.written(2000), [6]);
        assert_eq!(c.written(2002), [20]);
        assert!(c.written(5004).iter().all(|&v| v == 10));
        // alive in every round
        assert!(c.written(6000).len() >= 2);
        assert!(c.written(6000).iter().all(|&v| v == 1));
        // the failsafe settings come before the current and alive
        assert_eq!(c.writes[0], (2000, 6));
        assert_eq!(c.writes[1], (2002, 20));
        assert_eq!(c.writes[2], (5004, 10));
        assert_eq!(c.writes[3], (6000, 1));
    }

    // Alive keeps coming, about ten times a second.
    let before = charger.lock().unwrap().written(6000).len();
    let start = Instant::now();
    scan_until(&mut scanner, 1, |_| false);
    let after = charger.lock().unwrap().written(6000).len();
    let seconds = start.elapsed().as_secs_f64();
    assert!(
        (after - before) as f64 >= 5.0 * seconds,
        "{} alive writes in {seconds:.1} s",
        after - before
    );

    // Below 6 A the charging pauses (0), above it whole amperes.
    write(scanner.program_mut(), "CURRENT", &4.0f32.to_le_bytes());
    assert!(scan_until(&mut scanner, 5, |p| int(p, "CHARGER.WRITTENA") == 0));
    assert_eq!(*charger.lock().unwrap().written(5004).last().unwrap(), 0);
    write(scanner.program_mut(), "CURRENT", &16.7f32.to_le_bytes());
    assert!(scan_until(&mut scanner, 5, |p| int(p, "CHARGER.WRITTENA") == 16));
    assert_eq!(*charger.lock().unwrap().written(5004).last().unwrap(), 16);

    // A new failsafe current is written once.
    write(scanner.program_mut(), "FAILSAFE", &0i16.to_le_bytes());
    assert!(scan_until(&mut scanner, 5, |_| charger
        .lock()
        .unwrap()
        .written(2000)
        .len()
        == 2));
    assert_eq!(charger.lock().unwrap().written(2000), [6, 0]);
    scan_until(&mut scanner, 1, |_| false);
    assert_eq!(charger.lock().unwrap().written(2000).len(), 2);
}

#[test]
fn a_charger_with_holding_registers_only_is_read_with_function_3() {
    let Some(toolchain) = skipped() else { return };
    let mut simulated = Charger::vestel();
    simulated.holding_only = true;
    let charger = Arc::new(Mutex::new(simulated));
    let address = listen(charger.clone());
    let (_dir, mut scanner) = build(&toolchain, &address);
    assert!(scan_until(&mut scanner, 10, |p| int(p, "CHARGER.ROUNDS") >= 2));
    let p = scanner.program();
    assert_eq!(int(p, "CHARGER.READFUNCTIONUSED"), 3);
    assert_eq!(int(p, "CHARGER.ONLINE"), 1);
    assert_eq!(real(p, "CHARGER.POWERKW"), 3.565);
    assert_eq!(int(p, "CHARGER.FAILURES"), 1);
}

#[test]
fn after_the_charger_closes_the_connection_the_block_connects_again_and_writes_the_setup() {
    let Some(toolchain) = skipped() else { return };
    let charger = Arc::new(Mutex::new(Charger::vestel()));
    let address = listen(charger.clone());
    let (_dir, mut scanner) = build(&toolchain, &address);
    assert!(scan_until(&mut scanner, 10, |p| int(p, "CHARGER.ROUNDS") >= 1));

    charger.lock().unwrap().close_after = Some(0);
    assert!(scan_until(&mut scanner, 10, |p| int(p, "CHARGER.ONLINE") == 0));
    // The port reconnects after 5 s; then the failsafe settings again.
    assert!(scan_until(&mut scanner, 15, |_| charger
        .lock()
        .unwrap()
        .written(2000)
        .len()
        == 2));
    assert!(scan_until(&mut scanner, 5, |p| int(p, "CHARGER.ONLINE") == 1));
    assert_eq!(charger.lock().unwrap().connections, 2);
}

#[test]
fn read_only_beside_ocpp_writes_nothing_and_renews_the_connection_before_the_charger_closes_it() {
    let Some(toolchain) = skipped() else { return };
    let mut simulated = Charger::vestel();
    simulated.ocpp = true;
    simulated.close_idle = Some(Duration::from_secs(3));
    let charger = Arc::new(Mutex::new(simulated));
    let address = listen(charger.clone());
    let (_dir, mut scanner) = build(&toolchain, &address);
    write(scanner.program_mut(), "READONLY", &[1]);
    write(scanner.program_mut(), "RENEW", &2_000_000_000i64.to_le_bytes());
    assert!(scan_until(&mut scanner, 10, |p| int(p, "CHARGER.ONLINE") == 1));
    // Over several of the charger's 3 s: never offline, never a failure.
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(8) {
        scanner.scan();
        let p = scanner.program();
        assert_eq!(int(p, "CHARGER.ONLINE"), 1, "offline after {:?}", started.elapsed());
        std::thread::sleep(Duration::from_millis(1));
    }
    let p = scanner.program();
    assert_eq!(int(p, "CHARGER.FAILURES"), 0);
    assert_eq!(int(p, "CHARGER.ERROR"), 0);
    assert_eq!(int(p, "CHARGER.CABLESTATE"), 3);
    assert_eq!(real(p, "CHARGER.POWERKW"), 3.565);
    assert!((lreal(p, "CHARGER.METERKWH") - 1234.5).abs() < 1e-9);
    assert_eq!(int(p, "CHARGER.EVSEMAXA"), 32);
    assert_eq!(int(p, "CHARGER.WRITTENA"), 0);
    let c = charger.lock().unwrap();
    assert!(c.writes.is_empty(), "{:?}", c.writes);
    assert!(c.connections >= 4, "{} connections", c.connections);
}

/// Against a real Vestel EVC04 (lab): `PROCERION_EVC04=tcp://<address>:502`. It writes what the
/// charger already holds without a car (6 A, the reserve 6 A after 20 s) and runs for half a
/// minute, longer than the charger's 20 s alive timeout, so a lost connection shows. With
/// `PROCERION_EVC04_READ_ONLY` set it only reads, for a charger with OCPP on.
#[test]
#[ignore]
fn a_real_charger_answers_and_keeps_the_connection() {
    let Some(address) = std::env::var("PROCERION_EVC04").ok() else { return };
    let Some(toolchain) = skipped() else { return };
    let (_dir, mut scanner) = build(&toolchain, &address);
    write(scanner.program_mut(), "CURRENT", &6.0f32.to_le_bytes());
    let read_only = std::env::var_os("PROCERION_EVC04_READ_ONLY").is_some();
    if read_only {
        write(scanner.program_mut(), "READONLY", &[1]);
    }
    let started = Instant::now();
    let mut lost = 0;
    let mut online = false;
    while started.elapsed() < Duration::from_secs(30) {
        scanner.scan();
        let now = int(scanner.program(), "CHARGER.ONLINE") == 1;
        if online && !now {
            lost += 1;
            let p = scanner.program();
            eprintln!(
                "connection lost after {:.1} s: rounds {}, error id {}, port error {}",
                started.elapsed().as_secs_f64(),
                int(p, "CHARGER.ROUNDS"),
                int(p, "CHARGER.ERRORID"),
                int(p, "CHARGER.PORT.ERRORID")
            );
        }
        online = now;
        std::thread::sleep(Duration::from_millis(10));
    }
    let p = scanner.program();
    for name in [
        "ONLINE", "ERROR", "ERRORID", "FAILURES", "ROUNDS", "READFUNCTIONUSED", "STATE", "CHARGING",
        "EQUIPMENTSTATE", "CABLESTATE", "CARCONNECTED", "FAULTCODE", "SESSIONMAXA", "EVSEMINA",
        "EVSEMAXA", "CABLEMAXA", "WRITTENA",
    ] {
        eprintln!("{name:>18} {}", int(p, &format!("CHARGER.{name}")));
    }
    for name in ["VOLTAGEL1", "CURRENTL1", "POWERKW", "SESSIONKWH"] {
        eprintln!("{name:>18} {}", real(p, &format!("CHARGER.{name}")));
    }
    eprintln!("{:>18} {}", "METERKWH", lreal(p, "CHARGER.METERKWH"));
    eprintln!("{:>18} {lost}", "connections lost");
    assert_eq!(int(p, "CHARGER.ONLINE"), 1);
    assert_eq!(int(p, "CHARGER.FAILURES"), 0);
    assert_eq!(lost, 0);
    assert_eq!(int(p, "CHARGER.WRITTENA"), if read_only { 0 } else { 6 });
    assert!(real(p, "CHARGER.VOLTAGEL1") > 200.);
    assert!(lreal(p, "CHARGER.METERKWH") > 0.);
}
