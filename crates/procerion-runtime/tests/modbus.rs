//! The `modbus` library: FB_MODBUS_MASTER asks a simulated slave through FB_SERIAL_PORT (the
//! `serial` library) over TCP on 127.0.0.1, once framed as Modbus RTU (address, PDU, CRC) and once
//! as Modbus TCP (MBAP header). The slave answers as the Modbus specification says, sends its
//! answers in parts, gives an exception for an address it does not have, spoils the checksum of
//! one answer and takes a broadcast without answering it.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::io::SimulatedIo;
use procerion_runtime::native::NativeProgram;
use procerion_runtime::program::Program;
use procerion_runtime::scan::Scanner;
use procerion_runtime::toolchain::{Cxx, TaskSettings, Toolchain};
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

const LIBRARY: [&str; 9] = [
    "../../libraries/serial/0.1.0/FB_SERIAL_PORT.st",
    "../../libraries/modbus/0.3.0/FB_MODBUS_MASTER.st",
    "../../libraries/modbus/0.3.0/FB_MODBUS_POLL.st",
    "../../libraries/modbus/0.3.0/FB_MODBUS_SLAVE.st",
    "../../libraries/modbus/0.3.0/MB_TO_REAL.st",
    "../../libraries/modbus/0.3.0/MB_TO_DINT.st",
    "../../libraries/modbus/0.3.0/MB_TO_UDINT.st",
    "../../libraries/modbus/0.3.0/MB_REAL_WORD.st",
    "../../libraries/modbus/0.3.0/MB_DINT_WORD.st",
];

const SIZE: usize = 1000;

/// The simulated slave: unit 1, 1000 of each kind of data.
struct Slave {
    unit: u8,
    coils: Vec<bool>,
    discrete: Vec<bool>,
    holding: Vec<u16>,
    input: Vec<u16>,
    /// the answer to a read at this address gets a wrong checksum, once
    spoil_at: Option<usize>,
    requests: Vec<Vec<u8>>,
}

impl Slave {
    fn new() -> Self {
        Slave {
            unit: 1,
            coils: (0..SIZE).map(|i| i % 3 == 0).collect(),
            discrete: (0..SIZE).map(|i| i % 2 == 1).collect(),
            holding: (0..SIZE).map(|i| 1000 + i as u16).collect(),
            input: (0..SIZE).map(|i| 0x8000 + i as u16).collect(),
            spoil_at: Some(300),
            requests: Vec::new(),
        }
    }

    /// The answer PDU to a request PDU.
    fn answer(&mut self, pdu: &[u8]) -> Vec<u8> {
        let function = pdu[0];
        let address = u16::from_be_bytes([pdu[1], pdu[2]]) as usize;
        let word = u16::from_be_bytes([pdu[3], pdu[4]]);
        let count = match function {
            1..=4 | 15 | 16 => word as usize,
            _ => 1,
        };
        if address + count > SIZE {
            return vec![function | 0x80, 2];
        }
        match function {
            1 | 2 => {
                let source = if function == 1 {
                    &self.coils
                } else {
                    &self.discrete
                };
                let mut bytes = vec![0u8; count.div_ceil(8)];
                for i in 0..count {
                    if source[address + i] {
                        bytes[i / 8] |= 1 << (i % 8);
                    }
                }
                let mut answer = vec![function, bytes.len() as u8];
                answer.extend(bytes);
                answer
            }
            3 | 4 => {
                let source = if function == 3 {
                    &self.holding
                } else {
                    &self.input
                };
                let mut answer = vec![function, (count * 2) as u8];
                for value in &source[address..address + count] {
                    answer.extend(value.to_be_bytes());
                }
                answer
            }
            5 => {
                self.coils[address] = word == 0xFF00;
                pdu[..5].to_vec()
            }
            6 => {
                self.holding[address] = word;
                pdu[..5].to_vec()
            }
            15 => {
                for i in 0..count {
                    self.coils[address + i] = pdu[6 + i / 8] & (1 << (i % 8)) != 0;
                }
                pdu[..5].to_vec()
            }
            16 => {
                for i in 0..count {
                    self.holding[address + i] =
                        u16::from_be_bytes([pdu[6 + 2 * i], pdu[7 + 2 * i]]);
                }
                pdu[..5].to_vec()
            }
            _ => vec![function | 0x80, 1],
        }
    }
}

fn crc(bytes: &[u8]) -> u16 {
    let mut crc = 0xFFFFu16;
    for byte in bytes {
        crc ^= *byte as u16;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xA001
            } else {
                crc >> 1
            };
        }
    }
    crc
}

/// Serves one connection, framed as RTU or as Modbus TCP.
fn serve(mut stream: TcpStream, slave: Arc<Mutex<Slave>>, tcp: bool) {
    stream
        .set_read_timeout(Some(Duration::from_millis(20)))
        .unwrap();
    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 512];
    loop {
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
        loop {
            let length = if tcp {
                if buffer.len() < 6 {
                    break;
                }
                6 + u16::from_be_bytes([buffer[4], buffer[5]]) as usize
            } else {
                if buffer.len() < 2 {
                    break;
                }
                match buffer[1] {
                    15 | 16 if buffer.len() >= 7 => 9 + buffer[6] as usize,
                    15 | 16 => break,
                    _ => 8,
                }
            };
            if buffer.len() < length {
                break;
            }
            let frame: Vec<u8> = buffer.drain(..length).collect();
            let mut s = slave.lock().unwrap();
            s.requests.push(frame.clone());
            let answer = if tcp {
                let unit = frame[6];
                let pdu = s.answer(&frame[7..]);
                let mut answer = frame[..4].to_vec();
                answer.extend(((pdu.len() + 1) as u16).to_be_bytes());
                answer.push(unit);
                answer.extend(pdu);
                Some(answer)
            } else {
                let body = &frame[..length - 2];
                assert_eq!(
                    crc(body).to_le_bytes(),
                    [frame[length - 2], frame[length - 1]],
                    "the request's CRC"
                );
                let unit = frame[0];
                if unit != 0 && unit != s.unit {
                    None
                } else {
                    let pdu = s.answer(&frame[1..length - 2]);
                    let mut answer = vec![unit];
                    let address = u16::from_be_bytes([frame[2], frame[3]]) as usize;
                    let spoil = frame[1] == 3 && s.spoil_at == Some(address);
                    answer.extend(pdu);
                    let mut check = crc(&answer).to_le_bytes();
                    if spoil {
                        s.spoil_at = None;
                        check[0] ^= 0x5A;
                    }
                    answer.extend(check);
                    // a broadcast is never answered
                    (unit != 0).then_some(answer)
                }
            };
            drop(s);
            if let Some(answer) = answer {
                std::thread::sleep(Duration::from_millis(3));
                let half = answer.len() / 2;
                stream.write_all(&answer[..half]).unwrap();
                std::thread::sleep(Duration::from_millis(3));
                stream.write_all(&answer[half..]).unwrap();
            }
        }
    }
}

fn listen(slave: Arc<Mutex<Slave>>, tcp: bool) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("tcp://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        serve(stream, slave, tcp);
    });
    address
}

fn build(toolchain: &Toolchain, main: &str) -> (tempfile::TempDir, Scanner) {
    let dir = tempfile::tempdir().unwrap();
    let mut source = String::new();
    for file in LIBRARY {
        source +=
            &std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap();
        source.push('\n');
    }
    source += main;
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

#[test]
fn a_master_reads_and_writes_a_slave_over_rtu_and_tcp() {
    let Some(toolchain) = toolchain() else {
        eprintln!(
            "skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
        );
        return;
    };
    let slave = Arc::new(Mutex::new(Slave::new()));
    let rtu = listen(slave.clone(), false);
    let tcp = listen(slave.clone(), true);
    // Each step is one request; Snap keeps 13 registers and Seen 20 bits of every step.
    let main = format!(
        "PROGRAM Main
VAR
    Port : FB_SERIAL_PORT;
    Bus : FB_MODBUS_MASTER;
    PortT : FB_SERIAL_PORT;
    BusT : FB_MODBUS_MASTER;
    Go : BOOL;
    Step : INT := 1;
    Unit : INT;
    Fn : INT;
    Address : DINT;
    Quantity : INT;
    Values : ARRAY[0..122] OF WORD;
    Coils : ARRAY[0..255] OF BOOL;
    Errors : ARRAY[1..20] OF INT;
    Exceptions : ARRAY[1..20] OF INT;
    Snap : ARRAY[0..299] OF WORD;
    Seen : ARRAY[0..399] OF BOOL;
    Checksums : UDINT;
    Back : REAL;
    R1 : REAL; R2 : REAL; D1 : DINT; U1 : UDINT; W1 : WORD; W2 : WORD;
    k : INT;
END_VAR
R1 := MB_TO_REAL(16#41CC, 16#0000, FALSE);
R2 := MB_TO_REAL(16#0000, 16#41CC, TRUE);
D1 := MB_TO_DINT(16#FFFF, 16#FFFE, FALSE);
U1 := MB_TO_UDINT(16#0001, 16#0000, TRUE);
W1 := MB_DINT_WORD(-2, 1, FALSE);
W2 := MB_REAL_WORD(25.5, 0, TRUE);
Unit := 1;
Quantity := 1;
CASE Step OF
    1: Fn := 3; Address := 100; Quantity := 10;
    2: Fn := 4; Address := 0; Quantity := 4;
    3: Fn := 1; Address := 5; Quantity := 20;
    4: Fn := 2; Address := 0; Quantity := 9;
    5: Fn := 6; Address := 200; Values[0] := 16#1234;
    6: Fn := 16; Address := 210; Quantity := 3; Values[0] := 7; Values[1] := 8; Values[2] := 9;
    7: Fn := 5; Address := 50; Coils[0] := TRUE;
    8: Fn := 15; Address := 60; Quantity := 10;
       FOR k := 0 TO 9 DO Coils[k] := (k = 1) OR (k = 8) OR (k = 9); END_FOR;
    9: Fn := 3; Address := 200; Quantity := 13;
    10: Fn := 1; Address := 50; Quantity := 20;
    11: Fn := 3; Address := 990; Quantity := 20;
    12: Fn := 3; Address := 0; Unit := 9;
    13: Fn := 3; Address := 300; Quantity := 2;
    14: Fn := 6; Address := 400; Unit := 0; Values[0] := 77;
    15: Fn := 3; Address := 400;
    16: Fn := 3; Address := 0; Quantity := 0;
    17: Fn := 16; Address := 500; Quantity := 2;
        Values[0] := MB_REAL_WORD(25.5, 0, FALSE); Values[1] := MB_REAL_WORD(25.5, 1, FALSE);
    18: Fn := 3; Address := 500; Quantity := 2;
END_CASE;
Port(Enable := TRUE, Port := '{rtu}', Baud := 19200, Parity := 2,
     Send := Bus.Send, TxData := Bus.TxData, TxCount := Bus.TxCount);
PortT(Enable := TRUE, Port := '{tcp}', Send := BusT.Send, TxData := BusT.TxData, TxCount := BusT.TxCount);
Bus(Execute := Go AND (Step <= 16), Unit := Unit, FunctionCode := Fn, Address := Address, Quantity := Quantity,
    Values := Values, Coils := Coils, Baud := 19200, Timeout := T#150ms, Retries := 1,
    RxData := Port.RxData, RxCount := Port.RxCount);
BusT(Execute := Go AND (Step > 16), Tcp := TRUE, Unit := Unit, FunctionCode := Fn, Address := Address,
     Quantity := Quantity, Values := Values, Coils := Coils, Timeout := T#150ms, Retries := 1,
     RxData := PortT.RxData, RxCount := PortT.RxCount);
IF Step <= 18 THEN
    IF Go AND (((Step <= 16) AND (Bus.Done OR Bus.Error)) OR ((Step > 16) AND (BusT.Done OR BusT.Error))) THEN
        IF Step <= 16 THEN
            Errors[Step] := Bus.ErrorId;
            Exceptions[Step] := Bus.ExceptionCode;
            FOR k := 0 TO 12 DO Snap[Step * 13 + k] := Bus.Registers[k]; END_FOR;
            FOR k := 0 TO 19 DO Seen[Step * 20 + k] := Bus.Bits[k]; END_FOR;
            IF Step = 13 THEN Checksums := Bus.ChecksumErrors; END_IF;
        ELSE
            Errors[Step] := BusT.ErrorId;
            IF Step = 18 THEN Back := MB_TO_REAL(BusT.Registers[0], BusT.Registers[1], FALSE); END_IF;
        END_IF;
        Go := FALSE;
        Step := Step + 1;
    ELSIF NOT Go AND NOT Bus.Busy AND NOT BusT.Busy AND Port.Ready AND PortT.Ready THEN
        Go := TRUE;
    END_IF;
END_IF;
END_PROGRAM
"
    );
    let (_dir, mut scanner) = build(&toolchain, &main);
    let deadline = Instant::now() + Duration::from_secs(30);
    while int(scanner.program(), "STEP") <= 18 && Instant::now() < deadline {
        scanner.scan();
        std::thread::sleep(Duration::from_millis(1));
    }
    let p = scanner.program();
    assert_eq!(int(p, "STEP"), 19);
    let errors: Vec<i64> = (1..=18).map(|i| int(p, &format!("ERRORS[{i}]"))).collect();
    assert_eq!(
        errors,
        vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 2, 0, 0, 0, 1, 0, 0]
    );
    let snap = |step: usize, k: usize| int(p, &format!("SNAP[{}]", step * 13 + k));
    let seen = |step: usize, k: usize| int(p, &format!("SEEN[{}]", step * 20 + k)) == 1;

    // reads
    assert_eq!(
        (0..10).map(|k| snap(1, k)).collect::<Vec<_>>(),
        (1100..1110).collect::<Vec<i64>>()
    );
    assert_eq!(
        (0..4).map(|k| snap(2, k)).collect::<Vec<_>>(),
        vec![0x8000, 0x8001, 0x8002, 0x8003]
    );
    assert!((0..20).all(|k| seen(3, k) == ((5 + k) % 3 == 0)));
    assert!((0..9).all(|k| seen(4, k) == (k % 2 == 1)));

    // writes, read back by the master and seen in the slave
    assert_eq!(snap(9, 0), 0x1234);
    assert_eq!(
        (10..13).map(|k| snap(9, k)).collect::<Vec<_>>(),
        vec![7, 8, 9]
    );
    assert!(seen(10, 0)); // coil 50
    let coils: Vec<bool> = (10..20).map(|k| seen(10, k)).collect();
    let mut wanted = vec![false; 10];
    wanted[1] = true;
    wanted[8] = true;
    wanted[9] = true;
    assert_eq!(coils, wanted);

    // an exception, no answer, a spoilt checksum asked for again, a broadcast, bad inputs
    assert_eq!(int(p, "EXCEPTIONS[11]"), 2);
    assert_eq!(int(p, "CHECKSUMS"), 1);
    assert_eq!(
        (0..2).map(|k| snap(13, k)).collect::<Vec<_>>(),
        vec![1300, 1301]
    );
    assert_eq!(snap(15, 0), 77);

    // Modbus TCP and the conversions
    assert_eq!(real(p, "BACK"), 25.5);
    let s = slave.lock().unwrap();
    assert_eq!(s.holding[500..502], [0x41CC, 0x0000]);
    assert_eq!(real(p, "R1"), 25.5);
    assert_eq!(real(p, "R2"), 25.5);
    assert_eq!(int(p, "D1") as i32, -2);
    assert_eq!(int(p, "U1"), 1);
    assert_eq!(int(p, "W1"), 0xFFFE);
    assert_eq!(int(p, "W2"), 0x0000);

    // the frames on the line, byte for byte: FC 3 from unit 1 at address 100, and the MBAP header
    let first = &s.requests[0];
    assert_eq!(first[..6], [0x01, 0x03, 0x00, 0x64, 0x00, 0x0A]);
    assert_eq!(first[6..], crc(&first[..6]).to_le_bytes());
    let mbap = s
        .requests
        .iter()
        .find(|r| r.len() > 7 && r[2..4] == [0, 0] && r[7] == 16)
        .unwrap();
    assert_eq!(mbap[4..7], [0x00, 0x0B, 0x01]);
    assert_eq!(
        mbap[7..],
        [16, 0x01, 0xF4, 0x00, 0x02, 0x04, 0x41, 0xCC, 0x00, 0x00]
    );
    // 15 requests on the RTU line (none for the bad inputs), one retry for unit 9 and one for the
    // spoilt checksum, and 2 on TCP
    assert_eq!(s.requests.len(), 15 + 1 + 1 + 2);
}

#[test]
fn the_example_reads_the_power_and_writes_the_setpoint() {
    let Some(toolchain) = toolchain() else {
        eprintln!(
            "skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
        );
        return;
    };
    let slave = Arc::new(Mutex::new(Slave::new()));
    // 50.0 kW in input registers 12 and 13
    slave.lock().unwrap().input[12] = 0x4248;
    slave.lock().unwrap().input[13] = 0x0000;
    let address = listen(slave.clone(), false);
    let example = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../libraries/modbus/0.3.0/Main.st"),
    )
    .unwrap()
    .replace("'/dev/serial'", &format!("'{address}'"));
    let (_dir, mut scanner) = build(&toolchain, &example);
    let deadline = Instant::now() + Duration::from_secs(20);
    while real(scanner.program(), "POWER") != 50.0 && Instant::now() < deadline {
        scanner.scan();
        std::thread::sleep(Duration::from_millis(1));
    }
    let p = scanner.program();
    assert_eq!(real(p, "POWER"), 50.0);
    assert_eq!(int(p, "OK"), 1);
    assert_eq!(real(p, "SENT"), 21.0);
    // 21.0 is 16#41A8_0000, high word first
    assert_eq!(slave.lock().unwrap().holding[100..102], [0x41A8, 0x0000]);
}

#[test]
fn a_list_of_jobs_is_read_every_interval_and_written_when_it_changes() {
    let Some(toolchain) = toolchain() else {
        eprintln!(
            "skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
        );
        return;
    };
    let slave = Arc::new(Mutex::new(Slave::new()));
    let address = listen(slave.clone(), false);
    // 1 four holding registers, 2 eight coils, 3 two registers written, 4 one coil written,
    // 5 a unit that is not there, 6 a job that does not fit in the table
    let main = format!(
        "PROGRAM Main
VAR
    Port : FB_SERIAL_PORT;
    Poll : FB_MODBUS_POLL;
    Units : ARRAY[1..16] OF INT := [1, 1, 1, 1, 9, 1];
    Functions : ARRAY[1..16] OF INT := [3, 1, 16, 5, 3, 3];
    Addresses : ARRAY[1..16] OF DINT := [100, 5, 600, 700, 0, 0];
    Quantities : ARRAY[1..16] OF INT := [4, 8, 2, 1, 1, 4];
    Offsets : ARRAY[1..16] OF INT := [0, 10, 0, 3, 20, 510];
    Out : ARRAY[0..255] OF WORD;
    OutBits : ARRAY[0..255] OF BOOL;
    News : INT;
    Changed : BOOL;
END_VAR
Out[0] := 16#41CC;
Out[1] := 16#0000;
OutBits[3] := TRUE;
IF Poll.Rounds >= 3 AND NOT Changed THEN
    Out[1] := 99;
    Changed := TRUE;
ELSIF Changed THEN
    Out[1] := 99;
END_IF;
Port(Enable := TRUE, Port := '{address}', Baud := 19200, Parity := 2,
     Send := Poll.Send, TxData := Poll.TxData, TxCount := Poll.TxCount);
Poll(Enable := Port.Ready, Count := 6, Units := Units, Functions := Functions, Addresses := Addresses,
     Quantities := Quantities, Offsets := Offsets, Out := Out, OutBits := OutBits, Interval := T#200ms,
     Baud := 19200, Timeout := T#60ms, Retries := 0, RxData := Port.RxData, RxCount := Port.RxCount);
IF Poll.NewData THEN
    News := News + 1;
END_IF;
END_PROGRAM
"
    );
    let (_dir, mut scanner) = build(&toolchain, &main);
    let deadline = Instant::now() + Duration::from_secs(30);
    while int(scanner.program(), "POLL.ROUNDS") < 6 && Instant::now() < deadline {
        scanner.scan();
        std::thread::sleep(Duration::from_millis(1));
    }
    let p = scanner.program();
    assert!(int(p, "POLL.ROUNDS") >= 6);
    assert_eq!(int(p, "NEWS"), int(p, "POLL.ROUNDS"));
    assert_eq!(
        (0..4)
            .map(|k| int(p, &format!("POLL.IN[{k}]")))
            .collect::<Vec<_>>(),
        vec![1100, 1101, 1102, 1103]
    );
    assert!(
        (0..8).all(|k| (int(p, &format!("POLL.INBITS[{}]", 10 + k)) == 1) == ((5 + k) % 3 == 0))
    );
    let errors: Vec<i64> = (1..=6)
        .map(|i| int(p, &format!("POLL.ERRORID[{i}]")))
        .collect();
    assert_eq!(errors, vec![0, 0, 0, 0, 2, 1]);
    assert!(int(p, "POLL.FAILURES[5]") >= 5);
    assert_eq!(int(p, "POLL.OK[1]"), 1);
    assert_eq!(int(p, "POLL.ERROR"), 1);

    let s = slave.lock().unwrap();
    assert_eq!(s.holding[600..602], [0x41CC, 99]);
    assert!(s.coils[700]);
    // the registers were written once, then once more after the change; the coil once
    let writes = |function: u8| s.requests.iter().filter(|r| r[1] == function).count();
    assert_eq!(writes(16), 2);
    assert_eq!(writes(5), 1);
    // every round reads both read jobs and asks unit 9 once
    assert!(writes(3) >= 2 * 6);
}

/// A request with its CRC.
fn rtu(body: &[u8]) -> Vec<u8> {
    let mut frame = body.to_vec();
    frame.extend(crc(body).to_le_bytes());
    frame
}

/// Sends a frame (in two parts) and gathers what comes back until 300 ms without a byte.
fn ask(stream: &mut TcpStream, frame: &[u8]) -> Vec<u8> {
    let half = frame.len() / 2;
    stream.write_all(&frame[..half]).unwrap();
    std::thread::sleep(Duration::from_millis(2));
    stream.write_all(&frame[half..]).unwrap();
    let mut answer = Vec::new();
    let mut chunk = [0u8; 300];
    stream
        .set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => answer.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
    }
    answer
}

#[test]
fn the_plc_answers_as_a_slave_on_a_shared_line() {
    let Some(toolchain) = toolchain() else {
        eprintln!(
            "skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
        );
        return;
    };
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("tcp://{}", listener.local_addr().unwrap());
    let main = format!(
        "PROGRAM Main
VAR
    Port : FB_SERIAL_PORT;
    Slave : FB_MODBUS_SLAVE;
    Holding : ARRAY[0..255] OF WORD;
    Coils : ARRAY[0..255] OF BOOL;
    Measured : ARRAY[0..255] OF WORD;
    Alarms : ARRAY[0..255] OF BOOL;
    Started : BOOL;
    Writes : INT;
    LastAddress : INT;
    LastQuantity : INT;
    k : INT;
END_VAR
IF NOT Started THEN
    FOR k := 0 TO 255 DO
        Holding[k] := INT_TO_WORD(1000 + k);
        Measured[k] := INT_TO_WORD(2000 + k);
        Coils[k] := (k MOD 3) = 0;
        Alarms[k] := (k MOD 2) = 1;
    END_FOR;
    Started := TRUE;
END_IF;
Port(Enable := TRUE, Port := '{address}', Baud := 19200, Parity := 2,
     Send := Slave.Send, TxData := Slave.TxData, TxCount := Slave.TxCount);
Slave(Enable := Port.Ready, Unit := 7, Holding := Holding, Coils := Coils, InputRegisters := Measured,
      DiscreteInputs := Alarms, RxData := Port.RxData, RxCount := Port.RxCount);
IF Slave.Written THEN
    Writes := Writes + 1;
    LastAddress := Slave.WrittenAddress;
    LastQuantity := Slave.WrittenQuantity;
END_IF;
END_PROGRAM
"
    );
    let (_dir, mut scanner) = build(&toolchain, &main);
    let finished = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let done = finished.clone();
    let master = std::thread::spawn(move || {
        let (mut line, _) = listener.accept().unwrap();
        let mut answers = Vec::new();
        let requests: Vec<Vec<u8>> = vec![
            rtu(&[7, 3, 0, 10, 0, 3]),                         // 0 holding 10..12
            rtu(&[7, 4, 0, 0, 0, 2]),                          // 1 input registers 0..1
            rtu(&[7, 1, 0, 0, 0, 10]),                         // 2 coils 0..9
            rtu(&[7, 2, 0, 1, 0, 3]),                          // 3 discrete inputs 1..3
            rtu(&[7, 6, 0, 20, 0x12, 0x34]),                   // 4 write holding 20
            rtu(&[7, 16, 0, 30, 0, 2, 4, 0, 1, 0, 2]),         // 5 write holding 30..31
            rtu(&[7, 5, 0, 40, 0x00, 0x00]),                   // 6 coil 40 off (it was on)
            rtu(&[7, 15, 0, 50, 0, 10, 2, 0b1000_0010, 0b11]), // 7 coils 50..59
            rtu(&[7, 3, 0, 250, 0, 10]),                       // 8 outside: exception 2
            rtu(&[7, 8, 0, 0, 0, 0]),                          // 9 unknown: exception 1
            rtu(&[9, 3, 0, 0, 0, 1]),                          // 10 another unit: silence
            rtu(&[0, 6, 0, 60, 0, 77]),                        // 11 broadcast: silence
        ];
        for request in &requests {
            answers.push(ask(&mut line, request));
        }
        // a broken request is not answered
        let mut broken = rtu(&[7, 3, 0, 0, 0, 1]);
        broken[6] ^= 0xFF;
        answers.push(ask(&mut line, &broken));
        // another slave's answer to the master, then a request to this one in the same burst
        let mut burst = rtu(&[9, 3, 4, 0x07, 0x03, 0x00, 0x0A]);
        burst.extend(rtu(&[7, 3, 0, 60, 0, 1]));
        answers.push(ask(&mut line, &burst));
        done.store(true, std::sync::atomic::Ordering::SeqCst);
        answers
    });
    let deadline = Instant::now() + Duration::from_secs(30);
    while !finished.load(std::sync::atomic::Ordering::SeqCst) && Instant::now() < deadline {
        scanner.scan();
        std::thread::sleep(Duration::from_millis(1));
    }
    let answers = master.join().unwrap();
    let answer = |body: &[u8]| rtu(body);
    assert_eq!(
        answers[0],
        answer(&[7, 3, 6, 0x03, 0xF2, 0x03, 0xF3, 0x03, 0xF4])
    );
    assert_eq!(answers[1], answer(&[7, 4, 4, 0x07, 0xD0, 0x07, 0xD1]));
    // coils 0, 3, 6, 9: bits 0, 3, 6 in the first byte, bit 1 in the second
    assert_eq!(answers[2], answer(&[7, 1, 2, 0b0100_1001, 0b10]));
    // inputs 1, 2, 3: on, off, on
    assert_eq!(answers[3], answer(&[7, 2, 1, 0b101]));
    assert_eq!(answers[4], rtu(&[7, 6, 0, 20, 0x12, 0x34]));
    assert_eq!(answers[5], answer(&[7, 16, 0, 30, 0, 2]));
    assert_eq!(answers[6], rtu(&[7, 5, 0, 40, 0x00, 0x00]));
    assert_eq!(answers[7], answer(&[7, 15, 0, 50, 0, 10]));
    assert_eq!(answers[8], answer(&[7, 0x83, 2]));
    assert_eq!(answers[9], answer(&[7, 0x88, 1]));
    assert!(answers[10].is_empty());
    assert!(answers[11].is_empty());
    assert!(answers[12].is_empty());
    // holding 60 is 77 from the broadcast
    assert_eq!(answers[13], answer(&[7, 3, 2, 0, 77]));

    let p = scanner.program();
    assert_eq!(int(p, "HOLDING[20]"), 0x1234);
    assert_eq!(int(p, "HOLDING[30]"), 1);
    assert_eq!(int(p, "HOLDING[31]"), 2);
    assert_eq!(int(p, "HOLDING[60]"), 77);
    assert_eq!(int(p, "COILS[40]"), 0);
    let coils: Vec<i64> = (50..60).map(|k| int(p, &format!("COILS[{k}]"))).collect();
    assert_eq!(coils, vec![0, 1, 0, 0, 0, 0, 0, 1, 1, 1]);
    // the writes to unit 7 and the broadcast
    assert_eq!(int(p, "WRITES"), 5);
    assert_eq!(int(p, "LASTADDRESS"), 60);
    assert_eq!(int(p, "LASTQUANTITY"), 1);
    assert_eq!(int(p, "SLAVE.EXCEPTIONS"), 2);
    assert_eq!(int(p, "SLAVE.REQUESTS"), 12);
    assert!(int(p, "SLAVE.CHECKSUMERRORS") >= 1);
}
