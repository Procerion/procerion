//! FBD, Ladder and SFC as JSON for scripts and agents (Studio 0.999.377): the same diagram as the
//! editors keep, written so that it can be made without knowing the editors. FBD pins go by name
//! and blocks without a position are laid out; Ladder may leave out what has a standard; SFC
//! transitions go by step names. What the JSON does not show (permanent IDs, positions of steps)
//! is taken from the diagram it replaces.
use crate::fbd::{Block, BlockKind, Graph, Wire};
use crate::fbd_types::SignalType;
use crate::networks::{Document, Network};
use crate::sfc::{Action, Chart, Step, Transition};
use crate::user_fb::Definition;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// `value` as a `T`; a mistake is told with the lines around it, as the reader has no file.
pub fn typed<T: DeserializeOwned>(value: &Value) -> Result<T, String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|error| {
        let at = error.line().saturating_sub(1);
        let near: Vec<_> = text
            .lines()
            .skip(at.saturating_sub(3))
            .take(5)
            .map(str::trim)
            .collect();
        let error = error.to_string();
        let error = error.split(" at line ").next().unwrap_or_default();
        format!("{error}, near: {}", near.join(" "))
    })
}

fn is_false(value: &bool) -> bool {
    !*value
}
fn is_true(value: &bool) -> bool {
    *value
}
fn yes() -> bool {
    true
}

// ---- FBD ----

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FbdText {
    networks: Vec<NetworkText>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NetworkText {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<u64>,
    #[serde(default)]
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    comment: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    label: String,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    enabled: bool,
    #[serde(default)]
    blocks: Vec<BlockText>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BlockText {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<u64>,
    kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    /// The signal type of the pins: INT, DINT, REAL, TIME; BOOL when left out.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    signal: Option<String>,
    /// The declared variable of an input or output block.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    variable: String,
    /// The constant of an input block without a variable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    constant: Option<Value>,
    /// The project's function block (kind user_fb).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    fb: String,
    /// Pin name → a value as text, or where a wire comes from.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    inputs: BTreeMap<String, Value>,
    /// Pin name → the variable the output is copied to.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    outputs: BTreeMap<String, String>,
    /// VAR_IN_OUT, array and structure ports of a project block → declared variables.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    bound: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    module: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    input_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    delay_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    preset: Option<u16>,
    #[serde(default, skip_serializing_if = "is_false")]
    en_eno: bool,
    /// The label a jump goes to.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    jump_to: String,
    /// The ST of an execute block.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    code: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    comment: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    x: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    y: Option<f32>,
}

/// Where a wire comes from.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FromText {
    /// The block's id or name.
    block: Value,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pin: String,
    #[serde(default, skip_serializing_if = "is_false")]
    not: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    feedback: bool,
}

fn constant(block: &Block) -> Value {
    match block.signal_type {
        SignalType::Bool => json!(block.value),
        SignalType::Int => json!(block.int_value),
        SignalType::Time => json!(block.constant_literal().unwrap_or_default()),
        _ => json!(block
            .constant_literal()
            .unwrap_or_else(|_| block.numeric_value.clone())),
    }
}

fn block_text(block: &Block, graph: &Graph) -> BlockText {
    let mut inputs: BTreeMap<String, Value> = block
        .input_values
        .iter()
        .map(|(pin, value)| (pin.clone(), json!(value)))
        .collect();
    let mut wired = BTreeSet::new();
    for wire in graph.wires.iter().filter(|w| w.to == block.id) {
        let from = graph.blocks.iter().find(|b| b.id == wire.from);
        let text = FromText {
            block: json!(wire.from),
            pin: from
                .filter(|_| wire.from_pin > 0)
                .map(|b| b.output_name_at(wire.from_pin))
                .unwrap_or_default(),
            not: wire.inverted,
            feedback: wire.feedback,
        };
        wired.insert(wire.pin);
        inputs.insert(block.input_name(wire.pin), json!(text));
    }
    let free = |pin: Option<usize>| {
        pin.is_some_and(|pin| !wired.contains(&pin) && block.input_value(pin).is_none())
    };
    let io = matches!(block.kind, BlockKind::Input | BlockKind::Output);
    BlockText {
        id: Some(block.id),
        kind: block.kind.id().into(),
        name: block.name.clone(),
        signal: (!block.signal_type.is_bool() && block.kind != BlockKind::UserFb)
            .then(|| block.signal_type.name().into()),
        variable: if io {
            block.binding.clone()
        } else {
            String::new()
        },
        constant: (block.kind == BlockKind::Input && block.binding.trim().is_empty())
            .then(|| constant(block)),
        fb: block
            .user_fb
            .as_ref()
            .map(|d| d.object_name.clone())
            .unwrap_or_default(),
        inputs,
        outputs: block.output_values.clone().into_iter().collect(),
        bound: block.port_bindings.clone().into_iter().collect(),
        module: block.module.clone(),
        input_count: (block.kind.variable_inputs() && block.input_count != 2)
            .then_some(block.input_count),
        delay_ms: free(block.timer_pt_pin()).then_some(block.delay_ms),
        preset: free(block.counter_pv_pin()).then_some(block.preset),
        en_eno: block.en_eno,
        jump_to: block.target.clone(),
        code: block.execute_code.clone(),
        comment: block.comment.clone(),
        x: Some(block.x),
        y: Some(block.y),
    }
}

pub fn fbd(document: &Document) -> Value {
    json!(FbdText {
        networks: document
            .networks
            .iter()
            .map(|n| NetworkText {
                id: Some(n.id),
                name: n.name.clone(),
                comment: n.comment.clone(),
                label: n.label.clone(),
                enabled: n.enabled,
                blocks: n
                    .graph
                    .blocks
                    .iter()
                    .map(|b| block_text(b, &n.graph))
                    .collect(),
            })
            .collect()
    })
}

fn kind(name: &str) -> Result<BlockKind, String> {
    serde_json::from_value::<BlockKind>(json!(name))
        .ok()
        .or_else(|| {
            let lower = name.to_ascii_lowercase();
            KINDS.into_iter().find(|k| k.id() == lower)
        })
        .ok_or_else(|| {
            format!(
                "There is no FBD block {name}. There are: {}",
                KINDS.map(BlockKind::id).join(", ")
            )
        })
}

/// Every block kind, in the order the format describes them.
pub const KINDS: [BlockKind; 48] = {
    use BlockKind::*;
    [
        Input, Output, And, Or, Not, Xor, Nand, Nor, Sr, Rs, Rising, Falling, Ton, Tof, Tp, Ctu,
        Ctd, Ctud, Add, Sub, Mul, Div, Mod, Abs, Sqrt, Min, Max, Limit, Sel, Mux, Eq, Ne, Lt, Le,
        Gt, Ge, BoolToInt, IntToBool, IntToReal, RealToInt, IntToDint, DintToInt, DintToReal,
        RealToDint, UserFb, Execute, Jump, Return,
    ]
};

/// The blocks and their pins, for the description of the format.
pub fn fbd_blocks() -> String {
    let mut text = String::new();
    for kind in KINDS {
        let block = blank(1, kind);
        let pins = |names: Vec<String>| {
            if names.is_empty() {
                "–".into()
            } else {
                names.join(", ")
            }
        };
        text += &match kind {
            BlockKind::UserFb => "- user_fb: the pins of the function block\n".into(),
            BlockKind::Mux => "- mux: K, IN0, IN1 … → OUT\n".into(),
            _ => format!(
                "- {}: {}{} → {}\n",
                kind.id(),
                pins((0..block.inputs()).map(|p| block.input_name(p)).collect()),
                if kind.variable_inputs() {
                    " … IN16"
                } else {
                    ""
                },
                pins(
                    (0..block.outputs())
                        .map(|p| block.output_name_at(p))
                        .collect()
                ),
            ),
        };
    }
    text
}

fn blank(id: u64, kind: BlockKind) -> Block {
    Block {
        execute_code: String::new(),
        user_fb: None,
        port_bindings: Default::default(),
        input_values: Default::default(),
        output_values: Default::default(),
        module: String::new(),
        target: String::new(),
        en_eno: false,
        signal_type: SignalType::Bool,
        int_value: 0,
        numeric_value: String::new(),
        id,
        kind,
        name: String::new(),
        x: 0.,
        y: 0.,
        value: false,
        delay_ms: crate::fbd::default_delay(),
        preset: crate::fbd::default_preset(),
        binding: String::new(),
        input_count: crate::fbd::default_inputs(),
        comment: String::new(),
    }
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.trim().to_owned()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(on) => Some(if *on { "TRUE" } else { "FALSE" }.into()),
        _ => None,
    }
}

fn set_constant(block: &mut Block, value: &Value) -> Result<(), String> {
    let wrong = || format!("{value} is not a {} constant", block.signal_type.name());
    let text = scalar(value).ok_or_else(wrong)?;
    match block.signal_type {
        SignalType::Bool => {
            block.value = match text.to_ascii_uppercase().as_str() {
                "TRUE" | "1" => true,
                "FALSE" | "0" => false,
                _ => return Err(wrong()),
            }
        }
        SignalType::Int => block.int_value = text.parse().map_err(|_| wrong())?,
        SignalType::Time => {
            let ms = if text.bytes().all(|b| b.is_ascii_digit()) && !text.is_empty() {
                text
            } else {
                let ms = plc_studio::visu_design::parse_time_ms(&text).ok_or_else(wrong)?;
                ms.to_string()
            };
            block.numeric_value = ms;
        }
        _ => block.numeric_value = text,
    }
    block.constant_literal().map(|_| ())
}

/// A pin by its name, whatever the case.
fn pin(names: impl Iterator<Item = String>, wanted: &str) -> Result<usize, String> {
    let names: Vec<_> = names.collect();
    names
        .iter()
        .position(|n| n.eq_ignore_ascii_case(wanted))
        .ok_or_else(|| {
            if names.is_empty() {
                return format!("it has no such pin {wanted}");
            }
            format!("it has no pin {wanted}; it has {}", names.join(", "))
        })
}

fn block_of(
    text: &BlockText,
    id: u64,
    old: Option<&Block>,
    definitions: &[Definition],
) -> Result<Block, String> {
    let kind = kind(&text.kind)?;
    let old = old.filter(|b| b.kind == kind);
    let mut block = old.cloned().unwrap_or_else(|| blank(id, kind));
    block.id = id;
    block.input_values.clear();
    block.output_values.clear();
    block.port_bindings.clear();
    if kind == BlockKind::UserFb {
        let known = definitions.iter().find(|d| {
            d.object_name.eq_ignore_ascii_case(&text.fb)
                || d.type_name.eq_ignore_ascii_case(&text.fb)
        });
        let kept = old
            .and_then(|b| b.user_fb.as_ref())
            .filter(|d| d.object_name.eq_ignore_ascii_case(&text.fb));
        block.user_fb = Some(known.or(kept).cloned().ok_or_else(|| {
            let names: Vec<_> = definitions.iter().map(|d| d.object_name.as_str()).collect();
            format!(
                "there is no function block «{}» that can stand in FBD. There are: {}",
                text.fb,
                if names.is_empty() {
                    "none".into()
                } else {
                    names.join(", ")
                }
            )
        })?);
    } else if !text.fb.is_empty() {
        return Err("only the kind user_fb has fb".into());
    }
    block.signal_type = match &text.signal {
        Some(name) => SignalType::parse(name)
            .ok_or_else(|| format!("{name} is not BOOL, INT, DINT, REAL or TIME"))?,
        None => match kind.conversion_types() {
            Some((from, _)) => from,
            None if kind.numeric_types().is_empty()
                || kind.numeric_types().contains(&SignalType::Bool) =>
            {
                SignalType::Bool
            }
            None if kind == BlockKind::Sqrt => SignalType::Real,
            None => {
                return Err(
                    "a block that calculates or compares needs type (INT, DINT, REAL or TIME)"
                        .into(),
                )
            }
        },
    };
    block.binding = text.variable.trim().into();
    if !block.binding.is_empty() && !matches!(kind, BlockKind::Input | BlockKind::Output) {
        return Err("only input and output blocks have variable; use inputs and outputs".into());
    }
    match &text.constant {
        Some(value) if kind == BlockKind::Input && block.binding.is_empty() => {
            set_constant(&mut block, value)?
        }
        Some(_) => return Err("constant is for an input block without variable".into()),
        None => {}
    }
    block.module = text.module.clone();
    block.target = text.jump_to.clone();
    block.execute_code = text.code.clone();
    block.comment = text.comment.clone();
    block.en_eno = text.en_eno;
    if let Some(delay) = text.delay_ms {
        block.delay_ms = delay;
    }
    if let Some(preset) = text.preset {
        block.preset = preset;
    }
    block.input_count = text.input_count.unwrap_or_else(|| {
        // As many as the pins it names: IN3 needs three, and MUX counts from IN0.
        let last = text
            .inputs
            .keys()
            .filter_map(|name| name.to_ascii_uppercase().strip_prefix("IN")?.parse().ok())
            .map(|n: usize| if kind == BlockKind::Mux { n + 1 } else { n })
            .max()
            .unwrap_or(2);
        if kind.variable_inputs() {
            last.clamp(2, 16)
        } else {
            2
        }
    });
    block.name = if text.name.trim().is_empty() {
        old.map(|b| b.name.clone()).unwrap_or_else(|| {
            if block.binding.is_empty() {
                format!("Block_{id}")
            } else {
                block.binding.clone()
            }
        })
    } else {
        text.name.trim().into()
    };
    for (name, value) in &text.inputs {
        if let Some(value) = scalar(value) {
            if !block.has_pin_values() {
                return Err(format!("its pin {name} takes a wire, not a value"));
            }
            let at = pin((0..block.inputs()).map(|p| block.input_name(p)), name)?;
            block.set_pin_value(false, at, &value);
        }
    }
    for (name, variable) in &text.outputs {
        let at = pin((0..block.outputs()).map(|p| block.output_name_at(p)), name)?;
        block.set_pin_value(true, at, variable);
    }
    for (name, variable) in &text.bound {
        let ports = block
            .user_fb
            .iter()
            .flat_map(|d| d.bound.iter().map(|p| p.name.clone()));
        let ports: Vec<_> = ports.collect();
        let at = pin(ports.iter().cloned(), name)?;
        block
            .port_bindings
            .insert(ports[at].clone(), variable.trim().into());
    }
    Ok(block)
}

fn network_of(
    text: &NetworkText,
    id: u64,
    old: Option<&Network>,
    definitions: &[Definition],
) -> Result<Network, String> {
    let name = match text.name.trim() {
        "" => format!("Network {id}"),
        name => name.to_owned(),
    };
    let mut ids = BTreeSet::new();
    for id in text.blocks.iter().filter_map(|b| b.id) {
        if id == 0 || !ids.insert(id) {
            return Err(format!("{name}: the block id {id} is 0 or used twice."));
        }
    }
    let mut next = 1;
    let mut blocks = Vec::new();
    for one in &text.blocks {
        let id = one.id.unwrap_or_else(|| {
            while !ids.insert(next) {
                next += 1;
            }
            next
        });
        let before = old.and_then(|n| n.graph.blocks.iter().find(|b| b.id == id));
        let block = block_of(one, id, before, definitions)
            .map_err(|e| format!("{name}, block {id} ({} {}): {e}.", one.kind, one.name))?;
        blocks.push(block);
    }
    let mut wires = Vec::new();
    for (one, block) in text.blocks.iter().zip(&blocks) {
        for (name_of_pin, source) in &one.inputs {
            if scalar(source).is_some() {
                continue;
            }
            let at = |e: String| {
                format!(
                    "{name}, block {} ({}), pin {name_of_pin}: {e}.",
                    block.id, block.name
                )
            };
            let source: FromText = typed(source).map_err(at)?;
            let from = match &source.block {
                Value::Number(id) => blocks.iter().find(|b| Some(b.id) == id.as_u64()),
                Value::String(wanted) => {
                    let found: Vec<_> = blocks.iter().filter(|b| b.name == *wanted).collect();
                    if found.len() > 1 {
                        return Err(at(format!("several blocks are named {wanted}; use the id")));
                    }
                    found.first().copied()
                }
                _ => None,
            }
            .ok_or_else(|| {
                at(format!(
                    "there is no block {} in this network",
                    source.block
                ))
            })?;
            let from_pin = if source.pin.is_empty() {
                0
            } else {
                pin(
                    (0..from.pin_outputs()).map(|p| from.output_name_at(p)),
                    &source.pin,
                )
                .map_err(at)?
            };
            let to_pin = pin(
                (0..block.pin_inputs()).map(|p| block.input_name(p)),
                name_of_pin,
            )
            .map_err(at)?;
            wires.push(Wire {
                from: from.id,
                from_pin,
                to: block.id,
                pin: to_pin,
                feedback: source.feedback,
                inverted: source.not,
            });
        }
    }
    // The order the editor had, for the ones that are still there.
    if let Some(old) = old {
        let key = |w: &Wire| (w.from, w.from_pin, w.to, w.pin);
        let order: HashMap<_, _> = old
            .graph
            .wires
            .iter()
            .enumerate()
            .map(|(i, w)| (key(w), i))
            .collect();
        wires.sort_by_key(|w| order.get(&key(w)).copied().unwrap_or(usize::MAX));
    }
    let mut graph = Graph {
        schema_version: 1,
        blocks,
        wires,
    };
    if text.blocks.iter().all(|b| b.x.is_some() && b.y.is_some()) {
        for (block, text) in graph.blocks.iter_mut().zip(&text.blocks) {
            (block.x, block.y) = (text.x.unwrap(), text.y.unwrap());
        }
    } else {
        arrange(&mut graph).map_err(|e| format!("{name}: {e}"))?;
    }
    Ok(Network {
        id,
        name,
        comment: text.comment.clone(),
        label: text.label.clone(),
        enabled: text.enabled,
        uid: old.map(|n| n.uid.clone()).unwrap_or_default(),
        graph,
    })
}

/// The document the JSON describes, with what it leaves out taken from `old`.
pub fn fbd_from(
    value: &Value,
    old: &Document,
    definitions: &[Definition],
) -> Result<Document, String> {
    let text: FbdText = typed(value)?;
    let mut ids: BTreeSet<u64> = BTreeSet::new();
    for id in text.networks.iter().filter_map(|n| n.id) {
        if id == 0 || !ids.insert(id) {
            return Err(format!("The network id {id} is 0 or used twice."));
        }
    }
    let mut next = 1;
    let mut networks = Vec::new();
    for one in &text.networks {
        let id = one.id.unwrap_or_else(|| {
            while !ids.insert(next) {
                next += 1;
            }
            next
        });
        let before = one
            .id
            .and_then(|id| old.networks.iter().find(|n| n.id == id));
        let network = network_of(one, id, before, definitions)?;
        network
            .graph
            .validate()
            .map_err(|e| format!("{}: {e}", network.name))?;
        networks.push(network);
    }
    let document = Document {
        schema_version: 2,
        networks,
    };
    document.validate()?;
    Ok(document)
}

/// From one column to the next where no pin has a text.
const COLUMN: f32 = 250.;
/// The blocks are this wide in the editor.
const BLOCK: f32 = 180.;
/// The furthest a block may stand to the right.
const EDGE: f32 = 4000.;
/// A character of a value written at a pin, and the line it stands on.
const CHARACTER: f32 = 6.7;
const STUB: f32 = 20.;
const GAP: f32 = 24.;

/// The room the values written at a block's pins need: before it and after it.
fn pin_room(block: &Block) -> (f32, f32) {
    let room =
        |text: Option<&str>| text.map_or(0., |text| STUB + CHARACTER * text.chars().count() as f32);
    let widest = |values: &mut dyn Iterator<Item = f32>| values.fold(0., f32::max);
    (
        widest(&mut (0..block.pin_inputs()).map(|pin| room(block.input_value(pin)))),
        widest(&mut (0..block.pin_outputs()).map(|pin| room(block.output_value(pin)))),
    )
}

/// Columns after how far a signal has come, rows beside what they feed.
fn arrange(graph: &mut Graph) -> Result<(), String> {
    let place: HashMap<u64, usize> = graph
        .blocks
        .iter()
        .enumerate()
        .map(|(i, b)| (b.id, i))
        .collect();
    let links: Vec<(usize, usize)> = graph
        .wires
        .iter()
        .filter(|w| !w.feedback)
        .map(|w| (place[&w.from], place[&w.to]))
        .collect();
    let count = graph.blocks.len();
    let mut column = vec![0usize; count];
    for round in 0..=count {
        let mut moved = false;
        for (from, to) in &links {
            if column[*to] <= column[*from] {
                column[*to] = column[*from] + 1;
                moved = true;
            }
        }
        if !moved {
            break;
        }
        if round == count {
            return Err(
                "the wires go in a ring; mark the one that goes back with \"feedback\": true"
                    .into(),
            );
        }
    }
    // A source stands just before the first block that uses it.
    for at in 0..count {
        if !links.iter().any(|(_, to)| *to == at) {
            if let Some(first) = links
                .iter()
                .filter(|(from, _)| *from == at)
                .map(|(_, to)| column[*to])
                .min()
            {
                column[at] = first - 1;
            }
        }
    }
    let last = column.iter().copied().max().unwrap_or(0);
    // The values at the pins stand between the columns; without that room, the columns are even.
    let mut before = vec![0f32; last + 1];
    let mut after = vec![0f32; last + 1];
    for (at, block) in graph.blocks.iter().enumerate() {
        let (left, right) = pin_room(block);
        before[column[at]] = before[column[at]].max(left);
        after[column[at]] = after[column[at]].max(right);
    }
    let mut across = vec![(before[0] + 10.).max(40.)];
    for now in 1..=last {
        let room = after[now - 1] + before[now];
        across.push(across[now - 1] + BLOCK + (room + 20.).max(COLUMN - BLOCK));
    }
    if across[last] > EDGE {
        let step = COLUMN.min((EDGE - 40.) / last as f32);
        if step < BLOCK + 20. {
            return Err("too many blocks after each other for one network; divide it".into());
        }
        across = (0..=last).map(|now| 40. + now as f32 * step).collect();
    }
    let mut row = vec![0f32; count];
    // From the outputs back, so that a block's sources stand in the order of its pins, each beside
    // its pin: the wire is straight, and does not cross the values at the pins above.
    let out = |b: usize, pin: usize| {
        let at = egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(BLOCK, graph.blocks[b].height()),
        );
        crate::fbd_ui::output_port(at, &graph.blocks[b], pin).y
    };
    let into = |b: usize, pin: usize| {
        let at = egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(BLOCK, graph.blocks[b].height()),
        );
        crate::fbd_ui::port(at, true, pin).y
    };
    for now in (0..=last).rev() {
        let mut here: Vec<(f32, usize, usize)> = (0..count)
            .filter(|b| column[*b] == now)
            .map(|b| {
                let wanted: Vec<(f32, usize)> = graph
                    .wires
                    .iter()
                    .filter(|w| !w.feedback && place[&w.from] == b)
                    .map(|w| {
                        let to = place[&w.to];
                        (row[to] + into(to, w.pin) - out(b, w.from_pin), w.pin)
                    })
                    .collect();
                let first = wanted
                    .iter()
                    .copied()
                    .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                first.map_or((f32::MAX, 0, b), |(y, pin)| (y, pin, b))
            })
            .collect();
        here.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        let mut free = 40.;
        for (wanted, _, b) in here {
            row[b] = if wanted == f32::MAX {
                free
            } else {
                free.max(wanted)
            };
            free = row[b] + graph.blocks[b].height() + GAP;
        }
    }
    if row.iter().any(|y| *y > 3000.) {
        return Err("too many blocks for one network; divide it".into());
    }
    for (at, block) in graph.blocks.iter_mut().enumerate() {
        block.x = across[column[at]].round();
        block.y = row[at];
    }
    Ok(())
}

// ---- Ladder ----

pub fn ladder(document: &crate::ladder::Document) -> Value {
    json!({ "networks": document.rungs })
}

fn fill(object: &mut Map<String, Value>, defaults: Value) {
    if let Value::Object(defaults) = defaults {
        for (key, value) in defaults {
            object.entry(key).or_insert(value);
        }
    }
}

/// A contact may be written as its variable alone (`"Start"`, `"NOT Stop"`), a branch as a list.
fn fill_branches(branches: Option<&mut Value>) {
    for branch in branches.and_then(Value::as_array_mut).into_iter().flatten() {
        if branch.is_array() {
            *branch = json!({ "contacts": branch.take() });
        }
        for contact in branch
            .get_mut("contacts")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if let Some(text) = contact.as_str() {
                let text = text.trim();
                let plain = text
                    .get(..4)
                    .filter(|p| p.eq_ignore_ascii_case("NOT "))
                    .map(|_| text[4..].trim());
                *contact = json!({ "variable": plain.unwrap_or(text), "normally_closed": plain.is_some() });
            }
            if let Some(contact) = contact.as_object_mut() {
                fill(contact, json!({ "normally_closed": false }));
                if let Some(timer) = contact.get_mut("timer").and_then(Value::as_object_mut) {
                    fill(timer, json!({ "kind": "TON", "preset_ms": 1000 }));
                }
                if let Some(counter) = contact.get_mut("counter").and_then(Value::as_object_mut) {
                    fill(
                        counter,
                        json!({ "kind": "CTU", "preset": 10, "control": "", "value": "" }),
                    );
                }
                fill_branches(contact.get_mut("parallel"));
            }
        }
    }
}

pub fn ladder_from(
    value: &Value,
    old: &crate::ladder::Document,
) -> Result<crate::ladder::Document, String> {
    let mut networks = value
        .get("networks")
        .cloned()
        .ok_or("The diagram has no networks.")?;
    if let Some(other) = value
        .as_object()
        .and_then(|o| o.keys().find(|k| *k != "networks"))
    {
        return Err(format!(
            "There is no {other} in a Ladder diagram, only networks."
        ));
    }
    for (at, rung) in networks.as_array_mut().into_iter().flatten().enumerate() {
        let Some(rung) = rung.as_object_mut() else {
            continue;
        };
        fill(
            rung,
            json!({ "name": format!("Network {}", at + 1), "enabled": true, "output": "", "coil": "Normal", "branches": [] }),
        );
        fill_branches(rung.get_mut("branches"));
        for coil in rung
            .get_mut("coils")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if let Some(coil) = coil.as_object_mut() {
                fill(coil, json!({ "coil": "Normal" }));
            }
        }
    }
    let mut document = crate::ladder::Document {
        rungs: typed(&networks)?,
        ..old.clone()
    };
    // A permanent ID stays with its network; one made up or copied is no ID.
    let mut known: BTreeSet<&str> = old
        .rungs
        .iter()
        .map(|r| r.uid.as_str())
        .filter(|u| !u.is_empty())
        .collect();
    for rung in &mut document.rungs {
        if !rung.uid.is_empty() && !known.remove(rung.uid.as_str()) {
            rung.uid.clear();
        }
    }
    document.upgrade_schema();
    document.validate()?;
    Ok(document)
}

// ---- SFC ----

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChartText {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    reset: String,
    steps: Vec<StepText>,
    #[serde(default)]
    transitions: Vec<TransitionText>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StepText {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<u32>,
    name: String,
    #[serde(default, skip_serializing_if = "is_false")]
    initial: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    comment: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    actions: Vec<ActionText>,
    /// How far the step is moved from its place in the layout; [0, 0] puts it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    offset: Option<[i32; 2]>,
    /// A macro step's own chart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chart: Option<ChartText>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ActionText {
    #[serde(default)]
    qualifier: crate::sfc::Qualifier,
    #[serde(default, skip_serializing_if = "is_zero")]
    time_ms: u32,
    /// The BOOL variable it drives, or the ST it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    variable: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    code: Option<String>,
}
fn is_zero(value: &u32) -> bool {
    *value == 0
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TransitionText {
    from: Names,
    to: Names,
    condition: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    comment: String,
}

/// One step, or several for a simultaneous branch.
#[derive(Serialize, Deserialize)]
#[serde(
    untagged,
    expecting = "from and to are the name of a step, or a list of names"
)]
enum Names {
    One(String),
    Several(Vec<String>),
}
impl Names {
    fn all(&self) -> Vec<&String> {
        match self {
            Self::One(name) => vec![name],
            Self::Several(names) => names.iter().collect(),
        }
    }
}

fn chart_text(chart: &Chart) -> ChartText {
    let names = |ids: &[u32]| {
        let mut names: Vec<_> = ids
            .iter()
            .map(|id| chart.step_name(*id).to_owned())
            .collect();
        if names.len() == 1 {
            Names::One(names.remove(0))
        } else {
            Names::Several(names)
        }
    };
    ChartText {
        reset: chart.reset.clone(),
        steps: chart
            .steps
            .iter()
            .map(|s| StepText {
                id: Some(s.id),
                name: s.name.clone(),
                initial: s.initial,
                comment: s.comment.clone(),
                actions: s
                    .actions
                    .iter()
                    .map(|a| {
                        let (variable, code) = match &a.target {
                            crate::sfc::Target::Variable(v) => (Some(v.clone()), None),
                            crate::sfc::Target::Code(c) => (None, Some(c.clone())),
                        };
                        ActionText {
                            qualifier: a.qualifier,
                            time_ms: a.time_ms,
                            variable,
                            code,
                        }
                    })
                    .collect(),
                offset: s.offset,
                chart: s.body.as_ref().map(chart_text),
            })
            .collect(),
        transitions: chart
            .transitions
            .iter()
            .map(|t| TransitionText {
                from: names(&t.from),
                to: names(&t.to),
                condition: t.condition.clone(),
                comment: t.comment.clone(),
            })
            .collect(),
    }
}

pub fn sfc(chart: &Chart) -> Value {
    json!(chart_text(chart))
}

fn chart_of(text: &ChartText, old: Option<&Chart>) -> Result<Chart, String> {
    let before = |s: &StepText| {
        let steps = &old?.steps;
        match s.id {
            Some(id) => steps.iter().find(|o| o.id == id),
            None => steps.iter().find(|o| o.name.eq_ignore_ascii_case(&s.name)),
        }
    };
    let mut ids = BTreeSet::new();
    let mut chosen: Vec<Option<u32>> = Vec::new();
    for step in &text.steps {
        let id = step.id.or_else(|| before(step).map(|o| o.id));
        if id == Some(0) || id.is_some_and(|id| !ids.insert(id)) {
            return Err(format!(
                "The step {} has the id 0 or that of another step.",
                step.name
            ));
        }
        chosen.push(id);
    }
    let mut next = ids.last().copied().unwrap_or(0);
    let mut steps = Vec::new();
    for (step, id) in text.steps.iter().zip(chosen) {
        let was = before(step);
        let mut actions = Vec::new();
        for action in &step.actions {
            let target = match (&action.variable, &action.code) {
                (Some(variable), None) => crate::sfc::Target::Variable(variable.trim().into()),
                (None, Some(code)) => crate::sfc::Target::Code(code.clone()),
                _ => {
                    return Err(format!(
                        "An action of the step {} has either variable or code.",
                        step.name
                    ))
                }
            };
            actions.push(Action {
                qualifier: action.qualifier,
                time_ms: action.time_ms,
                target,
            });
        }
        steps.push(Step {
            id: id.unwrap_or_else(|| {
                next += 1;
                next
            }),
            name: step.name.trim().into(),
            initial: step.initial,
            comment: step.comment.clone(),
            offset: match step.offset {
                Some(moved) => Some(moved).filter(|m| *m != [0, 0]),
                None => was.and_then(|o| o.offset),
            },
            actions,
            body: step
                .chart
                .as_ref()
                .map(|c| chart_of(c, was.and_then(|o| o.body.as_ref())))
                .transpose()?,
        });
    }
    let mut transitions = Vec::new();
    for (at, one) in text.transitions.iter().enumerate() {
        let find = |names: &Names| {
            names
                .all()
                .into_iter()
                .map(|name| {
                    let step = steps
                        .iter()
                        .find(|s: &&Step| s.name.eq_ignore_ascii_case(name.trim()));
                    step.map(|s| s.id).ok_or_else(|| {
                        format!(
                            "Transition {} names the step {name}, which is not in this chart.",
                            at + 1
                        )
                    })
                })
                .collect::<Result<Vec<_>, _>>()
        };
        transitions.push(Transition {
            id: 0,
            from: find(&one.from)?,
            to: find(&one.to)?,
            condition: one.condition.clone(),
            comment: one.comment.clone(),
        });
    }
    // A transition between the same steps keeps its id.
    let mut free: Vec<&Transition> = old
        .map(|o| o.transitions.iter().collect())
        .unwrap_or_default();
    for one in &mut transitions {
        if let Some(at) = free
            .iter()
            .position(|o| o.from == one.from && o.to == one.to)
        {
            one.id = free.remove(at).id;
        }
    }
    let mut next = old
        .into_iter()
        .flat_map(|o| &o.transitions)
        .map(|t| t.id)
        .max()
        .unwrap_or(0);
    for one in transitions.iter_mut().filter(|t| t.id == 0) {
        next += 1;
        one.id = next;
    }
    Ok(Chart {
        schema_version: 1,
        uid: old.map(|o| o.uid.clone()).unwrap_or_default(),
        reset: text.reset.clone(),
        steps,
        transitions,
    })
}

pub fn sfc_from(value: &Value, old: &Chart) -> Result<Chart, String> {
    chart_of(&typed::<ChartText>(value)?, Some(old))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every(value: &Value, visit: &mut dyn FnMut(&Value)) {
        visit(value);
        match value {
            Value::Array(list) => list.iter().for_each(|v| every(v, visit)),
            Value::Object(object) => object.values().for_each(|v| every(v, visit)),
            _ => {}
        }
    }

    /// The diagrams of the templates, as their project files keep them.
    fn projects() -> Vec<toml::Value> {
        ["12-ventilation/Ventilation", "13-brewing-sfc/BrewingSfc"]
            .iter()
            .map(|name| {
                let path = format!(
                    "{}/../../templates/{name}.procerion",
                    env!("CARGO_MANIFEST_DIR")
                );
                toml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
            })
            .collect()
    }

    #[test]
    fn a_diagram_read_and_written_is_the_same_diagram() {
        let (mut fbds, mut charts) = (0, 0);
        for project in projects() {
            for object in project["objects"].as_array().unwrap() {
                if object["language"]
                    .as_str()
                    .unwrap()
                    .eq_ignore_ascii_case("fbd")
                {
                    let document: Document = object["fbd"].clone().try_into().unwrap();
                    let definitions: Vec<_> = document
                        .networks
                        .iter()
                        .flat_map(|n| &n.graph.blocks)
                        .filter_map(|b| b.user_fb.clone())
                        .collect();
                    let text = fbd(&document);
                    every(&text, &mut |v| assert!(v.get("wires").is_none()));
                    assert_eq!(fbd_from(&text, &document, &definitions).unwrap(), document);
                    // Without the old diagram and the positions it is still the same program.
                    let mut bare = text.clone();
                    for block in bare["networks"]
                        .as_array_mut()
                        .unwrap()
                        .iter_mut()
                        .flat_map(|n| n["blocks"].as_array_mut().unwrap())
                    {
                        block.as_object_mut().unwrap().remove("x");
                    }
                    let made = fbd_from(&bare, &Document::default(), &definitions).unwrap();
                    let declarations = object["declarations"].as_str().unwrap();
                    let st = |d: &Document| {
                        crate::fbd_compile::with_declarations(d, "P", declarations).unwrap()
                    };
                    assert_eq!(st(&made), st(&document));
                    for network in &made.networks {
                        for (at, a) in network.graph.blocks.iter().enumerate() {
                            for b in &network.graph.blocks[at + 1..] {
                                let apart = (a.x - b.x).abs() >= 190.
                                    || a.y + a.height() <= b.y
                                    || b.y + b.height() <= a.y;
                                assert!(apart, "{}: {} on {}", network.name, a.name, b.name);
                            }
                        }
                    }
                    fbds += 1;
                }
                if let Some(chart) = object.get("sfc").filter(|_| {
                    object["language"]
                        .as_str()
                        .unwrap()
                        .eq_ignore_ascii_case("sfc")
                }) {
                    let chart: Chart = chart.clone().try_into().unwrap();
                    assert_eq!(sfc_from(&sfc(&chart), &chart).unwrap(), chart);
                    charts += 1;
                }
            }
        }
        assert!(fbds > 0 && charts > 0);
    }

    #[test]
    fn a_network_is_made_from_names_alone() {
        let made = fbd_from(
            &json!({ "networks": [{ "name": "Pump", "blocks": [
                { "kind": "input", "variable": "Start" },
                { "kind": "input", "variable": "Stop" },
                { "kind": "or", "name": "Hold", "inputs": { "IN1": { "block": "Start" }, "IN2": { "block": "Run", "feedback": true } } },
                { "kind": "and", "name": "Run", "inputs": { "IN1": { "block": "Hold" }, "IN2": { "block": "Stop", "not": true } } },
                { "kind": "ton", "name": "Delay", "inputs": { "IN": { "block": "Run" }, "PT": "T#5s" }, "outputs": { "ET": "Waited" } },
                { "kind": "output", "variable": "Pump", "inputs": { "IN": { "block": "Delay", "pin": "Q" } } },
            ] }] }),
            &Document::default(),
            &[],
        )
        .unwrap();
        let st = crate::fbd_compile::with_declarations(
            &made,
            "P",
            "VAR\n Start, Stop, Pump : BOOL;\n Waited : TIME;\nEND_VAR\n",
        )
        .unwrap();
        assert!(st.contains("Pump :=") && st.contains("T#5000ms"), "{st}");
        // The names at the pins get room before the first block and between two.
        let long = "Measurement.Temperature";
        let made = fbd_from(
            &json!({ "networks": [{ "blocks": [
                { "kind": "gt", "name": "High", "type": "REAL", "inputs": { "IN1": long, "IN2": "80.0" } },
                { "kind": "and", "name": "Both", "inputs": { "IN1": { "block": "High" }, "IN2": long } },
                { "kind": "output", "variable": "Alarm", "inputs": { "IN": { "block": "Both" } } },
            ] }] }),
            &Document::default(),
            &[],
        )
        .unwrap();
        let x: Vec<f32> = made.networks[0].graph.blocks.iter().map(|b| b.x).collect();
        let text = STUB + CHARACTER * long.len() as f32;
        assert!(x[0] >= text && x[1] - x[0] - BLOCK >= text, "{x:?}");
        assert_eq!(x[2] - x[1], COLUMN);
        // A block stands beside the pin it goes to: the wire is straight, under the value above it.
        let made = fbd_from(
            &json!({ "networks": [{ "blocks": [
                { "kind": "gt", "name": "High", "type": "REAL", "inputs": { "IN1": long, "IN2": "80.0" } },
                { "kind": "and", "name": "Both", "inputs": { "IN1": "Running", "IN2": { "block": "High" } } },
            ] }] }),
            &Document::default(),
            &[],
        )
        .unwrap();
        let [high, both] = &made.networks[0].graph.blocks[..] else {
            panic!()
        };
        let rect = |b: &Block| {
            egui::Rect::from_min_size(egui::pos2(b.x, b.y), egui::vec2(BLOCK, b.height()))
        };
        assert_eq!(
            crate::fbd_ui::output_port(rect(high), high, 0).y,
            crate::fbd_ui::port(rect(both), true, 1).y
        );
        let wrong = |block: Value| {
            fbd_from(
                &json!({ "networks": [{ "blocks": [block] }] }),
                &Document::default(),
                &[],
            )
            .unwrap_err()
        };
        assert!(wrong(json!({ "kind": "tonn" })).contains("tof"));
        assert!(
            wrong(json!({ "kind": "ton", "inputs": { "EN": "TRUE" } })).contains("it has IN, PT")
        );
        assert!(wrong(json!({ "kind": "add" })).contains("needs type"));
        assert!(wrong(json!({ "kind": "user_fb", "fb": "FB_X" })).contains("FB_X"));
        assert!(wrong(json!({ "kind": "and", "input": {} })).contains("unknown field `input`"));
    }

    #[test]
    fn ladder_and_sfc_leave_out_what_has_a_standard() {
        let old = crate::ladder::Document::default();
        let made = ladder_from(&json!({ "networks": [{ "output": "Pump", "branches": [["Start", "NOT Stop"], ["Pump", { "variable": "Stop", "normally_closed": true }]] }] }), &old).unwrap();
        assert!(made.rungs[0].branches[0].contacts[1].normally_closed);
        assert_eq!(ladder_from(&ladder(&made), &made).unwrap(), made);
        assert!(
            ladder_from(&json!({ "networks": [{ "coil": "normal" }] }), &old)
                .unwrap_err()
                .contains("Normal")
        );

        let chart = sfc_from(&json!({
            "steps": [{ "name": "Wait", "initial": true }, { "name": "Fill", "actions": [{ "variable": "Valve" }] }],
            "transitions": [{ "from": "Wait", "to": "Fill", "condition": "Start" }, { "from": ["Fill"], "to": "Wait", "condition": "Full" }],
        }), &Chart::default()).unwrap();
        assert!(chart
            .problems("VAR\n Start, Full, Valve : BOOL;\nEND_VAR\n")
            .is_empty());
        // A step is moved, stays where it was when nothing is said, and is put back.
        let steps = |offset: Value| json!({ "steps": [{ "name": "Wait", "initial": true, "offset": offset }] });
        let moved = sfc_from(&steps(json!([280, 0])), &chart).unwrap();
        assert_eq!(moved.steps[0].offset, Some([280, 0]));
        assert_eq!(sfc(&moved)["steps"][0]["offset"], json!([280, 0]));
        assert_eq!(
            sfc_from(&steps(Value::Null), &moved).unwrap().steps[0].offset,
            Some([280, 0])
        );
        assert_eq!(
            sfc_from(&steps(json!([0, 0])), &moved).unwrap().steps[0].offset,
            None
        );
        assert!(sfc_from(&json!({ "steps": [], "transitions": [{ "from": "A", "to": "B", "condition": "TRUE" }] }), &chart).unwrap_err().contains("step A"));
    }
}
