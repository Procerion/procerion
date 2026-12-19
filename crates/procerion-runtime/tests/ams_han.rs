//! The AMS HAN library (`libraries/ams-han`): FB_HAN_FRAME and FB_HAN_DECODE against HDLC
//! frames built here the way the Norwegian HAN documentation describes the three meter
//! families (Aidon: OBIS + value + scaler/unit; Kamstrup: OBIS + value; Kaifa: values by
//! position). The bytes go in through simulated inputs in small chunks, as a serial module
//! delivers them.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::io::{SimulatedHandle, SimulatedIo};
use procerion_runtime::native::NativeProgram;
use procerion_runtime::scan::Scanner;
use procerion_runtime::toolchain::{Cxx, TaskSettings, Toolchain};
use std::path::{Path, PathBuf};

const LIBRARY: [&str; 2] = [
    "../../libraries/ams-han/0.2.0/FB_HAN_FRAME.st",
    "../../libraries/ams-han/0.2.0/FB_HAN_DECODE.st",
];

/// Byte count in %IB0, up to 48 bytes in %IB1..48.
const MAIN: &str = "PROGRAM Main
VAR
    CountIn AT %IB0 : BYTE;
    DataIn AT %IB1 : ARRAY[0..47] OF BYTE;
    Chunk : ARRAY[0..255] OF BYTE;
    Frame : FB_HAN_FRAME;
    Meter : FB_HAN_DECODE;
    Kamstrup : FB_HAN_DECODE;
    i : INT;
END_VAR
FOR i := 0 TO 47 DO
    Chunk[i] := DataIn[i];
END_FOR;
Frame(Data := Chunk, Count := BYTE_TO_INT(CountIn));
Meter(Execute := Frame.FrameReady, Info := Frame.Info, InfoLength := Frame.InfoLength);
Kamstrup(Execute := Frame.FrameReady, Info := Frame.Info, InfoLength := Frame.InfoLength, ExpectedVendor := 2);
END_PROGRAM
";

/// CRC-16/X.25 (HDLC FCS): reflected 0x1021, init and final XOR 0xFFFF.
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

/// An HDLC frame type 3 with flags, addresses as given, control 0x13, HCS and FCS.
fn hdlc(dest: &[u8], src: &[u8], info: &[u8]) -> Vec<u8> {
    let length = 2 + dest.len() + src.len() + 1 + 2 + info.len() + 2;
    let mut frame = vec![0xA0 | (length >> 8) as u8, length as u8];
    frame.extend_from_slice(dest);
    frame.extend_from_slice(src);
    frame.push(0x13);
    let hcs = crc16(&frame);
    frame.extend_from_slice(&hcs.to_le_bytes());
    frame.extend_from_slice(info);
    let fcs = crc16(&frame);
    frame.extend_from_slice(&fcs.to_le_bytes());
    let mut out = vec![0x7E];
    out.extend(frame);
    out.push(0x7E);
    out
}

/// LLC, data-notification, invoke id and the date-time field, then the body.
fn notification(date_time: &[u8], body: &[u8]) -> Vec<u8> {
    let mut info = vec![0xE6, 0xE7, 0x00, 0x0F, 0x40, 0x00, 0x00, 0x00];
    info.extend_from_slice(date_time);
    info.extend_from_slice(body);
    info
}

fn obis(code: [u8; 6]) -> Vec<u8> {
    let mut v = vec![0x09, 0x06];
    v.extend_from_slice(&code);
    v
}

fn text(tag: u8, s: &str) -> Vec<u8> {
    let mut v = vec![tag, s.len() as u8];
    v.extend_from_slice(s.as_bytes());
    v
}

fn u32v(v: u32) -> Vec<u8> {
    let mut out = vec![0x06];
    out.extend_from_slice(&v.to_be_bytes());
    out
}

fn i16v(v: i16) -> Vec<u8> {
    let mut out = vec![0x10];
    out.extend_from_slice(&v.to_be_bytes());
    out
}

fn u16v(v: u16) -> Vec<u8> {
    let mut out = vec![0x12];
    out.extend_from_slice(&v.to_be_bytes());
    out
}

fn scaler(s: i8, unit: u8) -> Vec<u8> {
    vec![0x02, 0x02, 0x0F, s as u8, 0x16, unit]
}

/// 2026-11-20 14:30:05, weekday 5, no deviation.
fn clock() -> Vec<u8> {
    vec![0x07, 0xEA, 11, 20, 5, 14, 30, 5, 0xFF, 0x80, 0x00, 0x00]
}

/// Aidon: an array of structures { OBIS, value [, { scaler, unit }] }.
fn aidon(items: &[Vec<u8>]) -> Vec<u8> {
    let mut body = vec![0x01, items.len() as u8];
    for item in items {
        body.extend_from_slice(item);
    }
    hdlc(&[0x41], &[0x08, 0x83], &notification(&[0x00], &body))
}

fn aidon_value(code: [u8; 6], value: Vec<u8>, s: i8, unit: u8) -> Vec<u8> {
    let mut v = vec![0x02, 0x03];
    v.extend(obis(code));
    v.extend(value);
    v.extend(scaler(s, unit));
    v
}

fn aidon_text(code: [u8; 6], value: Vec<u8>) -> Vec<u8> {
    let mut v = vec![0x02, 0x02];
    v.extend(obis(code));
    v.extend(value);
    v
}

fn aidon_list(list: u8) -> Vec<u8> {
    let p = |c| aidon_value([1, 0, c, 7, 0, 255], u32v(0), 0, 27);
    let mut items = vec![aidon_value([1, 0, 1, 7, 0, 255], u32v(1234), 0, 27)];
    if list >= 2 {
        items = vec![
            aidon_text([1, 1, 0, 2, 129, 255], text(0x0A, "AIDON_V0001")),
            aidon_text([0, 0, 96, 1, 0, 255], text(0x0A, "7359992890941742")),
            aidon_text([0, 0, 96, 1, 7, 255], text(0x0A, "6525")),
            aidon_value([1, 0, 1, 7, 0, 255], u32v(2345), 0, 27),
            p(2),
            aidon_value([1, 0, 3, 7, 0, 255], u32v(120), 0, 29),
            p(4),
            aidon_value([1, 0, 31, 7, 0, 255], i16v(105), -1, 33),
            aidon_value([1, 0, 51, 7, 0, 255], i16v(42), -1, 33),
            aidon_value([1, 0, 71, 7, 0, 255], i16v(7), -1, 33),
            aidon_value([1, 0, 32, 7, 0, 255], u16v(2301), -1, 35),
            aidon_value([1, 0, 52, 7, 0, 255], u16v(2299), -1, 35),
            aidon_value([1, 0, 72, 7, 0, 255], u16v(2310), -1, 35),
        ];
    }
    if list == 3 {
        let mut clock_item = vec![0x02, 0x02];
        clock_item.extend(obis([0, 0, 1, 0, 0, 255]));
        clock_item.extend([0x09, 0x0C]);
        clock_item.extend(clock());
        items.push(clock_item);
        items.push(aidon_value([1, 0, 1, 8, 0, 255], u32v(1_234_567), 1, 30));
        items.push(aidon_value([1, 0, 2, 8, 0, 255], u32v(89), 1, 30));
        items.push(aidon_value([1, 0, 3, 8, 0, 255], u32v(4_000), 1, 32));
        items.push(aidon_value([1, 0, 4, 8, 0, 255], u32v(5_000), 1, 32));
    }
    aidon(&items)
}

/// Kamstrup: a structure of a list version and pairs of OBIS code and value.
fn kamstrup_list(list: u8) -> Vec<u8> {
    let mut items: Vec<Vec<u8>> = vec![text(0x0A, "Kamstrup_V0001")];
    let mut pair = |code: [u8; 6], value: Vec<u8>| {
        items.push(obis(code));
        items.push(value);
    };
    pair([1, 1, 0, 0, 5, 255], text(0x0A, "5706567274389702"));
    pair([1, 1, 96, 1, 1, 255], text(0x0A, "6841121BN243101040"));
    pair([1, 1, 1, 7, 0, 255], u32v(3456));
    pair([1, 1, 2, 7, 0, 255], u32v(10));
    pair([1, 1, 3, 7, 0, 255], u32v(0));
    pair([1, 1, 4, 7, 0, 255], u32v(300));
    pair([1, 1, 31, 7, 0, 255], u32v(1234));
    pair([1, 1, 51, 7, 0, 255], u32v(567));
    pair([1, 1, 71, 7, 0, 255], u32v(89));
    pair([1, 1, 32, 7, 0, 255], u16v(231));
    pair([1, 1, 52, 7, 0, 255], u16v(229));
    pair([1, 1, 72, 7, 0, 255], u16v(230));
    if list == 3 {
        let mut c = vec![0x09, 0x0C];
        c.extend(clock());
        pair([0, 1, 1, 0, 0, 255], c);
        pair([1, 1, 1, 8, 0, 255], u32v(2_345_678));
        pair([1, 1, 2, 8, 0, 255], u32v(12));
        pair([1, 1, 3, 8, 0, 255], u32v(34));
        pair([1, 1, 4, 8, 0, 255], u32v(56));
    }
    let mut body = vec![0x02, items.len() as u8];
    for item in items {
        body.extend(item);
    }
    let mut date_time = vec![0x0C];
    date_time.extend(clock());
    hdlc(&[0x2B], &[0x21], &notification(&date_time, &body))
}

/// Kaifa: a structure of values without OBIS codes.
fn kaifa_list(elements: usize) -> Vec<u8> {
    let mut items: Vec<Vec<u8>> = Vec::new();
    if elements == 1 {
        items.push(u32v(1500));
    } else {
        items.push(text(0x09, "KFM_001"));
        items.push(text(0x09, "6970631400000000"));
        items.push(text(0x09, "MA304H3E"));
        items.extend([u32v(4567), u32v(0), u32v(0), u32v(210)]);
        if elements == 13 || elements == 18 {
            items.extend([u32v(12_345), u32v(6_789), u32v(10)]);
            items.extend([u32v(2_305), u32v(0), u32v(2_298)]);
        } else {
            items.extend([u32v(12_345), u32v(2_305)]);
        }
        if elements == 14 || elements == 18 {
            let mut c = vec![0x09, 0x0C];
            c.extend(clock());
            items.push(c);
            items.extend([u32v(9_876_543), u32v(321), u32v(5_555), u32v(6_666)]);
        }
    }
    assert_eq!(items.len(), elements);
    let mut body = vec![0x02, items.len() as u8];
    for item in items {
        body.extend(item);
    }
    let mut date_time = vec![0x09, 0x0C];
    date_time.extend(clock());
    hdlc(&[0x41], &[0x08, 0x83], &notification(&date_time, &body))
}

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

struct Rig {
    scanner: Scanner,
    io: SimulatedHandle,
}

impl Rig {
    fn read(&self, name: &str) -> Vec<u8> {
        let path = format!("MAININSTANCE.{name}");
        let program = self.scanner.program();
        let variable = program
            .variable(&path)
            .unwrap_or_else(|| panic!("no variable {path}"));
        program.read(variable)
    }
    fn int(&self, name: &str) -> i16 {
        i16::from_le_bytes(self.read(name)[..2].try_into().unwrap())
    }
    fn dint(&self, name: &str) -> i32 {
        i32::from_le_bytes(self.read(name)[..4].try_into().unwrap())
    }
    fn lint(&self, name: &str) -> i64 {
        i64::from_le_bytes(self.read(name)[..8].try_into().unwrap())
    }
    fn real(&self, name: &str) -> f32 {
        f32::from_le_bytes(self.read(name)[..4].try_into().unwrap())
    }
    fn lreal(&self, name: &str) -> f64 {
        f64::from_le_bytes(self.read(name)[..8].try_into().unwrap())
    }
    fn text(&self, name: &str) -> String {
        let length = self.int(&format!("METER.{name}LENGTH")) as usize;
        (0..length)
            .map(|i| self.read(&format!("METER.{name}[{i}]"))[0] as char)
            .collect()
    }
    fn meter(&self, name: &str) -> f32 {
        self.real(&format!("METER.{name}"))
    }

    /// Feeds bytes in chunks of `chunk`, one scan per chunk, then one empty scan.
    fn feed(&mut self, bytes: &[u8], chunk: usize) {
        for part in bytes.chunks(chunk) {
            let mut image = vec![part.len() as u8];
            image.extend_from_slice(part);
            self.io.set_input_bytes(0, &image);
            self.scanner.scan();
        }
        self.io.set_input_bytes(0, &[0]);
        self.scanner.scan();
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3 * b.abs().max(1.0)
}

#[test]
fn the_crc_is_the_hdlc_fcs() {
    assert_eq!(crc16(b"123456789"), 0x906E);
}

#[test]
fn the_han_blocks_read_aidon_kamstrup_and_kaifa_lists() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let mut source = String::new();
    for file in LIBRARY {
        source +=
            &std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap();
        source.push('\n');
    }
    source += MAIN;
    let path = dir.path().join("Main.st");
    std::fs::write(&path, source).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap();
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    let (io, handle) = SimulatedIo::new(64);
    let scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let mut rig = Rig {
        scanner,
        io: handle,
    };
    rig.scanner.scan();

    // Aidon list 1, with line noise before it: power only, format 1, list 1.
    let mut stream = vec![0x00, 0x7E, 0x55, 0x12];
    stream.extend(aidon_list(1));
    rig.feed(&stream, 3);
    assert_eq!(rig.dint("FRAME.FRAMES"), 1);
    assert_eq!(rig.dint("METER.MESSAGES"), 1);
    assert_eq!(rig.int("METER.ERRORID"), 0);
    assert_eq!(rig.int("METER.FORMAT"), 1);
    assert_eq!(rig.int("METER.LISTNUMBER"), 1);
    assert!(close(rig.meter("ACTIVEPOWERIMPORT"), 1234.0));
    // Aidon by its format before a list version has come; the Kamstrup check refuses it.
    assert_eq!(rig.int("METER.VENDOR"), 1);
    assert_eq!(rig.int("KAMSTRUP.ERRORID"), 5);
    assert_eq!(rig.int("KAMSTRUP.VENDOR"), 1);
    assert_eq!(rig.read("KAMSTRUP.ACTIVEPOWERIMPORT"), vec![0; 4]);

    // Aidon list 2 and 3 back to back, sharing one flag between them.
    let list2 = aidon_list(2);
    let list3 = aidon_list(3);
    let mut stream = list2[..list2.len() - 1].to_vec();
    stream.extend(&list3);
    rig.feed(&stream[..list2.len()], 48);
    assert_eq!(rig.int("METER.LISTNUMBER"), 2);
    assert_eq!(rig.text("LISTVERSION"), "AIDON_V0001");
    assert_eq!(rig.text("METERID"), "7359992890941742");
    assert_eq!(rig.lint("METER.METERIDNUMBER"), 7_359_992_890_941_742);
    assert_eq!(rig.text("METERTYPE"), "6525");
    assert!(close(rig.meter("ACTIVEPOWERIMPORT"), 2345.0));
    assert!(close(rig.meter("REACTIVEPOWERIMPORT"), 120.0));
    assert!(close(rig.meter("CURRENTL1"), 10.5));
    assert!(close(rig.meter("CURRENTL2"), 4.2));
    assert!(close(rig.meter("CURRENTL3"), 0.7));
    assert!(close(rig.meter("VOLTAGEL1"), 230.1));
    assert!(close(rig.meter("VOLTAGEL3"), 231.0));
    rig.feed(&stream[list2.len()..], 48);
    assert_eq!(rig.dint("FRAME.FRAMES"), 3);
    assert_eq!(rig.int("METER.LISTNUMBER"), 3);
    assert!((rig.lreal("METER.ENERGYIMPORT") - 12_345.67).abs() < 1e-6);
    assert!((rig.lreal("METER.ENERGYEXPORT") - 0.89).abs() < 1e-9);
    assert!((rig.lreal("METER.REACTIVEENERGYEXPORT") - 50.0).abs() < 1e-9);
    assert_eq!(rig.read("METER.CLOCKVALID")[0], 1);
    assert_eq!(
        (
            rig.int("METER.CLOCKYEAR"),
            rig.int("METER.CLOCKMONTH"),
            rig.int("METER.CLOCKDAY"),
            rig.int("METER.CLOCKHOUR"),
            rig.int("METER.CLOCKMINUTE"),
            rig.int("METER.CLOCKSECOND")
        ),
        (2026, 11, 20, 14, 30, 5)
    );

    // A damaged frame: FCS error, nothing decoded, values kept.
    let mut bad = aidon_list(1);
    let n = bad.len();
    bad[n - 5] ^= 0x01;
    rig.feed(&bad, 5);
    assert_eq!(rig.dint("FRAME.CRCERRORS"), 1);
    assert_eq!(rig.int("FRAME.ERRORID"), 2);
    assert_eq!(rig.dint("METER.MESSAGES"), 3);
    assert!(close(rig.meter("ACTIVEPOWERIMPORT"), 2345.0));

    // Kamstrup list 2 and 3: fixed resolution, clock in the header and in the body.
    rig.feed(&kamstrup_list(2), 7);
    assert_eq!(rig.int("FRAME.ERRORID"), 0);
    assert_eq!(rig.int("METER.ERRORID"), 0);
    assert_eq!(rig.int("METER.FORMAT"), 2);
    assert_eq!(rig.int("METER.LISTNUMBER"), 2);
    assert_eq!(rig.text("LISTVERSION"), "Kamstrup_V0001");
    assert_eq!(rig.int("METER.VENDOR"), 2);
    assert_eq!(rig.int("KAMSTRUP.ERRORID"), 0);
    assert_eq!(rig.int("KAMSTRUP.VENDOR"), 2);
    assert!(close(
        f32::from_le_bytes(rig.read("KAMSTRUP.ACTIVEPOWERIMPORT")[..4].try_into().unwrap()),
        3456.0
    ));
    assert_eq!(rig.text("METERID"), "5706567274389702");
    assert_eq!(rig.text("METERTYPE"), "6841121BN243101040");
    assert!(close(rig.meter("ACTIVEPOWERIMPORT"), 3456.0));
    assert!(close(rig.meter("ACTIVEPOWEREXPORT"), 10.0));
    assert!(close(rig.meter("REACTIVEPOWEREXPORT"), 300.0));
    assert!(close(rig.meter("CURRENTL1"), 12.34));
    assert!(close(rig.meter("CURRENTL3"), 0.89));
    assert!(close(rig.meter("VOLTAGEL2"), 229.0));
    rig.feed(&kamstrup_list(3), 7);
    assert_eq!(rig.int("METER.LISTNUMBER"), 3);
    assert!((rig.lreal("METER.ENERGYIMPORT") - 23_456.78).abs() < 1e-6);
    assert!((rig.lreal("METER.REACTIVEENERGYEXPORT") - 0.56).abs() < 1e-9);

    // Kaifa lists 1, 2 (three-phase) and 3, and the single-phase lists 2 and 3.
    rig.feed(&kaifa_list(1), 10);
    assert_eq!(rig.int("METER.ERRORID"), 0);
    assert_eq!(rig.int("METER.FORMAT"), 3);
    assert_eq!(rig.int("METER.LISTNUMBER"), 1);
    assert!(close(rig.meter("ACTIVEPOWERIMPORT"), 1500.0));
    rig.feed(&kaifa_list(13), 10);
    assert_eq!(rig.int("METER.LISTNUMBER"), 2);
    assert_eq!(rig.text("LISTVERSION"), "KFM_001");
    assert_eq!(rig.int("METER.VENDOR"), 3);
    assert_eq!(rig.int("KAMSTRUP.ERRORID"), 5);
    assert_eq!(rig.text("METERID"), "6970631400000000");
    assert_eq!(rig.text("METERTYPE"), "MA304H3E");
    assert!(close(rig.meter("ACTIVEPOWERIMPORT"), 4567.0));
    assert!(close(rig.meter("REACTIVEPOWEREXPORT"), 210.0));
    assert!(close(rig.meter("CURRENTL1"), 12.345));
    assert!(close(rig.meter("CURRENTL2"), 6.789));
    assert!(close(rig.meter("VOLTAGEL1"), 230.5));
    assert!(close(rig.meter("VOLTAGEL3"), 229.8));
    rig.feed(&kaifa_list(18), 10);
    assert_eq!(rig.int("METER.LISTNUMBER"), 3);
    assert!((rig.lreal("METER.ENERGYIMPORT") - 9_876.543).abs() < 1e-6);
    assert!((rig.lreal("METER.REACTIVEENERGYEXPORT") - 6.666).abs() < 1e-9);
    assert_eq!(rig.int("METER.CLOCKHOUR"), 14);
    rig.feed(&kaifa_list(9), 10);
    assert_eq!(rig.int("METER.ERRORID"), 0);
    assert!(close(rig.meter("CURRENTL1"), 12.345));
    assert!(close(rig.meter("VOLTAGEL1"), 230.5));
    rig.feed(&kaifa_list(14), 10);
    assert_eq!(rig.int("METER.LISTNUMBER"), 3);
    assert!((rig.lreal("METER.ENERGYEXPORT") - 0.321).abs() < 1e-9);

    // A frame that is no data-notification, and a Kaifa-like list of unknown length.
    let messages = rig.dint("METER.MESSAGES");
    rig.feed(
        &hdlc(&[0x41], &[0x08, 0x83], &[0xE6, 0xE7, 0x00, 0xC0, 0x01]),
        48,
    );
    assert_eq!(rig.int("METER.ERRORID"), 1);
    let body = [0x02, 0x02, 0x06, 0, 0, 0, 1, 0x06, 0, 0, 0, 2];
    rig.feed(
        &hdlc(&[0x41], &[0x08, 0x83], &notification(&[0x00], &body)),
        48,
    );
    assert_eq!(rig.int("METER.ERRORID"), 4);
    assert_eq!(rig.dint("METER.ERRORS"), 2);
    assert_eq!(rig.dint("METER.MESSAGES"), messages);
}
