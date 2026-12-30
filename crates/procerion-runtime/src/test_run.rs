//! `procerion-runtime test PACKAGE --cycle-ms N --scans N --trace PATH,PATH…` (runtime v0.89.0):
//! runs a built program (`.prcpkg`) for a test, with simulated I/O and a simulated clock, as fast
//! as the computer can, and gives the values of the traced variables after every scan. Studio's
//! test manager builds a test program around the POU under test and compares the trace with
//! what the test expects.
use crate::config::RuntimeConfig;
use crate::program::Variable;
use crate::scan::Scanner;
use plc_runtime_client::IecValue;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// At most this many scans in one test run.
pub const MAX_SCANS: u64 = 1_000_000;
/// At most this many traced variables.
pub const MAX_TRACE: usize = 512;

/// Runs `package` for `scans` scans of `cycle_ms` and returns
/// `{"scans": n, "fault": text|null, "trace": {"PATH": [value after scan 1, …]}}`. A fault in the
/// program's code ends the run at that scan.
pub fn run(package: &Path, cycle_ms: u64, scans: u64, trace: &[String]) -> Result<Value, String> {
    if scans == 0 || scans > MAX_SCANS {
        return Err(format!("the number of scans must be 1 to {MAX_SCANS}"));
    }
    if trace.len() > MAX_TRACE {
        return Err(format!("at most {MAX_TRACE} traced variables"));
    }
    with_program(package, cycle_ms, |scanner| test(scanner, scans, trace))
}

/// Gives `work` the program of `package`, in a folder of its own that goes afterwards.
pub(crate) fn with_program<T>(
    package: &Path,
    cycle_ms: u64,
    work: impl FnOnce(&mut Scanner) -> Result<T, String>,
) -> Result<T, String> {
    if cycle_ms == 0 || cycle_ms > 60_000 {
        return Err("the cycle must be 1 to 60000 ms".into());
    }
    static RUNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let run = RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("procerion-test-{}-{run}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let result = start(&dir, package, cycle_ms).and_then(|mut scanner| work(&mut scanner));
    // The program is unloaded (the scanner dropped) before its folder goes.
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// The program of `package`, started for a run with simulated I/O and the exact clock.
fn start(dir: &Path, package: &Path, cycle_ms: u64) -> Result<Scanner, String> {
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
    Ok(scanner)
}

/// The program's variables at `paths`, whatever case they are written in.
pub(crate) fn variables(scanner: &Scanner, paths: &[String]) -> Result<Vec<Variable>, String> {
    // Looked up by name: a program may have a hundred thousand of them.
    let wanted: HashSet<String> = paths
        .iter()
        .map(|p| p.trim().to_ascii_uppercase())
        .collect();
    let known: HashMap<String, &Variable> = scanner
        .program()
        .variables()
        .iter()
        .map(|v| (v.path.to_ascii_uppercase(), v))
        .filter(|(path, _)| wanted.contains(path))
        .collect();
    let mut variables = Vec::new();
    let mut unknown = Vec::new();
    for path in paths {
        match known.get(&path.trim().to_ascii_uppercase()) {
            Some(variable) => variables.push((*variable).clone()),
            None => unknown.push(path.as_str()),
        }
    }
    if !unknown.is_empty() {
        return Err(format!("unknown variables: {}", unknown.join(", ")));
    }
    Ok(variables)
}

fn test(scanner: &mut Scanner, scans: u64, trace: &[String]) -> Result<Value, String> {
    let variables = variables(scanner, trace)?;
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

pub(crate) fn value(kind: &str, bytes: &[u8]) -> Value {
    IecValue::from_le_bytes(kind, bytes)
        .map(|v| v.to_json())
        .unwrap_or(Value::Null)
}
