//! The EV charging library (`libraries/energy-ev`): FB_EV_POWER_ALLOCATION shares what the grid
//! connection has left between chargers, by priority, with each one's minimum and maximum, a
//! restart delay and a fallback when the meter value is missing.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::native::NativeProgram;
use procerion_runtime::program::Program;
use procerion_runtime::toolchain::{Cxx, TaskSettings, Toolchain};
use std::path::{Path, PathBuf};

const LIBRARY: &str = "../../libraries/energy-ev/0.1.0/FB_EV_POWER_ALLOCATION.st";

const MAIN: &str = "PROGRAM Main
VAR
    Chargers : FB_EV_POWER_ALLOCATION;
    Enable : BOOL := TRUE;
    Limit : REAL;
    Grid : REAL;
    GridOk : BOOL := TRUE;
    Fallback : REAL;
    Count : INT;
    Connected : ARRAY[1..8] OF BOOL;
    ChargerKW : ARRAY[1..8] OF REAL;
    Phases : ARRAY[1..8] OF INT;
    MinA : ARRAY[1..8] OF REAL;
    MaxA : ARRAY[1..8] OF REAL;
    Prio : ARRAY[1..8] OF INT;
END_VAR
Chargers(Enable := Enable, GridLimitKW := Limit, GridPowerKW := Grid, GridValid := GridOk,
         FallbackKW := Fallback, Count := Count, Connected := Connected, ChargerKW := ChargerKW,
         Phases := Phases, MinCurrentA := MinA, MaxCurrentA := MaxA, Priority := Prio,
         RestartDelay := T#60s, CycleTime := T#100ms);
END_PROGRAM
";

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
        let path = format!("MAININSTANCE.{path}");
        self.program
            .variable(&path)
            .unwrap_or_else(|| panic!("no variable {path}"))
            .clone()
    }

    fn write(&mut self, path: &str, bytes: &[u8]) {
        let variable = self.variable(path);
        self.program.write(&variable, bytes).unwrap();
    }

    fn set_real(&mut self, path: &str, value: f32) {
        self.write(path, &value.to_le_bytes());
    }

    fn set_int(&mut self, path: &str, value: i16) {
        self.write(path, &value.to_le_bytes());
    }

    fn set_flag(&mut self, path: &str, value: bool) {
        self.write(path, &[u8::from(value)]);
    }

    fn read(&self, path: &str) -> Vec<u8> {
        self.program.read(&self.variable(path))
    }

    fn real(&self, path: &str) -> f32 {
        f32::from_le_bytes(self.read(path)[..4].try_into().unwrap())
    }

    fn int(&self, path: &str) -> i16 {
        i16::from_le_bytes(self.read(path)[..2].try_into().unwrap())
    }

    fn flag(&self, path: &str) -> bool {
        self.read(path)[0] != 0
    }

    fn close(&self, path: &str, expected: f32) {
        let value = self.real(path);
        assert!(
            (value - expected).abs() <= expected.abs() * 1e-4 + 1e-3,
            "{path} = {value}, expected {expected}"
        );
    }

    fn run(&mut self) {
        self.program.run_task(0);
    }

    /// A charger: phases, minimum and maximum current, connected.
    fn charger(&mut self, n: usize, phases: i16, min: f32, max: f32, connected: bool) {
        self.set_int(&format!("PHASES[{n}]"), phases);
        self.set_real(&format!("MINA[{n}]"), min);
        self.set_real(&format!("MAXA[{n}]"), max);
        self.set_flag(&format!("CONNECTED[{n}]"), connected);
    }

    fn current(&self, n: usize) -> f32 {
        self.real(&format!("CHARGERS.CURRENTA[{n}]"))
    }

    fn charging(&self, n: usize) -> bool {
        self.flag(&format!("CHARGERS.CHARGING[{n}]"))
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
    let mut source =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(LIBRARY)).unwrap();
    source.push('\n');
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

/// 6 A and 16 A on three phases of 230 V, in kW.
const MIN3: f32 = 6.0 * 690.0 / 1000.0;
const MAX3: f32 = 16.0 * 690.0 / 1000.0;

#[test]
fn the_power_left_is_shared_by_priority_between_each_chargers_minimum_and_maximum() {
    let Some(mut rig) = rig() else { return };

    // Two 3-phase chargers with the defaults (6-16 A), 20 kW of other load under a 40 kW limit:
    // 20 kW for the chargers, 10 kW each.
    rig.set_real("LIMIT", 40.0);
    rig.set_real("GRID", 20.0);
    rig.set_int("COUNT", 2);
    rig.charger(1, 0, 0.0, 0.0, true);
    rig.charger(2, 0, 0.0, 0.0, true);
    rig.run();
    assert!(rig.flag("CHARGERS.VALID"));
    rig.close("CHARGERS.AVAILABLEKW", 20.0);
    rig.close("CHARGERS.POWERKW[1]", 10.0);
    rig.close("CHARGERS.POWERKW[2]", 10.0);
    rig.close("CHARGERS.CURRENTA[1]", 10_000.0 / 690.0);
    rig.close("CHARGERS.SPAREKW", 0.0);

    // The chargers' own draw is part of the grid import: 30 kW measured of which 10 kW is
    // charger 1 leaves the same 20 kW.
    rig.set_real("GRID", 30.0);
    rig.set_real("CHARGERKW[1]", 10.0);
    rig.run();
    rig.close("CHARGERS.OTHERLOADKW", 20.0);
    rig.close("CHARGERS.AVAILABLEKW", 20.0);
    rig.set_real("CHARGERKW[1]", 0.0);

    // Plenty: each at its maximum, the rest spare.
    rig.set_real("GRID", 10.0);
    rig.run();
    rig.close("CHARGERS.CURRENTA[1]", 16.0);
    rig.close("CHARGERS.CURRENTA[2]", 16.0);
    rig.close("CHARGERS.SPAREKW", 30.0 - 2.0 * MAX3);

    // Tight: only one minimum fits; charger 1 (lower number) keeps charging with all of it.
    rig.set_real("GRID", 34.0);
    rig.run();
    assert!(rig.charging(1));
    assert!(!rig.charging(2));
    rig.close("CHARGERS.POWERKW[1]", 6.0);
    assert_eq!(rig.current(2), 0.0);
    assert_eq!(rig.int("CHARGERS.WAITING"), 1);

    // Nothing fits: both paused.
    rig.set_real("GRID", 37.0);
    rig.run();
    assert!(!rig.charging(1) && !rig.charging(2));
    assert_eq!(rig.int("CHARGERS.WAITING"), 2);
}

#[test]
fn a_paused_charger_waits_before_it_starts_again_and_a_new_car_does_not() {
    let Some(mut rig) = rig() else { return };
    rig.set_real("LIMIT", 40.0);
    rig.set_real("GRID", 34.0);
    rig.set_int("COUNT", 2);
    rig.charger(1, 3, 6.0, 16.0, true);
    rig.charger(2, 3, 6.0, 16.0, true);
    rig.run();
    assert!(rig.charging(1) && !rig.charging(2));

    // Charger 2 gets a higher priority: it takes the power, charger 1 is paused.
    rig.set_int("PRIO[2]", -1);
    rig.run();
    assert!(!rig.charging(1) && rig.charging(2));

    // Room for both again, but charger 1 waits the restart delay (60 s at 100 ms a cycle).
    rig.set_real("GRID", 20.0);
    let mut cycles = 0;
    while !rig.charging(1) {
        rig.run();
        cycles += 1;
        assert!(cycles < 700, "charger 1 never started again");
        if !rig.charging(1) {
            rig.close("CHARGERS.POWERKW[2]", MAX3);
        }
    }
    assert!((595..=605).contains(&cycles), "{cycles} cycles");
    // Both charging: the 20 kW equally.
    rig.close("CHARGERS.POWERKW[1]", 10.0);
    rig.close("CHARGERS.POWERKW[2]", 10.0);

    // Pulled out and plugged in again: a new car starts at once.
    rig.set_real("GRID", 34.0);
    rig.set_int("PRIO[2]", 0);
    rig.run();
    rig.set_flag("CONNECTED[2]", false);
    rig.run();
    rig.set_flag("CONNECTED[2]", true);
    rig.set_real("GRID", 20.0);
    rig.run();
    assert!(rig.charging(1) && rig.charging(2));
}

#[test]
fn phases_and_maximums_cap_the_shares_and_the_fallback_stands_in_for_the_meter() {
    let Some(mut rig) = rig() else { return };
    // 25 kW for: 3-phase 6-16 A, 1-phase 6-32 A, 3-phase 6-10 A.
    rig.set_real("LIMIT", 25.0);
    rig.set_real("GRID", 0.0);
    rig.set_int("COUNT", 3);
    rig.charger(1, 3, 6.0, 16.0, true);
    rig.charger(2, 1, 6.0, 32.0, true);
    rig.charger(3, 3, 6.0, 10.0, true);
    rig.run();
    rig.close("CHARGERS.POWERKW[3]", 6.9);
    rig.close("CHARGERS.POWERKW[2]", 32.0 * 0.23);
    rig.close("CHARGERS.POWERKW[1]", 25.0 - 6.9 - 32.0 * 0.23);
    rig.close("CHARGERS.CURRENTA[2]", 32.0);
    rig.close("CHARGERS.ALLOCATEDKW", 25.0);

    // No meter value: the fallback power, here enough for charger 1's minimum and charger 2's.
    rig.set_flag("GRIDOK", false);
    rig.set_real("FALLBACK", MIN3 + 1.5);
    rig.run();
    rig.close("CHARGERS.AVAILABLEKW", MIN3 + 1.5);
    assert!(rig.charging(1) && rig.charging(2) && !rig.charging(3));
    rig.close("CHARGERS.ALLOCATEDKW", MIN3 + 1.5);
    rig.close("CHARGERS.POWERKW[1]", MIN3 + 0.06);
    rig.close("CHARGERS.POWERKW[2]", 1.38 + 0.06);

    // Disabled: everything paused.
    rig.set_flag("ENABLE", false);
    rig.run();
    assert!((1..=3).all(|n| !rig.charging(n) && rig.current(n) == 0.0));
}

#[test]
fn wrong_settings_pause_every_charger_with_an_error() {
    let Some(mut rig) = rig() else { return };
    rig.set_real("LIMIT", 40.0);
    rig.set_int("COUNT", 1);
    rig.charger(1, 3, 6.0, 16.0, true);
    rig.run();
    assert!(rig.charging(1));

    rig.set_int("COUNT", 9);
    rig.run();
    assert_eq!(rig.int("CHARGERS.ERRORID"), 1);
    assert!(!rig.flag("CHARGERS.VALID") && !rig.charging(1));

    rig.set_int("COUNT", 1);
    rig.set_int("PHASES[1]", 2);
    rig.run();
    assert_eq!(rig.int("CHARGERS.ERRORID"), 2);
    rig.set_int("PHASES[1]", 3);
    rig.set_real("MAXA[1]", 5.0);
    rig.run();
    assert_eq!(rig.int("CHARGERS.ERRORID"), 2);
    rig.set_real("MAXA[1]", 16.0);
    rig.set_real("LIMIT", -1.0);
    rig.run();
    assert_eq!(rig.int("CHARGERS.ERRORID"), 3);
    assert_eq!(rig.current(1), 0.0);
}
