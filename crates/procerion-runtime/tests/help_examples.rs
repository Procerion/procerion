//! Every example in the help (`crates/help/content/examples`) builds with STruC++ and a C++
//! compiler exactly as it stands, and runs a few scans. Examples without a `PROGRAM Main` (a
//! function, a function block) get an empty one beside them, as in a project.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::io::SimulatedIo;
use procerion_runtime::native::NativeProgram;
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

/// What the help pages say the examples compute, checked after 20 scans:
/// (example, variable, type, value).
const EXPECTED: &[(&str, &str, &str, f64)] = &[
    // REAL_TO_INT rounds (49.998 -> 50), it does not truncate.
    ("CONVERSION", "ROUNDED", "INT", 50.0),
    ("CONVERSION", "TOTAL", "DINT", 16_383_000.0),
    ("MATH", "HYPOTENUSE", "REAL", 5.0),
    ("MATH", "DISTANCE", "REAL", 1.0),
    ("MATH", "CUBE", "REAL", 27.0),
    ("MATH", "ANGLE", "REAL", 0.927_295),
    ("MATH", "REMAINDER", "INT", 2.0),
    ("SELECTION", "SETPOINT", "REAL", 30.0),
    ("SELECTION", "HIGHEST", "REAL", 23.5),
    ("SELECTION", "LOWEST", "REAL", 21.0),
    // SEL: the FALSE value comes first.
    ("SELECTION", "SPEED", "REAL", 50.0),
    // MUX counts from 0.
    ("SELECTION", "CHOICE", "INT", 20.0),
    // Runtime v0.32.1: dates, byte order and checks. 2025-05-22 was a Thursday (0 is Sunday).
    ("DATE_TIME", "WEEKDAY", "INT", 4.0),
    ("DATE_TIME", "YEAR", "INT", 2025.0),
    ("DATE_TIME", "MONTH", "INT", 5.0),
    ("DATE_TIME", "DAYOFMONTH", "INT", 22.0),
    ("DATE_TIME", "SECONDS", "DINT", 90.0),
    // On a little-endian machine (the PC and the PFC200) the bytes turn round.
    ("STRING_BYTES", "FIRSTBYTE", "INT", 72.0),
    ("STRING_BYTES", "REPLYLENGTH", "INT", 5.0),
    ("BYTE_ORDER", "TOSEND", "DINT", 67_305_985.0),
    ("BYTE_ORDER", "RECEIVED", "DINT", 16_909_060.0),
    ("BYTE_ORDER", "LEVELOK", "BOOL", 1.0),
    ("BYTE_ORDER", "CODEOK", "BOOL", 1.0),
    ("OPERATORS", "ALARM", "BOOL", 1.0),
    ("OPERATORS", "FLASHING", "BOOL", 1.0),
    ("OPERATORS", "CHANGED", "BOOL", 0.0),
    ("BITS", "SHIFTED", "WORD", 12.0),
    ("BITS", "HIGHBYTE", "BYTE", 0.0),
    ("BITS", "ROTATED", "BYTE", 3.0),
    ("BITS", "MASKED", "WORD", 0.0),
    ("STRINGS", "LENGTH", "INT", 9.0),
    // FIND counts from 1: 'P1' starts at character 6 of 'Pump P101'.
    ("STRINGS", "POSITION", "INT", 6.0),
    ("IF", "HEATING", "BOOL", 1.0),
    ("LOOPS", "FOUND", "INT", 5.0),
    ("LOOPS", "I", "INT", 8.0),
    ("ARRAY", "AVERAGE", "REAL", 20.625),
    // Object-oriented ST (Studio 0.999.182, STruC++ 0.8.1 and the rewrite of the 2025 forms).
    ("INTERFACE", "STARTED", "INT", 2.0),
    ("INTERFACE", "FIRSTISPUMP", "BOOL", 1.0),
    ("INTERFACE", "SECONDISPUMP", "BOOL", 0.0),
    ("METHOD", "NORMALOPENING", "REAL", 100.0),
    ("METHOD", "SLOWOPENING", "REAL", 80.0),
    ("PROPERTY", "SHOWN", "REAL", 96.0),
    ("PROPERTY", "ALARM", "BOOL", 1.0),
    ("CLASS", "TOTAL", "INT", 5.0),
    ("NAMESPACE", "INTANK", "REAL", 5.0),
    ("NAMESPACE", "INSILO", "REAL", 20.0),
    ("SFC_TEXT", "FILLED", "INT", 3.0),
    ("SFC_TEXT", "FULL", "BOOL", 1.0),
    ("SFC_TEXT", "PUMP", "BOOL", 0.0),
    ("UNION", "TEMPERATURE", "REAL", 20.5),
    ("UNION", "UPPER", "WORD", 16256.0),
];

fn value(program: &dyn procerion_runtime::program::Program, name: &str, kind: &str) -> Option<f64> {
    let variable = program.variable(&format!("MAININSTANCE.{name}"))?;
    let bytes = program.read(variable);
    Some(match kind {
        "BOOL" | "BYTE" => f64::from(bytes[0]),
        "INT" => f64::from(i16::from_le_bytes(bytes[..2].try_into().ok()?)),
        "WORD" => f64::from(u16::from_le_bytes(bytes[..2].try_into().ok()?)),
        "DINT" => f64::from(i32::from_le_bytes(bytes[..4].try_into().ok()?)),
        "REAL" => f64::from(f32::from_le_bytes(bytes[..4].try_into().ok()?)),
        _ => return None,
    })
}

#[test]
fn every_help_example_builds_and_runs() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let only = std::env::var("PROCERION_HELP_EXAMPLE").ok();
    let mut failures = Vec::new();
    for name in procerion_help::example_names() {
        if only.as_deref().is_some_and(|o| o != name) {
            continue;
        }
        let example = procerion_help::example(name).unwrap();
        let mut source = example.source.to_string();
        if !source.to_ascii_uppercase().contains("PROGRAM MAIN") {
            source.push_str("\nPROGRAM Main\nVAR\n    Unused : BOOL;\nEND_VAR\nUnused := NOT Unused;\nEND_PROGRAM\n");
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Main.st");
        std::fs::write(&path, &source).unwrap();
        match toolchain.build(&path, dir.path(), &TaskSettings::default()) {
            Ok(built) => {
                let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
                let (io, _handle) = SimulatedIo::new(64);
                let mut scanner =
                    Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
                for _ in 0..20 {
                    scanner.scan();
                }
                for (_, variable, kind, expected) in EXPECTED.iter().filter(|e| e.0 == name) {
                    match value(scanner.program(), variable, kind) {
                        Some(actual) if (actual - expected).abs() < 1e-4 => {}
                        actual => failures.push(format!(
                            "{name}: {variable} is {actual:?}, the help says {expected}"
                        )),
                    }
                }
                eprintln!("{name}: ok");
            }
            Err(error) => failures.push(format!("{name}: {error}")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
