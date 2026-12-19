//! The energy price library (`libraries/energy-prices`): FB_PRICE_SERIES checks and approves a
//! series and FB_PRICE_OPTIMIZER plans charging in its cheapest periods, with fixed data written
//! into the program the way a data source writes it, and `UTC_SECONDS()` from the runtime's own
//! standard header.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::native::NativeProgram;
use procerion_runtime::program::Program;
use procerion_runtime::toolchain::{Cxx, TaskSettings, Toolchain};
use std::path::{Path, PathBuf};

const LIBRARY: [&str; 2] = [
    "../../libraries/energy-prices/0.1.0/FB_PRICE_SERIES.st",
    "../../libraries/energy-prices/0.1.0/FB_PRICE_OPTIMIZER.st",
];

const MAIN: &str = "PROGRAM Main
VAR
    Now : LINT;
    Clock : LINT;
    Prices : FB_PRICE_SERIES;
    Charging : FB_PRICE_OPTIMIZER;
    EnergyNeeded : REAL;
    Deadline : LINT;
    MaxPrice : REAL := 3.0E38;
    ChargeBelow : REAL := -3.0E38;
    ChargerOn : BOOL;
END_VAR
Clock := UTC_SECONDS();
Prices(Now := Now);
Charging(Series := Prices, Now := Now, Deadline := Deadline, EnergyNeeded := EnergyNeeded,
    Power := 10.0, MaxPrice := MaxPrice, ChargeBelow := ChargeBelow);
ChargerOn := Charging.Charge;
END_PROGRAM
";

/// 2026-12-09 00:00 UTC.
const MIDNIGHT: i64 = 1_796_774_400;
const HOUR: i64 = 3600;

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

    /// Writes a series as a data source does: each period's start, end and price, and the count.
    fn series(&mut self, periods: &[(i64, i64, f32)]) {
        for (i, (start, end, price)) in periods.iter().enumerate() {
            let n = i + 1;
            self.set_lint(&format!("MAININSTANCE.PRICES.STARTTIME[{n}]"), *start);
            self.set_lint(&format!("MAININSTANCE.PRICES.ENDTIME[{n}]"), *end);
            self.set_real(&format!("MAININSTANCE.PRICES.PRICE[{n}]"), *price);
        }
        self.set_dint("MAININSTANCE.PRICES.COUNT", periods.len() as i32);
    }

    fn at(&mut self, now: i64) {
        self.set_lint("MAININSTANCE.NOW", now);
        self.program.run_task(0);
    }

    fn plan(&self) -> Vec<bool> {
        (1..=self.dint("MAININSTANCE.PRICES.PERIODS"))
            .map(|n| self.flag(&format!("MAININSTANCE.CHARGING.PLAN[{n}]")))
            .collect()
    }
}

fn rig() -> Option<Rig> {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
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

/// Eight hours from midnight, one price each.
fn night() -> Vec<(i64, i64, f32)> {
    [1.20, 0.80, 0.50, -0.10, 0.60, 0.50, 1.50, 2.00]
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            let start = MIDNIGHT + i as i64 * HOUR;
            (start, start + HOUR, p)
        })
        .collect()
}

#[test]
fn a_series_is_checked_before_it_is_used_and_the_last_approved_one_stays() {
    let Some(mut rig) = rig() else { return };

    // The runtime's clock.
    rig.at(MIDNIGHT);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    assert!((rig.lint("MAININSTANCE.CLOCK") - now).abs() <= 5);

    // Nothing yet.
    assert!(!rig.flag("MAININSTANCE.PRICES.VALID"));
    assert_eq!(rig.dint("MAININSTANCE.PRICES.PERIODS"), 0);
    assert_eq!(rig.int("MAININSTANCE.CHARGING.ERRORID"), 1);

    rig.series(&night());
    rig.at(MIDNIGHT + 90 * 60);
    assert!(rig.flag("MAININSTANCE.PRICES.VALID"));
    assert!(!rig.flag("MAININSTANCE.PRICES.REJECTED"));
    assert_eq!(rig.dint("MAININSTANCE.PRICES.PERIODS"), 8);
    assert_eq!(rig.dint("MAININSTANCE.PRICES.REVISION"), 1);
    assert_eq!(rig.dint("MAININSTANCE.PRICES.CURRENT"), 2);
    rig.close("MAININSTANCE.PRICES.CURRENTPRICE", 0.80);
    rig.close("MAININSTANCE.PRICES.NEXTPRICE", 0.50);
    assert_eq!(
        rig.lint("MAININSTANCE.PRICES.COVEREDUNTIL"),
        MIDNIGHT + 8 * HOUR
    );
    rig.close("MAININSTANCE.PRICES.HOURSAHEAD", 6.5);
    rig.close("MAININSTANCE.PRICES.MINPRICE", -0.10);
    rig.close("MAININSTANCE.PRICES.MAXPRICE", 2.00);
    // Half an hour of 0.80, then the six hours from 02:00: (0.4 + 0.5 - 0.1 + 0.6 + 0.5 + 1.5 + 2.0) / 6.5.
    rig.close("MAININSTANCE.PRICES.MEANPRICE", 5.4 / 6.5);
    assert_eq!(rig.dint("MAININSTANCE.PRICES.GAPS"), 0);

    // The same series again is no new revision.
    rig.series(&night());
    rig.at(MIDNIGHT + 91 * 60);
    assert_eq!(rig.dint("MAININSTANCE.PRICES.REVISION"), 1);

    // Overlapping periods are refused; the approved series stays.
    let mut wrong = night();
    wrong[4].0 -= 60;
    rig.series(&wrong);
    rig.at(MIDNIGHT + 92 * 60);
    assert!(rig.flag("MAININSTANCE.PRICES.REJECTED"));
    assert_eq!(rig.int("MAININSTANCE.PRICES.ERRORID"), 3);
    assert_eq!(rig.dint("MAININSTANCE.PRICES.ERRORINDEX"), 5);
    assert!(rig.flag("MAININSTANCE.PRICES.VALID"));
    assert_eq!(rig.dint("MAININSTANCE.PRICES.REVISION"), 1);
    rig.close("MAININSTANCE.PRICES.CURRENTPRICE", 0.80);

    // A period that ends before it starts.
    let mut wrong = night();
    wrong[2].1 = wrong[2].0;
    rig.series(&wrong);
    rig.at(MIDNIGHT + 93 * 60);
    assert_eq!(rig.int("MAININSTANCE.PRICES.ERRORID"), 2);
    assert_eq!(rig.dint("MAININSTANCE.PRICES.ERRORINDEX"), 3);

    // A hole is allowed and counted; no price is known in it.
    let mut holed = night();
    holed.remove(3);
    rig.series(&holed);
    rig.at(MIDNIGHT + 3 * HOUR + 60);
    assert!(!rig.flag("MAININSTANCE.PRICES.REJECTED"));
    assert_eq!(rig.dint("MAININSTANCE.PRICES.REVISION"), 2);
    assert_eq!(rig.dint("MAININSTANCE.PRICES.GAPS"), 1);
    assert!(!rig.flag("MAININSTANCE.PRICES.VALID"));
    rig.close("MAININSTANCE.PRICES.NEXTPRICE", 0.60);

    // Old prices never pass for new ones: past the end the series is not valid.
    rig.series(&night());
    rig.at(MIDNIGHT + 8 * HOUR);
    assert!(!rig.flag("MAININSTANCE.PRICES.VALID"));
    rig.close("MAININSTANCE.PRICES.HOURSAHEAD", 0.0);
    assert_eq!(rig.int("MAININSTANCE.CHARGING.ERRORID"), 1);
}

#[test]
fn charging_is_planned_in_the_cheapest_periods_before_the_deadline() {
    let Some(mut rig) = rig() else { return };
    rig.series(&night());
    rig.set_real("MAININSTANCE.ENERGYNEEDED", 25.0);
    rig.set_lint("MAININSTANCE.DEADLINE", MIDNIGHT + 6 * HOUR);
    rig.at(MIDNIGHT + 30 * 60);

    // 10 kW: three hours give 30 kWh; the cheapest before 06:00 are -0.10, 0.50, 0.50 (the
    // earlier 0.50 first, then the later one), so 02:00, 03:00 and 05:00.
    assert_eq!(rig.int("MAININSTANCE.CHARGING.ERRORID"), 0);
    assert_eq!(
        rig.plan(),
        vec![false, false, true, true, false, true, false, false]
    );
    assert!(rig.flag("MAININSTANCE.CHARGING.FEASIBLE"));
    assert_eq!(rig.dint("MAININSTANCE.CHARGING.PLANNEDPERIODS"), 3);
    rig.close("MAININSTANCE.CHARGING.PLANNEDENERGY", 30.0);
    // 10 kWh at -0.10, 10 at 0.50 and the 5 still needed at 0.50.
    rig.close("MAININSTANCE.CHARGING.PLANNEDCOST", -1.0 + 5.0 + 2.5);
    rig.close("MAININSTANCE.CHARGING.THRESHOLD", 0.50);
    assert_eq!(
        rig.lint("MAININSTANCE.CHARGING.NEXTSTART"),
        MIDNIGHT + 2 * HOUR
    );
    assert!(!rig.flag("MAININSTANCE.CHARGERON"));

    rig.at(MIDNIGHT + 2 * HOUR + 10);
    assert!(rig.flag("MAININSTANCE.CHARGERON"));

    // Charging as planned: 30 minutes later 5 kWh are in; 20 kWh still needed, and the period
    // Now is in counts only from Now (half an hour, 5 kWh).
    rig.set_real("MAININSTANCE.ENERGYNEEDED", 20.0);
    rig.at(MIDNIGHT + 2 * HOUR + 30 * 60);
    assert_eq!(
        rig.plan(),
        vec![false, false, true, true, false, true, false, false]
    );
    rig.close("MAININSTANCE.CHARGING.PLANNEDENERGY", 25.0);

    // Too little time before the deadline.
    rig.set_real("MAININSTANCE.ENERGYNEEDED", 50.0);
    rig.at(MIDNIGHT + 3 * HOUR);
    assert!(!rig.flag("MAININSTANCE.CHARGING.FEASIBLE"));
    assert_eq!(
        rig.plan(),
        vec![false, false, false, true, true, true, false, false]
    );
    rig.close("MAININSTANCE.CHARGING.PLANNEDENERGY", 30.0);

    // A highest price, and always charging when the price is negative, even with nothing needed.
    rig.set_real("MAININSTANCE.ENERGYNEEDED", 0.0);
    rig.set_real("MAININSTANCE.CHARGEBELOW", 0.0);
    rig.set_real("MAININSTANCE.MAXPRICE", 0.55);
    rig.set_lint("MAININSTANCE.DEADLINE", 0);
    rig.at(MIDNIGHT + 30 * 60);
    assert_eq!(
        rig.plan(),
        vec![false, false, false, true, false, false, false, false]
    );
    rig.set_real("MAININSTANCE.ENERGYNEEDED", 40.0);
    rig.at(MIDNIGHT + 30 * 60 + 1);
    assert!(!rig.flag("MAININSTANCE.CHARGING.FEASIBLE"));
    assert_eq!(
        rig.plan(),
        vec![false, false, true, true, false, true, false, false]
    );

    // A deadline that has passed, and no power.
    rig.set_lint("MAININSTANCE.DEADLINE", MIDNIGHT);
    rig.at(MIDNIGHT + HOUR);
    assert_eq!(rig.int("MAININSTANCE.CHARGING.ERRORID"), 3);
    assert!(!rig.flag("MAININSTANCE.CHARGERON"));
}
