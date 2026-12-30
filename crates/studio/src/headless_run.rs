//! The program run on this computer without the window (Studio 0.999.378): on a simulated clock,
//! with values written at given times and others recorded (`procerion-runtime simulate`), and the
//! recordings read back and given to the scope's analyses. A recording is the scope's own
//! `.pscope` file, so the user opens the same samples in Studio. No PLC and no network.
use crate::diagram_json;
use crate::headless::Session;
use crate::scope::{RecordedChannel, Recording, Scope};
use crate::scope_analysis::{Analyser, Key};
use plc_runtime_client::analysis::{Analyse, Fresh, Samples, MAX_SAMPLES};
use plc_runtime_client::scope::{ScopeEvent, EVENT_ALARM, EVENT_FORCE, EVENT_RELEASE, EVENT_WRITE};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Samples when `sample_ms` is left out: every scan of a short run, fewer of a long one.
const SAMPLES: u64 = 50_000;
/// The most channels in a recording.
const MAX_CHANNELS: usize = 64;
/// The longest real time a run may be given.
const MAX_LIMIT_S: u64 = 300;
/// The rows of the table in an answer.
const POINTS: usize = 11;
const MAX_POINTS: usize = 200;
/// Changes told of each variable in an answer.
const CHANGES: usize = 20;
/// Samples an analysis that counts gets at a time.
const FRESH: usize = 20_000;
/// The longest list of numbers in an analysis' answer.
const CURVE: usize = 25;

/// What the user or the agent asks for.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Setup {
    duration_s: f64,
    #[serde(default)]
    record: Vec<String>,
    /// A trace of the project: its channels are recorded too, with their limits and math.
    #[serde(default)]
    trace: Option<String>,
    #[serde(default)]
    watch: Vec<String>,
    #[serde(default)]
    steps: Vec<Step>,
    #[serde(default)]
    sample_ms: Option<u64>,
    /// The recording begins here; what comes before is only run.
    #[serde(default)]
    record_from_s: Option<f64>,
    #[serde(default)]
    cycle_ms: Option<u64>,
    #[serde(default)]
    start_utc: Option<String>,
    #[serde(default)]
    points: Option<usize>,
    #[serde(default)]
    limit_s: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    #[serde(default)]
    at_s: f64,
    #[serde(default)]
    set: BTreeMap<String, Value>,
    #[serde(default)]
    force: BTreeMap<String, Value>,
    #[serde(default)]
    release: Vec<String>,
}

/// Whether a simulation is written as it should be.
#[cfg(test)]
pub(crate) fn understood(setup: &Value) -> Result<(), String> {
    diagram_json::typed::<Setup>(setup).map(drop)
}

/// Which analyses of a recording, and what of them.
#[derive(Default)]
pub struct Analysis<'a> {
    /// A view of the project, or
    pub view: Option<&'a str>,
    /// one tool with its inputs and settings by id.
    pub tool: Option<&'a str>,
    pub inputs: Option<&'a Value>,
    pub settings: Option<&'a Value>,
    /// The moment to look at; the end when none.
    pub at_s: Option<f64>,
    /// Only these panels, with commas between.
    pub panels: Option<&'a str>,
}

/// A program built for this computer, kept until it changes.
pub(crate) struct Program {
    source: String,
    /// A copy of the package; the build's own folder goes when the command is done.
    package: PathBuf,
    md5: String,
}
impl Drop for Program {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.package);
    }
}

/// Where the runtime gets what it runs, for a moment.
fn work_file(ending: &str) -> Result<PathBuf, String> {
    static FILES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let folder = std::env::temp_dir().join("procerion-simulate");
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let file = FILES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Ok(folder.join(format!("{}-{file}.{ending}", std::process::id())))
}

/// The built variable that `name` means: its path in any case, or the path without the
/// program's instance when only one program has it.
fn find<'a>(built: &'a [(String, String)], name: &str) -> Result<&'a (String, String), String> {
    let name = name.trim();
    if let Some(found) = built.iter().find(|(p, _)| p.eq_ignore_ascii_case(name)) {
        return Ok(found);
    }
    let inside: Vec<_> = built
        .iter()
        .filter(|(p, _)| {
            p.split_once('.')
                .is_some_and(|(_, rest)| rest.eq_ignore_ascii_case(name))
        })
        .collect();
    match inside.as_slice() {
        [one] => return Ok(one),
        [] => {}
        many => {
            let paths: Vec<_> = many.iter().map(|(p, _)| p.as_str()).collect();
            return Err(format!(
                "{name} is in several programs: {}.",
                paths.join(", ")
            ));
        }
    }
    let last = name.rsplit('.').next().unwrap_or(name).to_uppercase();
    let near: Vec<_> = built
        .iter()
        .filter(|(p, _)| !last.is_empty() && p.to_uppercase().contains(&last))
        .take(5)
        .map(|(p, _)| p.as_str())
        .collect();
    Err(if near.is_empty() {
        format!("The program has no variable {name}. The variables are known after a build.")
    } else {
        format!(
            "The program has no variable {name}. Near it: {}.",
            near.join(", ")
        )
    })
}

/// A value as JSON or as ST writes it, for a variable of `kind`.
fn iec(path: &str, kind: &str, value: &Value) -> Result<Value, String> {
    let text = match value {
        Value::String(text) => text.clone(),
        Value::Bool(_) | Value::Number(_) => value.to_string(),
        _ => {
            return Err(format!(
                "{path} takes one value, such as TRUE, 12.5 or \"T#5s\"."
            ))
        }
    };
    plc_studio::iec_text::parse(kind, &text)
        .map(|v| v.to_json())
        .map_err(|e| format!("{path}: {e}"))
}

/// Milliseconds of a time in seconds.
fn ms(seconds: f64, what: &str) -> Result<u64, String> {
    if !seconds.is_finite() || !(0. ..=1e9).contains(&seconds) {
        return Err(format!("{what} is a number of seconds from 0."));
    }
    Ok((seconds * 1000.).round() as u64)
}

/// Six digits are enough to judge by, and short to read.
fn short(value: f64) -> Value {
    if !value.is_finite() {
        return Value::Null;
    }
    let rounded: f64 = format!("{value:.5e}").parse().unwrap_or(value);
    if rounded.fract() == 0. && rounded.abs() < 1e15 {
        json!(rounded as i64)
    } else {
        json!(rounded)
    }
}

/// TIME comes as nanoseconds and is told in milliseconds.
fn scale(kind: &str) -> f64 {
    if kind == "TIME" {
        1e-6
    } else {
        1.
    }
}

/// What the answer tells of each channel, and a table of all at even times.
fn summary(
    times: &[f64],
    channels: &[(String, String, String, Vec<f64>)],
    points: usize,
) -> (Vec<Value>, Value) {
    let told = channels
        .iter()
        .map(|(path, kind, unit, values)| {
            let by = scale(kind);
            let mut one = json!({ "path": path, "type": kind });
            let unit = if kind == "TIME" { "ms" } else { unit };
            if !unit.is_empty() {
                one["unit"] = json!(unit);
            }
            one["first"] = short(values.first().copied().unwrap_or(f64::NAN) * by);
            one["last"] = short(values.last().copied().unwrap_or(f64::NAN) * by);
            let found = crate::scope_math::stats(times, values, kind == "BOOL");
            if let Some(s) = found {
                if let Some(high) = s.high {
                    one["true_percent"] = short(high * 100.);
                } else {
                    one["min"] = short(s.min * by);
                    one["max"] = short(s.max * by);
                    one["mean"] = short(s.mean * by);
                    one["rms"] = short(s.rms * by);
                }
                if let Some(frequency) = s.frequency {
                    one["frequency_hz"] = short(frequency);
                }
            }
            one
        })
        .collect();
    let rows = spread(times.len(), points);
    let mut columns = vec!["s".to_owned()];
    columns.extend(channels.iter().map(|c| c.0.clone()));
    let table: Vec<Vec<Value>> = rows
        .iter()
        .map(|&row| {
            let mut line = vec![short(times[row])];
            line.extend(channels.iter().map(|(_, kind, _, values)| {
                short(values.get(row).copied().unwrap_or(f64::NAN) * scale(kind))
            }));
            line
        })
        .collect();
    (told, json!({ "columns": columns, "rows": table }))
}

/// `most` indices spread evenly over `count`, the first and the last among them.
fn spread(count: usize, most: usize) -> Vec<usize> {
    if count <= most.max(2) {
        return (0..count).collect();
    }
    let most = most.max(2);
    (0..most).map(|n| n * (count - 1) / (most - 1)).collect()
}

fn points(asked: Option<usize>) -> usize {
    asked.unwrap_or(POINTS).clamp(2, MAX_POINTS)
}

impl Session {
    /// The program built for this computer; the last one again when nothing has changed.
    fn program(&mut self) -> Result<Result<(), Value>, String> {
        let refused = |error: String| json!({ "ok": false, "problems": [{ "kind": "project", "severity": "error", "message": error }] });
        let source = match self.studio.configured_build_source() {
            Ok(source) => source,
            Err(error) => return Ok(Err(refused(error))),
        };
        if self.simulated.as_ref().is_some_and(|p| p.source == source) {
            return Ok(Ok(()));
        }
        self.simulated = None;
        let panel = self.studio.current_runtime();
        let (compiler, toolchain, _) = panel.test_tools()?;
        let task = panel.task.clone();
        let built = crate::build::compile_with_toolchain(
            source.clone(),
            task,
            None,
            &compiler,
            &toolchain,
            None,
            Vec::new(),
            |_| {},
        );
        match built {
            Ok(artifact) => {
                let variables = artifact.variables.iter();
                self.built = Some(
                    variables
                        .map(|v| (v.path.clone(), v.kind.clone()))
                        .collect(),
                );
                let package = work_file("prcpkg")?;
                let copied = std::fs::copy(&artifact.zip, &package);
                crate::build::discard(&artifact);
                // Owned before the copy is judged, so a broken one goes too.
                let program = Program {
                    source,
                    package,
                    md5: artifact.md5,
                };
                copied.map_err(|e| format!("{}: {e}", program.package.display()))?;
                self.simulated = Some(program);
                Ok(Ok(()))
            }
            Err(log) => Ok(Err(self.build_failed(&log))),
        }
    }

    /// Runs the program as `setup` says and gives what the variables did; the samples go to
    /// `out` for the scope.
    pub fn simulate(
        &mut self,
        device: Option<&str>,
        setup: &Value,
        out: Option<&Path>,
    ) -> Result<Value, String> {
        let setup: Setup = diagram_json::typed(setup)?;
        let device = self.device(device)?;
        self.select(device);
        if let Err(failed) = self.program()? {
            return Ok(failed);
        }
        let panel = self.studio.current_runtime();
        let (_, _, runtime) = panel.test_tools()?;
        let task = panel.task.clone();
        let program = self.simulated.as_ref().ok_or("There is no program.")?;
        let built: Vec<(String, String)> = self.built.clone().unwrap_or_default();

        let cycle_ms = setup
            .cycle_ms
            .unwrap_or_else(|| u64::from(task.base_cycle_ms()));
        if cycle_ms == 0 {
            return Err("cycle_ms must be at least 1.".into());
        }
        let duration = ms(setup.duration_s, "duration_s")?;
        let scans = duration.div_ceil(cycle_ms).max(1);
        let from = ms(setup.record_from_s.unwrap_or(0.), "record_from_s")?.div_ceil(cycle_ms);
        if from >= scans {
            return Err("record_from_s comes after the end.".into());
        }
        let every = match setup.sample_ms {
            Some(sample) => (sample / cycle_ms).max(1),
            None => (scans - from).div_ceil(SAMPLES),
        };
        let limit = setup.limit_s.unwrap_or(60).clamp(1, MAX_LIMIT_S);
        let utc = setup
            .start_utc
            .as_deref()
            .map(|text| {
                plc_runtime_client::datasources::timestamp_seconds(text).ok_or_else(|| {
                    format!("start_utc is a time such as 2026-12-29T06:00:00Z, not {text}.")
                })
            })
            .transpose()?
            .or_else(|| {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
                now.ok().map(|d| d.as_secs() as i64)
            });

        // What is recorded: the names given, then the trace's channels.
        let mut channels: Vec<RecordedChannel> = Vec::new();
        let mut watch: BTreeSet<String> = BTreeSet::new();
        let add = |channels: &mut Vec<RecordedChannel>, channel: RecordedChannel| {
            if !channels.iter().any(|c| c.path == channel.path) {
                channels.push(channel);
            }
        };
        for name in &setup.record {
            let (path, kind) = find(&built, name)?;
            if kind == "STRING" {
                watch.insert(path.clone());
            } else {
                add(&mut channels, RecordedChannel::new(path, kind));
            }
        }
        if let Some(name) = &setup.trace {
            let trace = panel
                .scope
                .traces
                .iter()
                .find(|t| t.name.eq_ignore_ascii_case(name))
                .ok_or_else(|| format!("The PLC has no trace {name}."))?;
            for channel in trace.channels.iter().filter(|c| c.instrument.is_none()) {
                let mut one = RecordedChannel::of(channel);
                if channel.math.is_none() {
                    let (path, kind) = find(&built, &channel.path)?;
                    (one.path, one.kind) = (path.clone(), kind.clone());
                }
                add(&mut channels, one);
            }
        }
        let recorded: Vec<RecordedChannel> = channels
            .iter()
            .filter(|c| c.math.is_none())
            .cloned()
            .collect();
        if recorded.len() > MAX_CHANNELS {
            return Err(format!("At most {MAX_CHANNELS} recorded variables."));
        }
        for name in &setup.watch {
            watch.insert(find(&built, name)?.0.clone());
        }
        watch.extend(
            recorded
                .iter()
                .filter(|c| c.kind == "BOOL")
                .map(|c| c.path.clone()),
        );
        let asked = watch.clone();
        // The alarms are told without being asked for.
        let alarms: BTreeMap<String, String> = built
            .iter()
            .filter(|(_, kind)| kind == "BOOL")
            .filter_map(|(path, _)| {
                let (_, name) = path.split_once('.')?;
                let name = name.strip_prefix("ALARM_")?.strip_suffix("_ACTIVE")?;
                // As the alarm configuration writes it.
                let configured = panel.alarms.iter().flat_map(|a| &a.alarms);
                let name = configured
                    .map(|a| a.name.as_str())
                    .find(|n| n.eq_ignore_ascii_case(name))
                    .unwrap_or(name);
                Some((path.clone(), name.to_owned()))
            })
            .take(300)
            .collect();
        watch.extend(alarms.keys().cloned());

        let mut writes = Vec::new();
        let mut events = Vec::new();
        for step in &setup.steps {
            let at_ms = ms(step.at_s, "at_s")?;
            let kinds = [
                ("write", EVENT_WRITE, &step.set),
                ("force", EVENT_FORCE, &step.force),
            ];
            for (how, event, values) in kinds {
                for (name, value) in values {
                    let (path, kind) = find(&built, name)?;
                    let given = iec(path, kind, value)?;
                    writes
                        .push(json!({ "at_ms": at_ms, "path": path, "kind": how, "value": given }));
                    let value = value
                        .as_str()
                        .map_or_else(|| value.to_string(), str::to_owned);
                    events.push((at_ms, event, format!("{path} := {}", value.to_uppercase())));
                }
            }
            for name in &step.release {
                let (path, _) = find(&built, name)?;
                writes.push(json!({ "at_ms": at_ms, "path": path, "kind": "release" }));
                events.push((at_ms, EVENT_RELEASE, path.clone()));
            }
        }
        if let Some((late, _, text)) = events.iter().find(|(at, _, _)| *at >= duration) {
            return Err(format!(
                "The step at {} s ({text}) comes after the end, {} s.",
                *late as f64 / 1000.,
                setup.duration_s
            ));
        }

        let mut order = json!({
            "cycle_ms": cycle_ms, "scans": scans, "every": every, "limit_s": limit, "utc": utc,
            "record": recorded.iter().map(|c| &c.path).collect::<Vec<_>>(),
            "watch": watch, "writes": writes,
        });
        if from > 0 {
            order["record_from"] = json!(from);
        }
        let started = Instant::now();
        let file = work_file("json")?;
        std::fs::write(&file, order.to_string()).map_err(|e| format!("{}: {e}", file.display()))?;
        let mut command = std::process::Command::new(&runtime);
        command
            .arg("simulate")
            .arg(&program.package)
            .arg(&file);
        // The runtime ends by itself between two scans; a loop that never ends is stopped here.
        let answer =
            crate::test_manager::runtime_answer(command, &runtime, Duration::from_secs(limit + 10));
        let _ = std::fs::remove_file(&file);
        let answer = answer.map_err(|e| {
            if e.contains("usage: procerion-runtime") || e.contains("procerion-runtime --version") {
                "The Procerion runtime for this computer is older than 0.96.0 and cannot simulate."
                    .to_owned()
            } else if e.contains("record_from") {
                "The Procerion runtime for this computer is older than 0.97.0 and takes no record_from_s."
                    .to_owned()
            } else {
                e
            }
        })?;

        let samples = answer["samples"].as_u64().unwrap_or(0) as usize;
        let sample_ns = every * cycle_ms * 1_000_000;
        let from_ns = from * cycle_ms * 1_000_000;
        let times_ns: Vec<u64> = (0..samples as u64).map(|n| from_ns + n * sample_ns).collect();
        let times: Vec<f64> = times_ns.iter().map(|&t| t as f64 / 1e9).collect();
        let columns: Vec<Vec<f64>> = recorded
            .iter()
            .map(|c| {
                let list = answer["record"][&c.path]["values"].as_array();
                let list = list.into_iter().flatten();
                list.map(|v| v.as_f64().unwrap_or(f64::NAN)).collect()
            })
            .collect();
        let told: Vec<_> = recorded
            .iter()
            .zip(&columns)
            .map(|(c, v)| (c.path.clone(), c.kind.clone(), c.unit.clone(), v.clone()))
            .collect();
        let (mut variables, table) = summary(&times, &told, points(setup.points));
        // Those of every scan, not only of the samples.
        for (one, c) in variables
            .iter_mut()
            .zip(&recorded)
            .filter(|(_, c)| c.kind != "BOOL")
        {
            for end in ["min", "max"] {
                if let Some(v) = answer["record"][&c.path][end].as_f64() {
                    one[end] = short(v * scale(&c.kind));
                }
            }
        }
        let kind_of: BTreeMap<&str, &str> = built
            .iter()
            .map(|(p, k)| (p.as_str(), k.as_str()))
            .collect();
        let changes = |path: &str| -> Value {
            let kind = kind_of.get(path).copied().unwrap_or("");
            let list = answer["watch"][path]["changes"].as_array();
            let list: Vec<_> = list
                .into_iter()
                .flatten()
                .take(CHANGES + 1)
                .map(|change| {
                    let value = match (kind, change[1].as_str()) {
                        ("TIME", Some(ns)) => {
                            short(ns.parse::<f64>().unwrap_or(f64::NAN) * scale(kind))
                        }
                        ("REAL" | "LREAL", _) => short(change[1].as_f64().unwrap_or(f64::NAN)),
                        _ => change[1].clone(),
                    };
                    json!([short(change[0].as_f64().unwrap_or(0.) / 1000.), value])
                })
                .collect();
            json!({ "count": answer["watch"][path]["count"], "at": list })
        };
        let scans_done = answer["scans"].as_u64().unwrap_or(0);
        let mut result = json!({
            "ok": answer["fault"].is_null() && answer["stopped"] != true,
            "simulated_s": short((scans_done * cycle_ms) as f64 / 1000.),
            "cycle_ms": cycle_ms, "sample_ms": every * cycle_ms, "samples": samples,
        });
        if !recorded.is_empty() {
            result["variables"] = json!(variables);
            result["table"] = table;
        }
        let asked: Map<String, Value> = asked.iter().map(|p| (p.clone(), changes(p))).collect();
        if !asked.is_empty() {
            result["changes"] = Value::Object(asked);
        }
        let mut came: Map<String, Value> = Map::new();
        for (path, name) in &alarms {
            let list = answer["watch"][path]["changes"].as_array();
            let active = |change: &&Value| change[1] == true;
            for change in list.into_iter().flatten().filter(active) {
                let at_ms = change[0].as_u64().unwrap_or(0);
                events.push((at_ms, EVENT_ALARM, format!("raised: {name}")));
                came.insert(name.clone(), changes(path));
            }
        }
        if !alarms.is_empty() {
            result["alarms"] = Value::Object(came);
        }
        if let Some(fault) = answer["fault"].as_str() {
            result["fault"] = json!(fault);
        }
        if answer["stopped"] == true {
            result["stopped"] = json!(format!(
                "It took more than {limit} s of real time. Simulate a shorter time, or give a larger limit_s (at most {MAX_LIMIT_S})."
            ));
        }
        if let Some(out) = out.filter(|_| samples > 0) {
            events.sort_by_key(|(at, _, _)| *at);
            let events = events
                .iter()
                .filter(|(at, _, _)| at * 1_000_000 >= from_ns)
                .map(|(at, kind, text)| {
                    let since = at * 1_000_000 - from_ns;
                    let sample = since.div_ceil(sample_ns).min(samples as u64 - 1);
                    ScopeEvent {
                        sample,
                        time_ns: from_ns + sample * sample_ns,
                        kind: (*kind).into(),
                        text: text.clone(),
                    }
                })
                .collect();
            let recording = Recording {
                program: program.md5.clone(),
                task: "Simulation".into(),
                period_ns: sample_ns,
                channels,
                times_ns,
                values: columns,
                events,
            };
            let text = recording.text()?;
            std::fs::write(out, &text).map_err(|e| format!("{}: {e}", out.display()))?;
            result["recording"] = json!(out.display().to_string());
        }
        result["real_s"] = short(started.elapsed().as_secs_f64());
        Ok(result)
    }

    /// Gives a recording to the scope's analyses: those of a view of the project, or one tool
    /// with its inputs. The answer has the panels' contents, long curves with fewer points.
    pub fn analyse(
        &mut self,
        file: &Path,
        device: Option<&str>,
        asked: Analysis,
    ) -> Result<Value, String> {
        let Analysis {
            view,
            tool,
            inputs,
            settings,
            at_s,
            panels,
        } = asked;
        let texts =
            |value: Option<&Value>, what: &str| -> Result<BTreeMap<String, String>, String> {
                let Some(value) = value.filter(|v| !v.is_null()) else {
                    return Ok(BTreeMap::new());
                };
                let object = value
                    .as_object()
                    .ok_or_else(|| format!("{what} is an object of texts by id."))?;
                Ok(object
                    .iter()
                    .map(|(k, v)| {
                        (
                            k.clone(),
                            v.as_str().map_or_else(|| v.to_string(), str::to_owned),
                        )
                    })
                    .collect())
            };
        let wanted = match (view, tool) {
            (Some(view), None) => {
                let device = self.device(device)?;
                self.select(device);
                let views = &self.studio.current_runtime().scope.boards.views;
                let one = views
                    .iter()
                    .find(|v| v.name.eq_ignore_ascii_case(view))
                    .ok_or_else(|| {
                        let names: Vec<_> = views.iter().map(|v| v.name.as_str()).collect();
                        format!(
                            "There is no scope view {view}. There are: {}",
                            names.join(", ")
                        )
                    })?;
                if one.analyses.is_empty() {
                    return Err(format!("The view {view} has no analyses."));
                }
                one.analyses
                    .iter()
                    .map(|a| (a.tool.clone(), a.inputs.clone(), a.settings.clone()))
                    .collect()
            }
            (None, Some(tool)) => vec![(
                tool.to_owned(),
                texts(inputs, "inputs")?,
                texts(settings, "settings")?,
            )],
            _ => return Err("Give either a view of the project or a tool.".into()),
        };
        let mut scope = Scope::default();
        let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        scope.open_text(&text)?;
        let (times, channels) = scope.columns();
        let mut answers = Vec::new();
        for (tool, inputs, settings) in wanted {
            let answer = analysed(&tool, inputs, settings, &times, &channels, at_s, panels);
            answers.push(answer.unwrap_or_else(|error| json!({ "tool": tool, "error": error })));
        }
        let ok = answers.iter().all(|a| a.get("error").is_none());
        Ok(json!({ "ok": ok, "analyses": answers }))
    }
}

type Column = (String, String, String, Vec<f64>);

fn analysed(
    key: &str,
    mut inputs: BTreeMap<String, String>,
    chosen: BTreeMap<String, String>,
    times: &[f64],
    channels: &[Column],
    at_s: Option<f64>,
    panels: Option<&str>,
) -> Result<Value, String> {
    let tool = crate::scope_analysis::installed()
        .into_iter()
        .find(|t| t.key == key)
        .ok_or_else(|| format!("The analysis {key} is not installed. scope_views lists them."))?;
    let ctx = eframe::egui::Context::default();
    let mut analyser = Analyser::start(&tool, &ctx)?;
    let wait = |analyser: &mut Analyser, done: &dyn Fn(&Analyser) -> bool| {
        while !done(analyser) {
            if let Some(why) = &analyser.ended {
                return Err(why.clone());
            }
            if !analyser.problem.is_empty() {
                return Err(analyser.problem.clone());
            }
            std::thread::sleep(Duration::from_millis(5));
            analyser.tick(&ctx);
        }
        Ok(())
    };
    wait(&mut analyser, &|a| a.description.is_some())?;
    let about = analyser.description.clone().unwrap_or_default();
    let names: Vec<&str> = channels
        .iter()
        .filter(|c| c.1 != "BOOL")
        .map(|c| c.0.as_str())
        .collect();
    crate::scope_views::propose(&about, &mut inputs, &names);
    let place = |path: &str| channels.iter().position(|c| c.0.eq_ignore_ascii_case(path));
    let mut used: BTreeMap<String, usize> = BTreeMap::new();
    for (id, path) in &inputs {
        if !about.inputs.iter().any(|i| i.id == *id) {
            let ids: Vec<_> = about.inputs.iter().map(|i| i.id.as_str()).collect();
            return Err(format!(
                "There is no input {id}. There are: {}.",
                ids.join(", ")
            ));
        }
        let at = place(path).ok_or_else(|| format!("The recording has no channel {path}."))?;
        used.insert(id.clone(), at);
    }
    if let Some(missing) = about
        .inputs
        .iter()
        .find(|i| i.required && !used.contains_key(&i.id))
    {
        return Err(format!(
            "The input {} ({}) has no channel.",
            missing.id, missing.name
        ));
    }
    if let Some(unknown) = chosen
        .keys()
        .find(|k| !about.settings.iter().any(|s| s.id == **k))
    {
        return Err(format!("There is no setting {unknown}."));
    }
    let settings: BTreeMap<String, String> = about
        .settings
        .iter()
        .map(|s| {
            let value = chosen.get(&s.id).unwrap_or(&s.standard);
            (s.id.clone(), value.clone())
        })
        .collect();
    let most = match about.max_samples {
        0 => MAX_SAMPLES,
        n => n.min(MAX_SAMPLES),
    } as usize;
    // As in the scope: the newest samples, or those around the moment asked for.
    let end = match at_s {
        Some(at) => (times.partition_point(|t| *t <= at) + most / 2)
            .clamp(most.min(times.len()), times.len()),
        None => times.len(),
    };
    let rows = end.saturating_sub(most)..end;
    let take = |rows: &std::ops::Range<usize>| -> BTreeMap<String, Samples> {
        used.iter()
            .map(|(id, c)| {
                let (path, kind, _, values) = &channels[*c];
                let samples = Samples {
                    name: path.clone(),
                    kind: kind.clone(),
                    values: values[rows.clone()].to_vec(),
                };
                (id.clone(), samples)
            })
            .collect()
    };
    // What counts gets the whole recording first, in order.
    let mut chunks: Vec<Option<std::ops::Range<usize>>> = vec![None];
    if about.fresh {
        chunks = (0..times.len())
            .step_by(FRESH)
            .map(|from| Some(from..(from + FRESH).min(times.len())))
            .collect();
    }
    for (n, chunk) in chunks.iter().enumerate() {
        let request = Analyse {
            id: 0,
            language: crate::i18n::code().into(),
            settings: settings.clone(),
            at_s,
            times_s: times[rows.clone()].to_vec(),
            inputs: take(&rows),
            fresh: chunk.as_ref().map(|rows| Fresh {
                restart: n == 0,
                times_s: times[rows.clone()].to_vec(),
                inputs: take(rows),
            }),
            action: None,
        };
        let key = Key {
            revision: n as u64,
            rows: rows.clone(),
            at_s,
            channels: used.clone(),
            settings: settings.clone(),
            language: crate::i18n::code(),
            fed: None,
            pressed: 0,
        };
        analyser.report = None;
        analyser.ask(key, request);
        wait(&mut analyser, &|a| a.report.is_some())?;
    }
    let report = serde_json::to_value(&analyser.report).map_err(|e| e.to_string())?;
    let mut shown = Map::new();
    let only: Option<Vec<&str>> = panels.map(|p| p.split(',').map(str::trim).collect());
    let mut curves = Vec::new();
    for info in &about.panels {
        let Some(panel) = report["panels"].get(&info.id) else {
            continue;
        };
        // Curves are long: they are named, and given when asked for.
        let told = match &only {
            Some(only) => only.contains(&info.id.as_str()),
            None => {
                let curve =
                    ["lines", "plane", "chart"].contains(&panel["kind"].as_str().unwrap_or(""));
                if curve {
                    curves.push(info.id.clone());
                }
                !curve
            }
        };
        if told {
            shown.insert(
                info.id.clone(),
                json!({ "name": info.name, "content": brief(panel) }),
            );
        }
    }
    if let Some(unknown) = only
        .iter()
        .flatten()
        .find(|id| !about.panels.iter().any(|p| p.id == **id))
    {
        let ids: Vec<_> = about.panels.iter().map(|p| p.id.as_str()).collect();
        return Err(format!(
            "There is no panel {unknown}. There are: {}.",
            ids.join(", ")
        ));
    }
    let mut answer = json!({
        "tool": key, "name": tool.name, "settings": settings, "panels": shown,
        "inputs": used.iter().map(|(id, c)| (id.clone(), json!(channels[*c].0))).collect::<Map<_, _>>(),
    });
    if !curves.is_empty() {
        answer["more_panels"] = json!(curves);
    }
    if rows.len() < times.len() {
        answer["samples"] =
            json!({ "from_s": short(times[rows.start]), "to_s": short(times[rows.end - 1]) });
    }
    Ok(answer)
}

/// A panel's data to read: without colours, numbers short, long curves with fewer points.
fn brief(value: &Value) -> Value {
    match value {
        Value::Object(object) => Value::Object(
            object
                .iter()
                .filter(|(k, _)| k.as_str() != "color")
                .map(|(k, v)| (k.clone(), brief(v)))
                .collect(),
        ),
        Value::Array(list) if list.iter().all(|v| v.is_number() || v.is_null()) => {
            let rows = spread(list.len(), CURVE);
            rows.iter().map(|&n| brief(&list[n])).collect()
        }
        Value::Array(list) => list.iter().map(brief).collect(),
        Value::Number(n) => n.as_f64().map_or(Value::Null, short),
        other => other.clone(),
    }
}

/// A recording: what each channel did between two times, and a table.
pub fn read_recording(
    file: &Path,
    channels: Option<&str>,
    from_s: Option<f64>,
    to_s: Option<f64>,
    asked: Option<usize>,
) -> Result<Value, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut scope = Scope::default();
    scope.open_text(&text)?;
    let events = scope.recorded_events();
    let (times, all) = scope.columns();
    let from = times.partition_point(|t| *t < from_s.unwrap_or(f64::NEG_INFINITY));
    let to = times.partition_point(|t| *t <= to_s.unwrap_or(f64::INFINITY));
    if from >= to {
        return Err(format!(
            "The recording has no samples there; it goes from {} to {} s.",
            times.first().copied().unwrap_or(0.),
            times.last().copied().unwrap_or(0.)
        ));
    }
    let mut found = Vec::new();
    match channels {
        None => found.extend(all.iter()),
        Some(names) => {
            for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
                let same = |c: &&Column| {
                    c.0.eq_ignore_ascii_case(name)
                        || c.0
                            .split_once('.')
                            .is_some_and(|(_, rest)| rest.eq_ignore_ascii_case(name))
                };
                found.push(all.iter().find(same).ok_or_else(|| {
                    let names: Vec<_> = all.iter().map(|c| c.0.as_str()).collect();
                    format!(
                        "The recording has no channel {name}. It has: {}.",
                        names.join(", ")
                    )
                })?);
            }
        }
    }
    let part: Vec<Column> = found
        .iter()
        .map(|(path, kind, unit, values)| {
            (
                path.clone(),
                kind.clone(),
                unit.clone(),
                values[from..to].to_vec(),
            )
        })
        .collect();
    let (variables, table) = summary(&times[from..to], &part, points(asked));
    let inside: Vec<_> = events
        .iter()
        .filter(|(t, _, _)| (times[from]..=times[to - 1]).contains(t))
        .collect();
    Ok(json!({
        "from_s": short(times[from]), "to_s": short(times[to - 1]), "samples": to - from,
        "variables": variables, "table": table,
        "events": inside.iter().take(100).map(|(t, kind, text)| json!([short(*t), kind, text])).collect::<Vec<_>>(),
    }))
}

/// JSON to read: short lists and objects on one line, and never a line per number.
pub fn written(value: &Value) -> String {
    fn put(value: &Value, depth: usize, out: &mut String) {
        let flat = |v: &Value| !v.is_array() && !v.is_object();
        let inline = match value {
            Value::Array(list) => list.iter().all(flat),
            Value::Object(object) => object.is_empty(),
            _ => true,
        };
        let line = value.to_string();
        if inline || line.len() <= 100 {
            out.push_str(&line);
            return;
        }
        let (open, close) = if value.is_array() {
            ('[', ']')
        } else {
            ('{', '}')
        };
        out.push(open);
        let count = value
            .as_array()
            .map_or_else(|| value.as_object().map_or(0, Map::len), Vec::len);
        let mut item = |n: usize, key: Option<&str>, v: &Value| {
            out.push('\n');
            out.push_str(&"  ".repeat(depth + 1));
            if let Some(key) = key {
                out.push_str(&json!(key).to_string());
                out.push_str(": ");
            }
            put(v, depth + 1, out);
            if n + 1 < count {
                out.push(',');
            }
        };
        match value {
            Value::Array(list) => list.iter().enumerate().for_each(|(n, v)| item(n, None, v)),
            Value::Object(object) => object
                .iter()
                .enumerate()
                .for_each(|(n, (k, v))| item(n, Some(k), v)),
            _ => {}
        }
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
        out.push(close);
    }
    let mut out = String::new();
    put(value, 0, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_variable_is_found_by_its_path_or_without_the_instance() {
        let built: Vec<(String, String)> = [
            "MAIN_1.LEVEL",
            "MAIN_1.PUMP.RUN",
            "FAST_1.COUNT",
            "MAIN_1.COUNT",
        ]
        .map(|p| (p.to_owned(), "INT".to_owned()))
        .to_vec();
        assert_eq!(find(&built, "main_1.level").unwrap().0, "MAIN_1.LEVEL");
        assert_eq!(find(&built, "Level").unwrap().0, "MAIN_1.LEVEL");
        assert_eq!(find(&built, "Pump.Run").unwrap().0, "MAIN_1.PUMP.RUN");
        assert!(find(&built, "Count").unwrap_err().contains("several"));
        assert!(find(&built, "Lvl").unwrap_err().contains("no variable"));
        assert!(find(&built, "Other.Run")
            .unwrap_err()
            .contains("MAIN_1.PUMP.RUN"));
    }

    #[test]
    fn an_answer_is_short_and_still_json() {
        let value = json!({ "table": { "columns": ["s", "A"], "rows": (0..50).map(|n| json!([n, n * 2])).collect::<Vec<_>>() }, "long": vec![1.5; 80], "empty": [], "text": "a\nb" });
        let text = written(&value);
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), value);
        assert_eq!(text.lines().count(), 60, "{text}");
        assert_eq!(short(0.1f32.into()), json!(0.1));
        assert_eq!(short(1234567.8), json!(1234570));
        assert_eq!(spread(100, 3), [0, 49, 99]);
        assert_eq!(spread(2, 11), [0, 1]);
    }

    #[test]
    fn a_recording_opens_in_the_scope_and_is_read_back() {
        let mut math = RecordedChannel::new("M.A * 2", "REAL");
        math.math =
            serde_json::from_value(json!({ "a": "", "op": "expr", "expr": "M.A * 2" })).ok();
        let recording = Recording {
            program: "p".into(),
            task: "Simulation".into(),
            period_ns: 1_000_000_000,
            channels: vec![
                RecordedChannel {
                    hidden: true,
                    ..RecordedChannel::new("M.A", "REAL")
                },
                RecordedChannel::new("M.ON", "BOOL"),
                math,
            ],
            times_ns: (0..10).map(|n| n * 1_000_000_000).collect(),
            values: vec![
                (0..10).map(f64::from).collect(),
                (0..10).map(|n| f64::from(u8::from(n >= 5))).collect(),
            ],
            events: vec![ScopeEvent {
                sample: 5,
                time_ns: 5_000_000_000,
                kind: EVENT_WRITE.into(),
                text: "M.ON := TRUE".into(),
            }],
        };
        let file =
            std::env::temp_dir().join(format!("procerion-recording-{}.pscope", std::process::id()));
        let text = recording.text().unwrap();
        std::fs::write(&file, &text).unwrap();
        let mut scope = crate::scope::Scope::default();
        scope.open_text(&text).unwrap();
        assert_eq!(
            scope.shown_channels(),
            [("M.A", false), ("M.ON", true), ("M.A * 2", true)]
        );
        let all = read_recording(&file, None, None, None, None).unwrap();
        assert_eq!((&all["from_s"], &all["to_s"]), (&json!(0), &json!(9)));
        assert_eq!(all["variables"][2]["max"], 18, "{all:#}");
        assert_eq!(all["variables"][1]["true_percent"], 50);
        assert_eq!(all["events"], json!([[5, "write", "M.ON := TRUE"]]));
        let part = read_recording(&file, Some("a"), Some(2.), Some(4.5), Some(2)).unwrap();
        assert_eq!(
            part["table"],
            json!({ "columns": ["s", "M.A"], "rows": [[2, 2], [4, 4]] })
        );
        assert_eq!(part["events"], json!([]));
        assert!(read_recording(&file, Some("B"), None, None, None)
            .unwrap_err()
            .contains("M.ON"));
        assert!(read_recording(&file, None, Some(20.), None, None).is_err());
        let _ = std::fs::remove_file(&file);
    }
}
