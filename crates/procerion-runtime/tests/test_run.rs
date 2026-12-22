//! A test run (runtime v0.89.0): the program sees an exact cycle whatever the scans really take,
//! and every scan's values come back.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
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
PROGRAM Bench
VAR
    Start : BOOL;
    Timer : TON;
    Count : DINT;
    Level : REAL;
    Divisor : INT;
    Result : INT;
END_VAR
Count := Count + 1;
Start := Count >= 3;
Timer(IN := Start, PT := T#50ms);
Level := Level + 0.5;
IF Count = 15 THEN
    Divisor := 0;
    Result := 10 / Divisor;
END_IF;
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#10ms, PRIORITY := 0);
PROGRAM Bench_1 WITH MainTask : Bench;
END_RESOURCE
END_CONFIGURATION
";

#[test]
fn a_test_run_has_an_exact_clock_and_gives_every_scan() {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and a C++ compiler");
        return;
    };
    let dir = std::env::temp_dir().join(format!("procerion-test-run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Main.st"), SOURCE).unwrap();
    let built = toolchain
        .build(&dir.join("Main.st"), &dir, &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let package = dir.join("program.prcpkg");
    procerion_runtime::bundle::write(
        &package,
        &procerion_runtime::bundle::current_target(),
        &built.library,
        &built.debug_map,
    )
    .unwrap();
    let trace = [
        "Bench_1.Count".to_owned(),
        "BENCH_1.TIMER.Q".to_owned(),
        "Bench_1.Level".to_owned(),
    ];
    let result = procerion_runtime::test_run::run(&package, 10, 12, &trace).unwrap();
    assert_eq!(result["scans"], 12);
    assert!(result["fault"].is_null(), "{result}");
    assert_eq!(
        result["trace"]["BENCH_1.COUNT"],
        serde_json::json!([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12])
    );
    // Start at scan 3 (20 ms): the timer is done 50 ms later, at scan 8 (70 ms), however long
    // the scans really took on this computer.
    let q: Vec<bool> = result["trace"]["BENCH_1.TIMER.Q"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_bool().unwrap())
        .collect();
    assert_eq!(q.iter().position(|q| *q), Some(7), "{q:?}");
    assert_eq!(result["trace"]["BENCH_1.LEVEL"][3], serde_json::json!(2.0));
    // With a 5 ms base cycle the 10 ms task runs every other scan.
    let result = procerion_runtime::test_run::run(&package, 5, 6, &trace).unwrap();
    assert_eq!(
        result["trace"]["BENCH_1.COUNT"],
        serde_json::json!([1, 1, 2, 2, 3, 3])
    );
    // A fault in the program ends the run at its scan, with the values of the scans before.
    let result = procerion_runtime::test_run::run(&package, 10, 20, &trace).unwrap();
    assert_eq!(result["scans"], 15);
    assert!(
        result["fault"].as_str().is_some_and(|f| !f.is_empty()),
        "{result}"
    );
    assert_eq!(
        result["trace"]["BENCH_1.COUNT"].as_array().unwrap().len(),
        14
    );
    let error =
        procerion_runtime::test_run::run(&package, 10, 3, &["Bench_1.Nothing".into()]).unwrap_err();
    assert!(error.contains("Bench_1.Nothing"), "{error}");
    let _ = std::fs::remove_dir_all(&dir);
}
