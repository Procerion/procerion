//! Standard functions Procerion adds to STruC++ (0.7.0, 0.8.1) (`abi/procerion_std.hpp`, runtime v0.32.1):
//! endianness, validation, TRUNC to a type, time and date functions, ASSERT and (v0.33.0) strings
//! to `ARRAY OF BYTE` and back, run in a real program.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::io::SimulatedIo;
use procerion_runtime::native::NativeProgram;
use procerion_runtime::program::Program;
use procerion_runtime::scan::Scanner;
use procerion_runtime::toolchain::{Cxx, TaskSettings, Toolchain};
use std::path::{Path, PathBuf};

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

const SOURCE: &str = "
PROGRAM Check
VAR
    Value : DINT := 16#01020304;
    Big, Back, Little : DINT;
    Word16 : WORD := 16#1234;
    WordBig : WORD;
    Real32 : REAL := 1.5;
    RealBack : REAL;
    NotANumber, Huge : LREAL;
    Valid, NotNan, NotInf, Bcd, NotBcd : BOOL;
    TruncInt : INT;
    TruncDint : DINT;
    Day : DATE;
    Weekday : INT;
    Year, Month, Date1 : INT;
    Tod : TOD;
    Hour, Minute, Second, Milli : INT;
    Late, Next : DT;
    Y2, Mo2, D2, H2, Mi2, S2, Ms2 : INT;
    Gap : DINT;
    Days : DINT;
    Wrapped : INT;
    Minutes : DINT;
    Held : BOOL;
    Done : BOOL;
END_VAR
IF NOT Done THEN
    Big := TO_BIG_ENDIAN(Value);
    Back := FROM_BIG_ENDIAN(Big);
    Little := TO_LITTLE_ENDIAN(Value);
    WordBig := TO_BIG_ENDIAN(Word16);
    RealBack := FROM_BIG_ENDIAN(TO_BIG_ENDIAN(Real32));
    NotANumber := 0.0;
    NotANumber := NotANumber / NotANumber;
    Huge := 1.0E300;
    Huge := Huge * Huge;
    Valid := IS_VALID(Real32);
    NotNan := IS_VALID(NotANumber);
    NotInf := IS_VALID(Huge);
    Bcd := IS_VALID_BCD(WORD#16#1299);
    NotBcd := IS_VALID_BCD(WORD#16#12A9);
    TruncInt := TRUNC_INT(-2.7);
    TruncDint := TRUNC_DINT(3.9);
    Day := CONCAT_DATE(2025, 5, 22);
    Weekday := DAY_OF_WEEK(Day);
    SPLIT_DATE(Day, Year, Month, Date1);
    SPLIT_TOD(ADD_TOD_TIME(CONCAT_TOD(23, 0, 0, 0), T#2h), Wrapped, Minute, Second, Milli);
    Tod := CONCAT_TOD(12, 30, 15, 250);
    SPLIT_TOD(Tod, Hour, Minute, Second, Milli);
    Late := CONCAT_DT(2025, 5, 22, 23, 59, 59, 999);
    Next := ADD_DT_TIME(Late, T#1ms);
    SPLIT_DT(Next, Y2, Mo2, D2, H2, Mi2, S2, Ms2);
    Gap := TIME_TO_DINT(SUB_DT_DT(Next, Late));
    Days := TIME_TO_DINT(SUB_DATE_DATE(Day, CONCAT_DATE(2025, 5, 1)));
    Minutes := TIME_TO_DINT(SUB_TOD_TOD(CONCAT_TOD(12, 0, 0, 0), CONCAT_TOD(11, 30, 0, 0)));
    Held := ASSERT(Weekday = 4);
    ASSERT(Weekday = 5);
    Done := TRUE;
END_IF;
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#10ms, PRIORITY := 1);
PROGRAM Check_1 WITH MainTask : Check;
END_RESOURCE
END_CONFIGURATION
";

fn bytes(program: &dyn Program, name: &str) -> Vec<u8> {
    let variable = program
        .variable(&format!("CHECK_1.{name}"))
        .unwrap_or_else(|| panic!("no variable {name}"));
    program.read(variable)
}

fn int(program: &dyn Program, name: &str) -> i64 {
    let b = bytes(program, name);
    match b.len() {
        1 => i64::from(b[0] as i8),
        2 => i64::from(i16::from_le_bytes([b[0], b[1]])),
        4 => i64::from(i32::from_le_bytes(b[..4].try_into().unwrap())),
        _ => i64::from_le_bytes(b[..8].try_into().unwrap()),
    }
}

fn boolean(program: &dyn Program, name: &str) -> bool {
    bytes(program, name)[0] != 0
}

#[test]
fn the_standard_functions_give_what_the_standard_says() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(&path, SOURCE).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    let (io, _handle) = SimulatedIo::new(64);
    let mut scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    scanner.scan();
    let p = scanner.program();
    // Endianness (the test machine is little-endian).
    assert_eq!(int(p, "BIG"), 0x04030201);
    assert_eq!(int(p, "BACK"), 0x01020304);
    assert_eq!(int(p, "LITTLE"), 0x01020304);
    assert_eq!(int(p, "WORDBIG") as u16, 0x3412);
    assert_eq!(
        f32::from_le_bytes(bytes(p, "REALBACK")[..4].try_into().unwrap()),
        1.5
    );
    // Validation.
    assert!(boolean(p, "VALID") && !boolean(p, "NOTNAN") && !boolean(p, "NOTINF"));
    assert!(boolean(p, "BCD") && !boolean(p, "NOTBCD"));
    // TRUNC towards zero.
    assert_eq!((int(p, "TRUNCINT"), int(p, "TRUNCDINT")), (-2, 3));
    // 2025-05-22 was a Thursday (0 is Sunday).
    assert_eq!(int(p, "WEEKDAY"), 4);
    assert_eq!(
        (int(p, "YEAR"), int(p, "MONTH"), int(p, "DATE1")),
        (2025, 5, 22)
    );
    let parts: Vec<i64> = ["HOUR", "MINUTE", "SECOND", "MILLI"]
        .iter()
        .map(|n| int(p, n))
        .collect();
    assert_eq!(parts, [12, 30, 15, 250]);
    // One millisecond after 23:59:59.999 is the next day.
    let next: Vec<i64> = ["Y2", "MO2", "D2", "H2", "MI2", "S2", "MS2"]
        .iter()
        .map(|n| int(p, n))
        .collect();
    assert_eq!(next, [2025, 5, 23, 0, 0, 0, 0]);
    assert_eq!(int(p, "GAP"), 1);
    assert_eq!(int(p, "DAYS"), 21 * 86_400_000);
    assert_eq!(int(p, "WRAPPED"), 1, "23:00 + 2 h is 01:00");
    assert_eq!(int(p, "MINUTES"), 30 * 60_000);
    // ASSERT gives the condition; a failed one is only logged.
    assert!(boolean(p, "HELD") && boolean(p, "DONE"));
}

const BYTES_SOURCE: &str = "
PROGRAM Check
VAR
    Bytes : ARRAY [1..4] OF BYTE;
    Short : ARRAY [0..1] OF BYTE;
    Full : ARRAY [0..2] OF BYTE;
    Wide : ARRAY [0..5] OF BYTE;
    Odd : ARRAY [0..2] OF BYTE;
    Text, Joined, Whole : STRING;
    Small : STRING(2);
    W, WBack, WOdd : WSTRING;
    B1, B2, B3, B4, S0, S1, J3 : INT;
    W0, W1, W2, W3, W4 : INT;
    TextLen, WholeLen, SmallLen, WLen, WOddLen : INT;
    TextSame, WholeSame, SmallSame : BOOL;
END_VAR
Bytes := STRING_TO_ARRAY_OF_BYTE('AB');
B1 := BYTE_TO_INT(Bytes[1]); B2 := BYTE_TO_INT(Bytes[2]);
B3 := BYTE_TO_INT(Bytes[3]); B4 := BYTE_TO_INT(Bytes[4]);
Text := ARRAY_OF_BYTE_TO_STRING(Bytes);
TextLen := LEN(Text);
TextSame := Text = 'AB';
Short := STRING_TO_ARRAY_OF_BYTE(Text);
Joined := CONCAT(Text, 'C');
Full := STRING_TO_ARRAY_OF_BYTE(CONCAT(Joined, 'D'));
S0 := BYTE_TO_INT(Short[0]); S1 := BYTE_TO_INT(Short[1]); J3 := BYTE_TO_INT(Full[2]);
Whole := ARRAY_OF_BYTE_TO_STRING(Full);
WholeLen := LEN(Whole);
WholeSame := Whole = 'ABC';
Bytes := STRING_TO_ARRAY_OF_BYTE('WXYZ');
Small := ARRAY_OF_BYTE_TO_STRING(Bytes);
SmallLen := LEN(Small);
SmallSame := Small = 'WX';
W := \"A$00E9\";
Wide := WSTRING_TO_ARRAY_OF_BYTE(W);
W0 := BYTE_TO_INT(Wide[0]); W1 := BYTE_TO_INT(Wide[1]); W2 := BYTE_TO_INT(Wide[2]);
W3 := BYTE_TO_INT(Wide[3]); W4 := BYTE_TO_INT(Wide[4]);
WBack := ARRAY_OF_BYTE_TO_WSTRING(Wide);
WLen := LEN(WBack);
Odd[0] := 66; Odd[1] := 0; Odd[2] := 67;
WOdd := ARRAY_OF_BYTE_TO_WSTRING(Odd);
WOddLen := LEN(WOdd);
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#10ms, PRIORITY := 1);
PROGRAM Check_1 WITH MainTask : Check;
END_RESOURCE
END_CONFIGURATION
";

/// Strings to `ARRAY OF BYTE` and back (6.6.2.5.8, figures 13–14; runtime v0.33.0).
#[test]
fn strings_become_byte_arrays_and_back() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(&path, BYTES_SOURCE).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    let (io, _handle) = SimulatedIo::new(64);
    let mut scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    scanner.scan();
    let p = scanner.program();
    let ints = |names: &[&str]| names.iter().map(|n| int(p, n)).collect::<Vec<_>>();
    // The text fills the array from its lower bound, the rest is 0.
    assert_eq!(ints(&["B1", "B2", "B3", "B4"]), [65, 66, 0, 0]);
    // Back to a string it ends at the first 0.
    assert_eq!(int(p, "TEXTLEN"), 2);
    assert!(boolean(p, "TEXTSAME"));
    // A short array keeps the first bytes; an expression is taken as well.
    assert_eq!(ints(&["S0", "S1", "J3"]), [65, 66, 67]);
    // A full array without a 0 is the whole text.
    assert_eq!(int(p, "WHOLELEN"), 3);
    assert!(boolean(p, "WHOLESAME"));
    // A shorter string variable keeps the start.
    assert_eq!(int(p, "SMALLLEN"), 2);
    assert!(boolean(p, "SMALLSAME"));
    // WSTRING: UTF-16 code units, low byte first.
    assert_eq!(ints(&["W0", "W1", "W2", "W3", "W4"]), [65, 0, 0xE9, 0, 0]);
    assert_eq!(int(p, "WLEN"), 2);
    // An odd last byte is left out.
    assert_eq!(int(p, "WODDLEN"), 1);
}

const NAMED_SOURCE: &str = "
PROGRAM Check
VAR_EXTERNAL
    G_Year : INT;
    G_Millisecond : INT;
END_VAR
VAR
    Day : DATE;
    Month, Date1, Weekday : INT;
    Hour, Minute : INT;
    Stamp : DT;
    DtYear, DtSecond : INT;
END_VAR
Day := CONCAT_DATE(DAY := 22, MONTH := 5, YEAR := 2025);
Weekday := DAY_OF_WEEK(IN := Day);
SPLIT_DATE(IN := Day, DAY => Date1, MONTH => Month, YEAR => G_Year);
SPLIT_TOD(IN := CONCAT_TOD(MILLISECOND := 250, SECOND := 15, MINUTE := 30, HOUR := 12),
          MINUTE => Minute, MILLISECOND => G_Millisecond, HOUR => Hour);
Stamp := CONCAT_DT(2024, 2, 29, 23, 59, 58, 0);
SPLIT_DT(Stamp, DtYear, Month, Date1, Hour, Minute, DtSecond, Weekday);
END_PROGRAM

CONFIGURATION Config0
VAR_GLOBAL
    G_Year : INT;
    G_Millisecond : INT;
END_VAR
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#10ms, PRIORITY := 1);
PROGRAM Check_1 WITH MainTask : Check;
END_RESOURCE
END_CONFIGURATION
";

/// Named arguments in any order and global outputs of the SPLIT_ functions (runtime v0.34.0):
/// the toolchain rewrites the calls before STruC++ (`std_calls`).
#[test]
fn named_arguments_and_global_outputs_reach_the_right_variables() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(&path, NAMED_SOURCE).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    let (io, _handle) = SimulatedIo::new(64);
    let mut scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    scanner.scan();
    let p = scanner.program();
    let global = |name: &str| {
        let variable = p
            .variable(name)
            .unwrap_or_else(|| panic!("no global {name}"));
        i64::from(i16::from_le_bytes(
            p.read(variable)[..2].try_into().unwrap(),
        ))
    };
    assert_eq!(global("G_YEAR"), 2025, "a global output");
    assert_eq!(global("G_MILLISECOND"), 250);
    // The SPLIT_DT call ran last; its positional outputs are in place.
    let values: Vec<i64> = [
        "DTYEAR", "MONTH", "DATE1", "HOUR", "MINUTE", "DTSECOND", "WEEKDAY",
    ]
    .iter()
    .map(|n| int(p, n))
    .collect();
    assert_eq!(values, [2024, 2, 29, 23, 59, 58, 0]);
}
