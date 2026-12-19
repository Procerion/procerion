//! Copies signal bus groups into program variables before a scan, and publishes the groups
//! the runtime owns after it.
//!
//! In version 1 a binding connects one scalar signal (not STRING or TABLE) to a program
//! variable of the same IEC type. Studio will generate the bindings from the Signaler page.
use crate::program::{type_size, Program, Variable};
use procerion_bus::layout::{Item, Scalar};
use procerion_bus::{BusError, Layout, Published, Quality, Reader, Writer};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// One signal ↔ variable binding. The direction follows the group's owner.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub group: String,
    pub signal: String,
    pub variable: String,
}

/// Variables that receive a group's status. Each is optional.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusBinding {
    pub group: String,
    /// 0 init, 1 good, 2 bad, 3 stale (an integer variable).
    #[serde(default)]
    pub quality: Option<String>,
    #[serde(default)]
    pub age_ms: Option<String>,
    #[serde(default)]
    pub generation: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BusConfig {
    /// Directory with the group regions.
    pub dir: PathBuf,
    /// The bus layout JSON from Studio.
    pub layout: PathBuf,
    #[serde(default)]
    pub bindings: Vec<Binding>,
    #[serde(default)]
    pub status: Vec<StatusBinding>,
}

struct Field {
    offset: usize,
    size: usize,
    variable: Variable,
}

struct Status {
    quality: Option<Variable>,
    age_ms: Option<Variable>,
    generation: Option<Variable>,
}

struct Input {
    group: String,
    reader: Option<Reader>,
    fields: Vec<Field>,
    status: Option<Status>,
}

struct Output {
    writer: Writer,
    fields: Vec<Field>,
    period_ns: u64,
    last_ns: u64,
    last: Vec<u8>,
}

/// Counters for the status page and diagnostics.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BusCounters {
    pub reads: u64,
    pub publishes: u64,
    pub errors: u64,
    pub last_error: Option<String>,
}

pub struct BusLink {
    dir: PathBuf,
    layout: Layout,
    inputs: Vec<Input>,
    outputs: Vec<Output>,
    pub counters: BusCounters,
}

fn integer(kind: &str) -> bool {
    matches!(
        kind,
        "SINT" | "INT" | "DINT" | "LINT" | "USINT" | "UINT" | "UDINT" | "ULINT"
    )
}

fn variable(program: &dyn Program, path: &str) -> Result<Variable, String> {
    program
        .variable(path)
        .cloned()
        .ok_or_else(|| format!("the program has no variable {path}"))
}

fn status_variable(
    program: &dyn Program,
    path: &Option<String>,
) -> Result<Option<Variable>, String> {
    let Some(path) = path else { return Ok(None) };
    let found = variable(program, path)?;
    if !integer(&found.kind) {
        return Err(format!(
            "{path} must be an integer type, not {}",
            found.kind
        ));
    }
    Ok(Some(found))
}

impl BusLink {
    /// Points the bindings at the same variables in a new program, keeping the open readers
    /// and writers (and their writer locks). Unchanged on error: every variable must exist
    /// with the same type.
    pub fn rebind(&mut self, program: &dyn Program) -> Result<(), String> {
        let find = |old: &Variable| -> Result<Variable, String> {
            let found = variable(program, &old.path)?;
            if found.kind != old.kind {
                return Err(format!(
                    "{} is {} in the new program, bound as {}",
                    old.path, found.kind, old.kind
                ));
            }
            Ok(found)
        };
        let mut fresh = Vec::new();
        for input in &self.inputs {
            for field in &input.fields {
                fresh.push(find(&field.variable)?);
            }
            if let Some(status) = &input.status {
                for v in [&status.quality, &status.age_ms, &status.generation]
                    .into_iter()
                    .flatten()
                {
                    fresh.push(find(v)?);
                }
            }
        }
        for output in &self.outputs {
            for field in &output.fields {
                fresh.push(find(&field.variable)?);
            }
        }
        let mut fresh = fresh.into_iter();
        let mut next = || fresh.next().expect("one per binding");
        for input in &mut self.inputs {
            for field in &mut input.fields {
                field.variable = next();
            }
            if let Some(status) = &mut input.status {
                for v in [
                    &mut status.quality,
                    &mut status.age_ms,
                    &mut status.generation,
                ]
                .into_iter()
                .flatten()
                {
                    *v = next();
                }
            }
        }
        for output in &mut self.outputs {
            for field in &mut output.fields {
                field.variable = next();
            }
            // The new program's first values are published at once.
            output.last.clear();
        }
        Ok(())
    }
}

/// Little-endian bytes of `value` cut to the variable's width.
fn integer_bytes(value: u64, variable: &Variable) -> Vec<u8> {
    let size = type_size(&variable.kind).unwrap_or(8);
    value.to_le_bytes()[..size].to_vec()
}

impl BusLink {
    /// Opens readers and writers for every group the bindings mention. The regions must
    /// exist (the supervisor creates them at deploy; tests call `create_all`).
    pub fn open(config: &BusConfig, program: &dyn Program, base: &Path) -> Result<Self, String> {
        let layout_path = base.join(&config.layout);
        let layout = Layout::parse(
            &std::fs::read_to_string(&layout_path)
                .map_err(|e| format!("{}: {e}", layout_path.display()))?,
        )?;
        let dir = base.join(&config.dir);
        let mut inputs: Vec<Input> = Vec::new();
        let mut outputs: Vec<Output> = Vec::new();
        for binding in &config.bindings {
            let group = layout.group(&binding.group)?;
            let Some(Item::Scalar(field)) = group.item(&binding.signal) else {
                return Err(format!(
                    "{}.{} is not a scalar signal",
                    binding.group, binding.signal
                ));
            };
            if matches!(field.scalar, Scalar::String(_)) {
                return Err(format!(
                    "{}.{}: STRING signals cannot be bound yet",
                    binding.group, binding.signal
                ));
            }
            let found = variable(program, &binding.variable)?;
            if found.kind != field.scalar.name() {
                return Err(format!(
                    "{} is {} but {}.{} is {}",
                    binding.variable,
                    found.kind,
                    binding.group,
                    binding.signal,
                    field.scalar.name()
                ));
            }
            let entry = Field {
                offset: field.offset,
                size: field.scalar.size(),
                variable: found,
            };
            let name = group.group.name.clone();
            if group.group.owner == "runtime" {
                if let Some(output) = outputs
                    .iter_mut()
                    .find(|o| o.writer.layout().group.name == name)
                {
                    output.fields.push(entry);
                } else {
                    let writer = Writer::open(&dir, &layout, &name, "runtime")
                        .map_err(|e| format!("bus group {name}: {e}"))?;
                    outputs.push(Output {
                        period_ns: group.group.period_ms * 1_000_000,
                        last_ns: 0,
                        last: Vec::new(),
                        writer,
                        fields: vec![entry],
                    });
                }
            } else if let Some(input) = inputs.iter_mut().find(|i| i.group == name) {
                input.fields.push(entry);
            } else {
                inputs.push(Input {
                    reader: Some(
                        Reader::open(&dir, &layout, &name)
                            .map_err(|e| format!("bus group {name}: {e}"))?,
                    ),
                    group: name,
                    fields: vec![entry],
                    status: None,
                });
            }
        }
        for status in &config.status {
            let group = layout.group(&status.group)?;
            if group.group.owner == "runtime" {
                return Err(format!(
                    "{}: the runtime owns this group; status is for groups it reads",
                    group.group.name
                ));
            }
            let entry = Status {
                quality: status_variable(program, &status.quality)?,
                age_ms: status_variable(program, &status.age_ms)?,
                generation: status_variable(program, &status.generation)?,
            };
            let name = group.group.name.clone();
            if let Some(input) = inputs.iter_mut().find(|i| i.group == name) {
                input.status = Some(entry);
            } else {
                inputs.push(Input {
                    reader: Some(
                        Reader::open(&dir, &layout, &name)
                            .map_err(|e| format!("bus group {name}: {e}"))?,
                    ),
                    group: name,
                    fields: Vec::new(),
                    status: Some(entry),
                });
            }
        }
        Ok(Self {
            dir,
            layout,
            inputs,
            outputs,
            counters: BusCounters::default(),
        })
    }

    fn fail(&mut self, error: String) {
        self.counters.errors += 1;
        self.counters.last_error = Some(error);
    }

    /// Before the tasks: copy every group the runtime reads into the program.
    pub fn before_scan(&mut self, program: &mut dyn Program) {
        let mut errors = Vec::new();
        for input in &mut self.inputs {
            if input.reader.is_none() {
                // The region was replaced by a new layout; try to open it again.
                input.reader = Reader::open(&self.dir, &self.layout, &input.group).ok();
            }
            let Some(reader) = &mut input.reader else {
                continue;
            };
            let sample = match reader.read() {
                Ok(sample) => sample,
                Err(BusError::Retired) => {
                    input.reader = None;
                    errors.push(format!("bus group {} was replaced", input.group));
                    continue;
                }
                Err(error) => {
                    errors.push(format!("bus group {}: {error}", input.group));
                    continue;
                }
            };
            self.counters.reads += 1;
            for field in &input.fields {
                let bytes = &sample.payload[field.offset..field.offset + field.size];
                if let Err(error) = program.write(&field.variable, bytes) {
                    errors.push(error);
                }
            }
            if let Some(status) = &input.status {
                let quality = match sample.quality {
                    Quality::Init => 0,
                    Quality::Good => 1,
                    Quality::Bad => 2,
                    Quality::Stale => 3,
                };
                for (target, value) in [
                    (&status.quality, quality),
                    (&status.age_ms, sample.age_ms),
                    (&status.generation, sample.generation),
                ] {
                    if let Some(target) = target {
                        if let Err(error) = program.write(target, &integer_bytes(value, target)) {
                            errors.push(error);
                        }
                    }
                }
            }
        }
        for error in errors {
            self.fail(error);
        }
    }

    /// After the tasks: publish the runtime's groups when a value changed or a period passed.
    pub fn after_scan(&mut self, program: &dyn Program, now_ns: u64) {
        let mut errors = Vec::new();
        for output in &mut self.outputs {
            let mut values = Vec::new();
            for field in &output.fields {
                values.extend(program.read(&field.variable));
            }
            let due = now_ns.saturating_sub(output.last_ns) >= output.period_ns;
            if !due && values == output.last {
                continue;
            }
            let fields = &output.fields;
            let result = output.writer.publish(Published::Good, |payload| {
                let mut at = 0;
                for field in fields {
                    let bytes = values
                        .get(at..at + field.size)
                        .ok_or_else(|| format!("{} could not be read", field.variable.path))?;
                    payload.bytes[field.offset..field.offset + field.size].copy_from_slice(bytes);
                    at += field.size;
                }
                Ok(())
            });
            match result {
                Ok(()) => {
                    self.counters.publishes += 1;
                    output.last_ns = now_ns;
                    output.last = values;
                }
                Err(error) => errors.push(format!(
                    "bus group {}: {error}",
                    output.writer.layout().group.name
                )),
            }
        }
        for error in errors {
            self.fail(error);
        }
    }
}
