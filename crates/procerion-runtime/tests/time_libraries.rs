//! The TIME releases of the Procerion libraries (foundation 0.7.0, signal-processing 0.7.0,
//! energy-solar-pv 0.6.0, wago-dali 0.2.0) take their times as TIME instead of REAL seconds.
//! Each test runs the previous release (its blocks renamed `<name>_OLD`) and the new one side
//! by side in one program: both get the same pseudo-random inputs every scan, the old one the
//! times as REAL seconds and the new one as TIME, and the program counts every scan in which
//! an output differs. Times out (Elapsed) are compared to the old seconds within 1 ms.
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

/// The export sources of a library version, in manifest order.
fn sources(library: &str) -> (Vec<String>, Vec<String>) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../libraries").join(library);
    let manifest = std::fs::read_to_string(dir.join("library.toml")).unwrap();
    let mut names = Vec::new();
    let mut texts = Vec::new();
    for line in manifest.lines() {
        if let Some(name) = line.strip_prefix("name = \"FB_") {
            names.push(format!("FB_{}", name.trim_end_matches('"')));
        }
        if let Some(file) = line.strip_prefix("file = \"") {
            texts.push(std::fs::read_to_string(dir.join(file.trim_end_matches('"'))).unwrap());
        }
    }
    (names, texts)
}

/// Replaces whole identifiers.
fn rename(text: &str, names: &[String]) -> String {
    let mut out = String::with_capacity(text.len() + 256);
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if names.iter().any(|name| name == word) {
            out.push_str(word);
            out.push_str("_OLD");
        } else {
            out.push_str(word);
        }
        word.clear();
    };
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// `IF <differs> THEN` count the scan, with the first scan and check that differed.
fn compare(id: u32, old: &str, new: &str, outputs: &[&str]) -> String {
    let differs: Vec<_> = outputs.iter().map(|o| format!("({old}.{o} <> {new}.{o})")).collect();
    format!("Fail := Fail OR {};\nIF {} AND (FirstCheck = 0) THEN FirstCheck := {id}; END_IF;\n",
        differs.join(" OR "), differs.join(" OR "))
}

/// Pseudo-random inputs shared by every case: toggles C1..C5, a reset pulse C4, times
/// Ms1/Ms2 (ms, including 0 and a negative value) changing every 500 scans, and a cycle time
/// MsC that is mostly 10 ms. S* are the REAL seconds for the old blocks, T* the TIME for the
/// new ones.
const COMMON_DECLARATIONS: &str = "
    Scan : DINT := 0;
    Seed : DINT := 1;
    R : DINT;
    C1, C2, C3, C5 : BOOL;
    C4 : BOOL;
    Ms1 : DINT := 100;
    Ms2 : DINT := 50;
    MsC : DINT := 10;
    MsP : DINT := 5000;
    S1, S2, SC, SP : REAL;
    T1, T2, TC, TP : TIME;
    Tg : REAL := 50.0;
    Fail : BOOL;
    Mismatches : DINT := 0;
    FirstScan : DINT := -1;
    FirstCheck : DINT := 0;
    Hits : DINT := 0;
";
const COMMON_BODY: &str = "
Scan := Scan + 1;
Seed := (Seed * 75 + 74) MOD 65537;
R := Seed;
IF (R MOD 300) = 0 THEN C1 := NOT C1; END_IF;
IF (Scan = 5) THEN C1 := TRUE; END_IF;
IF (R MOD 60) = 0 THEN C2 := NOT C2; END_IF;
IF (R MOD 20) = 0 THEN C3 := NOT C3; END_IF;
C4 := (R MOD 400) = 0;
IF (R MOD 150) = 0 THEN C5 := NOT C5; END_IF;
IF (R MOD 50) = 0 THEN Tg := DINT_TO_REAL(R MOD 200); END_IF;
IF (Scan MOD 500) = 0 THEN
    CASE (R MOD 8) OF
        0: Ms1 := 0;
        1: Ms1 := 10;
        2: Ms1 := 50;
        3: Ms1 := 100;
        4: Ms1 := 200;
        5: Ms1 := 500;
        6: Ms1 := 1000;
    ELSE
        Ms1 := -10;
    END_CASE;
    CASE ((R / 8) MOD 8) OF
        0: Ms2 := 0;
        1: Ms2 := 20;
        2: Ms2 := 60;
        3: Ms2 := 150;
        4: Ms2 := 300;
        5: Ms2 := 700;
        6: Ms2 := 1200;
    ELSE
        Ms2 := 40;
    END_CASE;
    CASE ((R / 64) MOD 8) OF
        0: MsC := 100;
        1: MsC := 20;
        2: MsC := 0;
        3: MsC := 1000;
    ELSE
        MsC := 10;
    END_CASE;
    CASE ((R / 512) MOD 4) OF
        0: MsP := 1000;
        1: MsP := 60000;
        2: MsP := 3600000;
    ELSE
        MsP := 5000;
    END_CASE;
END_IF;
S1 := DINT_TO_REAL(Ms1) / 1000.0;
S2 := DINT_TO_REAL(Ms2) / 1000.0;
SC := DINT_TO_REAL(MsC) / 1000.0;
SP := DINT_TO_REAL(MsP) / 1000.0;
T1 := DINT_TO_TIME(Ms1);
T2 := DINT_TO_TIME(Ms2);
TC := DINT_TO_TIME(MsC);
TP := DINT_TO_TIME(MsP);
Fail := FALSE;
";
const COMMON_END: &str = "
IF Fail THEN
    Mismatches := Mismatches + 1;
    IF FirstScan < 0 THEN FirstScan := Scan; END_IF;
END_IF;
";

fn dint(program: &dyn Program, name: &str) -> i32 {
    let path = format!("MAININSTANCE.{name}");
    let variable = program.variable(&path).unwrap_or_else(|| panic!("no variable {path}"));
    i32::from_le_bytes(program.read(variable)[..4].try_into().unwrap())
}

/// Builds old + new + the comparison program, runs `scans` scans and checks that no output
/// differed and that the blocks did something (`Hits`).
fn side_by_side(old: &str, new: &str, declarations: &str, body: &str, scans: usize) {
    let Some(toolchain) = toolchain() else {
        eprintln!("skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX");
        return;
    };
    let (old_names, old_texts) = sources(old);
    let (_, new_texts) = sources(new);
    let mut source = String::new();
    for text in &old_texts {
        source += &rename(text, &old_names);
        source.push('\n');
    }
    for text in &new_texts {
        source += text;
        source.push('\n');
    }
    source += &format!(
        "PROGRAM Main\nVAR\n{COMMON_DECLARATIONS}{declarations}END_VAR\n{COMMON_BODY}{body}{COMMON_END}END_PROGRAM\n"
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Main.st");
    std::fs::write(&path, &source).unwrap();
    let built = toolchain
        .build(&path, dir.path(), &TaskSettings::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let program = NativeProgram::load(&built.library, &built.debug_map).unwrap();
    let (io, _handle) = SimulatedIo::new(64);
    let mut scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
    for _ in 0..scans {
        scanner.scan();
    }
    let p = scanner.program();
    assert_eq!(dint(p, "SCAN"), scans as i32);
    assert_eq!(
        dint(p, "MISMATCHES"),
        0,
        "{new} differs from {old}: first at scan {}, check {}",
        dint(p, "FIRSTSCAN"),
        dint(p, "FIRSTCHECK")
    );
    assert!(dint(p, "HITS") > 0, "{new}: the blocks never did anything");
}

/// `IF ABS(new TIME in ms - old seconds * 1000) > 1 ms THEN` it differs.
fn compare_time(id: u32, old: &str, new: &str) -> String {
    format!(
        "IF ABS(TIME_TO_REAL({new}.Elapsed) - {old}.ElapsedS * 1000.0) > 1.0 THEN Fail := TRUE; IF FirstCheck = 0 THEN FirstCheck := {id}; END_IF; END_IF;\n"
    )
}

#[test]
fn foundation_0_7_0_with_time_inputs_matches_0_6_0() {
    let declarations = "
    XAO : FB_ALARM_OLD; XAN : FB_ALARM;
    XDO : FB_DEBOUNCE_OLD; XDN : FB_DEBOUNCE;
    XPO : FB_PULSE_GENERATOR_OLD; XPN : FB_PULSE_GENERATOR;
    XCO : FB_RUNTIME_COUNTER_OLD; XCN : FB_RUNTIME_COUNTER;
    XMO : FB_STATE_MACHINE_OLD; XMN : FB_STATE_MACHINE;
    XWO : FB_WATCHDOG_OLD; XWN : FB_WATCHDOG;
";
    let mut body = String::from("
XAO(Enable := C1, Condition := C2, DelayS := S1, CycleTimeS := SC, Acknowledge := C3, Reset := C4);
XAN(Enable := C1, Condition := C2, Delay := T1, CycleTime := TC, Acknowledge := C3, Reset := C4);
XDO(Input := C2, OnDelayS := S1, OffDelayS := S2, CycleTimeS := SC, Reset := C4);
XDN(Input := C2, OnDelay := T1, OffDelay := T2, CycleTime := TC, Reset := C4);
XPO(Enable := C1, OnTimeS := S1, OffTimeS := S2, CycleTimeS := SC, Reset := C4);
XPN(Enable := C1, OnTime := T1, OffTime := T2, CycleTime := TC, Reset := C4);
XCO(Enable := C1, CycleTimeS := SC, Reset := C4, Restore := C5 AND C3, SavedSeconds := 100, SavedFractionS := 0.5);
XCN(Enable := C1, CycleTime := TC, Reset := C4, Restore := C5 AND C3, SavedSeconds := 100, SavedFractionS := 0.5);
XMO(RequestedState := R MOD 9, Request := C3, Allowed := C5, InitialState := 0, MaxState := 7, TimeoutS := S1, CycleTimeS := SC, Enable := C1, Reset := C4);
XMN(RequestedState := R MOD 9, Request := C3, Allowed := C5, InitialState := 0, MaxState := 7, Timeout := T1, CycleTime := TC, Enable := C1, Reset := C4);
XWO(Enable := C1, Heartbeat := C3, TimeoutS := S1, CycleTimeS := SC, Reset := C4);
XWN(Enable := C1, Heartbeat := C3, Timeout := T1, CycleTime := TC, Reset := C4);
Hits := Hits + BOOL_TO_DINT(XAN.Active) + BOOL_TO_DINT(XDN.Rising) + BOOL_TO_DINT(XPN.Rising)
    + BOOL_TO_DINT(XMN.TimedOut) + BOOL_TO_DINT(XWN.TimedOut) + BOOL_TO_DINT(XWN.Healthy);
");
    body += &compare(1, "XAO", "XAN", &["Active", "Latched", "Unacknowledged", "Pending", "Valid"]);
    body += &compare(2, "XDO", "XDN", &["Q", "Valid", "Busy", "Rising", "Falling"]);
    body += &compare(3, "XPO", "XPN", &["Q", "Valid", "Running", "Rising", "Falling"]);
    body += &compare(4, "XCO", "XCN", &["TotalSeconds", "FractionS", "Hours", "Valid", "Overflow", "Running"]);
    body += &compare(5, "XMO", "XMN", &["State", "Entered", "TimedOut", "Rejected", "Valid"]);
    body += &compare_time(6, "XMO", "XMN");
    body += &compare(7, "XWO", "XWN", &["Healthy", "TimedOut", "Valid", "Pulse"]);
    side_by_side("foundation/0.6.0", "foundation/0.7.0", declarations, &body, 20_000);
}

#[test]
fn signal_processing_0_7_0_with_time_inputs_matches_0_6_0() {
    let declarations = "
    XRO : FB_RAMP_OLD; XRN : FB_RAMP;
    XLO : FB_RATE_LIMITER_OLD; XLN : FB_RATE_LIMITER;
";
    let mut body = String::from("
XRO(Target := Tg, InitialValue := 5.0, Span := 100.0, UpTimeS := DINT_TO_REAL(Ms1 * 10) / 1000.0, DownTimeS := DINT_TO_REAL(Ms2 * 10) / 1000.0, CycleTimeS := SC, Reset := C4);
XRN(Target := Tg, InitialValue := 5.0, Span := 100.0, UpTime := T1 * 10, DownTime := T2 * 10, CycleTime := TC, Reset := C4);
XLO(Target := Tg, RisePerS := 20.0, FallPerS := 40.0, CycleTimeS := SC, InitialValue := 1.0, Enable := C1, Reset := C4);
XLN(Target := Tg, RisePerS := 20.0, FallPerS := 40.0, CycleTime := TC, InitialValue := 1.0, Enable := C1, Reset := C4);
Hits := Hits + BOOL_TO_DINT(XRN.Busy) + BOOL_TO_DINT(XLN.Busy);
");
    body += &compare(1, "XRO", "XRN", &["Value", "Valid", "Busy"]);
    body += &compare(2, "XLO", "XLN", &["Value", "Valid", "Busy"]);
    side_by_side("signal-processing/0.6.0", "signal-processing/0.7.0", declarations, &body, 20_000);
}

#[test]
fn energy_solar_pv_0_6_0_with_time_inputs_matches_0_5_0() {
    let declarations = "
    XDO : FB_DEMAND_TRACKER_OLD; XDN : FB_DEMAND_TRACKER;
    XPO : FB_PEAK_SHAVING_OLD; XPN : FB_PEAK_SHAVING;
    MsE : DINT := 0;
";
    let mut body = String::from("
XDO(Enable := C1, GridPowerKW := Tg, ForecastPowerKW := Tg / 2.0, PeriodS := SP, CycleTimeS := SC, Reset := C4);
XDN(Enable := C1, GridPowerKW := Tg, ForecastPowerKW := Tg / 2.0, Period := TP, CycleTime := TC, Reset := C4);
MsE := (MsE + MsC * 37) MOD (MsP + 2000);
XPO(Enable := C1, BaseGridPowerKW := Tg, ImportLimitKW := 120.0, TargetDemandKW := 80.0,
    ImportEnergyKWh := XDO.ImportEnergyKWh, ElapsedS := DINT_TO_REAL(MsE) / 1000.0, PeriodS := SP,
    SOCPercent := 60.0, MinSOCPercent := 20.0, MaxDischargeKW := 30.0);
XPN(Enable := C1, BaseGridPowerKW := Tg, ImportLimitKW := 120.0, TargetDemandKW := 80.0,
    ImportEnergyKWh := XDO.ImportEnergyKWh, Elapsed := DINT_TO_TIME(MsE), Period := TP,
    SOCPercent := 60.0, MinSOCPercent := 20.0, MaxDischargeKW := 30.0);
Hits := Hits + BOOL_TO_DINT(XDN.PeriodComplete) + BOOL_TO_DINT(XPN.Limited);
");
    body += &compare(1, "XDO", "XDN", &["ImportEnergyKWh", "AverageDemandKW", "ProjectedDemandKW", "PeriodComplete", "Valid"]);
    body += &compare_time(2, "XDO", "XDN");
    body += &compare(3, "XPO", "XPN", &["SetpointKW", "AllowedImportKW", "RequiredDischargeKW", "PredictedGridPowerKW",
        "RemainingInstantOverloadKW", "ProjectedDemandKW", "Limited", "DemandUnreachable", "PeriodComplete", "Valid"]);
    side_by_side("energy-solar-pv/0.5.0", "energy-solar-pv/0.6.0", declarations, &body, 20_000);
}

#[test]
fn wago_dali_0_2_0_with_time_inputs_matches_0_1_0() {
    let declarations = "
    XDO : FB_DALI_EASY_OLD; XDN : FB_DALI_EASY;
    InO, InN, OutO, OutN : ARRAY[0..23] OF BYTE;
    Command : INT := 1;
    Target : INT := 80;
    i : INT;
";
    let mut body = String::from("
IF (R MOD 30) = 0 THEN
    Command := DINT_TO_INT(R MOD 8);
    Target := DINT_TO_INT((R / 8) MOD 90);
END_IF;
IF (R MOD 40) = 0 THEN
    FOR i := 0 TO 23 DO
        InO[i] := DINT_TO_BYTE((R * (i + 3)) MOD 256);
        InN[i] := InO[i];
    END_FOR;
END_IF;
XDO(Inputs := InO, Outputs := OutO, Execute := C3, Command := Command, Target := Target, Scene := DINT_TO_INT(R MOD 18),
    DimTimeS := DINT_TO_REAL(Ms1 * 2) / 1000.0, CycleTimeS := SC, WatchdogPeriodS := S2);
XDN(Inputs := InN, Outputs := OutN, Execute := C3, Command := Command, Target := Target, Scene := DINT_TO_INT(R MOD 18),
    DimTime := T1 * 2, CycleTime := TC, WatchdogPeriod := T2);
FOR i := 0 TO 23 DO
    IF OutO[i] <> OutN[i] THEN Fail := TRUE; IF FirstCheck = 0 THEN FirstCheck := 100 + i; END_IF; END_IF;
END_FOR;
FOR i := 0 TO 63 DO
    IF (XDO.On[i] <> XDN.On[i]) OR (XDO.Failure[i] <> XDN.Failure[i]) THEN Fail := TRUE; END_IF;
END_FOR;
Hits := Hits + BOOL_TO_DINT(XDN.Done);
");
    body += &compare(1, "XDO", "XDN", &["Busy", "Done", "Error", "ErrorId", "TwoButtonMode", "BroadcastOn"]);
    side_by_side("wago-dali/0.1.0", "wago-dali/0.2.0", declarations, &body, 20_000);
}
