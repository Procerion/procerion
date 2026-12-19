//! Object-oriented ST and the newer language elements STruC++ 0.8.1 takes (Studio 0.999.176):
//! a variable of an interface type holding different function blocks, a method called through a
//! dereferenced reference (`r^.Run()`), an enumeration with values, `CONTINUE`, `STRING[n]` and
//! (0.999.177) a property of an interface,
//! run in a real program.
//!
//! Needs the tools like `tests/strucpp.rs` (with `PROCERION_COMPILER` pointing at STruC++ 0.8.1),
//! so it is skipped unless `PROCERION_COMPILER` and `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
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

fn version(toolchain: &Toolchain) -> String {
    let package = std::fs::read_to_string(toolchain.strucpp.join("package.json")).unwrap();
    let start = package.find("\"version\"").unwrap();
    package[start..].split('"').nth(3).unwrap().to_string()
}

const SOURCE: &str = "
TYPE Mode : (Off := 0, Slow := 10, Fast := 20); END_TYPE

INTERFACE IMotor
METHOD Run : INT
VAR_INPUT Speed : INT; END_VAR
END_METHOD
PROPERTY Limit : INT
GET
END_GET
SET
END_SET
END_PROPERTY
END_INTERFACE

FUNCTION_BLOCK Pump IMPLEMENTS IMotor
VAR_OUTPUT Running : INT; END_VAR
VAR Stored : INT; END_VAR
PROPERTY PUBLIC Limit : INT
GET
Limit := Stored;
END_GET
SET
Stored := Limit;
END_SET
END_PROPERTY
METHOD PUBLIC Run : INT
VAR_INPUT Speed : INT; END_VAR
Running := Speed;
Run := Speed * 2;
END_METHOD
END_FUNCTION_BLOCK

FUNCTION_BLOCK Fan IMPLEMENTS IMotor
VAR_OUTPUT Running : INT; END_VAR
VAR Stored : INT; END_VAR
PROPERTY PUBLIC Limit : INT
GET
Limit := Stored;
END_GET
SET
Stored := Limit * 10;
END_SET
END_PROPERTY
METHOD PUBLIC Run : INT
VAR_INPUT Speed : INT; END_VAR
Running := Speed + 100;
Run := Speed * 3;
END_METHOD
END_FUNCTION_BLOCK

PROGRAM Check
VAR
    P : Pump;
    F : Fan;
    Motor : IMotor;
    R : REF_TO Pump;
    FromPump, FromFan, FromRef : INT;
    PumpRunning, FanRunning : INT;
    Speed : Mode := Mode#Fast;
    SpeedValue : INT;
    Odd : INT;
    I : INT;
    Name : STRING[8];
    NameLen : INT;
    PumpLimit, FanLimit : INT;
END_VAR
Motor := P;
FromPump := Motor.Run(Speed := 5);
Motor.Limit := 4;
PumpLimit := Motor.Limit;
Motor := F;
FromFan := Motor.Run(Speed := 5);
Motor.Limit := 4;
FanLimit := Motor.Limit;
R := REF(P);
FromRef := R^.Run(Speed := 7);
PumpRunning := P.Running;
FanRunning := F.Running;
SpeedValue := Mode_TO_INT(Speed);
Odd := 0;
FOR I := 1 TO 9 DO
    IF I MOD 2 = 0 THEN
        CONTINUE;
    END_IF;
    Odd := Odd + I;
END_FOR;
Name := 'Procerion runtime';
NameLen := LEN(Name);
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#10ms, PRIORITY := 1);
PROGRAM Check_1 WITH MainTask : Check;
END_RESOURCE
END_CONFIGURATION
";

fn int(program: &dyn Program, name: &str) -> i64 {
    let variable = program
        .variable(&format!("CHECK_1.{name}"))
        .unwrap_or_else(|| panic!("no variable {name}"));
    let b = program.read(variable);
    match b.len() {
        1 => i64::from(b[0] as i8),
        2 => i64::from(i16::from_le_bytes([b[0], b[1]])),
        4 => i64::from(i32::from_le_bytes(b[..4].try_into().unwrap())),
        _ => i64::from_le_bytes(b[..8].try_into().unwrap()),
    }
}

#[test]
fn interface_variables_references_and_newer_statements_run() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    if version(&toolchain) == "0.7.0" {
        eprintln!("skipped: STruC++ 0.7.0 takes neither interface variables nor r^.Run()");
        return;
    }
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
    // The interface variable calls the block it holds.
    assert_eq!(int(p, "FROMPUMP"), 10);
    assert_eq!(int(p, "FROMFAN"), 15);
    // A property of the interface goes to the block's own GET and SET (Studio 0.999.177).
    assert_eq!(int(p, "PUMPLIMIT"), 4);
    assert_eq!(int(p, "FANLIMIT"), 40);
    // Through the reference the same pump runs again, with the new speed.
    assert_eq!(int(p, "FROMREF"), 14);
    assert_eq!(int(p, "PUMPRUNNING"), 7);
    assert_eq!(int(p, "FANRUNNING"), 105);
    // An enumeration value keeps its given number.
    assert_eq!(int(p, "SPEEDVALUE"), 20);
    // CONTINUE skips the even numbers: 1 + 3 + 5 + 7 + 9.
    assert_eq!(int(p, "ODD"), 25);
    // STRING[8] keeps eight characters.
    assert_eq!(int(p, "NAMELEN"), 8);
}
