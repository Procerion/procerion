//! The WAGO serial library (`libraries/wago-serial`) against simulated serial modules that
//! follow the handshake in the module manuals: a 750-650 with a 6-byte process image and a
//! 750-652 in 24-byte mode. Each test scan is followed by one simulated bus cycle.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::io::{SimulatedHandle, SimulatedIo};
use procerion_runtime::native::NativeProgram;
use procerion_runtime::program::Program;
use procerion_runtime::scan::Scanner;
use procerion_runtime::toolchain::{Cxx, TaskSettings, Toolchain};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

const LIBRARY: &str = "../../libraries/wago-serial/0.1.0";
const FILES: [&str; 6] = [
    "FB_SERIAL.st",
    "FB_SERIAL_4.st",
    "FB_SERIAL_6.st",
    "FB_SERIAL_8.st",
    "FB_SERIAL_24.st",
    "FB_SERIAL_48.st",
];

/// Narrow: 750-650 at %IB0/%QB0 (6 bytes). Wide: 750-652 at %IB8/%QB8 (24 bytes).
/// %IX40.0 / %IX40.1 start sending 40 bytes on each; %IX40.2 clears what they received.
const MAIN: &str = "PROGRAM Main
VAR
    NarrowIn AT %IB0 : ARRAY[0..5] OF BYTE;
    NarrowOut AT %QB0 : ARRAY[0..5] OF BYTE;
    WideIn AT %IB8 : ARRAY[0..23] OF BYTE;
    WideOut AT %QB8 : ARRAY[0..23] OF BYTE;
    SendNarrow AT %IX40.0 : BOOL;
    SendWide AT %IX40.1 : BOOL;
    Clear AT %IX40.2 : BOOL;
    Narrow : FB_SERIAL_6;
    Wide : FB_SERIAL_24;
    Message : ARRAY[0..255] OF BYTE;
    NarrowDone : INT := 0;
    WideDone : INT := 0;
    i : INT;
END_VAR
FOR i := 0 TO 39 DO
    Message[i] := INT_TO_BYTE(65 + i);
END_FOR;
Narrow(Inputs := NarrowIn, Outputs := NarrowOut, Enable := TRUE, Send := SendNarrow,
    TxLength := 40, TxData := Message, RxClear := Clear);
Wide(Inputs := WideIn, Outputs := WideOut, Enable := TRUE, Send := SendWide,
    TxLength := 40, TxData := Message, RxClear := Clear);
IF Narrow.TxDone THEN
    NarrowDone := NarrowDone + 1;
END_IF;
IF Wide.TxDone THEN
    WideDone := WideDone + 1;
END_IF;
END_PROGRAM
";

/// A serial module as the manuals describe it, seen from the K-bus.
struct Module {
    offset: usize,
    size: usize,
    /// 750-652 status byte layout with C1/S1.
    wide: bool,
    ta: bool,
    rr: bool,
    ia: bool,
    il: usize,
    data: Vec<u8>,
    sent: Vec<u8>,
    incoming: VecDeque<u8>,
    chunks: usize,
}

impl Module {
    fn new(offset: usize, size: usize, wide: bool) -> Self {
        Self {
            offset,
            size,
            wide,
            ta: false,
            rr: false,
            ia: false,
            il: 0,
            data: vec![0; size],
            sent: Vec::new(),
            incoming: VecDeque::new(),
            chunks: 0,
        }
    }

    fn data_start(&self) -> usize {
        if self.wide {
            2
        } else {
            1
        }
    }

    /// One bus cycle: take the controller's outputs, answer in the inputs.
    fn cycle(&mut self, io: &SimulatedHandle) {
        let out = io.output_bytes(self.offset, self.size);
        let (c0, c1) = (out[0], if self.wide { out[1] } else { 0 });
        let (tr, ra, ir) = (c0 & 1 != 0, c0 & 2 != 0, c0 & 4 != 0);
        let start = self.data_start();
        if ir {
            self.ia = true;
            self.ta = false;
            self.rr = false;
            self.il = 0;
        } else {
            self.ia = false;
            if tr != self.ta {
                let ol =
                    ((c0 >> 4) & 7) as usize + if self.wide { (c1 as usize & 7) * 8 } else { 0 };
                self.sent.extend_from_slice(&out[start..start + ol]);
                self.chunks += 1;
                self.ta = tr;
            }
            if ra == self.rr && !self.incoming.is_empty() {
                let n = self.incoming.len().min(self.size - start);
                for i in 0..n {
                    self.data[start + i] = self.incoming.pop_front().unwrap();
                }
                self.il = n;
                self.rr = !self.rr;
            }
        }
        let mut s0 = (self.ta as u8) | (self.rr as u8) << 1 | (self.ia as u8) << 2;
        let mut s1 = 0;
        if self.wide {
            s0 |= ((self.il & 7) as u8) << 3;
            s1 = ((self.il >> 3) & 7) as u8;
        } else {
            s0 |= ((self.il & 7) as u8) << 4;
        }
        self.data[0] = s0;
        if self.wide {
            self.data[1] = s1;
        }
        io.set_input_bytes(self.offset, &self.data);
    }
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

fn read(program: &dyn Program, path: &str) -> Vec<u8> {
    let variable = program
        .variable(path)
        .unwrap_or_else(|| panic!("no variable {path}"));
    program.read(variable)
}

fn int(program: &dyn Program, path: &str) -> i16 {
    i16::from_le_bytes(read(program, path)[..2].try_into().unwrap())
}

fn flag(program: &dyn Program, path: &str) -> bool {
    read(program, path)[0] != 0
}

fn received(program: &dyn Program, port: &str) -> Vec<u8> {
    let count = int(program, &format!("MAININSTANCE.{port}.RXCOUNT")) as usize;
    (0..count)
        .map(|i| read(program, &format!("MAININSTANCE.{port}.RXDATA[{i}]"))[0])
        .collect()
}

#[test]
fn the_serial_blocks_initialize_send_and_receive_through_the_handshake() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join(LIBRARY);
    let mut source = String::new();
    for file in FILES {
        source += &std::fs::read_to_string(base.join(file)).unwrap();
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
    let mut scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    let mut narrow = Module::new(0, 6, false);
    let mut wide = Module::new(8, 24, true);
    let scan = |scanner: &mut Scanner, narrow: &mut Module, wide: &mut Module, n: usize| {
        for _ in 0..n {
            scanner.scan();
            narrow.cycle(&handle);
            wide.cycle(&handle);
        }
    };

    // Initialization: IR until IA, then IR off until IA drops.
    scan(&mut scanner, &mut narrow, &mut wide, 5);
    assert!(flag(scanner.program(), "MAININSTANCE.NARROW.READY"));
    assert!(flag(scanner.program(), "MAININSTANCE.WIDE.READY"));

    // Sending 40 bytes: chunks of 5 on the 750-650, 22 on the 750-652.
    handle.set_input_bit(40, 0, true);
    handle.set_input_bit(40, 1, true);
    scan(&mut scanner, &mut narrow, &mut wide, 30);
    let message: Vec<u8> = (65..105).collect();
    assert_eq!(narrow.sent, message);
    assert_eq!(narrow.chunks, 8);
    assert_eq!(wide.sent, message);
    assert_eq!(wide.chunks, 2);
    assert_eq!(int(scanner.program(), "MAININSTANCE.NARROWDONE"), 1);
    assert_eq!(int(scanner.program(), "MAININSTANCE.WIDEDONE"), 1);
    assert!(!flag(scanner.program(), "MAININSTANCE.NARROW.TXBUSY"));

    // Receiving: the module hands over what fits each time, the block collects it.
    let text = b"WAGO serial test 0123456789";
    narrow.incoming.extend(text);
    wide.incoming.extend(text);
    scan(&mut scanner, &mut narrow, &mut wide, 20);
    assert_eq!(received(scanner.program(), "NARROW"), text);
    assert_eq!(received(scanner.program(), "WIDE"), text);

    // RxClear empties the buffer; a new send needs a new rising edge.
    handle.set_input_bit(40, 2, true);
    scan(&mut scanner, &mut narrow, &mut wide, 2);
    assert_eq!(int(scanner.program(), "MAININSTANCE.NARROW.RXCOUNT"), 0);
    scan(&mut scanner, &mut narrow, &mut wide, 10);
    assert_eq!(narrow.sent.len(), 40, "no new send without a new edge");
}
