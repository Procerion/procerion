//! The test manager (Studio 0.999.334): tests of the project's own function blocks and functions.
//! A test is a table in time: from each row's time on, the inputs hold their values, and at that
//! time the outputs must have the values the row expects. Studio builds a test program around the
//! POU for this PC, the Procerion runtime runs it with an exact simulated clock as fast as it can
//! (`procerion-runtime test`, runtime v0.89.0) and gives the outputs after every scan, and Studio
//! compares them with the table.
//!
//! An expected value is a value (`TRUE`, `12`, `21.5`, `T#2s`, `'Ready'`), a value with a
//! tolerance (`21.5 ±0.2`, `21.5 +- 0.2`), a range (`20..22`) or a comparison (`>= 5`, `< 3`,
//! `<> 0`). An empty cell is not checked.
use super::*;
use plc_studio::iec_text;
use procerion_codegen::ladder_blocks::{self, Interface};
use procerion_codegen::user_fb::Direction;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::mpsc;

/// The program and the instance the test runs as.
pub const PROGRAM: &str = "ProcerionTest";
pub const INSTANCE: &str = "ProcerionTestInstance";
/// At most this many rows in a test, and this long.
pub const MAX_ROWS: usize = 500;
pub const MAX_DURATION_MS: u64 = 24 * 3600 * 1000;

fn ten() -> u32 {
    10
}

/// One test of a POU.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestCase {
    pub name: String,
    /// The function block or function under test.
    pub pou: String,
    #[serde(default = "ten")]
    pub cycle_ms: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The pins shown in the table, in order.
    #[serde(default)]
    pub columns: Vec<String>,
    /// Last: an array of tables (TOML).
    #[serde(default)]
    pub rows: Vec<TestRow>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestRow {
    pub at_ms: u64,
    /// By pin: the value to set for an input, the value expected for an output.
    #[serde(default)]
    pub values: BTreeMap<String, String>,
}

impl TestCase {
    fn value(&self, row: usize, pin: &str) -> &str {
        self.rows[row]
            .values
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(pin))
            .map_or("", |(_, v)| v.trim())
    }
}

/// An expected value.
#[derive(Clone, Debug, PartialEq)]
pub enum Expect {
    Bool(bool),
    /// A number (TIME in ms) with a tolerance.
    Near(f64, f64),
    Range(f64, f64),
    Compare(&'static str, f64),
    Text(String),
}

fn is_time(kind: &str) -> bool {
    kind.eq_ignore_ascii_case("TIME")
}

fn is_text(kind: &str) -> bool {
    let upper = kind.to_ascii_uppercase();
    upper.starts_with("STRING") || upper.starts_with("WSTRING")
}

fn number(text: &str, kind: &str) -> Result<f64, String> {
    let text = text.trim();
    let parsed = if is_time(kind) {
        plc_studio::visu_design::parse_time_ms(text).map(|ms| ms as f64)
    } else {
        plc_studio::visu_design::parse_number(text).or_else(|| {
            match iec_text::parse(&kind.to_ascii_uppercase(), text) {
                Ok(value) => value.to_json().as_f64(),
                Err(_) => None,
            }
        })
    };
    parsed.ok_or_else(|| crate::i18n::format("«{}» er ikke en verdi for {}", &[text, kind]))
}

impl Expect {
    pub fn parse(text: &str, kind: &str) -> Result<Expect, String> {
        let text = text.trim();
        if kind.eq_ignore_ascii_case("BOOL") {
            return match text.to_ascii_uppercase().as_str() {
                "TRUE" | "1" => Ok(Expect::Bool(true)),
                "FALSE" | "0" => Ok(Expect::Bool(false)),
                _ => Err(crate::i18n::format(
                    "«{}» er ikke en verdi for {}",
                    &[text, kind],
                )),
            };
        }
        if is_text(kind) {
            let inner = text
                .strip_prefix('\'')
                .and_then(|t| t.strip_suffix('\''))
                .or_else(|| text.strip_prefix('"').and_then(|t| t.strip_suffix('"')))
                .unwrap_or(text);
            return Ok(Expect::Text(inner.replace("$'", "'").replace("$$", "$")));
        }
        for op in [">=", "<=", "<>", ">", "<", "="] {
            if let Some(rest) = text.strip_prefix(op) {
                return Ok(Expect::Compare(op, number(rest, kind)?));
            }
        }
        for sign in ["±", "+-", "+/-"] {
            if let Some((value, tolerance)) = text.split_once(sign) {
                return Ok(Expect::Near(
                    number(value, kind)?,
                    number(tolerance, kind)?.abs(),
                ));
            }
        }
        if let Some((low, high)) = text.split_once("..") {
            let (low, high) = (number(low, kind)?, number(high, kind)?);
            return Ok(Expect::Range(low.min(high), low.max(high)));
        }
        Ok(Expect::Near(number(text, kind)?, 0.0))
    }

    /// Whether `actual` (as the runtime gives it: TIME in ns) meets the expectation.
    pub fn check(&self, actual: &Value, kind: &str) -> bool {
        let value = || {
            // The runtime writes 64-bit numbers, and so TIME, as text.
            let v = actual
                .as_f64()
                .or_else(|| actual.as_bool().map(|b| b as u8 as f64))
                .or_else(|| actual.as_str()?.parse().ok())?;
            Some(if is_time(kind) { v / 1e6 } else { v })
        };
        match self {
            Expect::Bool(wanted) => actual.as_bool() == Some(*wanted),
            Expect::Text(wanted) => actual.as_str() == Some(wanted.as_str()),
            Expect::Near(wanted, tolerance) => value().is_some_and(|v| {
                let slack = tolerance.max(wanted.abs() * 1e-6).max(1e-9);
                (v - wanted).abs() <= slack
            }),
            Expect::Range(low, high) => value().is_some_and(|v| v >= *low && v <= *high),
            Expect::Compare(op, wanted) => value().is_some_and(|v| match *op {
                ">=" => v >= *wanted,
                "<=" => v <= *wanted,
                "<>" => v != *wanted,
                ">" => v > *wanted,
                "<" => v < *wanted,
                _ => v == *wanted,
            }),
        }
    }
}

/// The value as the table shows it.
pub fn shown(actual: &Value, kind: &str) -> String {
    match actual {
        Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        Value::String(s) if is_time(kind) => s
            .parse::<f64>()
            .map_or_else(|_| s.clone(), |ns| format!("T#{}ms", trim_number(ns / 1e6))),
        Value::String(s) if !is_text(kind) => s.clone(),
        Value::String(s) => format!("'{s}'"),
        Value::Number(n) if is_time(kind) => {
            let ms = n.as_f64().unwrap_or(0.0) / 1e6;
            format!("T#{}ms", trim_number(ms))
        }
        Value::Number(n) => n.as_f64().map(trim_number).unwrap_or_else(|| n.to_string()),
        Value::Null => "?".into(),
        other => other.to_string(),
    }
}

fn trim_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{value:.0}")
    } else {
        let text = format!("{value:.6}");
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

/// An input value as an ST literal of the pin's type.
pub fn literal(text: &str, kind: &str) -> Result<String, String> {
    let upper = kind.to_ascii_uppercase();
    let value = iec_text::parse(&upper, text.trim()).map_err(|error| {
        crate::i18n::format(
            "«{}» er ikke en verdi for {}: {}",
            &[text.trim(), kind, &error],
        )
    })?;
    use plc_runtime_client::IecValue as V;
    Ok(match value {
        V::Bool(b) => if b { "TRUE" } else { "FALSE" }.to_owned(),
        V::Real(r) => real_literal(r as f64),
        V::Lreal(r) => real_literal(r),
        V::Time(ns) => {
            if ns % 1_000_000 == 0 {
                format!("T#{}ms", ns / 1_000_000)
            } else {
                format!("T#{}us", ns / 1000)
            }
        }
        V::String(s) => format!("'{}'", s.replace('$', "$$").replace('\'', "$'")),
        // 64-bit numbers are text in JSON.
        other => match other.to_json() {
            Value::String(number) => number,
            number => number.to_string(),
        },
    })
}

fn real_literal(value: f64) -> String {
    let text = format!("{value:?}");
    if text.contains(['.', 'e', 'E']) {
        text
    } else {
        format!("{text}.0")
    }
}

/// What a test run checks: a row's output against the trace at the row's scan.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub row: usize,
    pub pin: String,
    pub kind: String,
    pub scan: usize,
    pub path: String,
    pub expect: Expect,
}

/// The test program and how to run and judge it.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub source: String,
    pub cycle_ms: u32,
    pub scans: u64,
    /// The traced paths, upper case, one per output pin with an expectation.
    pub traces: Vec<String>,
    pub checks: Vec<Check>,
}

/// The test program for `case` of the POU with `interface`.
pub fn plan(case: &TestCase, interface: &Interface) -> Result<Plan, String> {
    let tr = crate::i18n::tr;
    let format = crate::i18n::format;
    if case.cycle_ms == 0 || case.cycle_ms > 60_000 {
        return Err(tr("Syklustiden må være 1–60000 ms.").to_owned());
    }
    if case.rows.is_empty() {
        return Err(tr("Testen har ingen rader.").to_owned());
    }
    if case.rows.len() > MAX_ROWS {
        return Err(format("Høyst {} rader.", &[&MAX_ROWS.to_string()]));
    }
    let cycle = case.cycle_ms as u64;
    let mut scans_of = Vec::new();
    let mut previous = None;
    for (index, row) in case.rows.iter().enumerate() {
        if row.at_ms % cycle != 0 {
            return Err(format(
                "Rad {}: tiden {} ms er ikke et helt antall sykluser på {} ms.",
                &[
                    &(index + 1).to_string(),
                    &row.at_ms.to_string(),
                    &cycle.to_string(),
                ],
            ));
        }
        if previous.is_some_and(|p| row.at_ms < p) {
            return Err(format(
                "Rad {}: tidene må gå framover.",
                &[&(index + 1).to_string()],
            ));
        }
        if row.at_ms > MAX_DURATION_MS {
            return Err(tr("En test kan vare høyst ett døgn.").to_owned());
        }
        previous = Some(row.at_ms);
        scans_of.push((row.at_ms / cycle) as usize);
    }
    for pin in &case.columns {
        if interface.pin(pin).is_none() {
            return Err(format("{} har ingen pinne {}.", &[&interface.name, pin]));
        }
    }
    let function = interface.is_function();
    // Inputs (and in-outs) driven by the table: a variable each; in-outs always (they must be
    // passed).
    let driven: Vec<&ladder_blocks::Pin> = interface
        .pins
        .iter()
        .filter(|pin| {
            pin.direction == Direction::InOut
                || (pin.direction == Direction::Input
                    && case
                        .columns
                        .iter()
                        .any(|c| c.eq_ignore_ascii_case(&pin.name)))
                || (function && pin.direction == Direction::Input)
        })
        .collect();
    let outputs: Vec<&ladder_blocks::Pin> = interface
        .pins
        .iter()
        .filter(|pin| {
            pin.direction == Direction::Output && !(function && pin.name == ladder_blocks::RESULT)
        })
        .collect();
    let mut source = format!("PROGRAM {PROGRAM}\nVAR\n    ProcerionScan : DINT;\n");
    if !function {
        source.push_str(&format!("    Uut : {};\n", interface.name));
    } else {
        source.push_str(&format!(
            "    Result : {};\n",
            interface.result.clone().unwrap_or_else(|| "BOOL".into())
        ));
        for pin in &outputs {
            source.push_str(&format!("    Out_{} : {};\n", pin.name, pin.datatype));
        }
    }
    for pin in &driven {
        source.push_str(&format!("    In_{} : {};\n", pin.name, pin.datatype));
    }
    source.push_str("END_VAR\n");
    // The inputs of each row, at its scan.
    let mut by_scan: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for (index, &scan) in scans_of.iter().enumerate() {
        for pin in &driven {
            let text = case.value(index, &pin.name);
            if text.is_empty() {
                continue;
            }
            let literal = literal(text, &pin.datatype).map_err(|error| {
                format(
                    "Rad {}, {}: {}",
                    &[&(index + 1).to_string(), &pin.name, &error],
                )
            })?;
            by_scan
                .entry(scan)
                .or_default()
                .push(format!("In_{} := {literal};", pin.name));
        }
    }
    if !by_scan.is_empty() {
        source.push_str("CASE ProcerionScan OF\n");
        for (scan, lines) in &by_scan {
            source.push_str(&format!("    {scan}: {}\n", lines.join(" ")));
        }
        source.push_str("END_CASE;\n");
    }
    let mut arguments: Vec<String> = driven
        .iter()
        .map(|pin| format!("{} := In_{}", pin.name, pin.name))
        .collect();
    if function {
        arguments.extend(
            outputs
                .iter()
                .map(|pin| format!("{} => Out_{}", pin.name, pin.name)),
        );
        source.push_str(&format!(
            "Result := {}({});\n",
            interface.name,
            arguments.join(", ")
        ));
    } else {
        source.push_str(&format!("Uut({});\n", arguments.join(", ")));
    }
    source.push_str("ProcerionScan := ProcerionScan + 1;\nEND_PROGRAM\n");

    let path_of = |pin: &ladder_blocks::Pin| -> String {
        let local = if function {
            if pin.name == ladder_blocks::RESULT {
                "RESULT".to_owned()
            } else if pin.direction == Direction::InOut {
                format!("IN_{}", pin.name)
            } else {
                format!("OUT_{}", pin.name)
            }
        } else if pin.direction == Direction::InOut {
            format!("IN_{}", pin.name)
        } else {
            format!("UUT.{}", pin.name)
        };
        format!("{INSTANCE}.{local}").to_ascii_uppercase()
    };
    let mut checks = Vec::new();
    let mut traces: Vec<String> = Vec::new();
    for (index, &scan) in scans_of.iter().enumerate() {
        for pin in interface
            .pins
            .iter()
            .filter(|p| p.direction != Direction::Input)
        {
            let text = case.value(index, &pin.name);
            if text.is_empty()
                || !case
                    .columns
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(&pin.name))
            {
                continue;
            }
            let expect = Expect::parse(text, &pin.datatype).map_err(|error| {
                format(
                    "Rad {}, {}: {}",
                    &[&(index + 1).to_string(), &pin.name, &error],
                )
            })?;
            let path = path_of(pin);
            if !traces.contains(&path) {
                traces.push(path.clone());
            }
            checks.push(Check {
                row: index,
                pin: pin.name.clone(),
                kind: pin.datatype.clone(),
                scan,
                path,
                expect,
            });
        }
    }
    if checks.is_empty() {
        return Err(
            tr("Testen forventer ingenting: fyll inn en forventet verdi for en utgang.").to_owned(),
        );
    }
    let scans = scans_of.last().copied().unwrap_or(0) as u64 + 1;
    Ok(Plan {
        source,
        cycle_ms: case.cycle_ms,
        scans,
        traces,
        checks,
    })
}

/// One check's result.
#[derive(Clone, Debug, PartialEq)]
pub struct Checked {
    pub row: usize,
    pub pin: String,
    pub actual: String,
    pub ok: bool,
}

/// A test run's result.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub checks: Vec<Checked>,
    pub fault: Option<String>,
    pub scans: u64,
    pub seconds: f64,
}

impl Outcome {
    pub fn passed(&self) -> bool {
        self.fault.is_none() && self.checks.iter().all(|c| c.ok)
    }
}

/// Judges the runtime's answer (`test_run::run`) by the plan.
pub fn evaluate(plan: &Plan, answer: &Value) -> Outcome {
    let fault = answer["fault"].as_str().map(str::to_owned);
    let checks = plan
        .checks
        .iter()
        .map(|check| {
            let actual = answer["trace"][&check.path].get(check.scan);
            match actual {
                Some(value) => Checked {
                    row: check.row,
                    pin: check.pin.clone(),
                    actual: shown(value, &check.kind),
                    ok: check.expect.check(value, &check.kind),
                },
                None => Checked {
                    row: check.row,
                    pin: check.pin.clone(),
                    actual: "—".into(),
                    ok: false,
                },
            }
        })
        .collect();
    Outcome {
        checks,
        fault,
        scans: answer["scans"].as_u64().unwrap_or(0),
        seconds: 0.0,
    }
}

/// The report of a test, as text.
pub fn report(case: &TestCase, outcome: &Outcome) -> String {
    let tr = crate::i18n::tr;
    let format = crate::i18n::format;
    let ok = outcome.checks.iter().filter(|c| c.ok).count();
    let mut text = format(
        "Test «{}» ({}, {} ms): {} – {} av {} kontroller",
        &[
            &case.name,
            &case.pou,
            &case.cycle_ms.to_string(),
            if outcome.passed() {
                tr("BESTÅTT")
            } else {
                tr("FEILET")
            },
            &ok.to_string(),
            &outcome.checks.len().to_string(),
        ],
    );
    text.push('\n');
    if let Some(fault) = &outcome.fault {
        text.push_str(&format(
            "Feil i programmet ved skann {}: {}",
            &[&outcome.scans.to_string(), fault],
        ));
        text.push('\n');
    }
    for check in &outcome.checks {
        let row = &case.rows[check.row];
        text.push_str(&format!(
            "{}\tt = {} ms\t{}\t{} {}\t{} {}\n",
            if check.ok { "OK" } else { tr("FEIL") },
            row.at_ms,
            check.pin,
            tr("forventet"),
            case.value(check.row, &check.pin),
            tr("fikk"),
            check.actual
        ));
    }
    text
}

// ---------------------------------------------------------------------------------------------
// In Studio

/// What a background run reports: (test index, result).
type Done = (usize, Result<Outcome, String>);

#[derive(Default)]
pub(crate) struct View {
    pub open: bool,
    pub selected: usize,
    /// Tests when there is no project information to keep them in.
    pub tests: Vec<TestCase>,
    pub results: BTreeMap<usize, Result<Outcome, String>>,
    pub running: Option<mpsc::Receiver<Done>>,
    pub queued: usize,
}

/// Everything a run needs, taken from Studio before the thread starts.
struct Job {
    index: usize,
    plan: Plan,
    source: String,
    task: crate::task::Settings,
    compiler: std::path::PathBuf,
    toolchain: String,
    runtime: std::path::PathBuf,
}

fn execute(job: &Job) -> Result<Outcome, String> {
    let started = std::time::Instant::now();
    let artifact = crate::build::compile_with_toolchain(
        job.source.clone(),
        job.task.clone(),
        None,
        &job.compiler,
        &job.toolchain,
        None,
        Vec::new(),
        |_| {},
    )?;
    let outcome = run_built(job, &artifact, started);
    crate::build::discard(&artifact);
    outcome
}

/// The answer of the runtime as a command: one JSON object. One that takes longer than `limit`,
/// as a loop in the program that never ends, is stopped.
pub(crate) fn runtime_answer(
    mut command: std::process::Command,
    runtime: &std::path::Path,
    limit: std::time::Duration,
) -> Result<Value, String> {
    use std::io::Read;
    use std::process::Stdio;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: {e}", runtime.display()))?;
    // Both are read while it runs, or a full pipe would hold it.
    let read = |mut from: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = from.read_to_end(&mut bytes);
            bytes
        })
    };
    let out = child.stdout.take().map(|s| read(Box::new(s)));
    let err = child.stderr.take().map(|s| read(Box::new(s)));
    let started = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break Some(status);
        }
        if started.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    let bytes = |thread: Option<std::thread::JoinHandle<Vec<u8>>>| {
        thread.and_then(|t| t.join().ok()).unwrap_or_default()
    };
    let (out, err) = (bytes(out), bytes(err));
    let Some(status) = status else {
        return Err(crate::i18n::format(
            "The program did not finish within {} s; a loop in it may never end.",
            &[&limit.as_secs().to_string()],
        ));
    };
    if !status.success() {
        let error = String::from_utf8_lossy(&err);
        return Err(error
            .lines()
            .last()
            .unwrap_or("")
            .trim_start_matches("procerion-runtime:")
            .trim()
            .to_owned());
    }
    serde_json::from_slice(&out).map_err(|e| e.to_string())
}

/// The longest a test may take.
const TEST_LIMIT: std::time::Duration = std::time::Duration::from_secs(120);

fn run_built(
    job: &Job,
    artifact: &crate::build::Artifact,
    started: std::time::Instant,
) -> Result<Outcome, String> {
    let mut command = std::process::Command::new(&job.runtime);
    command
        .arg("test")
        .arg(&artifact.zip)
        .args(["--cycle-ms", &job.plan.cycle_ms.to_string()])
        .args(["--scans", &job.plan.scans.to_string()])
        .args(["--trace", &job.plan.traces.join(",")]);
    let answer = runtime_answer(command, &job.runtime, TEST_LIMIT)?;
    let mut outcome = evaluate(&job.plan, &answer);
    outcome.seconds = started.elapsed().as_secs_f64();
    Ok(outcome)
}

impl Studio {
    pub(crate) fn tests(&self) -> &Vec<TestCase> {
        match &self.project_info {
            Some(info) => &info.tests,
            None => &self.test_manager.tests,
        }
    }

    pub(crate) fn tests_mut(&mut self) -> &mut Vec<TestCase> {
        match &mut self.project_info {
            Some(info) => &mut info.tests,
            None => &mut self.test_manager.tests,
        }
    }

    /// The function blocks and functions a test can be of: (name, object index).
    fn testable(&self) -> Vec<(String, usize)> {
        self.objects
            .iter()
            .enumerate()
            .filter(|(_, o)| {
                o.parent.is_none()
                    && matches!(
                        o.kind,
                        objects::Kind::FunctionBlock | objects::Kind::Function
                    )
                    && (o.language == objects::Language::St
                        || (o.language == objects::Language::Sfc
                            && o.kind == objects::Kind::FunctionBlock))
            })
            .map(|(i, o)| (o.name.clone(), i))
            .collect()
    }

    pub(crate) fn test_interface(&self, pou: &str) -> Option<(Interface, Option<u64>)> {
        let object = self
            .objects
            .iter()
            .find(|o| o.parent.is_none() && o.name.eq_ignore_ascii_case(pou))?;
        let text = match object.language {
            objects::Language::Sfc => &object.declarations,
            _ => &object.source,
        };
        Some((ladder_blocks::parse(&object.name, text), object.owner))
    }

    fn test_job(&self, index: usize) -> Result<Job, String> {
        let case = self.tests().get(index).ok_or("?")?.clone();
        let (interface, owner) = self
            .test_interface(&case.pou)
            .ok_or_else(|| crate::i18n::format("{} finnes ikke i prosjektet.", &[&case.pou]))?;
        let plan = plan(&case, &interface)?;
        let panel = match owner {
            None => &self.runtime,
            Some(id) => {
                &self
                    .instances
                    .iter()
                    .find(|d| d.id == id)
                    .ok_or("?")?
                    .runtime
            }
        };
        let (compiler, toolchain, runtime) = panel.test_tools()?;
        self.validate_library_sources()?;
        let mut task = crate::task::Settings {
            interval_ms: case.cycle_ms,
            ..Default::default()
        };
        task.set_calls(vec![crate::task::Call {
            program: PROGRAM.into(),
            instance: INSTANCE.into(),
        }]);
        let mut source = crate::source_bundle::assemble_entries(
            &[(PROGRAM.to_owned(), None, plan.source.clone())],
            owner,
            &self.objects,
        );
        source.push_str(&task.configuration(&[(PROGRAM.to_owned(), INSTANCE.to_owned())])?);
        Ok(Job {
            index,
            plan,
            source,
            task,
            compiler,
            toolchain,
            runtime,
        })
    }

    /// Runs one test and waits for it (the command line).
    pub(crate) fn run_test_now(&self, index: usize) -> Result<Outcome, String> {
        execute(&self.test_job(index)?)
    }

    /// Runs the tests `indices` one after the other in the background.
    pub(crate) fn run_tests(&mut self, indices: Vec<usize>) {
        if self.test_manager.running.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let mut jobs = Vec::new();
        for index in indices {
            match self.test_job(index) {
                Ok(job) => jobs.push(job),
                Err(error) => {
                    self.test_manager.results.insert(index, Err(error));
                }
            }
        }
        if jobs.is_empty() {
            return;
        }
        self.test_manager.queued = jobs.len();
        for job in &jobs {
            self.test_manager.results.remove(&job.index);
        }
        std::thread::spawn(move || {
            for job in jobs {
                let result = execute(&job);
                if sender.send((job.index, result)).is_err() {
                    return;
                }
            }
        });
        self.test_manager.running = Some(receiver);
    }

    fn poll_tests(&mut self, ctx: &egui::Context) {
        let Some(receiver) = &self.test_manager.running else {
            return;
        };
        loop {
            match receiver.try_recv() {
                Ok((index, result)) => {
                    self.test_manager.results.insert(index, result);
                    self.test_manager.queued = self.test_manager.queued.saturating_sub(1);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.test_manager.running = None;
                    self.test_manager.queued = 0;
                    return;
                }
            }
        }
    }

    pub(crate) fn test_manager_window(&mut self, ctx: &egui::Context) {
        self.poll_tests(ctx);
        if !self.test_manager.open {
            return;
        }
        let tr = crate::i18n::tr;
        let format = crate::i18n::format;
        let mut open = true;
        let mut run: Option<Vec<usize>> = None;
        let testable = self.testable();
        let busy = self.test_manager.running.is_some();
        let interfaces: BTreeMap<String, Interface> = testable
            .iter()
            .filter_map(|(name, _)| {
                self.test_interface(name)
                    .map(|(i, _)| (name.to_ascii_lowercase(), i))
            })
            .collect();
        egui::Window::new(tr("Testbehandler"))
            .id(egui::Id::unique("test-manager"))
            .open(&mut open)
            .default_size([980.0, 560.0])
            .resizable(true)
            .show(ctx, |ui| {
                let mut tests = std::mem::take(self.tests_mut());
                let view = &mut self.test_manager;
                ui.horizontal_top(|ui| {
                    // The list of tests.
                    ui.allocate_ui_with_layout(egui::vec2(240.0, ui.available_height()), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if ui.button(tr("+ Test")).clicked() {
                                let pou = testable.first().map(|t| t.0.clone()).unwrap_or_default();
                                let mut name = tr("Test").to_owned();
                                let mut n = 1;
                                while tests.iter().any(|t| t.name == name) {
                                    n += 1;
                                    name = format!("{} {n}", tr("Test"));
                                }
                                let columns = interfaces.get(&pou.to_ascii_lowercase()).map(|i| i.pins.iter().map(|p| p.name.clone()).collect()).unwrap_or_default();
                                tests.push(TestCase { name, pou, cycle_ms: 10, columns, rows: vec![TestRow::default()], ..Default::default() });
                                view.selected = tests.len() - 1;
                            }
                            if ui.add_enabled(!busy && !tests.is_empty(), egui::Button::new(tr("Kjør alle"))).clicked() {
                                run = Some((0..tests.len()).collect());
                            }
                        });
                        ui.separator();
                        egui::ScrollArea::vertical().id_salt("test-list").show(ui, |ui| {
                            for (index, test) in tests.iter().enumerate() {
                                let mark = match view.results.get(&index) {
                                    Some(Ok(outcome)) if outcome.passed() => "✔",
                                    Some(_) => "✖",
                                    None => "·",
                                };
                                let text = format!("{mark} {}  ({})", test.name, test.pou);
                                if ui.selectable_label(view.selected == index, text).clicked() {
                                    view.selected = index;
                                }
                            }
                        });
                        let passed = view.results.values().filter(|r| matches!(r, Ok(o) if o.passed())).count();
                        if !view.results.is_empty() {
                            ui.separator();
                            ui.label(format("{} av {} bestått", &[&passed.to_string(), &view.results.len().to_string()]));
                        }
                        if busy {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(format("Kjører … ({} igjen)", &[&view.queued.to_string()]));
                            });
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        let Some(case) = tests.get_mut(view.selected) else {
                            ui.weak(if testable.is_empty() {
                                tr("Prosjektet har ingen funksjonsblokk eller funksjon å teste.")
                            } else {
                                tr("Lag en test med «+ Test».")
                            });
                            return;
                        };
                        let index = view.selected;
                        let mut remove = false;
                        egui::Grid::new("test-head").num_columns(4).show(ui, |ui| {
                            ui.label(tr("Navn"));
                            ui.add(crate::theme::field(&mut case.name).desired_width(212.0));
                            ui.label("POU");
                            egui::ComboBox::from_id_salt("test-pou").selected_text(&case.pou).show_ui(ui, |ui| {
                                for (name, _) in &testable {
                                    if ui.selectable_label(case.pou.eq_ignore_ascii_case(name), name).clicked() && !case.pou.eq_ignore_ascii_case(name) {
                                        case.pou = name.clone();
                                        case.columns = interfaces.get(&name.to_ascii_lowercase()).map(|i| i.pins.iter().map(|p| p.name.clone()).collect()).unwrap_or_default();
                                    }
                                }
                            });
                            ui.end_row();
                            ui.label(tr("Syklus"));
                            ui.add(egui::DragValue::new(&mut case.cycle_ms).range(1..=60_000).suffix(" ms"));
                            ui.label(tr("Beskrivelse"));
                            ui.add(crate::theme::field(&mut case.description).desired_width(272.0));
                            ui.end_row();
                        });
                        let interface = interfaces.get(&case.pou.to_ascii_lowercase());
                        ui.horizontal_wrapped(|ui| {
                            if ui.add_enabled(!busy, egui::Button::new(tr("Kjør testen"))).clicked() {
                                run = Some(vec![index]);
                            }
                            if ui.button(tr("+ Rad")).clicked() {
                                let at = case.rows.last().map_or(0, |r| r.at_ms + 10 * case.cycle_ms as u64);
                                case.rows.push(TestRow { at_ms: at, values: BTreeMap::new() });
                            }
                            if let Some(interface) = interface {
                                procerion_ui::menu::button(ui, tr("Kolonner"), |ui| {
                                    for pin in &interface.pins {
                                        let mut shown = case.columns.iter().any(|c| c.eq_ignore_ascii_case(&pin.name));
                                        let direction = match pin.direction {
                                            Direction::Input => tr("inn"),
                                            Direction::Output => tr("ut"),
                                            Direction::InOut => tr("inn/ut"),
                                        };
                                        if ui.checkbox(&mut shown, format!("{} : {} ({direction})", pin.name, pin.datatype)).changed() {
                                            if shown {
                                                case.columns = interface.pins.iter().filter(|p| p.name == pin.name || case.columns.iter().any(|c| c.eq_ignore_ascii_case(&p.name))).map(|p| p.name.clone()).collect();
                                            } else {
                                                case.columns.retain(|c| !c.eq_ignore_ascii_case(&pin.name));
                                            }
                                        }
                                    }
                                });
                            }
                            if let Some(Ok(outcome)) = view.results.get(&index) {
                                if ui.button(tr("Kopier rapport")).clicked() {
                                    ui.ctx().copy_text(report(case, outcome));
                                }
                            }
                            if ui.button(tr("Slett testen")).clicked() {
                                remove = true;
                            }
                        });
                        match view.results.get(&index) {
                            Some(Ok(outcome)) => {
                                let ok = outcome.checks.iter().filter(|c| c.ok).count();
                                let line = format("{} av {} kontroller · {} skann · {} s", &[&ok.to_string(), &outcome.checks.len().to_string(), &outcome.scans.to_string(), &format!("{:.1}", outcome.seconds)]);
                                if outcome.passed() {
                                    ui.colored_label(egui::Color32::from_rgb(60, 160, 80), format!("✔ {} · {line}", tr("Bestått")));
                                } else {
                                    ui.colored_label(crate::theme::error(), format!("✖ {} · {line}", tr("Feilet")));
                                }
                                if let Some(fault) = &outcome.fault {
                                    ui.colored_label(crate::theme::error(), format("Feil i programmet ved skann {}: {}", &[&outcome.scans.to_string(), fault]));
                                }
                            }
                            Some(Err(error)) => {
                                ui.colored_label(crate::theme::error(), error);
                            }
                            None => {}
                        }
                        let Some(interface) = interface else {
                            ui.colored_label(crate::theme::warning(), format("{} finnes ikke i prosjektet.", &[&case.pou]));
                            if remove {
                                tests.remove(index);
                                view.selected = view.selected.saturating_sub(1);
                            }
                            return;
                        };
                        ui.weak(tr("Innganger holder verdien fra raden sin; utganger sjekkes ved radens tid. Forventet: 12, 21.5 ±0.2, 20..22, >= 5, T#2s, TRUE. Tom celle sjekkes ikke."));
                        ui.separator();
                        let results: BTreeMap<(usize, String), &Checked> = match view.results.get(&index) {
                            Some(Ok(outcome)) => outcome.checks.iter().map(|c| ((c.row, c.pin.to_ascii_lowercase()), c)).collect(),
                            _ => BTreeMap::new(),
                        };
                        let pins: Vec<&ladder_blocks::Pin> = case
                            .columns
                            .iter()
                            .filter_map(|c| interface.pin(c))
                            .collect();
                        let mut delete_row = None;
                        let height = ui.available_height();
                        crate::wide_table::scroll(ui, "test-table", height, |ui| {
                            let mut times = crate::wide_table::Pinned::new(72.);
                            egui::Grid::new("test-rows").striped(true).num_columns(pins.len() + 2).show(ui, |ui| {
                                times.cell(ui);
                                for pin in &pins {
                                    let arrow = if pin.direction == Direction::Input { "→" } else { "✓" };
                                    ui.strong(format!("{arrow} {}", pin.name)).on_hover_text(&pin.datatype);
                                }
                                ui.label("");
                                ui.end_row();
                                for (row, values) in case.rows.iter_mut().enumerate() {
                                    times.cell(ui);
                                    for pin in &pins {
                                        let key = values
                                            .values
                                            .keys()
                                            .find(|k| k.eq_ignore_ascii_case(&pin.name))
                                            .cloned()
                                            .unwrap_or_else(|| pin.name.clone());
                                        let cell = values.values.entry(key.clone()).or_default();
                                        let result = results.get(&(row, pin.name.to_ascii_lowercase()));
                                        ui.horizontal(|ui| {
                                            let mut edit = crate::theme::field(cell).desired_width(102.0);
                                            if let Some(result) = result {
                                                let color = if result.ok { egui::Color32::from_rgb(60, 160, 80) } else { crate::theme::error() };
                                                edit = edit.text_color(color);
                                            }
                                            let response = ui.add(edit);
                                            if let Some(result) = result {
                                                if !result.ok {
                                                    ui.colored_label(crate::theme::error(), &result.actual);
                                                }
                                                response.on_hover_text(format("Fikk {}", &[&result.actual]));
                                            }
                                        });
                                        if cell.is_empty() {
                                            values.values.remove(&key);
                                        }
                                    }
                                    if ui.small_button("×").on_hover_text(tr("Fjern raden")).clicked() {
                                        delete_row = Some(row);
                                    }
                                    ui.end_row();
                                }
                            });
                            times.show(ui, |ui, row| {
                                if let Some(at) = row.checked_sub(1) {
                                    ui.add(egui::DragValue::new(&mut case.rows[at].at_ms).speed(case.cycle_ms as f64));
                                } else {
                                    crate::theme::column(ui, tr("Tid (ms)"));
                                }
                            });
                        });
                        if let Some(row) = delete_row {
                            case.rows.remove(row);
                            view.results.remove(&index);
                        }
                        if remove {
                            tests.remove(index);
                            view.results.clear();
                            view.selected = view.selected.saturating_sub(1);
                        }
                    });
                });
                *self.tests_mut() = tests;
            });
        if let Some(indices) = run {
            self.run_tests(indices);
        }
        self.test_manager.open = open;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counter() -> Interface {
        ladder_blocks::parse(
            "FB_Counter",
            "FUNCTION_BLOCK FB_Counter\nVAR_INPUT\n    Enable : BOOL;\n    Step : INT := 1;\n    Delay : TIME;\nEND_VAR\nVAR_OUTPUT\n    Count : INT;\n    Ready : BOOL;\n    Level : REAL;\nEND_VAR\nEND_FUNCTION_BLOCK\n",
        )
    }

    fn row(at_ms: u64, values: &[(&str, &str)]) -> TestRow {
        TestRow {
            at_ms,
            values: values
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        }
    }

    #[test]
    fn the_test_program_drives_the_inputs_at_their_scans_and_traces_the_outputs() {
        let case = TestCase {
            name: "Counts".into(),
            pou: "FB_Counter".into(),
            cycle_ms: 10,
            columns: vec![
                "Enable".into(),
                "Delay".into(),
                "Count".into(),
                "Ready".into(),
            ],
            rows: vec![
                row(
                    0,
                    &[("Enable", "TRUE"), ("Delay", "T#1.5s"), ("Count", "1")],
                ),
                row(50, &[("Count", ">= 5"), ("Ready", "FALSE")]),
                row(100, &[("Enable", "FALSE"), ("Count", "9..11")]),
            ],
            ..Default::default()
        };
        let plan = plan(&case, &counter()).unwrap();
        assert!(
            plan.source.contains("    Uut : FB_Counter;\n"),
            "{}",
            plan.source
        );
        assert!(
            plan.source
                .contains("    In_Enable : BOOL;\n    In_Delay : TIME;\n"),
            "{}",
            plan.source
        );
        assert!(
            !plan.source.contains("In_Step"),
            "a pin without a column keeps its own value"
        );
        assert!(
            plan.source.contains(
                "    0: In_Enable := TRUE; In_Delay := T#1500ms;\n    10: In_Enable := FALSE;\n"
            ),
            "{}",
            plan.source
        );
        assert!(
            plan.source
                .contains("Uut(Enable := In_Enable, Delay := In_Delay);"),
            "{}",
            plan.source
        );
        assert_eq!(plan.scans, 11);
        assert_eq!(
            plan.traces,
            vec![
                "PROCERIONTESTINSTANCE.UUT.COUNT",
                "PROCERIONTESTINSTANCE.UUT.READY"
            ]
        );
        let at: Vec<(usize, &str, usize)> = plan
            .checks
            .iter()
            .map(|c| (c.row, c.pin.as_str(), c.scan))
            .collect();
        assert_eq!(
            at,
            vec![
                (0, "Count", 0),
                (1, "Count", 5),
                (1, "Ready", 5),
                (2, "Count", 10)
            ]
        );

        // The runtime's answer: one value per scan.
        let answer = serde_json::json!({
            "scans": 11, "fault": null,
            "trace": {
                "PROCERIONTESTINSTANCE.UUT.COUNT": [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12],
                "PROCERIONTESTINSTANCE.UUT.READY": [false, false, false, false, false, true, true, true, true, true, true],
            }
        });
        let outcome = evaluate(&plan, &answer);
        let results: Vec<(bool, &str)> = outcome
            .checks
            .iter()
            .map(|c| (c.ok, c.actual.as_str()))
            .collect();
        assert_eq!(
            results,
            vec![(true, "1"), (true, "6"), (false, "TRUE"), (false, "12")]
        );
        assert!(!outcome.passed());
        let report = report(&case, &outcome);
        assert!(report.contains("2 of 4"), "{report}");
    }

    #[test]
    fn a_function_is_called_with_its_inputs_and_its_result_is_traced() {
        let interface = ladder_blocks::parse(
            "Scale",
            "FUNCTION Scale : REAL\nVAR_INPUT\n    Raw : INT;\n    Gain : REAL;\nEND_VAR\nScale := Raw * Gain;\nEND_FUNCTION\n",
        );
        let case = TestCase {
            name: "Scale".into(),
            pou: "Scale".into(),
            cycle_ms: 10,
            columns: vec!["Raw".into(), "Gain".into(), ladder_blocks::RESULT.into()],
            rows: vec![row(
                0,
                &[
                    ("Raw", "10"),
                    ("Gain", "0.5"),
                    (ladder_blocks::RESULT, "5 ±0.01"),
                ],
            )],
            ..Default::default()
        };
        let plan = plan(&case, &interface).unwrap();
        assert!(
            plan.source
                .contains("Result := Scale(Raw := In_Raw, Gain := In_Gain);"),
            "{}",
            plan.source
        );
        assert!(
            plan.source
                .contains("    0: In_Raw := 10; In_Gain := 0.5;\n"),
            "{}",
            plan.source
        );
        assert_eq!(plan.traces, vec!["PROCERIONTESTINSTANCE.RESULT"]);
    }

    #[test]
    fn expected_values_take_tolerances_ranges_comparisons_and_times() {
        let check = |text: &str, kind: &str, actual: Value| {
            Expect::parse(text, kind).unwrap().check(&actual, kind)
        };
        assert!(check("21.5 ±0.2", "REAL", serde_json::json!(21.62)));
        assert!(!check("21.5 +- 0.1", "REAL", serde_json::json!(21.62)));
        assert!(check("20..22", "INT", serde_json::json!(21)));
        assert!(check(">= 5", "DINT", serde_json::json!(5)));
        assert!(!check("<> 0", "DINT", serde_json::json!(0)));
        assert!(check("TRUE", "BOOL", serde_json::json!(true)));
        assert!(check("T#2s", "TIME", serde_json::json!(2_000_000_000i64)));
        // As the runtime writes it.
        assert!(check("T#2s", "TIME", serde_json::json!("2000000000")));
        assert_eq!(shown(&serde_json::json!("2000000000"), "TIME"), "T#2000ms");
        assert!(check("'Ready'", "STRING", serde_json::json!("Ready")));
        assert!(Expect::parse("lots", "INT").is_err());
        assert_eq!(literal("21,5", "REAL").unwrap(), "21.5");
        assert!(literal("'It''s'", "STRING").is_ok());
        assert!(literal("x", "INT").is_err());
    }

    #[test]
    fn rows_must_fall_on_whole_cycles_and_go_forward() {
        let mut case = TestCase {
            name: "T".into(),
            pou: "FB_Counter".into(),
            cycle_ms: 10,
            columns: vec!["Count".into()],
            rows: vec![row(0, &[("Count", "0")]), row(15, &[("Count", "1")])],
            ..Default::default()
        };
        assert!(plan(&case, &counter()).unwrap_err().contains("15"));
        case.rows[1].at_ms = 0;
        case.rows[0].at_ms = 20;
        assert!(plan(&case, &counter()).is_err());
        case.rows = vec![row(0, &[("Enable", "TRUE")])];
        assert!(plan(&case, &counter()).is_err(), "nothing expected");
    }

    #[test]
    fn a_test_survives_the_project_file() {
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct File {
            name: String,
            tests: Vec<TestCase>,
        }
        let file = File {
            name: "x".into(),
            tests: vec![TestCase {
                name: "T".into(),
                pou: "FB_Counter".into(),
                cycle_ms: 10,
                description: "Counts up".into(),
                columns: vec!["Enable".into(), "Count".into()],
                rows: vec![row(0, &[("Enable", "TRUE")]), row(50, &[("Count", "5")])],
            }],
        };
        let text = toml::to_string(&file).unwrap();
        assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
    }

    /// The whole way: Studio builds the test program with the project's function block and the
    /// Procerion runtime runs it (needs the tools: PROCERION_TEST_ROOT unset skips it).
    #[test]
    #[ignore]
    fn a_test_of_a_function_block_runs_on_the_procerion_runtime() {
        let mut studio = Studio::new();
        let mut block = objects::Object::new(
            None,
            "FB_Delay".into(),
            objects::Kind::FunctionBlock,
            objects::Language::St,
            "",
        );
        block.source = "FUNCTION_BLOCK FB_Delay\nVAR_INPUT\n    Start : BOOL;\nEND_VAR\nVAR_OUTPUT\n    Done : BOOL;\n    Count : DINT;\nEND_VAR\nVAR\n    Timer : TON;\nEND_VAR\nTimer(IN := Start, PT := T#100ms);\nDone := Timer.Q;\nIF Start THEN Count := Count + 1; END_IF;\nEND_FUNCTION_BLOCK\n".into();
        studio.objects.push(block);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let catalog = plc_catalog::RuntimeCatalog::discover(&root.join("packages"));
        let model = catalog
            .models()
            .into_iter()
            .find(|m| m.package.id == "org.procerion.runtime")
            .unwrap();
        studio.runtime.select_model(&model);
        *studio.tests_mut() = vec![TestCase {
            name: "Delay".into(),
            pou: "FB_Delay".into(),
            cycle_ms: 10,
            columns: vec!["Start".into(), "Done".into(), "Count".into()],
            rows: vec![
                row(0, &[("Start", "FALSE"), ("Done", "FALSE")]),
                row(50, &[("Start", "TRUE"), ("Done", "FALSE")]),
                row(140, &[("Done", "FALSE"), ("Count", "10")]),
                row(150, &[("Done", "TRUE")]),
                row(200, &[("Count", "16")]),
            ],
            ..Default::default()
        }];
        let job = studio.test_job(0).unwrap();
        let outcome = execute(&job).unwrap_or_else(|error| panic!("{error}"));
        assert!(outcome.passed(), "{}", report(&studio.tests()[0], &outcome));
        // A wrong expectation fails, with the value it got.
        studio.tests_mut()[0].rows[3]
            .values
            .insert("Done".into(), "FALSE".into());
        let outcome = execute(&studio.test_job(0).unwrap()).unwrap();
        assert!(!outcome.passed());
        assert_eq!(
            outcome.checks.iter().find(|c| !c.ok).unwrap().actual,
            "TRUE"
        );
    }
}
