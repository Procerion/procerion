//! A simulation (runtime v0.96.0): values written at given times, others recorded, on an exact
//! clock.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::simulate::{run, Setup};
use procerion_runtime::toolchain::{Cxx, TaskSettings, Toolchain};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const SOURCE: &str = "
TYPE ST_Plant : STRUCT Level : REAL := 1.0; Open : BOOL; END_STRUCT END_TYPE

VAR_GLOBAL
    Total : INT;
    Plant : ST_Plant;
END_VAR

PROGRAM Tank
VAR
    Valve AT %IX0.0 : BOOL;
    Inflow : REAL := 1.0;
    Level : REAL;
    High : BOOL;
    Delay : TON;
    Text : STRING[20] := 'filling';
    Pulse : BOOL;
    Count : INT;
    Clock : LINT;
    Divisor : INT := 1;
END_VAR
Count := Count + 1;
Pulse := Count = 5;
IF Valve THEN Level := Level + Inflow; END_IF;
Delay(IN := Level > 10.0, PT := T#1s);
High := Delay.Q;
IF High THEN Text := 'full'; END_IF;
Clock := UTC_SECONDS();
Total := Count;
Count := Count / Divisor;
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#100ms, PRIORITY := 0);
PROGRAM Tank_1 WITH MainTask : Tank;
END_RESOURCE
END_CONFIGURATION
";

fn setup(value: Value) -> Setup {
    serde_json::from_value(value).unwrap()
}

#[test]
fn values_are_written_and_recorded_on_the_simulated_clock() {
    let (Some(strucpp), Some(cxx)) = (
        std::env::var_os("PROCERION_COMPILER"),
        Cxx::from_environment(),
    ) else {
        eprintln!("skipped: set PROCERION_COMPILER and a C++ compiler");
        return;
    };
    let toolchain = Toolchain {
        node: "node".into(),
        strucpp: PathBuf::from(strucpp),
        scripts: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts"),
        cxx,
    };
    let dir = std::env::temp_dir().join(format!("procerion-simulate-{}", std::process::id()));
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

    // The input opens at 1 s (scan 10), held against the I/O; the inflow doubles at 1.5 s.
    let ran = run(
        &package,
        &setup(json!({
            "cycle_ms": 100, "scans": 40, "every": 10, "utc": 1000,
            "record": ["Tank_1.Level", "Tank_1.Pulse"],
            "watch": ["Tank_1.High", "Tank_1.Text", "TANK_1.CLOCK"],
            "writes": [
                { "at_ms": 1500, "path": "Tank_1.Inflow", "value": 2.0 },
                { "at_ms": 1000, "path": "Tank_1.Valve", "kind": "force", "value": true },
                { "at_ms": 3000, "path": "Tank_1.Valve", "kind": "release" },
            ],
        })),
    )
    .unwrap();
    assert_eq!((&ran["scans"], &ran["samples"]), (&json!(40), &json!(4)));
    // Scans 0, 10, 20 and 30: 1 at 1 s; 5 × 1 and 6 × 2 at 2 s; and 25 + 10 − 0 when released.
    assert_eq!(
        ran["record"]["TANK_1.LEVEL"],
        json!({ "values": [0.0, 1.0, 17.0, 35.0], "min": 0.0, "max": 35.0 })
    );
    // The pulse of one scan falls between the samples, and is seen in the maximum.
    assert_eq!(
        ran["record"]["TANK_1.PULSE"],
        json!({ "values": [0.0, 0.0, 0.0, 0.0], "min": 0.0, "max": 1.0 })
    );
    // Above 10 at 1.7 s (5 + 3 × 2), and high 1 s later.
    assert_eq!(
        ran["watch"]["TANK_1.HIGH"],
        json!({ "count": 1, "changes": [[0, false], [2700, true]] })
    );
    assert_eq!(
        ran["watch"]["TANK_1.TEXT"]["changes"],
        json!([[0, "filling"], [2700, "full"]])
    );
    let clock = &ran["watch"]["TANK_1.CLOCK"];
    assert_eq!(clock["count"], 3);
    assert_eq!(clock["changes"][3][0], 3000);

    // A recording from 2 s on: the same scans run, only what comes after is kept. The variables of
    // a global list, a structure among them, are read and written like the program's own.
    let ran = run(
        &package,
        &setup(json!({
            "cycle_ms": 100, "scans": 40, "every": 10, "record_from": 20,
            "record": ["Tank_1.Count", "Total", "Plant.Level"],
            "writes": [{ "at_ms": 2500, "path": "Plant.Level", "value": 5.0 }],
        })),
    )
    .unwrap();
    assert_eq!((&ran["scans"], &ran["samples"]), (&json!(40), &json!(2)));
    assert_eq!(ran["record"]["TANK_1.COUNT"]["values"], json!([21.0, 31.0]));
    assert_eq!(ran["record"]["TOTAL"]["values"], json!([21.0, 31.0]));
    assert_eq!(ran["record"]["PLANT.LEVEL"]["values"], json!([1.0, 5.0]));

    // A fault ends the run where it was.
    let ran = run(
        &package,
        &setup(json!({
            "cycle_ms": 100, "scans": 40, "record": ["Tank_1.Level"],
            "writes": [{ "at_ms": 500, "path": "Tank_1.Divisor", "value": 0 }],
        })),
    )
    .unwrap();
    assert_eq!((&ran["scans"], &ran["samples"]), (&json!(6), &json!(5)));
    assert!(ran["fault"].as_str().is_some_and(|f| !f.is_empty()));

    // Many scans are fast, and mistakes are told by name.
    let ran = run(
        &package,
        &setup(json!({ "cycle_ms": 100, "scans": 864_000, "every": 864 })),
    )
    .unwrap();
    assert_eq!(ran["scans"], 864_000);
    for (value, told) in [
        (json!({ "record": ["Tank_1.Lvl"] }), "Tank_1.Lvl"),
        (json!({ "record": ["Tank_1.Text"] }), "watch it instead"),
        (
            json!({ "writes": [{ "at_ms": 0, "path": "Tank_1.Count", "value": "x" }] }),
            "Tank_1.Count",
        ),
    ] {
        let mut value = value;
        value["cycle_ms"] = json!(100);
        value["scans"] = json!(1);
        let error = run(&package, &setup(value)).unwrap_err();
        assert!(error.contains(told), "{error}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
