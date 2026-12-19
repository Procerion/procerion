//! The IEC 61131-3 forms the build rewrites before STruC++ 0.8.1 sees them
//! (`scripts/st-rewrite.mjs`, Studio 0.999.179) and the helpers they use in
//! `abi/procerion_std.hpp` (runtime v0.36.0), run in a real program: `/* */` comments, pragmas,
//! `STRING#'…'`, partial access (`.%X`, `.%B`, `.%W`), CONCAT with more than two arguments,
//! R_EDGE/F_EDGE inputs, BCD conversions and LEN_MAX.
//!
//! Needs the tools like `tests/strucpp.rs` with STruC++ 0.8.1, so it is skipped unless
//! `PROCERION_COMPILER` and `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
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
FUNCTION_BLOCK Counter
VAR_INPUT
    Up : BOOL R_EDGE;   (* counts rising edges *)
    Down : BOOL F_EDGE; (* counts falling edges *)
END_VAR
VAR_OUTPUT
    Rises, Falls : INT;
END_VAR
METHOD PUBLIC Seen : BOOL
Seen := Up;
END_METHOD
IF Up THEN Rises := Rises + 1; END_IF;
IF Down THEN Falls := Falls + 1; END_IF;
END_FUNCTION_BLOCK

PROGRAM Check
VAR
    Scans : INT;
    Pulse : BOOL;
    C : Counter;
    W : WORD := 16#1234;
    D : DWORD;
    BitTwo, BitThree : BOOL;
    HighByte : BYTE;
    LowWord : WORD;
    Text : STRING[20];
    Joined : STRING;
    Room : INT;
    Bcd : WORD;
    FromBcd : INT;
    Digits : DINT;
END_VAR
/* A comment as in C,
   over two lines. */
{ attribute 'unknown' }
Scans := Scans + 1;
Pulse := Scans >= 2 AND Scans <= 4;
C(Up := Pulse, Down := Pulse);
BitTwo := W.%X2;
BitThree := W.%X3;
HighByte := W.%B1;
D.%W1 := W;
D.%B0 := 16#AB;
LowWord := D.%W0;
Text := STRING#'Procerion';
Joined := CONCAT(Text, ' ', 'runtime', '!');
Room := LEN_MAX(Text);
Bcd := INT_TO_BCD_WORD(1234);
FromBcd := WORD_BCD_TO_INT(WORD#16#0987);
Digits := DWORD_BCD_TO_DINT(DWORD#16#12345678);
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
        1 => i64::from(b[0]),
        2 => i64::from(u16::from_le_bytes([b[0], b[1]])),
        4 => i64::from(u32::from_le_bytes(b[..4].try_into().unwrap())),
        _ => i64::from_le_bytes(b[..8].try_into().unwrap()),
    }
}

fn text(program: &dyn Program, name: &str) -> String {
    let b = bytes(program, name);
    let length = b[0] as usize;
    String::from_utf8_lossy(&b[1..1 + length]).into_owned()
}

// The forms of the 2025 standard rewritten from Studio 0.999.180 (runtime v0.37.0): CLASS,
// VAR PUBLIC, a function without result, SUPER.M() and SUPER(), the long time types and `?=`.
const SOURCE_2025: &str = "
INTERFACE IShape
METHOD Area : REAL
END_METHOD
END_INTERFACE

INTERFACE IOther
END_INTERFACE

CLASS ABSTRACT Shape IMPLEMENTS IShape
METHOD PUBLIC ABSTRACT Area : REAL
END_METHOD
END_CLASS

CLASS FINAL Square EXTENDS Shape
VAR PUBLIC
    Side : REAL;
END_VAR
METHOD PUBLIC Area : REAL
Area := Side * Side;
END_METHOD
END_CLASS

FUNCTION_BLOCK Base
VAR_OUTPUT
    Runs : INT;
END_VAR
METHOD PUBLIC Level : INT
Level := 1;
END_METHOD
Runs := Runs + 1;
END_FUNCTION_BLOCK

FUNCTION_BLOCK Derived EXTENDS Base
VAR_OUTPUT
    Extra : INT;
END_VAR
METHOD PUBLIC OVERRIDE Level : INT
Level := SUPER.Level() + 1;
END_METHOD
SUPER();
Extra := Extra + 10;
END_FUNCTION_BLOCK

FUNCTION AddTo
VAR_IN_OUT
    Target : INT;
END_VAR
VAR_INPUT
    Step : INT;
END_VAR
Target := Target + Step;
END_FUNCTION

PROGRAM Check
VAR
    Q : Square;
    Shape1 : IShape;
    Other : IOther;
    Found : REF_TO Square;
    Size : REAL;
    HasSquare, HasOther : BOOL;
    D : Derived;
    Depth : INT;
    Total : INT;
    Short : LTIME := LT#1500us;
    ShortNs : LINT;
    TwoSeconds : LINT;
    Stamp : LDT := LDT#2025-05-22-12:00:00;
    Day : LDATE;
    DayNs : LINT;
    Noon : LTOD;
    NoonNs : LINT;
END_VAR
Q.Side := 2.0;
Shape1 := Q;
Size := Shape1.Area();
Found ?= Shape1;
HasSquare := Found <> NULL;
Other ?= Shape1;
HasOther := Other <> NULL;
D();
Depth := D.Level();
AddTo(Target := Total, Step := 2);
ShortNs := LTIME_TO_LINT(Short);
TwoSeconds := LTIME_TO_LINT(TIME_TO_LTIME(T#2s));
Day := LDT_TO_LDATE(Stamp);
DayNs := LDATE_TO_LINT(Day);
Noon := LDT_TO_LTOD(Stamp);
NoonNs := LTOD_TO_LINT(Noon);
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#10ms, PRIORITY := 1);
PROGRAM Check_1 WITH MainTask : Check;
END_RESOURCE
END_CONFIGURATION
";

fn run(source: &str, scans: usize) -> Option<Scanner> {
    let toolchain = toolchain()?;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(&path, source).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    let (io, _handle) = SimulatedIo::new(64);
    let mut scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    for _ in 0..scans {
        scanner.scan();
    }
    Some(scanner)
}

#[test]
fn the_2025_forms_run_as_the_standard_says() {
    let Some(scanner) = run(SOURCE_2025, 3) else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let p = scanner.program();
    let area = f32::from_le_bytes(bytes(p, "SIZE")[..4].try_into().unwrap());
    assert_eq!(area, 4.0);
    // The interface refers to a Square, which is not an IOther.
    assert_eq!(int(p, "HASSQUARE"), 1);
    assert_eq!(int(p, "HASOTHER"), 0);
    // SUPER() runs the base body, SUPER.Level() the base method.
    assert_eq!(int(p, "D.RUNS"), 3);
    assert_eq!(int(p, "D.EXTRA"), 30);
    assert_eq!(int(p, "DEPTH"), 2);
    assert_eq!(int(p, "TOTAL"), 6);
    assert_eq!(int(p, "SHORTNS"), 1_500_000);
    assert_eq!(int(p, "TWOSECONDS"), 2_000_000_000);
    // 2025-05-22 is day 20230 after 1970-01-01.
    assert_eq!(int(p, "DAYNS"), 20_230 * 86_400 * 1_000_000_000);
    assert_eq!(int(p, "NOONNS"), 12 * 3_600 * 1_000_000_000);
}

#[test]
fn the_rewritten_forms_run_as_the_standard_says() {
    let Some(scanner) = run(SOURCE, 7) else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let p = scanner.program();
    // The pulse is TRUE in scans 2 to 4: one rising edge, one falling edge.
    assert_eq!(int(p, "C.RISES"), 1);
    assert_eq!(int(p, "C.FALLS"), 1);
    // 16#1234: bit 2 is 1, bit 3 is 0; byte 1 is 16#12.
    assert_eq!(int(p, "BITTWO"), 1);
    assert_eq!(int(p, "BITTHREE"), 0);
    assert_eq!(int(p, "HIGHBYTE"), 0x12);
    // Word 1 of D is W, byte 0 is 16#AB.
    assert_eq!(int(p, "D"), 0x1234_00AB);
    assert_eq!(int(p, "LOWWORD"), 0x00AB);
    assert_eq!(text(p, "TEXT"), "Procerion");
    assert_eq!(text(p, "JOINED"), "Procerion runtime!");
    assert_eq!(int(p, "ROOM"), 20);
    assert_eq!(int(p, "BCD"), 0x1234);
    assert_eq!(int(p, "FROMBCD"), 987);
    assert_eq!(int(p, "DIGITS"), 12_345_678);
}

const SOURCE_DIVISION: &str = "
FUNCTION_BLOCK Average
VAR_INPUT Sum : DINT; Count : INT; END_VAR
VAR_OUTPUT Mean : DINT; END_VAR
IF Count <> 0 THEN Mean := Sum / Count; END_IF;
END_FUNCTION_BLOCK

PROGRAM Check
VAR
    A : DINT := 7;
    B : DINT := 2;
    Zero : DINT;
    MinusOne : DINT := -1;
    Lowest : DINT := -2147483648;
    Chain, Unary, Power, Left, Remainder, ByZero, NegatedLowest, Named, Called, Mixed : DINT;
    R : REAL := 5.5;
    S : REAL := 2.0;
    RealRest, RealQuotient : REAL;
    T1 : TIME := T#10s;
    T2 : TIME;
    Avg : Average;
END_VAR
Chain := A * B / 3 / 2;
Unary := -A / B;
Power := 100 / B ** 2;
Left := A / 2 * B;
Remainder := A MOD B + MOD(A, 4);
ByZero := A MOD Zero;
NegatedLowest := Lowest / MinusOne + Lowest MOD MinusOne;
Avg(Sum := A * 10, Count := INT#3);
Named := Avg.Mean;
Called := DIV(A, B);
Mixed := (A + 1) / (B - 4);
RealRest := R MOD S;
RealQuotient := R / S;
T2 := T1 / B;
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#10ms, PRIORITY := 1);
PROGRAM Check_1 WITH MainTask : Check;
END_RESOURCE
END_CONFIGURATION
";

#[test]
fn divisions_bind_as_the_standard_says_and_mod_by_zero_is_zero() {
    let Some(scanner) = run(SOURCE_DIVISION, 1) else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let p = scanner.program();
    let dint = |name: &str| int(p, name) as u32 as i32;
    let real = |name: &str| f32::from_le_bytes(bytes(p, name)[..4].try_into().unwrap());
    // (7 * 2) / 3 / 2 = 4 / 2, not 7 * (2 / 3 / 2).
    assert_eq!(dint("CHAIN"), 2);
    assert_eq!(dint("UNARY"), -3);
    assert_eq!(dint("POWER"), 25);
    assert_eq!(dint("LEFT"), 6);
    assert_eq!(dint("REMAINDER"), 1 + 3);
    assert_eq!(dint("BYZERO"), 0);
    // The most negative value divided by -1 wraps instead of trapping; its MOD -1 is 0.
    assert_eq!(dint("NEGATEDLOWEST"), i32::MIN);
    assert_eq!(dint("NAMED"), 23);
    assert_eq!(dint("CALLED"), 3);
    assert_eq!(dint("MIXED"), -4);
    assert_eq!(real("REALREST"), 1.5);
    assert_eq!(real("REALQUOTIENT"), 2.75);
    assert_eq!(int(p, "T2"), 5_000_000_000);
}

const SOURCE_CHAR: &str = "
TYPE Tag : STRUCT
    Letter : CHAR;
    Wide : WCHAR;
END_STRUCT
END_TYPE

FUNCTION Next : CHAR
VAR_INPUT C : CHAR; END_VAR
Next := BYTE_TO_CHAR(CHAR_TO_BYTE(C) + 1);
END_FUNCTION

PROGRAM Check
VAR
    A : CHAR := 'A';
    B : CHAR;
    Empty : CHAR;
    W : WCHAR := WCHAR#\"x\";
    Letters : ARRAY [0..2] OF CHAR;
    T : Tag;
    Code, EmptyCode, WideCode, Wide2Code, NarrowCode, FirstCode : BYTE;
    Same, Before : BOOL;
    Joined : STRING;
    WideText : WSTRING;
    Ten : STRING[10] := 'abcdefgh';
    Long, Short : STRING;
END_VAR
B := Next(A);
Code := CHAR_TO_BYTE(B);
EmptyCode := CHAR_TO_BYTE(Empty);
Letters[0] := CHAR#'p';
Letters[1] := USINT_TO_CHAR(108);
Letters[2] := Letters[1];
T.Letter := 'z';
T.Wide := CHAR_TO_WCHAR(T.Letter);
WideCode := WORD_TO_BYTE(WCHAR_TO_WORD(T.Wide));
Wide2Code := WORD_TO_BYTE(WCHAR_TO_WORD(W));
NarrowCode := CHAR_TO_BYTE(WCHAR_TO_CHAR(WORD_TO_WCHAR(16#263A)));
FirstCode := CHAR_TO_BYTE(STRING_TO_CHAR('Procerion'));
Same := Letters[1] = Letters[2];
Before := A < B;
Joined := CONCAT(CHAR_TO_STRING(Letters[0]), CONCAT(Letters[1], Letters[2]));
WideText := WCHAR_TO_WSTRING(W);
Long := CONCAT(Ten, Ten, 'xyz');
Short := CONCAT('ab', Ten);
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#10ms, PRIORITY := 1);
PROGRAM Check_1 WITH MainTask : Check;
END_RESOURCE
END_CONFIGURATION
";

#[test]
fn characters_are_strings_of_one_and_convert_as_the_standard_says_and_concat_holds_both() {
    let Some(scanner) = run(SOURCE_CHAR, 1) else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let p = scanner.program();
    assert_eq!(text(p, "B"), "B");
    assert_eq!(int(p, "CODE"), i64::from(b'B'));
    assert_eq!(int(p, "EMPTYCODE"), 0);
    assert_eq!(int(p, "WIDECODE"), i64::from(b'z'));
    assert_eq!(int(p, "WIDE2CODE"), i64::from(b'x'));
    assert_eq!(int(p, "NARROWCODE"), i64::from(b'?'));
    assert_eq!(int(p, "FIRSTCODE"), i64::from(b'P'));
    assert_eq!(int(p, "SAME"), 1);
    assert_eq!(int(p, "BEFORE"), 1);
    assert_eq!(text(p, "JOINED"), "pll");
    // CONCAT holds both strings, not just as many characters as the longer one.
    assert_eq!(text(p, "LONG"), "abcdefghabcdefghxyz");
    assert_eq!(text(p, "SHORT"), "ababcdefgh");
}

const SOURCE_NAMESPACE: &str = "
NAMESPACE Plant
TYPE
    Mode : (Off, Manual, Auto);
    Reading : STRUCT
        Value : INT;
        Valid : BOOL;
    END_STRUCT;
END_TYPE

FUNCTION Twice : INT
VAR_INPUT X : INT; END_VAR
Twice := Offset() + X * 2;
END_FUNCTION

FUNCTION Offset : INT
Offset := 0;
END_FUNCTION

NAMESPACE Pumps
FUNCTION_BLOCK Pump
VAR_INPUT Run : BOOL; END_VAR
VAR_OUTPUT Speed : INT; State : Mode; END_VAR
IF Run THEN
    Speed := Twice(50);
    State := Mode#Auto;
ELSE
    Speed := 0;
    State := Mode#Off;
END_IF;
END_FUNCTION_BLOCK
END_NAMESPACE

PROGRAM Station
VAR Count : INT; END_VAR
Count := Count + 1;
END_PROGRAM
END_NAMESPACE

NAMESPACE Other
FUNCTION Twice : INT
VAR_INPUT X : INT; END_VAR
Twice := X * 20;
END_FUNCTION
END_NAMESPACE

USING Plant.Pumps;

PROGRAM Check
USING Plant;
VAR
    P : Pump;
    R : Plant.Reading;
    Doubled, OtherDoubled, Speed, ModeCode : INT;
    IsAuto : BOOL;
END_VAR
P(Run := TRUE);
Speed := P.Speed;
IsAuto := P.State = Plant.Mode#Auto;
R.Value := Twice(21);
R.Valid := TRUE;
Doubled := R.Value;
OtherDoubled := Other.Twice(2);
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#10ms, PRIORITY := 1);
PROGRAM Check_1 WITH MainTask : Check;
PROGRAM Station_1 WITH MainTask : Plant.Station;
END_RESOURCE
END_CONFIGURATION
";

#[test]
fn namespaces_give_their_elements_qualified_names_and_using_reaches_them() {
    let Some(scanner) = run(SOURCE_NAMESPACE, 2) else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let p = scanner.program();
    assert_eq!(int(p, "SPEED"), 100);
    assert_eq!(int(p, "ISAUTO"), 1);
    assert_eq!(int(p, "DOUBLED"), 42);
    assert_eq!(int(p, "OTHERDOUBLED"), 40);
}

// VAR_CONFIG with incomplete addresses and an initial value, from Studio 0.999.187: the address
// of a program variable goes into its declaration, a member of a function block instance is
// copied through a located variable of the program, and VAR_ACCESS is taken.
const SOURCE_CONFIG: &str = "
FUNCTION_BLOCK Valve
VAR_INPUT Open : BOOL; END_VAR
VAR
    Feedback AT %I* : BOOL;
    Coil AT %Q* : BOOL;
    Limit : INT;
END_VAR
Coil := Open AND Limit > 0;
END_FUNCTION_BLOCK

PROGRAM Main
VAR
    Start AT %I* : BOOL;
    Lamp AT %Q* : BOOL;
    V1, V2 : Valve;
    Seen : BOOL;
    Limit : INT;
END_VAR
V1(Open := Start);
V2(Open := Start);
Seen := V1.Feedback;
Limit := V1.Limit;
Lamp := Start;
END_PROGRAM

CONFIGURATION Config0
VAR_CONFIG
    Res0.Check_1.Start AT %IX0.0 : BOOL;
    Res0.Check_1.Lamp AT %QX0.1 : BOOL;
    Res0.Check_1.V1.Feedback AT %IX0.1 : BOOL;
    Res0.Check_1.V1.Coil AT %QX0.0 : BOOL;
    Res0.Check_1.V1.Limit : INT := 3;
END_VAR
VAR_ACCESS
    Running : Res0.Check_1.Seen : BOOL READ_ONLY;
END_VAR
RESOURCE Res0 ON PLC
TASK T(INTERVAL := T#10ms, PRIORITY := 1);
PROGRAM Check_1 WITH T : Main;
END_RESOURCE
END_CONFIGURATION
";

#[test]
fn var_config_gives_incomplete_addresses_and_initial_values_per_instance() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(&path, SOURCE_CONFIG).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    let (io, handle) = SimulatedIo::new(64);
    let mut scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    handle.set_input_bit(0, 0, true);
    handle.set_input_bit(0, 1, true);
    for _ in 0..3 {
        scanner.scan();
    }
    let p = scanner.program();
    assert_eq!(int(p, "SEEN"), 1);
    assert_eq!(int(p, "LIMIT"), 3);
    // V1's coil (Limit 3) is on; V2 has no address and Limit 0, so nothing else is written.
    assert!(handle.output_bit(0, 0));
    assert!(handle.output_bit(0, 1));
    handle.set_input_bit(0, 0, false);
    scanner.scan();
    scanner.scan();
    assert!(!handle.output_bit(0, 0));
    assert!(!handle.output_bit(0, 1));
}

#[test]
fn an_incomplete_address_without_var_config_is_an_error_with_its_line() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(
        &path,
        "PROGRAM Main\nVAR\n    Start AT %I* : BOOL;\nEND_VAR\nEND_PROGRAM\n",
    )
    .unwrap();
    let Err(error) = toolchain.build(&path, dir.path(), &TaskSettings::default()) else {
        panic!("the build must fail");
    };
    let error = error.to_string();
    assert!(
        error.contains("needs an address from VAR_CONFIG"),
        "{error}"
    );
    assert!(error.contains(":3:"), "{error}");
}

// USTRING, from Studio 0.999.188 (runtime v0.41.0): a STRING holding UTF-8, converted to and from
// WSTRING by character.
const SOURCE_USTRING: &str = "
PROGRAM Check
VAR
    U : USTRING := 'Blåbær €';
    W : WSTRING;
    Back : USTRING;
    Bytes, Units, Smiley, Number : INT;
    Same : BOOL;
    A : ARRAY [0..15] OF BYTE;
    Third, Fourth : BYTE;
    Text : USTRING[10];
    Digits : USTRING := USTRING#'42';
    Short : USTRING[4];
END_VAR
W := USTRING_TO_WSTRING(U);
Units := LEN(W);
Bytes := LEN(U);
Back := WSTRING_TO_USTRING(W);
Same := Back = U;
A := USTRING_TO_ARRAY_OF_BYTE(U);
Third := A[2];
Fourth := A[3];
Smiley := LEN(USTRING_TO_WSTRING(USTRING#'😀'));
Number := USTRING_TO_INT(Digits);
Text := INT_TO_USTRING(Number + 1);
Short := WSTRING_TO_USTRING(\"aåb€\");
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#10ms, PRIORITY := 1);
PROGRAM Check_1 WITH MainTask : Check;
END_RESOURCE
END_CONFIGURATION
";

#[test]
fn a_ustring_holds_utf8_and_converts_to_wstring_by_character() {
    let Some(scanner) = run(SOURCE_USTRING, 2) else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let p = scanner.program();
    assert_eq!(int(p, "UNITS"), 8);
    assert_eq!(int(p, "BYTES"), 12);
    assert_eq!(int(p, "SAME"), 1);
    assert_eq!(int(p, "THIRD"), 0xC3);
    assert_eq!(int(p, "FOURTH"), 0xA5);
    assert_eq!(int(p, "SMILEY"), 2);
    assert_eq!(int(p, "NUMBER"), 42);
    assert_eq!(text(p, "TEXT"), "43");
    assert_eq!(text(p, "BACK"), "Blåbær €");
    // Four bytes hold a, å (2 bytes) and b; € (3 bytes) no longer fits and is left out whole.
    assert_eq!(text(p, "SHORT"), "aåb");
}

// SFC in text, from Studio 0.999.189: steps, transitions with priority, simultaneous divergence
// and convergence, the qualifiers N, S, R, P1 and P0, the final scan of an action and Step.X.
const SOURCE_SFC: &str = "
PROGRAM Check
VAR
    Scans, Count, Finals, Entered, Left : INT;
    Go, Lamp, LampSeen, InDone : BOOL;
END_VAR
Scans := Scans + 1;
Go := Scans >= 3;
IF Lamp THEN LampSeen := TRUE; END_IF;
INITIAL_STEP Start : Counting(N); Lamp(S); END_STEP
STEP A : Mark(P1); Gone(P0); END_STEP
STEP B : Lamp(R); END_STEP
STEP Done : END_STEP
TRANSITION FROM Start TO Done := Go; END_TRANSITION
TRANSITION (PRIORITY := 1) FROM Start TO (A, B) := Go; END_TRANSITION
TRANSITION FROM (A, B) TO Done := A.T >= T#0ms; END_TRANSITION
ACTION Counting :
    Count := Count + 1;
    IF NOT Counting.Q THEN Finals := Finals + 1; END_IF;
END_ACTION
ACTION Mark : IF Mark.Q THEN Entered := Entered + 1; END_IF; Finals := Finals + 10; END_ACTION
ACTION Gone : IF Gone.Q THEN Left := Left + 1; END_IF; END_ACTION
InDone := Done.X;
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#10ms, PRIORITY := 1);
PROGRAM Check_1 WITH MainTask : Check;
END_RESOURCE
END_CONFIGURATION
";

#[test]
fn sfc_in_text_runs_steps_actions_and_transitions_as_the_standard_says() {
    let Some(scanner) = run(SOURCE_SFC, 8) else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let p = scanner.program();
    // Counting ran in scans 1–3 and once more, with Counting.Q FALSE, after Start was left.
    // A pulse action (Mark, P1) runs twice too: with Mark.Q TRUE and then in its final scan.
    assert_eq!(int(p, "COUNT"), 4);
    assert_eq!(int(p, "FINALS"), 21);
    // The transition with PRIORITY := 1 went to A and B, not to Done.
    assert_eq!(int(p, "ENTERED"), 1);
    assert_eq!(int(p, "LEFT"), 1);
    assert_eq!(int(p, "LAMPSEEN"), 1);
    assert_eq!(int(p, "LAMP"), 0);
    assert_eq!(int(p, "DONE_X"), 1);
    assert_eq!(int(p, "A_X"), 0);
    assert_eq!(int(p, "INDONE"), 1);
}

#[test]
fn an_error_in_a_transition_condition_points_at_its_own_line() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(
        &path,
        "PROGRAM Main\nVAR Go : BOOL; END_VAR\nINITIAL_STEP S1 : END_STEP\nSTEP S2 : END_STEP\nTRANSITION FROM S1 TO S2 := Go AND Missing; END_TRANSITION\nEND_PROGRAM\n",
    )
    .unwrap();
    let Err(error) = toolchain.build(&path, dir.path(), &TaskSettings::default()) else {
        panic!("the build must fail");
    };
    let error = error.to_string();
    assert!(error.contains("Missing"), "{error}");
    assert!(error.contains(":5:"), "{error}");
}

// Structures with relative addresses, from Studio 0.999.190: each member of a located structure
// sits at the structure's address plus its own, in a program and in VAR_GLOBAL.
const SOURCE_RELATIVE: &str = "
TYPE Telegram : STRUCT
    Head AT %B0 : INT;
    Length AT %B2 : USINT;
    Ready AT %X3.1 : BOOL;
    Value AT %D1 : DINT;
END_STRUCT; END_TYPE

VAR_GLOBAL
    Echo AT %QB16 : Telegram;
END_VAR

PROGRAM Check
VAR
    Rx AT %IB8 : Telegram;
    Tx AT %QB0 : Telegram;
    Head, Length : INT;
    Ready : BOOL;
    Value : DINT;
END_VAR
Head := Rx.Head;
Length := USINT_TO_INT(Rx.Length);
Ready := Rx.Ready;
Value := Rx.Value;
Tx.Head := Rx.Head + 1;
Tx.Length := 7;
Tx.Ready := NOT Rx.Ready;
Tx.Value := Rx.Value * 2;
Echo := Rx;
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#10ms, PRIORITY := 1);
PROGRAM Check_1 WITH MainTask : Check;
END_RESOURCE
END_CONFIGURATION
";

#[test]
fn a_located_structure_puts_each_member_at_its_relative_address() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(&path, SOURCE_RELATIVE).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    let (io, handle) = SimulatedIo::new(64);
    let mut scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    // Rx at byte 8: Head (INT) 8–9, Length 10, Ready bit 11.1, Value (DINT) 12–15.
    handle.set_input_bytes(8, &[0x34, 0x12, 5, 0b10]);
    handle.set_input_bytes(12, &100_000i32.to_le_bytes());
    scanner.scan();
    scanner.scan();
    let p = scanner.program();
    assert_eq!(int(p, "HEAD"), 0x1234);
    assert_eq!(int(p, "LENGTH"), 5);
    assert_eq!(int(p, "READY"), 1);
    assert_eq!(int(p, "VALUE"), 100_000);
    // Tx at byte 0.
    assert_eq!(handle.output_bytes(0, 2), 0x1235u16.to_le_bytes());
    assert_eq!(handle.output_bytes(2, 1), [7]);
    assert!(!handle.output_bit(3, 1));
    assert_eq!(handle.output_bytes(4, 4), 200_000i32.to_le_bytes());
    // The global Echo at byte 16 is copied out by the program too.
    assert_eq!(handle.output_bytes(16, 3), [0x34, 0x12, 5]);
    assert!(handle.output_bit(19, 1));
    assert_eq!(handle.output_bytes(20, 4), 100_000i32.to_le_bytes());
}

// UNION (Studio 0.999.246, runtime v0.63.0): every member shares the storage from byte 0,
// little-endian; through structures, arrays, a function block instance and a function's input.
const SOURCE_UNION: &str = "
TYPE Word32 : UNION
    Bits : DWORD := 16#3F800000;
    Value : REAL;
    Halves : ARRAY[1..2] OF WORD;
    Bytes : ARRAY[0..3] OF BYTE;
    Flag : BOOL;
END_UNION;
END_TYPE
TYPE Wide : UNION
    Number : LREAL;
    Raw : LWORD;
END_UNION;
END_TYPE
TYPE Slot : STRUCT
    Count : INT;
    Data : Word32;
END_STRUCT;
END_TYPE
FUNCTION_BLOCK Holder
VAR_INPUT
    Inner : Word32;
END_VAR
VAR_OUTPUT
    High : WORD;
END_VAR
High := Inner.Halves[2];
END_FUNCTION_BLOCK
FUNCTION LowByte : BYTE
VAR_INPUT
    W : Word32;
END_VAR
LowByte := W.Bytes[0];
END_FUNCTION
PROGRAM Check
VAR
    Start : REAL;
    Plain : Word32;
    Pi : Word32;
    Slots : ARRAY[0..2] OF Slot;
    H : Holder;
    W : Wide;
    I : INT := 2;
    PiBits : DWORD;
    PiHigh : WORD;
    ByteTwo : BYTE;
    FromSlot : REAL;
    SlotBits : DWORD;
    HolderHigh : WORD;
    Low : BYTE;
    IsSet : BOOL;
    WideRaw : LWORD;
END_VAR
Start := Plain.Value;
Pi.Value := 3.14159274;
PiBits := Pi.Bits;
PiHigh := Pi.Halves[2];
ByteTwo := Pi.Bytes[I];
Slots[I].Data.Bytes[3] := 16#40;
Slots[I].Data.Bytes[2] := 16#20;
FromSlot := Slots[I].Data.Value * 2.0;
SlotBits := Slots[I].Data.Bits;
H.Inner.Bits := 16#12345678;
H(Inner := H.Inner);
HolderHigh := H.High;
Low := LowByte(W := Pi);
Pi.Flag := TRUE;
IsSet := Pi.Bytes[0] = 1;
W.Number := 1.0;
WideRaw := W.Raw;
END_PROGRAM
CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#10ms, PRIORITY := 1);
PROGRAM Check_1 WITH MainTask : Check;
END_RESOURCE
END_CONFIGURATION
";

#[test]
fn a_union_shares_its_storage_between_its_members() {
    let Some(scanner) = run(SOURCE_UNION, 2) else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let p = scanner.program();
    let real = |name: &str| f32::from_le_bytes(bytes(p, name)[..4].try_into().unwrap());
    // The initial value of Bits is the storage's: 1.0 as REAL.
    assert_eq!(real("START"), 1.0);
    let pi = std::f32::consts::PI.to_bits();
    assert_eq!(int(p, "PIBITS") as u32, pi);
    assert_eq!(int(p, "PIHIGH") as u32, pi >> 16);
    assert_eq!(int(p, "BYTETWO") as u32, (pi >> 16) & 0xFF);
    // 16#4020_0000 is 2.5; the slot's other bytes come from Bits' initial value (0, 0).
    assert_eq!(int(p, "SLOTBITS") as u32, 0x4020_0000);
    assert_eq!(real("FROMSLOT"), 5.0);
    assert_eq!(int(p, "HOLDERHIGH"), 0x1234);
    assert_eq!(int(p, "LOW") as u32, pi & 0xFF);
    // TRUE writes 1 into byte 0.
    assert_eq!(int(p, "ISSET"), 1);
    assert_eq!(int(p, "WIDERAW") as u64, 1.0f64.to_bits());
    // The storage is what Watch sees.
    assert_eq!(bytes(p, "PI.PROCERIONUNION[0]"), [1]);
}

#[test]
fn what_a_union_member_cannot_do_is_an_error_with_its_line() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    let source = "TYPE U : UNION\n    A : DWORD;\n    S : STRING;\nEND_UNION;\nEND_TYPE\nPROGRAM Main\nVAR\n    V : U;\nEND_VAR\nV.A.3 := TRUE;\nEND_PROGRAM\n";
    std::fs::write(&path, source).unwrap();
    let error = match toolchain.build(&path, dir.path(), &TaskSettings::default()) {
        Ok(_) => panic!("the build should fail"),
        Err(error) => error.to_string(),
    };
    assert!(
        error.contains("3") && error.contains("member of a UNION"),
        "{error}"
    );
    assert!(
        error.contains("10") && error.contains("bit of a UNION member"),
        "{error}"
    );
}
