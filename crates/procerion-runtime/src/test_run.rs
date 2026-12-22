//! `procerion-runtime test PACKAGE --cycle-ms N --scans N --trace PATH,PATH…` (runtime v0.89.0):
//! runs a built program (`.prcpkg`) for a test, with simulated I/O and a simulated clock, as fast
//! as the computer can, and gives the values of the traced variables after every scan. Studio's
//! test manager builds a test program around the POU under test and compares the trace with
//! what the test expects.
use crate::config::RuntimeConfig;
use plc_runtime_client::IecValue;
use serde_json::{json, Map, Value};
use std::path::Path;

/// At most this many scans in one test run.
pub const MAX_SCANS: u64 = 1_000_000;
/// At most this many traced variables.
pub const MAX_TRACE: usize = 512;

/// Runs `package` for `scans` scans of `cycle_ms` and returns
/// `{"scans": n, "fault": text|null, "trace": {"PATH": [value after scan 1, …]}}`. A fault in the
/// program's code ends the run at that scan.
pub fn run(package: &Path, cycle_ms: u64, scans: u64, trace: &[String]) -> Result<Value, String> {
    if cycle_ms == 0 || cycle_ms > 60_000 {
        return Err("the cycle must be 1 to 60000 ms".into());
    }
    if scans == 0 || scans > MAX_SCANS {
        return Err(format!("the number of scans must be 1 to {MAX_SCANS}"));
    }
    if trace.len() > MAX_TRACE {
        return Err(format!("at most {MAX_TRACE} traced variables"));
    }
    static RUNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let run = RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("procerion-test-{}-{run}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let result = run_in(&dir, package, cycle_ms, scans, trace);
    // The program is unloaded (the scanner dropped) before its folder goes.
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn run_in(
    dir: &Path,
    package: &Path,
    cycle_ms: u64,
    scans: u64,
    trace: &[String],
) -> Result<Value, String> {
    let program = dir.join("program");
    let header = crate::bundle::unpack(package, &program, &crate::bundle::current_target())?;
    let config: RuntimeConfig = serde_json::from_value(json!({
        "program": {
            "library": program.join(&header.library),
            "debug_map": program.join(crate::bundle::DEBUG_MAP),
        },
        "io": {"kind": "simulated"},
        "run_switch": "none",
        "status_log_s": 0,
        "retain": {"enabled": false},
        "cycle_ms": cycle_ms,
    }))
    .map_err(|e| e.to_string())?;
    let mut scanner = config.start(dir)?.scanner;
    if scanner.is_empty() {
        return Err("the package has no program".into());
    }
    scanner.simulate_clock(cycle_ms * 1_000_000);
    let mut variables = Vec::new();
    let mut unknown = Vec::new();
    for path in trace {
        match scanner
            .program()
            .variable(&path.trim().to_ascii_uppercase())
        {
            Some(variable) => variables.push(variable.clone()),
            None => unknown.push(path.as_str()),
        }
    }
    if !unknown.is_empty() {
        return Err(format!("unknown variables: {}", unknown.join(", ")));
    }
    let mut columns: Vec<Vec<Value>> = vec![Vec::new(); variables.len()];
    let mut done = 0;
    let mut fault = None;
    while done < scans {
        scanner.scan();
        done += 1;
        if let Some(error) = scanner.take_program_fault() {
            fault = Some(error);
            break;
        }
        for ((column, variable), bytes) in columns
            .iter_mut()
            .zip(&variables)
            .zip(scanner.read(&variables))
        {
            column.push(value(&variable.kind, &bytes));
        }
    }
    let mut traced = Map::new();
    for (path, column) in trace.iter().zip(columns) {
        traced.insert(path.trim().to_ascii_uppercase(), Value::Array(column));
    }
    Ok(json!({"scans": done, "fault": fault, "trace": traced}))
}

fn value(kind: &str, bytes: &[u8]) -> Value {
    IecValue::from_le_bytes(kind, bytes)
        .map(|v| v.to_json())
        .unwrap_or(Value::Null)
}
