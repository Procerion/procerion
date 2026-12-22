//! The data series library (`libraries/data-series`): FB_TIME_SERIES checks and approves a
//! series, holds or interpolates its value, leaves out points without a value (NaN, as a data
//! source writes for null), and gives the figures over a window, with fixed data written into the
//! program the way a data source writes it.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::native::NativeProgram;
use procerion_runtime::program::Program;
use procerion_runtime::toolchain::{Cxx, TaskSettings, Toolchain};
use std::path::{Path, PathBuf};

const LIBRARY: [&str; 1] = ["../../libraries/data-series/0.1.0/FB_TIME_SERIES.st"];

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
    program: NativeProgram,
}

impl Rig {
    fn variable(&self, path: &str) -> procerion_runtime::program::Variable {
        self.program
            .variable(path)
            .unwrap_or_else(|| panic!("no variable {path}"))
            .clone()
    }

    fn read(&self, path: &str) -> Vec<u8> {
        self.program.read(&self.variable(path))
    }

    fn write(&mut self, path: &str, bytes: &[u8]) {
        let variable = self.variable(path);
        self.program.write(&variable, bytes).unwrap();
    }

    fn set_lint(&mut self, path: &str, value: i64) {
        self.write(path, &value.to_le_bytes());
    }

    fn set_dint(&mut self, path: &str, value: i32) {
        self.write(path, &value.to_le_bytes());
    }

    fn set_real(&mut self, path: &str, value: f32) {
        self.write(path, &value.to_le_bytes());
    }

    fn lint(&self, path: &str) -> i64 {
        i64::from_le_bytes(self.read(path)[..8].try_into().unwrap())
    }

    fn dint(&self, path: &str) -> i32 {
        i32::from_le_bytes(self.read(path)[..4].try_into().unwrap())
    }

    fn int(&self, path: &str) -> i16 {
        i16::from_le_bytes(self.read(path)[..2].try_into().unwrap())
    }

    fn real(&self, path: &str) -> f32 {
        f32::from_le_bytes(self.read(path)[..4].try_into().unwrap())
    }

    fn flag(&self, path: &str) -> bool {
        self.read(path)[0] != 0
    }

    fn close(&self, path: &str, expected: f32) {
        let value = self.real(path);
        assert!(
            (value - expected).abs() <= expected.abs() * 1e-5 + 1e-4,
            "{path} = {value}, expected {expected}"
        );
    }

    fn at(&mut self, now: i64) {
        self.set_lint("MAININSTANCE.NOW", now);
        self.program.run_task(0);
    }
}

fn rig() -> Option<Rig> {
    let Some(toolchain) = toolchain() else {
        eprintln!(
            "skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
        );
        return None;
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
    // Keep the build folder for the life of the test process (the library is loaded from it).
    std::mem::forget(dir);
    Some(Rig { program })
}

const MAIN: &str = "PROGRAM Main
VAR
    Now : LINT;
    Interpolate : BOOL;
    Hold : TIME;
    Ahead : TIME := T#2h;
    Window : TIME := T#3h;
    Series : FB_TIME_SERIES;
END_VAR
Series(Now := Now, Interpolate := Interpolate, Hold := Hold, Ahead := Ahead, Window := Window);
END_PROGRAM
";

/// 2026-12-22 00:00 UTC.
const MIDNIGHT: i64 = 1_797_897_600;
const HOUR: i64 = 3600;

impl Rig {
    /// Writes a series as a data source does: the times, the values and the count.
    fn series(&mut self, points: &[(i64, f32)]) {
        for (i, (time, value)) in points.iter().enumerate() {
            let n = i + 1;
            self.set_lint(&format!("MAININSTANCE.SERIES.TIMES[{n}]"), *time);
            self.set_real(&format!("MAININSTANCE.SERIES.VALUES[{n}]"), *value);
        }
        self.set_dint("MAININSTANCE.SERIES.COUNT", points.len() as i32);
    }

    fn set_time(&mut self, path: &str, ms: i64) {
        self.set_lint(path, ms * 1_000_000);
    }
}

/// A forecast as MET Norway gives it: hourly first, then a six-hour step; the third hour has no
/// value (null in the answer, NaN in the program).
fn forecast() -> Vec<(i64, f32)> {
    let mut points: Vec<(i64, f32)> = [1.0, 2.0, f32::NAN, 4.0, 5.0, 6.0]
        .iter()
        .enumerate()
        .map(|(i, &v)| (MIDNIGHT + i as i64 * HOUR, v))
        .collect();
    points.push((MIDNIGHT + 11 * HOUR, 10.0));
    points
}

#[test]
fn a_forecast_gives_its_value_now_ahead_and_over_a_window() {
    let Some(mut rig) = rig() else { return };
    rig.at(MIDNIGHT);
    assert!(!rig.flag("MAININSTANCE.SERIES.VALID"));
    assert_eq!(rig.dint("MAININSTANCE.SERIES.POINTS"), 0);

    rig.series(&forecast());
    rig.at(MIDNIGHT + 1800);
    assert_eq!(rig.dint("MAININSTANCE.SERIES.POINTS"), 7);
    assert_eq!(rig.dint("MAININSTANCE.SERIES.REVISION"), 1);
    assert!(rig.flag("MAININSTANCE.SERIES.VALID"));
    assert_eq!(rig.dint("MAININSTANCE.SERIES.CURRENT"), 1);
    assert!(rig.flag("MAININSTANCE.SERIES.HASVALUE"));
    rig.close("MAININSTANCE.SERIES.VALUE", 1.0);
    rig.close("MAININSTANCE.SERIES.NEXTVALUE", 2.0);
    // Two hours ahead is the hour without a value.
    assert!(!rig.flag("MAININSTANCE.SERIES.HASAHEAD"));
    // The last point holds as long as the step before it: six hours.
    assert_eq!(
        rig.lint("MAININSTANCE.SERIES.COVEREDUNTIL"),
        MIDNIGHT + 17 * HOUR
    );
    rig.close("MAININSTANCE.SERIES.HOURSAHEAD", 16.5);
    // [00:30, 03:30): half of hour 0, hour 1, hour 2 without a value, half of hour 3.
    assert_eq!(rig.dint("MAININSTANCE.SERIES.SAMPLES"), 3);
    rig.close("MAININSTANCE.SERIES.MINIMUM", 1.0);
    rig.close("MAININSTANCE.SERIES.MAXIMUM", 4.0);
    rig.close("MAININSTANCE.SERIES.SUM", 7.0);
    rig.close(
        "MAININSTANCE.SERIES.MEAN",
        (1800.0 + 2.0 * 3600.0 + 4.0 * 1800.0) / 7200.0,
    );

    // Interpolated: half-way between 1 and 2; one hour ahead between 2 and the missing one holds.
    rig.write("MAININSTANCE.INTERPOLATE", &[1]);
    rig.set_time("MAININSTANCE.AHEAD", 3_600_000);
    rig.at(MIDNIGHT + 1800);
    rig.close("MAININSTANCE.SERIES.VALUE", 1.5);
    assert!(rig.flag("MAININSTANCE.SERIES.HASAHEAD"));
    rig.close("MAININSTANCE.SERIES.VALUEAHEAD", 2.0);
    rig.at(MIDNIGHT + 4 * HOUR + 1800);
    rig.close("MAININSTANCE.SERIES.VALUE", 5.5);

    // The same series again is no new revision, also with its NaN.
    rig.series(&forecast());
    rig.at(MIDNIGHT + 8 * HOUR);
    assert_eq!(rig.dint("MAININSTANCE.SERIES.REVISION"), 1);
    // Between the last hourly point and the six-hour point: 6 → 10 over six hours.
    rig.close("MAININSTANCE.SERIES.VALUE", 6.0 + (10.0 - 6.0) * 3.0 / 6.0);

    // The last point, then the end of the series.
    rig.at(MIDNIGHT + 16 * HOUR);
    assert!(rig.flag("MAININSTANCE.SERIES.VALID"));
    rig.close("MAININSTANCE.SERIES.VALUE", 10.0);
    rig.at(MIDNIGHT + 17 * HOUR);
    assert!(!rig.flag("MAININSTANCE.SERIES.VALID"));
    assert!(!rig.flag("MAININSTANCE.SERIES.HASVALUE"));
    assert_eq!(rig.dint("MAININSTANCE.SERIES.SAMPLES"), 0);

    // A hold of its own.
    rig.set_time("MAININSTANCE.HOLD", 3_600_000);
    rig.at(MIDNIGHT + 11 * HOUR + 1800);
    assert_eq!(
        rig.lint("MAININSTANCE.SERIES.COVEREDUNTIL"),
        MIDNIGHT + 12 * HOUR
    );
    assert!(rig.flag("MAININSTANCE.SERIES.VALID"));
}

#[test]
fn a_series_out_of_order_is_refused_and_the_last_one_stays() {
    let Some(mut rig) = rig() else { return };
    rig.series(&forecast());
    rig.at(MIDNIGHT + 1800);
    assert_eq!(rig.dint("MAININSTANCE.SERIES.REVISION"), 1);

    let mut wrong = forecast();
    wrong[3].0 = wrong[2].0;
    rig.series(&wrong);
    rig.at(MIDNIGHT + 1800);
    assert!(rig.flag("MAININSTANCE.SERIES.REJECTED"));
    assert_eq!(rig.int("MAININSTANCE.SERIES.ERRORID"), 2);
    assert_eq!(rig.dint("MAININSTANCE.SERIES.ERRORINDEX"), 4);
    assert_eq!(rig.dint("MAININSTANCE.SERIES.REVISION"), 1);
    assert!(rig.flag("MAININSTANCE.SERIES.VALID"));
    rig.close("MAININSTANCE.SERIES.VALUE", 1.0);

    // No answer yet keeps it too; a good new one replaces it.
    rig.set_dint("MAININSTANCE.SERIES.COUNT", 0);
    rig.at(MIDNIGHT + 1800);
    assert!(!rig.flag("MAININSTANCE.SERIES.REJECTED"));
    assert_eq!(rig.dint("MAININSTANCE.SERIES.POINTS"), 7);
    rig.series(&[(MIDNIGHT, 20.0), (MIDNIGHT + HOUR, 30.0)]);
    rig.at(MIDNIGHT + 1800);
    assert_eq!(rig.dint("MAININSTANCE.SERIES.POINTS"), 2);
    assert_eq!(rig.dint("MAININSTANCE.SERIES.REVISION"), 2);
    rig.close("MAININSTANCE.SERIES.VALUE", 20.0);
    assert_eq!(rig.real("MAININSTANCE.SERIES.POINTVALUE[3]"), 0.0);
}
