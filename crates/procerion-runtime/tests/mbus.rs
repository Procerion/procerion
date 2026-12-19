//! The `mbus` library: FB_MBUS_MASTER, FB_MBUS_FRAME and FB_MBUS_DECODE read a simulated meter
//! through FB_SERIAL_PORT (the `serial` library) over TCP on 127.0.0.1. The meter answers as
//! EN 13757-2/-3 says: E5 to SND_NKE, RSP_UD in two telegrams with the frame count bit, selection
//! by secondary address with wildcards, a new primary address, and one answer with a wrong
//! checksum that the master must ask for again.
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

const LIBRARY: [&str; 8] = [
    "../../libraries/serial/0.1.0/FB_SERIAL_PORT.st",
    "../../libraries/mbus/0.5.0/FB_MBUS_FRAME.st",
    "../../libraries/mbus/0.5.0/FB_MBUS_DECODE.st",
    "../../libraries/mbus/0.5.0/FB_MBUS_MASTER.st",
    "../../libraries/mbus/0.5.0/FB_MBUS_METERS.st",
    "../../libraries/mbus/0.5.0/FB_MBUS_ANDI.st",
    "../../libraries/mbus/0.5.0/FB_MBUS_ANDI_SETUP.st",
    "../../libraries/mbus/0.5.0/FB_MBUS_SCAN.st",
];

/// A heat meter's first telegram (CI 72 with the header), with DIF 1F at the end.
fn first_telegram() -> Vec<u8> {
    let mut data = vec![
        0x78, 0x56, 0x34, 0x12, // id 12345678
        0x2D, 0x2C, // manufacturer KAM
        0x01, 0x04, 0x17, 0x00, 0x00, 0x00, // version, heat, access, status, signature
    ];
    data.extend([0x04, 0x06, 0x39, 0x30, 0x00, 0x00]); // energy 12345 kWh (VIF 06)
    data.extend([0x04, 0x13, 0x40, 0xE2, 0x01, 0x00]); // volume 123456 l
    data.extend([0x02, 0x5A, 0xD2, 0x02]); // flow temperature 72.2 C
    data.extend([0x02, 0x5E, 0xB3, 0x01]); // return temperature 43.5 C
    data.extend([0x0B, 0x2B, 0x50, 0x34, 0x12]); // power 123450 W, 6 BCD digits
    data.extend([0x84, 0x10, 0x06, 0x10, 0x27, 0x00, 0x00]); // energy, tariff 1: 10000 kWh
    data.extend([0x42, 0x6C, 0x9F, 0x2C]); // stored (storage 1) date 2020-12-31 (type G)
    data.push(0x1F);
    data
}

/// The second telegram: voltage and current (table FD), a REAL, a text and a date and time.
fn second_telegram() -> Vec<u8> {
    let mut data = vec![
        0x78, 0x56, 0x34, 0x12, 0x2D, 0x2C, 0x01, 0x04, 0x18, 0x00, 0x00, 0x00,
    ];
    data.extend([0x02, 0xFD, 0x48, 0xE6, 0x08]); // 2278 x 0.1 V
    data.extend([0x02, 0xFD, 0x59, 0x34, 0x12]); // 4660 mA
    data.extend([0x05, 0x2E, 0x00, 0x00, 0x48, 0x41]); // power 12.5 kW as a REAL
    data.extend([0x0D, 0x78, 0x04, b'4', b'3', b'2', b'1']); // fabrication number "1234"
    data.extend([0x04, 0x6D, 0x1E, 0x0E, 0x9F, 0x2C]); // 2020-12-31 14:30 (type F)
    data.extend([0x2F, 0x2F]); // fillers
    data
}

fn long_frame(c: u8, a: u8, ci: u8, data: &[u8]) -> Vec<u8> {
    let l = (3 + data.len()) as u8;
    let mut frame = vec![0x68, l, l, 0x68, c, a, ci];
    frame.extend_from_slice(data);
    let sum = frame[4..].iter().fold(0u8, |s, b| s.wrapping_add(*b));
    frame.push(sum);
    frame.push(0x16);
    frame
}

#[derive(Default)]
struct MeterLog {
    requests: Vec<Vec<u8>>,
    address: u8,
}

/// The simulated meter: primary address 5, secondary address 12345678 KAM version 1 heat.
fn meter(mut stream: TcpStream, log: Arc<Mutex<MeterLog>>) {
    stream
        .set_read_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    let mut address = 5u8;
    let mut selected = false;
    let mut last_fcb: Option<bool> = None;
    let mut sent = 0usize; // telegrams sent in this reading
    let mut corrupt_next = false;
    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 256];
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
            let frame = if buffer.first() == Some(&0x10) && buffer.len() >= 5 {
                buffer.drain(..5).collect::<Vec<u8>>()
            } else if buffer.first() == Some(&0x68) && buffer.len() >= 4 {
                let l = buffer[1] as usize;
                if buffer.len() < l + 6 {
                    break;
                }
                buffer.drain(..l + 6).collect()
            } else if buffer.is_empty() || buffer[0] == 0x10 || buffer[0] == 0x68 {
                break;
            } else {
                buffer.remove(0);
                continue;
            };
            log.lock().unwrap().requests.push(frame.clone());
            let (c, a) = if frame[0] == 0x10 {
                (frame[1], frame[2])
            } else {
                (frame[4], frame[5])
            };
            let mine = a == address || a == 254 || (a == 253 && selected);
            let answer: Option<Vec<u8>> = if frame[0] == 0x10 && c == 0x40 {
                // SND_NKE: resets the frame count bit; at 253 it ends the selection
                if a == 253 {
                    let was = selected;
                    selected = false;
                    was.then(|| vec![0xE5])
                } else if mine {
                    last_fcb = None;
                    sent = 0;
                    Some(vec![0xE5])
                } else {
                    None
                }
            } else if frame[0] == 0x10 && (c == 0x5B || c == 0x7B) && mine {
                let fcb = c == 0x7B;
                if last_fcb != Some(fcb) {
                    // a new request: the next telegram (or the first again after the last)
                    sent = if last_fcb.is_none() { 1 } else { sent % 2 + 1 };
                    last_fcb = Some(fcb);
                }
                let data = if sent == 1 {
                    first_telegram()
                } else {
                    second_telegram()
                };
                let mut answer = long_frame(0x08, address, 0x72, &data);
                if corrupt_next {
                    corrupt_next = false;
                    let at = answer.len() - 2;
                    answer[at] ^= 0x55;
                }
                Some(answer)
            } else if frame[0] == 0x68 && frame[6] == 0x52 && a == 253 {
                let wanted = &frame[7..15];
                let own = [0x78, 0x56, 0x34, 0x12, 0x2D, 0x2C, 0x01, 0x04];
                let matches = wanted
                    .iter()
                    .zip(own.iter())
                    .enumerate()
                    .all(|(i, (w, o))| {
                        if i < 4 {
                            (w >> 4 == 0xF || w >> 4 == o >> 4)
                                && (w & 0x0F == 0x0F || w & 0x0F == o & 0x0F)
                        } else {
                            *w == 0xFF || w == o
                        }
                    });
                // a manufacturer of FF FF is a wildcard as a whole
                let matches = matches || {
                    let id_ok = wanted[..4].iter().zip(own[..4].iter()).all(|(w, o)| {
                        (w >> 4 == 0xF || w >> 4 == o >> 4)
                            && (w & 0x0F == 0x0F || w & 0x0F == o & 0x0F)
                    });
                    id_ok
                        && wanted[4] == 0xFF
                        && wanted[5] == 0xFF
                        && (wanted[6] == 0xFF || wanted[6] == own[6])
                        && (wanted[7] == 0xFF || wanted[7] == own[7])
                };
                selected = matches;
                if matches {
                    last_fcb = None;
                    sent = 0;
                }
                matches.then(|| vec![0xE5])
            } else if frame[0] == 0x68
                && frame[6] == 0x51
                && mine
                && frame[7] == 0x01
                && frame[8] == 0x7A
            {
                address = frame[9];
                log.lock().unwrap().address = address;
                corrupt_next = true;
                Some(vec![0xE5])
            } else {
                None
            };
            if let Some(answer) = answer {
                std::thread::sleep(Duration::from_millis(5));
                // the answer in two parts, as a slow line gives it
                let half = answer.len() / 2;
                stream.write_all(&answer[..half]).unwrap();
                std::thread::sleep(Duration::from_millis(5));
                stream.write_all(&answer[half..]).unwrap();
            }
        }
    }
}

fn program(address: &str) -> String {
    format!(
        "PROGRAM Main
VAR
    Port : FB_SERIAL_PORT;
    Bus : FB_MBUS_MASTER;
    Meter : FB_MBUS_DECODE;
    Step : INT := 1;
    Go : BOOL;
    Energy : LREAL; Volume : LREAL; FlowTemperature : LREAL; ReturnTemperature : LREAL; Power : LREAL;
    TariffEnergy : LREAL; Tariff : INT; StoredDate : LREAL; Storage : UDINT;
    Voltage : LREAL; Current : LREAL; RealPower : LREAL; Fabrication : LREAL; Clock : LREAL;
    Count : INT; Telegrams : INT; Id : UDINT; Manufacturer : STRING(3); Medium : BYTE; Access : BYTE;
    PingError : INT; SecondaryEnergy : LREAL; SecondaryTelegrams : INT; WrongSecondaryError : INT;
    MovedAnswered : INT; MovedEnergy : LREAL; Retried : UDINT; AnyEnergy : LREAL; InputError : INT;
    Finished : BOOL;
END_VAR
Bus.Timeout := T#300ms;
Bus.Pause := T#10ms;
CASE Step OF
    1: Bus.Mode := 0; Bus.Address := 5; Bus.Secondary := FALSE;
    2: Bus.Mode := 1; Bus.Address := 7;
    3: Bus.Mode := 0; Bus.Secondary := TRUE; Bus.SecondaryId := 16#1234FFFF;
    4: Bus.Mode := 1; Bus.Secondary := TRUE; Bus.SecondaryId := 16#99999999;
    5: Bus.Mode := 2; Bus.Secondary := FALSE; Bus.Address := 5; Bus.NewAddress := 9;
    6: Bus.Mode := 0; Bus.Address := 9;
    7: Bus.Mode := 0; Bus.Address := 254;
    8: Bus.Mode := 0; Bus.Address := 251;
END_CASE;
Port(Enable := TRUE, Port := '{address}', Baud := 2400, Parity := 2,
     Send := Bus.Send, TxData := Bus.TxData, TxCount := Bus.TxCount);
Bus(Execute := Go AND Port.Ready AND (Step <= 8), RxData := Port.RxData, RxCount := Port.RxCount);
Meter(Execute := Bus.TelegramReady, First := Bus.First, CI := Bus.CI, Data := Bus.Data, Length := Bus.Length);
IF (Bus.Done OR Bus.Error) AND Go THEN
    CASE Step OF
        1:
            Energy := Meter.Energy; Volume := Meter.Volume; FlowTemperature := Meter.FlowTemperature;
            ReturnTemperature := Meter.ReturnTemperature; Power := Meter.Power;
            TariffEnergy := Meter.Value[6]; Tariff := Meter.Tariff[6];
            StoredDate := Meter.Value[7]; Storage := Meter.Storage[7];
            Voltage := Meter.Value[8]; Current := Meter.Value[9]; RealPower := Meter.Value[10];
            Fabrication := Meter.Value[11]; Clock := Meter.Value[12];
            Count := Meter.Count; Telegrams := Bus.Telegrams; Id := Meter.Id;
            Manufacturer := Meter.Manufacturer; Medium := Meter.Medium; Access := Meter.Access;
        2: PingError := Bus.ErrorId;
        3: SecondaryEnergy := Meter.Energy; SecondaryTelegrams := Bus.Telegrams;
        4: WrongSecondaryError := Bus.ErrorId;
        6: MovedAnswered := Bus.Answered; MovedEnergy := Meter.Energy; Retried := Bus.ChecksumErrors;
        7: AnyEnergy := Meter.Energy;
        8: InputError := Bus.ErrorId; Finished := TRUE;
    END_CASE;
    Go := FALSE;
    Step := Step + 1;
ELSIF NOT Bus.Busy THEN
    Go := TRUE;
END_IF;
END_PROGRAM
"
    )
}

fn read(program: &dyn Program, path: &str) -> Vec<u8> {
    let variable = program
        .variable(path)
        .unwrap_or_else(|| panic!("no variable {path}"));
    program.read(variable)
}

fn real(program: &dyn Program, name: &str) -> f64 {
    f64::from_le_bytes(
        read(program, &format!("MAININSTANCE.{name}"))[..8]
            .try_into()
            .unwrap(),
    )
}

fn int(program: &dyn Program, name: &str) -> i64 {
    let bytes = read(program, &format!("MAININSTANCE.{name}"));
    let mut wide = [0u8; 8];
    wide[..bytes.len().min(8)].copy_from_slice(&bytes[..bytes.len().min(8)]);
    i64::from_le_bytes(wide)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * b.abs().max(1.0)
}

#[test]
fn a_master_reads_selects_pings_and_readdresses_a_meter() {
    let Some(toolchain) = toolchain() else {
        eprintln!(
            "skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
        );
        return;
    };
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("tcp://{}", listener.local_addr().unwrap());
    let log = Arc::new(Mutex::new(MeterLog::default()));
    let meter_log = log.clone();
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        meter(stream, meter_log);
    });

    let dir = tempfile::tempdir().unwrap();
    let mut source = String::new();
    for file in LIBRARY {
        source +=
            &std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap();
        source.push('\n');
    }
    source += &program(&address);
    let path = dir.path().join("Main.st");
    std::fs::write(&path, source).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    let (io, _handle) = SimulatedIo::new(64);
    let mut scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while int(scanner.program(), "FINISHED") == 0 && Instant::now() < deadline {
        scanner.scan();
        std::thread::sleep(Duration::from_millis(2));
    }
    let p = scanner.program();
    assert_eq!(int(p, "FINISHED"), 1, "step {}", int(p, "STEP"));

    // Two telegrams with the header, the records in one unit each.
    assert_eq!(int(p, "TELEGRAMS"), 2);
    assert_eq!(int(p, "COUNT"), 12);
    assert_eq!(int(p, "ID"), 12345678);
    // A STRING reads as its length, then the characters.
    assert_eq!(&read(p, "MAININSTANCE.MANUFACTURER")[..4], b"\x03KAM");
    assert_eq!(int(p, "MEDIUM"), 4);
    assert_eq!(int(p, "ACCESS"), 0x18);
    assert!(close(real(p, "ENERGY"), 12345.0));
    assert!(close(real(p, "VOLUME"), 123.456));
    assert!(close(real(p, "FLOWTEMPERATURE"), 72.2));
    assert!(close(real(p, "RETURNTEMPERATURE"), 43.5));
    assert!(close(real(p, "POWER"), 123.45));
    assert!(close(real(p, "TARIFFENERGY"), 10000.0));
    assert_eq!(int(p, "TARIFF"), 1);
    assert!(close(real(p, "STOREDDATE"), 20201231.0));
    assert_eq!(int(p, "STORAGE"), 1);
    assert!(close(real(p, "VOLTAGE"), 227.8));
    assert!(close(real(p, "CURRENT"), 4.66));
    assert!(close(real(p, "REALPOWER"), 12.5));
    assert!(close(real(p, "FABRICATION"), 1234.0));
    assert!(close(real(p, "CLOCK"), 202012311430.0));

    // No meter at address 7; the selection by a secondary address with wildcards; a wrong one.
    assert_eq!(int(p, "PINGERROR"), 2);
    assert!(close(real(p, "SECONDARYENERGY"), 12345.0));
    assert_eq!(int(p, "SECONDARYTELEGRAMS"), 2);
    assert_eq!(int(p, "WRONGSECONDARYERROR"), 4);

    // A new primary address; the first answer there has a wrong checksum and is asked for again
    // with the same frame count bit, so the meter repeats the same telegram.
    assert_eq!(log.lock().unwrap().address, 9);
    assert_eq!(int(p, "MOVEDANSWERED"), 9);
    assert!(close(real(p, "MOVEDENERGY"), 12345.0));
    assert_eq!(int(p, "RETRIED"), 1);
    assert!(close(real(p, "ANYENERGY"), 12345.0));
    assert_eq!(int(p, "INPUTERROR"), 1);

    // The requests on the line: SND_NKE then REQ_UD2 with the frame count bit set, then cleared.
    let requests = log.lock().unwrap().requests.clone();
    assert_eq!(requests[0], vec![0x10, 0x40, 0x05, 0x45, 0x16]);
    assert_eq!(requests[1], vec![0x10, 0x7B, 0x05, 0x80, 0x16]);
    assert_eq!(requests[2], vec![0x10, 0x5B, 0x05, 0x60, 0x16]);
    let select = requests
        .iter()
        .find(|r| r[0] == 0x68 && r[6] == 0x52)
        .unwrap();
    assert_eq!(
        select,
        &vec![
            0x68, 0x0B, 0x0B, 0x68, 0x53, 0xFD, 0x52, 0xFF, 0xFF, 0x34, 0x12, 0xFF, 0xFF, 0xFF,
            0xFF, 0xE2, 0x16
        ]
    );
}

fn literal(bytes: &[u8]) -> String {
    let items: Vec<String> = bytes.iter().map(|b| format!("16#{b:02X}")).collect();
    format!("[{}]", items.join(", "))
}

#[test]
fn the_decoder_reads_every_kind_of_record_and_stops_at_faults() {
    let Some(toolchain) = toolchain() else {
        eprintln!(
            "skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
        );
        return;
    };
    // CI 7A: access 22, status 04, signature
    let mut kinds = vec![0x22, 0x04, 0x00, 0x00];
    kinds.extend([0x0C, 0x14, 0x78, 0x56, 0x34, 0x12]); // volume, 8 BCD digits x 0.01 m3
    kinds.extend([0x0A, 0x5B, 0x23, 0xF1]); // flow temperature -123 C (F = negative)
    kinds.extend([0x06, 0x03, 0x40, 0x42, 0x0F, 0x00, 0x00, 0x00]); // 1000000 Wh in 48 bits
    kinds.extend([0x07, 0xFB, 0x00, 0x05, 0, 0, 0, 0, 0, 0, 0]); // 5 x 0.1 MWh in 64 bits
    kinds.extend([0xC4, 0x01, 0x06, 0x63, 0x00, 0x00, 0x00]); // stored 3: 99 kWh
    kinds.extend([0x01, 0x7C, 0x02, b'y', b'X', 0x07]); // a plain text unit "Xy": 7
    kinds.extend([0x01, 0xFC, 0x01, b'k', 0x00, 0x09]); // plain text unit with a VIFE: 9
    kinds.extend([0x02, 0xA6, 0x3E, 0x0A, 0x00]); // operating time 10 h with a VIFE
    kinds.extend([0x0D, 0xFD, 0x48, 0xE2, 0xE6, 0x08]); // 227.8 V as variable binary
    kinds.extend([0x0F, 0x01, 0x02, 0x03]); // manufacturer data
    let mut cut = first_telegram();
    cut.truncate(12 + 4);
    let mut many = Vec::new();
    for k in 0..40u8 {
        many.extend([0x01, 0x06, k + 1]);
    }
    let unknown = [0x0D, 0x06, 0xF8, 0x00];
    let program = format!(
        "PROGRAM Main
VAR
    Kinds : FB_MBUS_DECODE; Cut : FB_MBUS_DECODE; Other : FB_MBUS_DECODE; Many : FB_MBUS_DECODE; Unknown : FB_MBUS_DECODE;
    KindsData : ARRAY[0..255] OF BYTE := {};
    CutData : ARRAY[0..255] OF BYTE := {};
    ManyData : ARRAY[0..255] OF BYTE := {};
    UnknownData : ARRAY[0..255] OF BYTE := {};
    V : ARRAY[1..9] OF LREAL; Q : ARRAY[1..9] OF INT; S5 : UDINT;
END_VAR
Kinds(Execute := TRUE, CI := 16#7A, Data := KindsData, Length := {});
Cut(Execute := TRUE, CI := 16#72, Data := CutData, Length := {});
Other(Execute := TRUE, CI := 16#51, Data := CutData, Length := 0);
Many(Execute := TRUE, CI := 16#78, Data := ManyData, Length := {});
Unknown(Execute := TRUE, CI := 16#78, Data := UnknownData, Length := 4);
V[1] := Kinds.Value[1]; V[2] := Kinds.Value[2]; V[3] := Kinds.Value[3]; V[4] := Kinds.Value[4];
V[5] := Kinds.Value[5]; V[6] := Kinds.Value[6]; V[7] := Kinds.Value[7]; V[8] := Kinds.Value[8];
V[9] := Kinds.Value[9];
Q[1] := Kinds.Quantity[1]; Q[2] := Kinds.Quantity[2]; Q[3] := Kinds.Quantity[3]; Q[4] := Kinds.Quantity[4];
Q[5] := Kinds.Quantity[5]; Q[6] := Kinds.Quantity[6]; Q[7] := Kinds.Quantity[7]; Q[8] := Kinds.Quantity[8];
Q[9] := Kinds.Quantity[9];
S5 := Kinds.Storage[5];
END_PROGRAM
",
        literal(&kinds),
        literal(&cut),
        literal(&many),
        literal(&unknown),
        kinds.len(),
        cut.len(),
        many.len(),
    );
    let dir = tempfile::tempdir().unwrap();
    let mut source = String::new();
    for file in &LIBRARY[1..3] {
        source +=
            &std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap();
        source.push('\n');
    }
    source += &program;
    let path = dir.path().join("Main.st");
    std::fs::write(&path, source).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    let (io, _handle) = SimulatedIo::new(64);
    let mut scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    scanner.scan();
    let p = scanner.program();
    let value = |i: usize| real(p, &format!("V[{i}]"));
    let quantity = |i: usize| int(p, &format!("Q[{i}]"));

    assert_eq!(int(p, "KINDS.ERRORID"), 0);
    assert_eq!(int(p, "KINDS.COUNT"), 9);
    assert_eq!(int(p, "KINDS.MORE"), 0);
    assert_eq!(int(p, "KINDS.ACCESS"), 0x22);
    assert_eq!(int(p, "KINDS.STATUS"), 4);
    let expected = [
        (2, 123456.78),
        (9, -123.0),
        (1, 1000.0),
        (1, 500.0),
        (1, 99.0),
        (0, 7.0),
        (0, 9.0),
        (5, 10.0),
        (20, 227.8),
    ];
    for (i, (q, v)) in expected.iter().enumerate() {
        assert_eq!(quantity(i + 1), *q, "record {}", i + 1);
        assert!(
            close(value(i + 1), *v),
            "record {}: {}",
            i + 1,
            value(i + 1)
        );
    }
    assert_eq!(int(p, "S5"), 3);
    // Only a current value of storage 0 is taken as Energy: the 48-bit one.
    assert!(close(real(p, "KINDS.ENERGY"), 1000.0));
    assert!(close(real(p, "KINDS.FLOWTEMPERATURE"), -123.0));

    assert_eq!(int(p, "CUT.ERRORID"), 2);
    assert_eq!(int(p, "CUT.ID"), 12345678);
    assert_eq!(int(p, "OTHER.ERRORID"), 1);
    assert_eq!(int(p, "MANY.COUNT"), 32);
    assert_eq!(int(p, "MANY.OVERFLOW"), 1);
    assert!(close(real(p, "MANY.ENERGY"), 1.0));
    assert_eq!(int(p, "UNKNOWN.ERRORID"), 3);
}

/// Builds the library with the given program and gives a scanner for it.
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

/// A meter on 127.0.0.1 and its tcp:// address.
fn meter_on_tcp() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("tcp://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        meter(stream, Arc::new(Mutex::new(MeterLog::default())));
    });
    address
}

#[test]
fn the_example_reads_its_list_of_meters() {
    let Some(toolchain) = toolchain() else {
        eprintln!(
            "skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
        );
        return;
    };
    let address = meter_on_tcp();
    let main = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../libraries/mbus/0.5.0/Main.st"),
    )
    .unwrap()
    .replace("'/dev/serial'", &format!("'{address}'"))
    .replace("[1, 2, 3]", "[5, 7]")
    .replace("Count : INT := 3;", "Count : INT := 2;")
    .replace(
        "Meters(Enable",
        "Meters.Timeout := T#200ms;
Meters.Pause := T#10ms;
Meters(Enable",
    );
    let (_dir, mut scanner) = build(&toolchain, &main);
    let deadline = Instant::now() + Duration::from_secs(20);
    while int(scanner.program(), "METERS.ROUNDS") < 1 && Instant::now() < deadline {
        scanner.scan();
        std::thread::sleep(Duration::from_millis(2));
    }
    let p = scanner.program();
    assert_eq!(int(p, "METERS.ROUNDS"), 1);
    assert_eq!(int(p, "METERS.OK[1]"), 1);
    assert!(close(real(p, "METERS.ENERGY[1]"), 12345.0));
    assert!(close(real(p, "METERS.POWER[1]"), 123.45));
    assert_eq!(int(p, "METERS.OK[2]"), 0);
    assert_eq!(int(p, "METERS.ERRORID[2]"), 2);
    assert_eq!(int(p, "METERS.ERROR"), 1);
    // the whole answer of the meter read last passes through
    assert_eq!(int(p, "LAST.ID"), 12345678);
}

#[test]
fn a_list_of_meters_is_read_every_interval() {
    let Some(toolchain) = toolchain() else {
        eprintln!(
            "skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
        );
        return;
    };
    let address = meter_on_tcp();
    // meter 1 at its primary address, meter 2 not on the line, meter 3 the same meter selected
    // by its secondary address
    let main = format!(
        "PROGRAM Main
VAR
    Port : FB_SERIAL_PORT;
    Meters : FB_MBUS_METERS;
    Addresses : ARRAY[1..16] OF INT := [5, 7, 0];
    Ids : ARRAY[1..16] OF DWORD := [0, 0, 16#12345678];
    Reads : INT;
END_VAR
Port(Enable := TRUE, Port := '{address}', Send := Meters.Send, TxData := Meters.TxData,
     TxCount := Meters.TxCount);
Meters(Enable := Port.Ready, Count := 3, Addresses := Addresses, SecondaryIds := Ids,
       Interval := T#300ms, Timeout := T#200ms, Pause := T#10ms,
       RxData := Port.RxData, RxCount := Port.RxCount);
IF Meters.NewReading THEN
    Reads := Reads + 1;
END_IF;
END_PROGRAM
"
    );
    let (_dir, mut scanner) = build(&toolchain, &main);
    let deadline = Instant::now() + Duration::from_secs(30);
    while int(scanner.program(), "METERS.ROUNDS") < 2 && Instant::now() < deadline {
        scanner.scan();
        std::thread::sleep(Duration::from_millis(2));
    }
    let p = scanner.program();
    assert_eq!(int(p, "METERS.ROUNDS"), 2);
    assert_eq!(int(p, "READS"), 6);
    assert_eq!(int(p, "METERS.OK[1]"), 1);
    assert_eq!(int(p, "METERS.ERRORID[1]"), 0);
    assert_eq!(int(p, "METERS.ID[1]"), 12345678);
    assert!(close(real(p, "METERS.ENERGY[1]"), 12345.0));
    assert_eq!(int(p, "METERS.OK[2]"), 0);
    assert_eq!(int(p, "METERS.ERRORID[2]"), 2);
    assert_eq!(int(p, "METERS.FAILURES[2]"), 2);
    assert_eq!(int(p, "METERS.OK[3]"), 1);
    assert_eq!(int(p, "METERS.ID[3]"), 12345678);
    assert!(close(real(p, "METERS.ENERGY[3]"), 12345.0));
    assert_eq!(int(p, "METERS.ERROR"), 1);
    assert_eq!(int(p, "METERS.LAST"), 3);
}

/// Two answers of a Relay AnDi 4 as its manual shows them (MBCONF's log), from the C field to
/// the checksum: input 3 at address 14 with 0.01 C, the range -25.00 to 100.00 C and 11.26 C
/// measured, and input 4 at address 15 with VIF 6E.
const ANDI_INPUT_3: [u8; 31] = [
    0x08, 0x0E, 0x72, 0x14, 0x14, 0x14, 0x14, 0xAC, 0x48, 0x30, 0x19, 0x02, 0x00, 0x00, 0x00, 0x02,
    0xE5, 0x40, 0x3C, 0xF6, 0x02, 0xE5, 0x48, 0x10, 0x27, 0x02, 0x65, 0x66, 0x04, 0x0F, 0xF5,
];
const ANDI_INPUT_4: [u8; 31] = [
    0x08, 0x0F, 0x72, 0x15, 0x15, 0x15, 0x15, 0xAC, 0x48, 0x30, 0x19, 0x02, 0x00, 0x00, 0x00, 0x02,
    0xEE, 0x40, 0xB4, 0xE2, 0x02, 0xEE, 0x48, 0x30, 0x75, 0x02, 0x6E, 0xB4, 0xE2, 0x0F, 0xF7,
];

#[test]
fn an_andi_input_is_read_with_its_range_and_info() {
    let Some(toolchain) = toolchain() else {
        eprintln!(
            "skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
        );
        return;
    };
    // The whole frame goes through FB_MBUS_FRAME, as from the line, checksum included.
    let frame = |body: &[u8]| {
        let mut bytes = vec![0x68, body.len() as u8, body.len() as u8, 0x68];
        bytes.extend(body);
        bytes.push(body.iter().fold(0u8, |sum, b| sum.wrapping_add(*b)));
        bytes.push(0x16);
        bytes
    };
    let mut line = frame(&ANDI_INPUT_3);
    assert_eq!(line[line.len() - 2], 0xAB, "the checksum in the manual");
    let second = frame(&ANDI_INPUT_4);
    assert_eq!(second[second.len() - 2], 0xCB, "the checksum in the manual");
    line.extend(second);
    let main = format!(
        "PROGRAM Main
VAR
    Frame : FB_MBUS_FRAME;
    Meter : FB_MBUS_DECODE;
    Input : FB_MBUS_ANDI;
    Line : ARRAY[0..255] OF BYTE := {};
    Given : BOOL;
    Read : INT;
    Value : ARRAY[1..2] OF LREAL; Lower : ARRAY[1..2] OF LREAL; Upper : ARRAY[1..2] OF LREAL;
    Quantity : ARRAY[1..2] OF INT; Number : ARRAY[1..2] OF INT; Current : ARRAY[1..2] OF BOOL;
    Valid : ARRAY[1..2] OF BOOL; Id : ARRAY[1..2] OF UDINT; External : ARRAY[1..2] OF LREAL;
    Vife : ARRAY[1..3] OF INT;
END_VAR
IF NOT Given THEN
    Frame(Data := Line, Count := {});
    Given := TRUE;
ELSE
    Frame(Count := 0);
END_IF;
IF Frame.FrameReady THEN
    Meter(Execute := TRUE, First := TRUE, CI := Frame.CI, Data := Frame.FrameData, Length := Frame.DataLength);
    Input(Meter := Meter);
    IF Read < 2 THEN
        Read := Read + 1;
        Value[Read] := Input.Value; Lower[Read] := Input.Lower; Upper[Read] := Input.Upper;
        Quantity[Read] := Input.Quantity; Number[Read] := Input.Input;
        Current[Read] := Input.CurrentMode; Valid[Read] := Input.Valid; Id[Read] := Meter.Id;
        External[Read] := Meter.ExternalTemperature;
        IF Read = 1 THEN
            Vife[1] := Meter.Vife[1]; Vife[2] := Meter.Vife[2]; Vife[3] := Meter.Vife[3];
        END_IF;
    END_IF;
END_IF;
END_PROGRAM
",
        literal(&line),
        line.len()
    );
    let (_dir, mut scanner) = build(&toolchain, &main);
    for _ in 0..10 {
        scanner.scan();
    }
    let p = scanner.program();
    assert_eq!(int(p, "READ"), 2, "frames: {}", int(p, "FRAME.FRAMES"));
    assert_eq!(int(p, "VALID[1]"), 1);
    assert_eq!(int(p, "ID[1]"), 14141414);
    assert_eq!(&read(p, "MAININSTANCE.METER.MANUFACTURER")[..4], b"REL");
    assert_eq!(int(p, "VIFE[1]"), 0x40);
    assert_eq!(int(p, "VIFE[2]"), 0x48);
    assert_eq!(int(p, "VIFE[3]") as i16, -1);
    assert_eq!(int(p, "QUANTITY[1]"), 12);
    assert!(close(real(p, "VALUE[1]"), 11.26));
    assert!(close(real(p, "LOWER[1]"), -25.0));
    assert!(close(real(p, "UPPER[1]"), 100.0));
    // the measured value, not the lower limit that comes first
    assert!(close(real(p, "EXTERNAL[1]"), 11.26));
    assert_eq!(int(p, "NUMBER[1]"), 3);
    assert_eq!(int(p, "CURRENT[1]"), 1);
    assert_eq!(int(p, "INPUT.MODULES"), 0x0F);
    assert_eq!(int(p, "INPUT.WRITEPROTECTED"), 0);
    assert_eq!(int(p, "INPUT.RANGEOVERFLOW"), 0);

    assert_eq!(int(p, "VALID[2]"), 1);
    assert_eq!(int(p, "ID[2]"), 15151515);
    assert_eq!(int(p, "NUMBER[2]"), 4);
    assert_eq!(int(p, "QUANTITY[2]"), 16);
    assert!(close(real(p, "VALUE[2]"), -7500.0));
    assert!(close(real(p, "LOWER[2]"), -7500.0));
    assert!(close(real(p, "UPPER[2]"), 30000.0));
}

/// One input of a simulated AnDi as Relay's manual describes it: it answers SND_NKE and REQ_UD2
/// at its address with the range and the measured value, takes the configuration telegram
/// (SND_UD, CI 51) and refuses new settings once write protected.
#[derive(Clone, Debug)]
struct Andi {
    address: u8,
    id: [u8; 4],
    vif: u8,
    lower: i16,
    upper: i16,
    value: i16,
    medium: u8,
    input: u8,
    protected: bool,
    counter: u8,
    configured: Vec<Vec<u8>>,
}

fn andi(mut stream: TcpStream, state: Arc<Mutex<Andi>>) {
    stream
        .set_read_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 256];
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
            let frame = if buffer.first() == Some(&0x10) && buffer.len() >= 5 {
                buffer.drain(..5).collect::<Vec<u8>>()
            } else if buffer.first() == Some(&0x68) && buffer.len() >= 4 {
                let l = buffer[1] as usize;
                if buffer.len() < l + 6 {
                    break;
                }
                buffer.drain(..l + 6).collect()
            } else if buffer.is_empty() || buffer[0] == 0x10 || buffer[0] == 0x68 {
                break;
            } else {
                buffer.remove(0);
                continue;
            };
            let mut s = state.lock().unwrap();
            let (c, a) = if frame[0] == 0x10 {
                (frame[1], frame[2])
            } else {
                (frame[4], frame[5])
            };
            if a != s.address && a != 254 {
                continue;
            }
            let answer = if frame[0] == 0x10 && c == 0x40 {
                vec![0xE5]
            } else if frame[0] == 0x10 && (c == 0x5B || c == 0x7B) {
                s.counter = s.counter.wrapping_add(1);
                let mut data = s.id.to_vec();
                data.extend([0xAC, 0x48, 0x30, s.medium, s.counter, 0x00, 0x00, 0x00]);
                data.extend([0x02, s.vif | 0x80, 0x40]);
                data.extend(s.lower.to_le_bytes());
                data.extend([0x02, s.vif | 0x80, 0x48]);
                data.extend(s.upper.to_le_bytes());
                data.extend([0x02, s.vif]);
                data.extend(s.value.to_le_bytes());
                data.extend([0x0F, 0xF1 | ((s.input - 1) << 1)]);
                long_frame(0x08, s.address, 0x72, &data)
            } else if frame[0] == 0x68 && c == 0x53 && frame[6] == 0x51 {
                let body = frame[7..frame.len() - 2].to_vec();
                s.configured.push(frame.clone());
                if body == [0x0F, 0x55] {
                    s.protected = true;
                } else if s.protected {
                    // write protected: acknowledged, but nothing changes
                } else if body.len() == 2 && body[0] == 0x0F {
                    s.input = body[1] + 1;
                } else if body.len() == 25
                    && body[..2] == [0x01, 0x7A]
                    && body[3..5] == [0x07, 0x79]
                {
                    s.address = body[2];
                    s.id.copy_from_slice(&body[5..9]);
                    s.medium = body[12];
                    s.vif = body[14] & 0x7F;
                    s.lower = i16::from_le_bytes([body[16], body[17]]);
                    s.upper = i16::from_le_bytes([body[21], body[22]]);
                    s.input = body[24] + 1;
                }
                vec![0xE5]
            } else {
                continue;
            };
            drop(s);
            stream.write_all(&answer).unwrap();
        }
    }
}

#[test]
fn an_andi_input_is_configured_from_the_plc() {
    let Some(toolchain) = toolchain() else {
        eprintln!(
            "skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
        );
        return;
    };
    let state = Arc::new(Mutex::new(Andi {
        address: 14,
        id: [0x14, 0x14, 0x14, 0x14],
        vif: 0x65,
        lower: -2500,
        upper: 10000,
        value: 1126,
        medium: 0x19,
        input: 3,
        protected: false,
        counter: 0,
        configured: Vec::new(),
    }));
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("tcp://{}", listener.local_addr().unwrap());
    let device = state.clone();
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        andi(stream, device);
    });
    // 1 read at 14, 2 configure as 21 (pressure in mbar, 2-20 bar), 3 read at 21, 4 write protect,
    // 5 configure as 30 (acknowledged, refused), 6 read at 21 again
    let main = format!(
        "PROGRAM Main
VAR
    Port : FB_SERIAL_PORT;
    Bus : FB_MBUS_MASTER;
    Meter : FB_MBUS_DECODE;
    Input : FB_MBUS_ANDI;
    Setup : FB_MBUS_ANDI_SETUP;
    Bad : FB_MBUS_ANDI_SETUP;
    Go : BOOL;
    Step : INT := 1;
    Errors : ARRAY[1..6] OF INT;
    Before : LREAL;
    BeforeVersion : BYTE;
    Value : LREAL; Lower : LREAL; Upper : LREAL; Quantity : INT; Id : UDINT; Number : INT;
    LastId : UDINT; LastLower : LREAL;
END_VAR
Port(Enable := TRUE, Port := '{address}', Send := Bus.Send, TxData := Bus.TxData, TxCount := Bus.TxCount);
CASE Step OF
    2: Setup(Command := 0, NewAddress := 21, Id := 21212121, Version := BeforeVersion, Vif := 16#68,
             Lower := 2000, Upper := 20000, Input := 2);
    4: Setup(Command := 2);
    5: Setup(Command := 0, NewAddress := 30, Id := 30303030, Version := BeforeVersion, Vif := 16#65,
             Lower := 0, Upper := 100, Input := 1);
END_CASE;
Bad(Command := 0, NewAddress := 21, Version := 0);
CASE Step OF
    1: Bus(Execute := Go, Mode := 0, Address := 14, Timeout := T#300ms, Pause := T#10ms,
           RxData := Port.RxData, RxCount := Port.RxCount);
    2, 4, 5: Bus(Execute := Go, Mode := 3, Address := SEL(Step = 2, 21, 14), UserCI := 16#51,
           UserData := Setup.Data, UserLength := Setup.Length, Timeout := T#300ms, Pause := T#10ms,
           RxData := Port.RxData, RxCount := Port.RxCount);
ELSE
    Bus(Execute := Go, Mode := 0, Address := 21, Timeout := T#300ms, Pause := T#10ms,
        RxData := Port.RxData, RxCount := Port.RxCount);
END_CASE;
Meter(Execute := Bus.TelegramReady, First := Bus.First, CI := Bus.CI, Data := Bus.Data, Length := Bus.Length);
Input(Meter := Meter);
IF Step <= 6 THEN
    IF Go AND (Bus.Done OR Bus.Error) THEN
        Errors[Step] := Bus.ErrorId;
        IF Step = 1 THEN
            Before := Input.Value;
            BeforeVersion := Meter.Version;
        ELSIF Step = 3 THEN
            Value := Input.Value; Lower := Input.Lower; Upper := Input.Upper;
            Quantity := Input.Quantity; Id := Meter.Id; Number := Input.Input;
        ELSIF Step = 6 THEN
            LastId := Meter.Id; LastLower := Input.Lower;
        END_IF;
        Go := FALSE;
        Step := Step + 1;
    ELSIF NOT Go AND NOT Bus.Busy AND Port.Ready THEN
        Go := TRUE;
    END_IF;
END_IF;
END_PROGRAM
"
    );
    let (_dir, mut scanner) = build(&toolchain, &main);
    let deadline = Instant::now() + Duration::from_secs(30);
    while int(scanner.program(), "STEP") <= 6 && Instant::now() < deadline {
        scanner.scan();
        std::thread::sleep(Duration::from_millis(2));
    }
    let p = scanner.program();
    assert_eq!(int(p, "STEP"), 7);
    for i in 1..=6 {
        assert_eq!(int(p, &format!("ERRORS[{i}]")), 0, "step {i}");
    }
    assert!(close(real(p, "BEFORE"), 11.26));
    assert_eq!(int(p, "BEFOREVERSION"), 0x30);
    // the new settings, read back from the new address
    assert_eq!(int(p, "ID"), 21212121);
    assert_eq!(int(p, "QUANTITY"), 13);
    assert!(close(real(p, "VALUE"), 1.126));
    assert!(close(real(p, "LOWER"), 2.0));
    assert!(close(real(p, "UPPER"), 20.0));
    assert_eq!(int(p, "NUMBER"), 2);
    // write protected: the last configuration was acknowledged but not taken
    assert_eq!(int(p, "LASTID"), 21212121);
    assert!(close(real(p, "LASTLOWER"), 2.0));
    assert_eq!(int(p, "BAD.ERRORID"), 4);
    assert_eq!(int(p, "BAD.LENGTH"), 0);

    // The configuration telegram byte for byte, as in the manual's table.
    let s = state.lock().unwrap();
    assert!(s.protected);
    assert_eq!(s.address, 21);
    let mut expected = vec![
        0x68, 0x1C, 0x1C, 0x68, 0x53, 14, 0x51, 0x01, 0x7A, 21, 0x07, 0x79,
    ];
    expected.extend([0x21, 0x21, 0x21, 0x21, 0xAC, 0x48, 0x30, 0x19]);
    expected.extend([
        0x02, 0xE8, 0x40, 0xD0, 0x07, 0x02, 0xE8, 0x48, 0x20, 0x4E, 0x0F, 0x01,
    ]);
    let sum = expected[4..].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    expected.extend([sum, 0x16]);
    assert_eq!(s.configured[0], expected);
    let protect = [0x53u8, 21, 0x51, 0x0F, 0x55];
    let sum = protect.iter().fold(0u8, |a, b| a.wrapping_add(*b));
    let mut expected = vec![0x68, 0x05, 0x05, 0x68];
    expected.extend(protect);
    expected.extend([sum, 0x16]);
    assert_eq!(s.configured[1], expected);
    assert_eq!(s.configured.len(), 3);
}

/// A meter on the simulated line of several meters.
struct LineMeter {
    address: u8,
    id: [u8; 4],
    manufacturer: [u8; 2],
    version: u8,
    medium: u8,
    selected: bool,
}

impl LineMeter {
    fn new(address: u8, id: u32, manufacturer: [u8; 2], version: u8, medium: u8) -> Self {
        let digits = format!("{id:08}");
        let mut bcd = [0u8; 4];
        for (i, pair) in digits.as_bytes().chunks(2).rev().enumerate() {
            bcd[i] = ((pair[0] - b'0') << 4) | (pair[1] - b'0');
        }
        LineMeter {
            address,
            id: bcd,
            manufacturer,
            version,
            medium,
            selected: false,
        }
    }

    fn matches(&self, wanted: &[u8]) -> bool {
        let id = wanted[..4].iter().zip(self.id.iter()).all(|(w, o)| {
            (w >> 4 == 0xF || w >> 4 == o >> 4) && (w & 0x0F == 0x0F || w & 0x0F == o & 0x0F)
        });
        let manufacturer =
            (wanted[4] == 0xFF && wanted[5] == 0xFF) || wanted[4..6] == self.manufacturer[..];
        id && manufacturer
            && (wanted[6] == 0xFF || wanted[6] == self.version)
            && (wanted[7] == 0xFF || wanted[7] == self.medium)
    }

    fn answer(&mut self, frame: &[u8]) -> Option<Vec<u8>> {
        let (c, a) = if frame[0] == 0x10 {
            (frame[1], frame[2])
        } else {
            (frame[4], frame[5])
        };
        let mine = a == self.address || (a == 253 && self.selected);
        if frame[0] == 0x10 && c == 0x40 {
            if a == 253 {
                let was = self.selected;
                self.selected = false;
                return was.then(|| vec![0xE5]);
            }
            return mine.then(|| vec![0xE5]);
        }
        if frame[0] == 0x10 && (c == 0x5B || c == 0x7B) && mine {
            let mut data = self.id.to_vec();
            data.extend(self.manufacturer);
            data.extend([self.version, self.medium, 0x01, 0x00, 0x00, 0x00]);
            data.extend([0x04, 0x06, self.id[0], 0x01, 0x00, 0x00]);
            return Some(long_frame(0x08, self.address, 0x72, &data));
        }
        if frame[0] == 0x68 && frame[6] == 0x52 && a == 253 {
            self.selected = self.matches(&frame[7..15]);
            return self.selected.then(|| vec![0xE5]);
        }
        None
    }
}

/// The bytes on the line when meters answer at once: a meter pulls the line for a 0 bit, so the
/// bytes come out as the AND of the answers. Identical answers (E5) look like one; different ones
/// are garbled, and a garbled frame that by chance has a right checksum is spoilt.
fn on_the_line(answers: Vec<Vec<u8>>) -> Vec<u8> {
    let longest = answers.iter().map(|a| a.len()).max().unwrap_or(0);
    let mut line = vec![0xFFu8; longest];
    for answer in &answers {
        for (i, byte) in answer.iter().enumerate() {
            line[i] &= byte;
        }
    }
    if answers.len() > 1 && answers.iter().any(|a| *a != answers[0]) && line.len() > 6 {
        let at = line.len() - 2;
        let sum = line[4..at].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        if line[at] == sum {
            line[at] ^= 0xFF;
        }
    }
    line
}

fn line_of_meters(mut stream: TcpStream, meters: Arc<Mutex<Vec<LineMeter>>>) {
    stream
        .set_read_timeout(Some(Duration::from_millis(20)))
        .unwrap();
    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 256];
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
            let frame = if buffer.first() == Some(&0x10) && buffer.len() >= 5 {
                buffer.drain(..5).collect::<Vec<u8>>()
            } else if buffer.first() == Some(&0x68) && buffer.len() >= 4 {
                let l = buffer[1] as usize;
                if buffer.len() < l + 6 {
                    break;
                }
                buffer.drain(..l + 6).collect()
            } else if buffer.is_empty() || buffer[0] == 0x10 || buffer[0] == 0x68 {
                break;
            } else {
                buffer.remove(0);
                continue;
            };
            let answers: Vec<Vec<u8>> = meters
                .lock()
                .unwrap()
                .iter_mut()
                .filter_map(|m| m.answer(&frame))
                .collect();
            if !answers.is_empty() {
                stream.write_all(&on_the_line(answers)).unwrap();
            }
        }
    }
}

#[test]
fn meters_are_found_by_primary_and_by_secondary_address() {
    let Some(toolchain) = toolchain() else {
        eprintln!(
            "skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
        );
        return;
    };
    // two meters whose numbers share the first four digits, and two that share primary address 7
    let meters = Arc::new(Mutex::new(vec![
        LineMeter::new(3, 12345678, [0x2D, 0x2C], 1, 0x04),
        LineMeter::new(5, 12349999, [0xAC, 0x48], 2, 0x07),
        LineMeter::new(7, 55500001, [0x2D, 0x2C], 3, 0x02),
        LineMeter::new(7, 55500002, [0x2D, 0x2C], 3, 0x02),
    ]));
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("tcp://{}", listener.local_addr().unwrap());
    let line = meters.clone();
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        line_of_meters(stream, line);
    });
    let main = format!(
        "PROGRAM Main
VAR
    Port : FB_SERIAL_PORT;
    Scan : FB_MBUS_SCAN;
    Go : BOOL;
    Step : INT := 1;
    PrimaryFound : INT;
    PrimaryCollisions : INT;
    PrimaryAddress : ARRAY[1..4] OF INT;
    PrimaryId : ARRAY[1..4] OF UDINT;
    PrimaryMedium : ARRAY[1..4] OF BYTE;
END_VAR
Port(Enable := TRUE, Port := '{address}', Send := Scan.Send, TxData := Scan.TxData, TxCount := Scan.TxCount);
Scan(Execute := Go, Secondary := Step = 2, FirstAddress := 0, LastAddress := 10, Timeout := T#40ms, Pause := T#5ms,
     RxData := Port.RxData, RxCount := Port.RxCount);
IF Step <= 2 THEN
    IF Go AND (Scan.Done OR Scan.Error) THEN
        IF Step = 1 THEN
            PrimaryFound := Scan.Found;
            PrimaryCollisions := Scan.Collisions;
            PrimaryAddress[1] := Scan.Address[1]; PrimaryAddress[2] := Scan.Address[2];
            PrimaryId[1] := Scan.Id[1]; PrimaryId[2] := Scan.Id[2];
            PrimaryMedium[1] := Scan.Medium[1]; PrimaryMedium[2] := Scan.Medium[2];
        END_IF;
        Go := FALSE;
        Step := Step + 1;
    ELSIF NOT Go AND NOT Scan.Busy AND Port.Ready THEN
        Go := TRUE;
    END_IF;
END_IF;
END_PROGRAM
"
    );
    let (_dir, mut scanner) = build(&toolchain, &main);
    let deadline = Instant::now() + Duration::from_secs(90);
    while int(scanner.program(), "STEP") <= 2 && Instant::now() < deadline {
        scanner.scan();
        std::thread::sleep(Duration::from_millis(1));
    }
    let p = scanner.program();
    assert_eq!(int(p, "STEP"), 3);
    assert_eq!(int(p, "SCAN.ERRORID"), 0);

    // primary: 3 and 5 answer and are read; at 7 two meters answer at once
    assert_eq!(int(p, "PRIMARYFOUND"), 2);
    assert_eq!(int(p, "PRIMARYCOLLISIONS"), 1);
    assert_eq!(int(p, "PRIMARYADDRESS[1]"), 3);
    assert_eq!(int(p, "PRIMARYADDRESS[2]"), 5);
    assert_eq!(int(p, "PRIMARYID[1]"), 12345678);
    assert_eq!(int(p, "PRIMARYID[2]"), 12349999);
    assert_eq!(int(p, "PRIMARYMEDIUM[2]"), 7);

    // secondary: all four, the two at address 7 told apart by their last digit
    assert_eq!(int(p, "SCAN.FOUND"), 4);
    assert_eq!(int(p, "SCAN.COLLISIONS"), 0);
    let ids: Vec<i64> = (1..=4).map(|i| int(p, &format!("SCAN.ID[{i}]"))).collect();
    assert_eq!(ids, vec![12345678, 12349999, 55500001, 55500002]);
    let hex: Vec<i64> = (1..=4)
        .map(|i| int(p, &format!("SCAN.SECONDARYID[{i}]")))
        .collect();
    assert_eq!(hex, vec![0x12345678, 0x12349999, 0x55500001, 0x55500002]);
    let addresses: Vec<i64> = (1..=4)
        .map(|i| int(p, &format!("SCAN.ADDRESS[{i}]")))
        .collect();
    assert_eq!(addresses, vec![3, 5, 7, 7]);
    assert_eq!(int(p, "SCAN.VERSION[2]"), 2);
    assert_eq!(&read(p, "MAININSTANCE.SCAN.MANUFACTURER[2]")[..4], b"REL");
    // the whole tree: 1 + 10 at the top, 10 per level under 1234 and under 555000
    assert_eq!(int(p, "SCAN.PROBES"), 1 + 10 + 4 * 10 + 7 * 10);
    assert!(meters.lock().unwrap().iter().all(|m| !m.selected));
}
