//! The profiler (runtime v0.90.0): a program built with `// procerion:profile` counts the calls
//! and the time of each POU, and the runtime offers them as variables.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::program::Program;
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
FUNCTION_BLOCK FB_Work
VAR_INPUT Rounds : DINT; END_VAR
VAR_OUTPUT Sum : LREAL; END_VAR
VAR I : DINT; END_VAR
METHOD Square : LREAL
VAR_INPUT X : LREAL; END_VAR
Square := X * X;
END_METHOD
IF Rounds <= 0 THEN
    RETURN;
END_IF;
Sum := 0.0;
FOR I := 1 TO Rounds DO
    Sum := Sum + Square(SQRT(DINT_TO_LREAL(I)));
END_FOR;
END_FUNCTION_BLOCK

FUNCTION Twice : DINT
VAR_INPUT X : DINT; END_VAR
Twice := X * 2;
END_FUNCTION

PROGRAM Main
VAR
    Heavy : FB_Work;
    Idle : FB_Work;
    Count : DINT;
END_VAR
Count := Twice(Count / 2 + 1);
Heavy(Rounds := 2000);
Idle(Rounds := 0);
END_PROGRAM

// procerion:profile
CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#10ms, PRIORITY := 0);
PROGRAM Main_1 WITH MainTask : Main;
END_RESOURCE
END_CONFIGURATION
";

fn number(value: &serde_json::Value) -> f64 {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
        .unwrap_or_else(|| panic!("not a number: {value}"))
}

#[test]
fn each_pou_is_counted_and_timed_and_the_counts_can_be_reset() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and a C++ compiler");
        return;
    };
    let dir = std::env::temp_dir().join(format!("procerion-profile-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Main.st"), SOURCE).unwrap();
    let built = toolchain
        .build(&dir.join("Main.st"), &dir, &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));

    // Studio sees the figures in the symbol table.
    let table = procerion_runtime::toolchain::symbol_table(&built.debug_map).unwrap();
    let has = |path: &str| table.symbols.iter().any(|s| s.path == path);
    assert!(has("PROCERION_PROFILE.FB_WORK.LAST_US"));
    assert!(has("PROCERION_PROFILE.FB_WORK.SQUARE.CALLS"));
    assert!(has("PROCERION_PROFILE.TWICE.MAX_US"));
    assert!(has("PROCERION_PROFILE.MAIN.AVG_SELF_US"));
    assert!(has("PROCERION_PROFILE.RESET"));

    let package = dir.join("program.prcpkg");
    procerion_runtime::bundle::write(
        &package,
        &procerion_runtime::bundle::current_target(),
        &built.library,
        &built.debug_map,
    )
    .unwrap();
    let field = |pou: &str, field: &str| format!("PROCERION_PROFILE.{pou}.{field}");
    let trace: Vec<String> = [
        field("MAIN", "CALLS"),
        field("MAIN", "LAST_US"),
        field("MAIN", "LAST_SELF_US"),
        field("FB_WORK", "CALLS"),
        field("FB_WORK", "LAST_CALLS"),
        field("FB_WORK", "LAST_US"),
        field("FB_WORK", "LAST_SELF_US"),
        field("FB_WORK", "MAX_US"),
        field("FB_WORK.SQUARE", "LAST_CALLS"),
        field("FB_WORK.SQUARE", "CALLS"),
        field("TWICE", "CALLS"),
        "Main_1.Count".to_owned(),
    ]
    .into();
    let result = procerion_runtime::test_run::run(&package, 10, 5, &trace).unwrap();
    assert!(result["fault"].is_null(), "{result}");
    let at = |path: &str, scan: usize| result["trace"][path][scan].clone();
    // The program still does what it did.
    assert_eq!(at("MAIN_1.COUNT", 4), 10);
    for scan in 0..5 {
        let runs = scan as u64 + 1;
        assert_eq!(number(&at(&field("MAIN", "CALLS"), scan)), runs as f64);
        // Two instances a scan; the one that returns early counts too.
        assert_eq!(
            number(&at(&field("FB_WORK", "CALLS"), scan)),
            (2 * runs) as f64
        );
        assert_eq!(number(&at(&field("FB_WORK", "LAST_CALLS"), scan)), 2.0);
        assert_eq!(
            number(&at(&field("FB_WORK.SQUARE", "LAST_CALLS"), scan)),
            2000.0
        );
        assert_eq!(
            number(&at(&field("FB_WORK.SQUARE", "CALLS"), scan)),
            (2000 * runs) as f64
        );
        assert_eq!(number(&at(&field("TWICE", "CALLS"), scan)), runs as f64);
        let main = number(&at(&field("MAIN", "LAST_US"), scan));
        let main_self = number(&at(&field("MAIN", "LAST_SELF_US"), scan));
        let work = number(&at(&field("FB_WORK", "LAST_US"), scan));
        let work_self = number(&at(&field("FB_WORK", "LAST_SELF_US"), scan));
        // The program's time holds the blocks it calls; its own time does not.
        assert!(
            work > 0.0 && main >= work,
            "scan {scan}: Main {main} µs, FB_Work {work} µs"
        );
        assert!(
            main_self <= main - work + 0.001,
            "scan {scan}: {main_self} of {main} µs"
        );
        assert!(
            work_self < work,
            "scan {scan}: the method calls are FB_Work's children"
        );
        assert!(number(&at(&field("FB_WORK", "MAX_US"), scan)) >= work / 2.0);
    }

    // The reset, as a write from Watch would do it.
    let library = dir.join("load").join(built.library.file_name().unwrap());
    std::fs::create_dir_all(library.parent().unwrap()).unwrap();
    std::fs::copy(&built.library, &library).unwrap();
    let mut program =
        procerion_runtime::native::NativeProgram::load(&library, &built.debug_map).unwrap();
    program.run_task(0);
    program.run_task(0);
    let calls = program
        .variable("PROCERION_PROFILE.MAIN.CALLS")
        .unwrap()
        .clone();
    assert_eq!(program.read(&calls), 2u64.to_le_bytes());
    let reset = program.variable("PROCERION_PROFILE.RESET").unwrap().clone();
    program.write(&reset, &[1]).unwrap();
    assert_eq!(program.read(&calls), 0u64.to_le_bytes());
    assert!(
        program.write(&calls, &[0; 8]).is_err(),
        "the figures cannot be written"
    );
    program.run_task(0);
    assert_eq!(program.read(&calls), 1u64.to_le_bytes());
}

#[test]
fn without_the_line_nothing_is_measured() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and a C++ compiler");
        return;
    };
    let dir = std::env::temp_dir().join(format!("procerion-profile-off-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("Main.st"),
        SOURCE.replace("// procerion:profile", ""),
    )
    .unwrap();
    let built = toolchain
        .build(&dir.join("Main.st"), &dir, &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let table = procerion_runtime::toolchain::symbol_table(&built.debug_map).unwrap();
    assert!(!table
        .symbols
        .iter()
        .any(|s| s.path.starts_with("PROCERION_PROFILE.")));
    let program =
        procerion_runtime::native::NativeProgram::load(&built.library, &built.debug_map).unwrap();
    assert!(program.variable("PROCERION_PROFILE.RESET").is_none());
}
