//! `procerion-runtime simulate PACKAGE SETUP.json` (runtime v0.96.0): runs a built program
//! (`.prcpkg`) on this computer with simulated I/O and a simulated clock, as fast as it can,
//! writes to its variables at given times and records others. An hour of a slow process takes
//! seconds. Nothing listens on the network and nothing is kept.
//!
//! The clock is exact: scan `n` is at `n × cycle_ms`, for TIME(), timers and UTC_SECONDS().
use crate::scan::{Scanner, WriteJob, WriteKind};
use crate::test_run;
use plc_runtime_client::IecValue;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::path::Path;
use std::time::{Duration, Instant};

pub const MAX_SCANS: u64 = 20_000_000;
/// The most samples of each recorded variable.
pub const MAX_SAMPLES: u64 = 500_000;
/// The most values of all recorded variables together.
pub const MAX_VALUES: u64 = 4_000_000;
/// The most variables, recorded and watched each.
pub const MAX_VARIABLES: usize = 512;
/// The most changes told of each watched variable.
pub const MAX_CHANGES: usize = 200;
const MAX_WRITES: usize = 10_000;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setup {
    pub cycle_ms: u64,
    pub scans: u64,
    /// Records after every nth scan.
    #[serde(default = "one")]
    pub every: u64,
    /// Records from this scan (runtime v0.97.0): what comes before is only run.
    #[serde(default)]
    pub record_from: u64,
    /// Numbers, BOOL and TIME, as the scope records them.
    #[serde(default)]
    pub record: Vec<String>,
    /// Any variable: its value at the start and each time it changes.
    #[serde(default)]
    pub watch: Vec<String>,
    #[serde(default)]
    pub writes: Vec<Write>,
    /// What UTC_SECONDS() gives in the first scan; it follows the simulated clock from there.
    #[serde(default)]
    pub utc: Option<i64>,
    /// The real time it may take; the run then ends with what it has.
    #[serde(default = "minute")]
    pub limit_s: u64,
}

fn one() -> u64 {
    1
}
fn minute() -> u64 {
    60
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Write {
    /// Before the first scan at or after this time.
    pub at_ms: u64,
    pub path: String,
    #[serde(default)]
    pub kind: Kind,
    /// As in `runtime.write`; none for a release.
    #[serde(default)]
    pub value: Value,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Write,
    Force,
    Release,
}

/// `{"scans", "fault", "stopped", "samples", "record": {PATH: {"values", "min", "max"}},
/// "watch": {PATH: {"count", "changes": [[ms, value]]}}}`. The minimum and maximum are of every
/// scan recorded from, also those between the samples. A fault in the program ends the run at that scan.
pub fn run(package: &Path, setup: &Setup) -> Result<Value, String> {
    if setup.scans == 0 || setup.scans > MAX_SCANS {
        return Err(format!("the number of scans must be 1 to {MAX_SCANS}"));
    }
    if setup.every == 0 {
        return Err("every must be at least 1".into());
    }
    if setup.record_from >= setup.scans {
        return Err("the recording begins after the end".into());
    }
    let samples = (setup.scans - setup.record_from).div_ceil(setup.every);
    if samples > MAX_SAMPLES || samples * setup.record.len() as u64 > MAX_VALUES {
        return Err(format!(
            "{samples} samples of {} variables are too many; at most {MAX_SAMPLES}, and {MAX_VALUES} values in all",
            setup.record.len()
        ));
    }
    if setup.record.len() > MAX_VARIABLES || setup.watch.len() > MAX_VARIABLES {
        return Err(format!("at most {MAX_VARIABLES} variables"));
    }
    if setup.writes.len() > MAX_WRITES {
        return Err(format!("at most {MAX_WRITES} writes"));
    }
    test_run::with_program(package, setup.cycle_ms, |scanner| simulate(scanner, setup))
}

fn simulate(scanner: &mut Scanner, setup: &Setup) -> Result<Value, String> {
    if let Some(utc) = setup.utc {
        scanner.simulate_utc(utc);
    }
    let recorded = test_run::variables(scanner, &setup.record)?;
    let watched = test_run::variables(scanner, &setup.watch)?;
    if let Some(text) = recorded.iter().find(|v| v.kind == "STRING") {
        return Err(format!("{} is a STRING; watch it instead", text.path));
    }
    let paths: Vec<String> = setup.writes.iter().map(|w| w.path.clone()).collect();
    let mut writes = Vec::new();
    for (write, variable) in setup
        .writes
        .iter()
        .zip(test_run::variables(scanner, &paths)?)
    {
        let kind = match write.kind {
            Kind::Write => WriteKind::Write,
            Kind::Force => WriteKind::Force,
            Kind::Release => WriteKind::Release,
        };
        let bytes = match write.kind {
            Kind::Release => Vec::new(),
            _ => IecValue::from_json(&variable.kind, &write.value)
                .map_err(|e| format!("{}: {e}", write.path))?
                .to_le_bytes(),
        };
        writes.push((
            write.at_ms,
            WriteJob {
                variable,
                kind,
                bytes,
            },
        ));
    }
    // Those at the same time keep their order.
    writes.sort_by_key(|(at, _)| *at);
    let mut writes = writes.into_iter().peekable();

    let mut columns: Vec<Vec<f64>> = vec![Vec::new(); recorded.len()];
    let mut ranges = vec![(f64::INFINITY, f64::NEG_INFINITY); recorded.len()];
    let mut seen: Vec<Vec<u8>> = vec![Vec::new(); watched.len()];
    let mut changes: Vec<(u64, Vec<Value>)> = vec![(0, Vec::new()); watched.len()];
    let (mut fault, mut stopped) = (None, false);
    let started = Instant::now();
    let limit = Duration::from_secs(setup.limit_s);
    let mut done = 0;
    while done < setup.scans {
        let now = done * setup.cycle_ms;
        let mut batch = Vec::new();
        while let Some((_, job)) = writes.next_if(|(at, _)| *at <= now) {
            batch.push(job);
        }
        if !batch.is_empty() {
            scanner.apply(&batch)?;
        }
        scanner.scan();
        done += 1;
        fault = scanner.take_program_fault();
        if fault.is_some() {
            break;
        }
        let since = (done - 1).checked_sub(setup.record_from);
        let sampled = since.is_some_and(|n| n.is_multiple_of(setup.every));
        let recorded = if since.is_some() {
            recorded.as_slice()
        } else {
            &[]
        };
        for (n, (variable, bytes)) in recorded.iter().zip(scanner.read(recorded)).enumerate() {
            let value = IecValue::from_le_bytes(&variable.kind, &bytes)
                .ok()
                .and_then(|v| crate::scope::number(&v))
                .unwrap_or(f64::NAN);
            // min and max leave NaN out.
            ranges[n] = (ranges[n].0.min(value), ranges[n].1.max(value));
            if sampled {
                columns[n].push(value);
            }
        }
        for (n, (variable, bytes)) in watched.iter().zip(scanner.read(&watched)).enumerate() {
            if done > 1 && bytes == seen[n] {
                continue;
            }
            let (count, list) = &mut changes[n];
            *count += u64::from(done > 1);
            if list.len() <= MAX_CHANGES {
                list.push(json!([now, test_run::value(&variable.kind, &bytes)]));
            }
            seen[n] = bytes;
        }
        if done.is_multiple_of(64) && started.elapsed() > limit {
            stopped = true;
            break;
        }
    }
    let number = |v: f64| if v.is_finite() { json!(v) } else { Value::Null };
    let mut record = Map::new();
    let samples = columns.first().map_or(0, Vec::len);
    for ((variable, column), (min, max)) in recorded.iter().zip(columns).zip(ranges) {
        let values: Vec<Value> = column.into_iter().map(number).collect();
        record.insert(
            variable.path.clone(),
            json!({ "values": values, "min": number(min), "max": number(max) }),
        );
    }
    let mut watch = Map::new();
    for (variable, (count, list)) in watched.iter().zip(changes) {
        watch.insert(
            variable.path.clone(),
            json!({ "count": count, "changes": list }),
        );
    }
    Ok(json!({
        "scans": done, "fault": fault, "stopped": stopped, "samples": samples,
        "record": record, "watch": watch,
    }))
}
