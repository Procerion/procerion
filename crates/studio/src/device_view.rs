//! Device view of a Procerion runtime device, in the style of TIA Portal: one station at a
//! time – the controller with its own K-bus modules, or a WAGO 750-362 coupler on the
//! network – drawn as a rack, with the device overview below it. The overview lists every
//! channel with its fixed address, the type to map it as and a variable name. "Insert into
//! Main" writes the declarations, and the scaling lines or block calls a choice needs, into
//! Main. The overview also shows the variables Main already declares on each address, so
//! Main stays the one place where mappings live.
//!
//! Sizes and addresses come from `io_addresses`: the process image has the same layout on
//! the PFC K-bus and on the 750-362 (word modules first in slot order, then the digital bits
//! packed in slot order). The drawings are Studio's own; when WAGO I/O-Check is installed
//! locally, its generic module pictures are used instead (read from that installation, never
//! copied or distributed).
use crate::io_addresses::{self, Direction, ModuleKind, Overrides};
use crate::io_topology::Module;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc;

/// The controller's own K-bus modules (project schema 15).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalRack {
    /// The controller article, for example "750-8212".
    pub head: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modules: Vec<Module>,
    /// Sizes entered for modules Studio does not know.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sizes: Vec<Size>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Size {
    pub slot: u16,
    pub input_bytes: u16,
    pub output_bytes: u16,
}

impl LocalRack {
    pub fn validate(&self) -> Result<(), String> {
        if self.head.trim().is_empty() || self.head.len() > 64 || self.modules.len() > 250 {
            return Err("Invalid local K-bus rack".into());
        }
        let mut slots = BTreeSet::new();
        for module in &self.modules {
            if module.slot == 0
                || module.slot > 250
                || !slots.insert(module.slot)
                || module.model.trim().is_empty()
                || module.model.len() > 128
            {
                return Err("Invalid or duplicate local K-bus slot".into());
            }
        }
        for size in &self.sizes {
            if !slots.contains(&size.slot) || size.input_bytes > 256 || size.output_bytes > 256 {
                return Err("Invalid size of a local K-bus module".into());
            }
        }
        Ok(())
    }

    pub fn overrides(&self) -> Overrides {
        self.sizes
            .iter()
            .map(|s| (s.slot, (s.input_bytes, s.output_bytes)))
            .collect()
    }
}

/// A module for a project rack, made from an article number (no device-library source).
pub fn module(slot: u16, model: &str) -> Module {
    Module { submodule: String::new(), parameters: Vec::new(),
        slot,
        model: model.to_owned(),
        version: String::new(),
        source_hash: "0".repeat(64),
        channels: Vec::new(),
    }
}

/// The platform of a controller, as the runtime reports it: WAGO PFC100 (750-81xx) and
/// PFC200 (750-82xx) are ARM Linux. None when Studio does not know it.
pub fn platform(head: &str) -> Option<&'static str> {
    let article = io_addresses::article(head)?;
    let number = article.strip_prefix("750-")?;
    (number.len() == 4 && (number.starts_with("81") || number.starts_with("82")))
        .then_some("linux-arm")
}

/// Renumbers the slots 1, 2, 3 … in list order.
pub fn renumber(modules: &mut [Module]) {
    for (index, module) in modules.iter_mut().enumerate() {
        module.slot = index as u16 + 1;
    }
}

/// The articles offered under "Add module" (all have a size in `io_addresses`).
pub const ARTICLES: &[&str] = &[
    "750-400", "750-402", "750-430", "750-1405", "750-501", "750-504", "750-530", "750-1504",
    "750-507", "750-508", "750-532", "750-537", "750-454", "750-455", "750-459", "750-461",
    "750-466", "750-467", "750-468", "750-550", "750-552", "750-553", "750-555", "750-559",
    "750-495", "750-643", "750-652", "753-647", "753-646", "753-1646",
];

/// A change to a station's module list from the toolbar.
type ModuleEdit = Box<dyn FnOnce(&mut Vec<Module>)>;

/// How many toolbar changes each station can undo.
const UNDO_STEPS: usize = 50;

/// A station's modules before a change from the toolbar, for undo and redo.
#[derive(Clone, Debug, PartialEq)]
pub struct RackSnapshot {
    pub modules: Vec<Module>,
    /// The sizes entered for unknown modules (local rack or coupler).
    pub sizes: Overrides,
    pub selected: u16,
    /// What the change did, for the buttons' hover text and the message.
    pub what: String,
}

/// The local rack's stored sizes from a slot map, in slot order.
pub(crate) fn sizes_of(overrides: &Overrides) -> Vec<Size> {
    let mut sizes: Vec<Size> = overrides
        .iter()
        .map(|(slot, (input, output))| Size {
            slot: *slot,
            input_bytes: *input,
            output_bytes: *output,
        })
        .collect();
    sizes.sort_by_key(|s| s.slot);
    sizes
}

/// How many modules that are in the list both before and after a change got other addresses.
/// `mapping[new position]` is the module's old position, or None for an added module; both
/// lists are in slot order (`before_modules` is the old one), and the new slots are 1, 2, 3 ….
pub fn moved_addresses(
    before: &io_addresses::Layout,
    after: &io_addresses::Layout,
    mapping: &[Option<usize>],
    before_modules: &[Module],
) -> usize {
    let addresses = |layout: &io_addresses::Layout, slot: u16| -> Vec<Option<String>> {
        layout
            .rows
            .iter()
            .filter(|r| r.slot == slot)
            .map(|r| r.address.clone())
            .collect()
    };
    mapping
        .iter()
        .enumerate()
        .filter(|(new, old)| {
            old.is_some_and(|old| {
                addresses(before, before_modules[old].slot) != addresses(after, *new as u16 + 1)
            })
        })
        .count()
}

/// Which station of a device the view shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Station {
    Local,
    Coupler(u64),
}

/// What a row is mapped as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MapType {
    Bool,
    Byte,
    Word,
    Int,
    Uint,
    /// INT on the address and a REAL in engineering units, scaled in Main.
    Scaled,
    /// The module's bytes as an array.
    Bytes,
    /// The module's bytes and a Procerion block instance called in Main.
    Block,
    /// A field device's point in its own type (F1).
    Sint,
    Usint,
    Dint,
    Udint,
    Dword,
    Lint,
    Ulint,
    Lword,
    Real,
    Lreal,
}

impl MapType {
    pub fn label(self) -> &'static str {
        match self {
            Self::Bool => "BOOL",
            Self::Byte => "BYTE",
            Self::Word => "WORD",
            Self::Int => "INT",
            Self::Uint => "UINT",
            Self::Scaled => "REAL (skalert)",
            Self::Bytes => "ARRAY OF BYTE",
            Self::Block => "Blokk",
            Self::Sint => "SINT",
            Self::Usint => "USINT",
            Self::Dint => "DINT",
            Self::Udint => "UDINT",
            Self::Dword => "DWORD",
            Self::Lint => "LINT",
            Self::Ulint => "ULINT",
            Self::Lword => "LWORD",
            Self::Real => "REAL",
            Self::Lreal => "LREAL",
        }
    }
}

/// The Procerion block that drives a complex module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub fb: &'static str,
    pub library: &'static str,
    /// Extra inputs in the generated call.
    pub inputs: &'static str,
}

pub fn block(model: &str) -> Option<Block> {
    let article = io_addresses::article(model)?;
    // The device catalog, when one is fetched, decides for the modules it has.
    if let Some(catalog) = crate::device_catalog::active() {
        if let Some(entry) = catalog.wago(&article) {
            return entry.block.as_ref().map(|b| Block {
                fb: b.fb,
                library: b.library,
                inputs: b.inputs,
            });
        }
    }
    Some(match article.as_str() {
        "750-643" => Block {
            fb: "FB_MPBUS",
            library: "wago-mpbus",
            inputs: ", Enable := TRUE",
        },
        "750-495" => Block {
            fb: "FB_POWER_495",
            library: "wago-power",
            inputs: ", Enable := TRUE",
        },
        "753-647" => Block {
            fb: "FB_DALI_EASY",
            library: "wago-dali",
            inputs: "",
        },
        "750-652" => Block {
            fb: "FB_SERIAL_24",
            library: "wago-serial",
            inputs: ", Enable := TRUE, Layout := 1",
        },
        _ => return None,
    })
}

/// One row of the device overview.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// 0 for the rows of the digital area.
    pub slot: u16,
    pub model: String,
    pub channel: String,
    pub direction: Direction,
    pub address: Option<String>,
    /// The types this row can be mapped as; the first is the default.
    pub types: Vec<MapType>,
    /// Bytes of an `In`/`Out` area.
    pub bytes: usize,
    pub note: Option<&'static str>,
}

impl Item {
    pub fn default_name(&self) -> String {
        if self.slot == 0 {
            self.channel.replace(' ', "_")
        } else {
            format!("S{}_{}", self.slot, self.channel)
        }
    }
}

/// How a station packs its modules into the process image: a PROFINET coupler as its driver
/// does from the catalog's `[communication.profinet]` (Null when the catalog lacks it, so its
/// modules are unknown), a Modbus coupler whose description says `packing = "slot-order"`
/// (Weidmüller UR20) in slot order, an EtherCAT coupler whose description says
/// `packing = "line-order"` (EK1100) terminal by terminal, everything else as the K-bus image
/// (None).
pub fn packing(coupler: Option<&crate::io_topology::Coupler>) -> Option<std::rc::Rc<serde_json::Value>> {
    let coupler = coupler?;
    if coupler.fieldbus_protocol() == "profinet" {
        return Some(communication(coupler));
    }
    Some(communication(coupler)).filter(|c| io_addresses::packs_in_slot_order(c) || io_addresses::packs_in_line_order(c))
}

/// A station's layout with its packing.
pub fn station_layout(
    packing: Option<&serde_json::Value>,
    modules: &[Module],
    overrides: &Overrides,
) -> io_addresses::Layout {
    match packing {
        Some(communication) if io_addresses::packs_in_slot_order(communication) => io_addresses::slot_layout(modules, overrides),
        Some(communication) if io_addresses::packs_in_line_order(communication) => io_addresses::ethercat_layout(modules, overrides),
        Some(communication) => io_addresses::profinet_layout(modules, overrides, communication),
        None => io_addresses::layout(modules, overrides),
    }
}

/// The rows for a station: every channel, the complex modules' byte areas, then the digital
/// area byte by byte (to map digital channels together as BYTE or WORD).
#[cfg(test)]
pub fn items(modules: &[Module], overrides: &Overrides) -> (io_addresses::Layout, Vec<Item>) {
    items_packed(None, modules, overrides)
}

/// The rows for a station with its packing ([`packing`]).
pub fn items_packed(
    packing: Option<&serde_json::Value>,
    modules: &[Module],
    overrides: &Overrides,
) -> (io_addresses::Layout, Vec<Item>) {
    let layout = station_layout(packing, modules, overrides);
    // An EtherCAT terminal's rows have the types of its PDO entries.
    let line_order = packing.is_some_and(io_addresses::packs_in_line_order);
    let mut items: Vec<Item> = layout
        .rows
        .iter()
        .map(|row| {
            let kind = if overrides.contains_key(&row.slot) {
                None
            } else {
                io_addresses::module_kind(&row.model)
            };
            let types = match kind {
                _ if line_order => match crate::field_points::map_type(&row.iec_type) {
                    Some(MapType::Int) => vec![MapType::Int, MapType::Word, MapType::Scaled],
                    Some(own) => vec![own],
                    None => vec![MapType::Bytes],
                },
                Some(ModuleKind::Digital { .. }) if row.iec_type == "BOOL" => vec![MapType::Bool],
                Some(ModuleKind::Analog { .. }) if row.iec_type == "INT" => {
                    vec![MapType::Int, MapType::Uint, MapType::Word, MapType::Scaled]
                }
                _ if row.channel == "In" && block(&row.model).is_some() => {
                    vec![MapType::Bytes, MapType::Block]
                }
                _ => vec![MapType::Bytes],
            };
            let bytes = array_bytes(&row.iec_type).unwrap_or(0);
            Item {
                slot: row.slot,
                model: row.model.clone(),
                channel: row.channel.clone(),
                direction: row.direction,
                address: row.address.clone(),
                types,
                bytes,
                note: row.note,
            }
        })
        .collect();
    let certain = layout.unknown.is_empty();
    for (direction, start, bits, area, label) in [
        (
            Direction::Input,
            layout.input_word_bytes,
            layout.input_bits,
            'I',
            "DI byte",
        ),
        (
            Direction::Output,
            layout.output_word_bytes,
            layout.output_bits,
            'Q',
            "DO byte",
        ),
    ] {
        for n in 0..bits.div_ceil(8) {
            let at = start + n;
            let mut types = vec![MapType::Byte];
            if at.is_multiple_of(2) {
                types.push(MapType::Word);
            }
            items.push(Item {
                slot: 0,
                model: String::new(),
                channel: format!("{label} {n}"),
                direction,
                address: certain.then(|| format!("%{area}B{at}")),
                types,
                bytes: 1,
                note: None,
            });
        }
    }
    (layout, items)
}

/// The byte count of an `ARRAY[0..n] OF BYTE` type.
fn array_bytes(iec_type: &str) -> Option<usize> {
    let rest = iec_type.strip_prefix("ARRAY[0..")?;
    let last: usize = rest.split(']').next()?.parse().ok()?;
    Some(last + 1)
}

/// What the user chose for a row.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub name: String,
    pub kind: MapType,
    /// Raw range and engineering range of a scaled value.
    pub raw: (f64, f64),
    pub engineering: (f64, f64),
}

impl Choice {
    pub fn new(kind: MapType) -> Self {
        Self {
            name: String::new(),
            kind,
            raw: (0.0, 32767.0),
            engineering: (0.0, 100.0),
        }
    }
}

/// What "Insert into Main" adds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Generated {
    /// (name, declaration line) for the VAR block.
    pub declarations: Vec<(String, String)>,
    /// Statements at the start of the body (input scaling, block calls).
    pub first: Vec<String>,
    /// Statements at the end of the body (output scaling).
    pub last: Vec<String>,
    /// Libraries the blocks come from.
    pub libraries: BTreeSet<&'static str>,
}

fn real(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{value:.1}")
    } else {
        format!("{value}")
    }
}

/// `%IB12` as a word address `%IW6`.
fn word_address(byte_address: &str) -> Option<String> {
    let area = byte_address.get(1..2)?;
    let at: usize = byte_address.get(3..)?.parse().ok()?;
    at.is_multiple_of(2).then(|| format!("%{area}W{}", at / 2))
}

pub fn generate(items: &[Item], choices: &[(&Item, Choice)]) -> Result<Generated, String> {
    let mut out = Generated::default();
    let mut names: Vec<String> = Vec::new();
    let mut add = |out: &mut Generated, name: String, line: String| -> Result<(), String> {
        crate::add_device::valid_name(&name, &names).map_err(|e| format!("{name}: {e}"))?;
        names.push(name.clone());
        out.declarations.push((name, line));
        Ok(())
    };
    let blocks: BTreeSet<u16> = choices
        .iter()
        .filter(|(_, c)| c.kind == MapType::Block)
        .map(|(item, _)| item.slot)
        .collect();
    for (item, choice) in choices {
        let name = choice.name.trim().to_owned();
        if name.is_empty() {
            continue;
        }
        let Some(address) = &item.address else {
            return Err(format!(
                "{name}: no address yet (a module of unknown size comes first)"
            ));
        };
        if item.channel == "Out" && blocks.contains(&item.slot) {
            return Err(format!(
                "{name}: slot {} is mapped as a block, its outputs are part of it",
                item.slot
            ));
        }
        let comment = if item.slot == 0 {
            format!("(* {} *)", item.channel)
        } else {
            format!("(* slot {} {} {} *)", item.slot, item.model, item.channel)
        };
        match choice.kind {
            MapType::Bool
            | MapType::Byte
            | MapType::Int
            | MapType::Uint
            | MapType::Sint
            | MapType::Usint
            | MapType::Dint
            | MapType::Udint
            | MapType::Dword
            | MapType::Lint
            | MapType::Ulint
            | MapType::Lword
            | MapType::Real
            | MapType::Lreal => {
                let line = format!("{name} AT {address} : {}; {comment}", choice.kind.label());
                add(&mut out, name, line)?;
            }
            MapType::Word => {
                let at = if address.contains('B') {
                    word_address(address)
                        .ok_or_else(|| format!("{name}: WORD needs an even byte"))?
                } else {
                    address.clone()
                };
                add(
                    &mut out,
                    name.clone(),
                    format!("{name} AT {at} : WORD; {comment}"),
                )?;
            }
            MapType::Scaled => {
                let (r0, r1) = choice.raw;
                let (e0, e1) = choice.engineering;
                if r0 == r1 || e0 == e1 {
                    return Err(format!("{name}: the ranges must not be empty"));
                }
                let raw = format!("{name}_Raw");
                add(
                    &mut out,
                    raw.clone(),
                    format!("{raw} AT {address} : INT; {comment}"),
                )?;
                add(
                    &mut out,
                    name.clone(),
                    format!(
                        "{name} : REAL; (* {} .. {} from {raw} {} .. {} *)",
                        real(e0),
                        real(e1),
                        real(r0),
                        real(r1)
                    ),
                )?;
                let (r0, r1, e0, e1) = (real(r0), real(r1), real(e0), real(e1));
                if item.direction == Direction::Input {
                    out.first.push(format!(
                        "{name} := {e0} + (INT_TO_REAL({raw}) - {r0}) * ({e1} - {e0}) / ({r1} - {r0});"
                    ));
                } else {
                    out.last.push(format!(
                        "{raw} := REAL_TO_INT({r0} + ({name} - {e0}) * ({r1} - {r0}) / ({e1} - {e0}));"
                    ));
                }
            }
            MapType::Bytes => {
                let line = format!(
                    "{name} AT {address} : ARRAY[0..{}] OF BYTE; {comment}",
                    item.bytes.max(1) - 1
                );
                add(&mut out, name, line)?;
            }
            MapType::Block => {
                let fb = block(&item.model).ok_or_else(|| format!("{name}: no block"))?;
                let outputs = items
                    .iter()
                    .find(|i| i.slot == item.slot && i.channel == "Out")
                    .ok_or_else(|| format!("{name}: the module has no outputs"))?;
                let out_address = outputs
                    .address
                    .clone()
                    .ok_or_else(|| format!("{name}: no output address yet"))?;
                let (i, o) = (format!("{name}_In"), format!("{name}_Out"));
                add(
                    &mut out,
                    i.clone(),
                    format!(
                        "{i} AT {address} : ARRAY[0..{}] OF BYTE; {comment}",
                        item.bytes.max(1) - 1
                    ),
                )?;
                add(
                    &mut out,
                    o.clone(),
                    format!(
                        "{o} AT {out_address} : ARRAY[0..{}] OF BYTE; (* slot {} {} Out *)",
                        outputs.bytes.max(1) - 1,
                        item.slot,
                        item.model
                    ),
                )?;
                add(
                    &mut out,
                    name.clone(),
                    format!("{name} : {}; (* libraries/{} *)", fb.fb, fb.library),
                )?;
                out.first.push(format!(
                    "{name}(Inputs := {i}, Outputs := {o}{});",
                    fb.inputs
                ));
                out.libraries.insert(fb.library);
            }
        }
    }
    Ok(out)
}

/// A declaration moved to a coupler's new address area.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    pub name: String,
    pub from: String,
    pub to: String,
}

/// An address moved by a number of bytes (negative to a lower area).
fn move_by(address: &str, input_delta: i64, output_delta: i64) -> Option<String> {
    let area = address.get(1..2)?;
    let delta = if area == "I" {
        input_delta
    } else {
        output_delta
    };
    let width = address.get(2..3)?;
    let number = address.get(3..)?;
    let moved = |n: &str, unit: i64| -> Option<i64> {
        let value = n.parse::<i64>().ok()? + delta / unit;
        (value >= 0).then_some(value)
    };
    Some(match width {
        "X" => {
            let (byte, bit) = number.split_once('.')?;
            format!("%{area}X{}.{bit}", moved(byte, 1)?)
        }
        "B" => format!("%{area}B{}", moved(number, 1)?),
        "W" => format!("%{area}W{}", moved(number, 2)?),
        "D" => format!("%{area}D{}", moved(number, 4)?),
        _ => return None,
    })
}

/// Moves the declarations in `source` that belong to a coupler from its old address area to
/// its new one. `old_items` are the coupler's rows at the old area and `span` the bytes it uses
/// (inputs, outputs). In an old area that starts after byte 0 every declaration inside the
/// coupler's bytes moves. In area 0 the coupler shares addresses with the controller's own
/// modules, so only declarations whose comment Studio wrote for that coupler row move
/// (`(* slot 1 750-400 DI1 *)`); others on the coupler's addresses are returned as unsure.
/// Returns the new source (when something moved), the moves and the unsure names.
pub fn relocate(
    source: &str,
    old_items: &[Item],
    span: (usize, usize),
    old: (u32, u32),
    new: (u32, u32),
) -> (Option<String>, Vec<Moved>, Vec<String>) {
    let (input_delta, output_delta) = (
        i64::from(new.0) - i64::from(old.0),
        i64::from(new.1) - i64::from(old.1),
    );
    let mut moves = Vec::new();
    let mut unsure = Vec::new();
    let mut out = String::with_capacity(source.len());
    for line in source.split_inclusive('\n') {
        let (code, comment) = match line.find("(*") {
            Some(at) => (&line[..at], &line[at..]),
            None => (line, ""),
        };
        let code = code.split("//").next().unwrap_or(code);
        let words: Vec<&str> = code.split_whitespace().collect();
        let found = words
            .iter()
            .position(|w| w.eq_ignore_ascii_case("AT"))
            .and_then(|at| Some((*words.get(at.checked_sub(1)?)?, *words.get(at + 1)?)));
        let Some((name, raw)) = found else {
            out.push_str(line);
            continue;
        };
        let address = raw.trim_end_matches(':').to_ascii_uppercase();
        let name = name.trim_end_matches(',').to_owned();
        let input = address.starts_with("%I");
        let (offset, size) = if input {
            (old.0 as usize, span.0)
        } else {
            (old.1 as usize, span.1)
        };
        let byte = bit_offset(&address).map(|bit| bit / 8);
        let inside = byte.is_some_and(|b| b >= offset && b < offset + size);
        let belongs = if !inside || !(address.starts_with("%I") || address.starts_with("%Q")) {
            false
        } else if offset != 0 {
            true
        } else {
            // Area 0: shared with the controller's modules; trust only our own comments.
            let row = old_items.iter().find(|item| {
                item.address.as_deref().is_some_and(|a| {
                    a.eq_ignore_ascii_case(&address)
                        || word_address(a).is_some_and(|w| w.eq_ignore_ascii_case(&address))
                })
            });
            let ours = row.is_some_and(|item| {
                let tag = if item.slot == 0 {
                    item.channel.clone()
                } else {
                    format!("slot {} {} {}", item.slot, item.model, item.channel)
                };
                comment.contains(&tag)
            });
            // Studio's comment for another module (the controller's) says it is not ours.
            if !ours && row.is_some() && !comment.contains("slot ") {
                unsure.push(name.clone());
            }
            ours
        };
        match belongs
            .then(|| move_by(&address, input_delta, output_delta))
            .flatten()
        {
            Some(to) => {
                let at = code
                    .find(raw)
                    .unwrap_or_else(|| line.find(raw).unwrap_or(0));
                out.push_str(&line[..at]);
                out.push_str(&to);
                out.push_str(&line[at + raw.trim_end_matches(':').len()..]);
                moves.push(Moved {
                    name,
                    from: address,
                    to,
                });
            }
            None => out.push_str(line),
        }
    }
    let changed = (!moves.is_empty()).then_some(out);
    (changed, moves, unsure)
}

/// The variables Main declares on a fixed address: ADDRESS (upper case) → (name, type).
pub fn declared_addresses(main: &str) -> HashMap<String, (String, String)> {
    let mut found = HashMap::new();
    for line in main.lines() {
        let code = line.split("(*").next().unwrap_or("");
        let code = code.split("//").next().unwrap_or("");
        let words: Vec<&str> = code.split_whitespace().collect();
        let Some(at) = words.iter().position(|w| w.eq_ignore_ascii_case("AT")) else {
            continue;
        };
        let (Some(name), Some(address)) = (
            at.checked_sub(1).and_then(|i| words.get(i)),
            words.get(at + 1),
        ) else {
            continue;
        };
        let address = address.trim_end_matches(':');
        if !address.starts_with('%') {
            continue;
        }
        let iec_type = code
            .split_once(':')
            .map(|(_, t)| t.trim().trim_end_matches(';').trim().to_owned())
            .unwrap_or_default();
        found.insert(
            address.to_ascii_uppercase(),
            (name.trim_end_matches(',').to_owned(), iec_type),
        );
    }
    found
}

/// Adds statements to Main's body: `first` after the declarations, `last` before
/// END_PROGRAM. Lines Main already has are not added again. `None` when nothing is new.
pub fn insert_statements(
    main: &str,
    first: &[String],
    last: &[String],
) -> Result<Option<String>, String> {
    let existing: BTreeSet<String> = main.lines().map(|l| l.trim().to_owned()).collect();
    let first: Vec<&String> = first.iter().filter(|l| !existing.contains(*l)).collect();
    let last: Vec<&String> = last.iter().filter(|l| !existing.contains(*l)).collect();
    if first.is_empty() && last.is_empty() {
        return Ok(None);
    }
    let eol = if main.contains("\r\n") { "\r\n" } else { "\n" };
    let tokens: Vec<_> = st_language::lex(main, st_language::Dialect::Portable)
        .into_iter()
        .filter(|t| {
            !matches!(
                t.kind,
                st_language::Kind::Comment | st_language::Kind::Whitespace
            )
        })
        .collect();
    let keyword = |i: usize, word: &str| {
        tokens.get(i).is_some_and(|t| {
            t.kind == st_language::Kind::Keyword && main[t.bytes.clone()].eq_ignore_ascii_case(word)
        })
    };
    let program = (0..tokens.len())
        .find(|&i| keyword(i, "PROGRAM"))
        .ok_or(crate::i18n::tr("Main har ingen PROGRAM-deklarasjon."))?;
    let end = (program..tokens.len())
        .rev()
        .find(|&i| keyword(i, "END_PROGRAM"))
        .ok_or(crate::i18n::tr("Main har ingen END_PROGRAM."))?;
    let body = (program..end)
        .rev()
        .find(|&i| keyword(i, "END_VAR"))
        .unwrap_or(program + 1);
    let line_end = |at: usize| main[at..].find('\n').map_or(main.len(), |n| at + n + 1);
    let line_start = |at: usize| main[..at].rfind('\n').map_or(0, |n| n + 1);
    let start_at = line_end(tokens.get(body).ok_or(crate::i18n::tr("Main er tom."))?.bytes.end);
    let end_at = line_start(tokens[end].bytes.start);
    let block =
        |lines: &[&String]| -> String { lines.iter().map(|l| format!("{l}{eol}")).collect() };
    let mut after = String::with_capacity(main.len() + 256);
    after.push_str(&main[..start_at]);
    if start_at == main.len() && !main.ends_with('\n') {
        after.push_str(eol);
    }
    after.push_str(&block(&first));
    after.push_str(&main[start_at..end_at.max(start_at)]);
    after.push_str(&block(&last));
    after.push_str(&main[end_at.max(start_at)..]);
    Ok(Some(after))
}

/// Where "Insert" writes the declarations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Main,
    /// A global variable list of the device, made when it does not exist.
    Gvl(String),
}

/// The declarations into a GVL's `VAR_GLOBAL` block (one is added when there is none).
/// `None` when the GVL already declares all of them.
pub fn insert_into_gvl(source: &str, declarations: &[(String, String)]) -> Option<String> {
    let declared = crate::knx_setup::declared_names(source);
    let eol = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let lines: String = declarations
        .iter()
        .filter(|(name, _)| !declared.contains(&name.to_ascii_uppercase()))
        .map(|(_, line)| format!("    {line}{eol}"))
        .collect();
    if lines.is_empty() {
        return None;
    }
    let block = st_language::lex(source, st_language::Dialect::Portable)
        .into_iter()
        .find(|t| {
            t.kind == st_language::Kind::Keyword
                && source[t.bytes.clone()].eq_ignore_ascii_case("VAR_GLOBAL")
        });
    let mut after = source.to_owned();
    match block {
        Some(token) => {
            let at = source[token.bytes.end..]
                .find('\n')
                .map_or(source.len(), |n| token.bytes.end + n + 1);
            if at == source.len() && !source.ends_with('\n') {
                after.push_str(eol);
            }
            let at = at.min(after.len());
            after.insert_str(at, &lines);
        }
        None => {
            if !after.is_empty() && !after.ends_with('\n') {
                after.push_str(eol);
            }
            after.push_str(&format!("VAR_GLOBAL{eol}{lines}END_VAR{eol}"));
        }
    }
    Some(after)
}

/// Declarations and statements into Main. `None` when Main already has all of it.
pub fn apply(main: &str, generated: &Generated) -> Result<Option<String>, String> {
    let declared = crate::knx_setup::insert_into_main(main, &generated.declarations)?;
    let text = declared.as_ref().map_or(main, |(text, _)| text.as_str());
    match insert_statements(text, &generated.first, &generated.last)? {
        Some(text) => Ok(Some(text)),
        None => Ok(declared.map(|(text, _)| text)),
    }
}

/// "Insert as structure" for a whole module: a DUT with one field per channel, located
/// helper variables on the addresses and the copying in Main (digital modules are not byte
/// aligned, so the structure cannot sit on the address itself; STruC++ does not allow a
/// direct address as the target of an assignment either).
#[derive(Clone, Debug, PartialEq)]
pub struct StructPlan {
    pub type_name: String,
    /// The DUT source, `TYPE … END_TYPE`.
    pub dut: String,
    pub generated: Generated,
}

/// The DUT name for a module: `ST_750_466`, or from the model text for a module the coupler
/// reported without an article (`ST_DI_2`).
pub fn struct_type_name(model: &str) -> String {
    let base = match io_addresses::article(model) {
        Some(article) => article.replace('-', "_"),
        None => {
            let text = model.split('(').next().unwrap_or(model);
            let mut out = String::new();
            for c in text.trim().chars() {
                if c.is_ascii_alphanumeric() {
                    out.push(c);
                } else if !out.ends_with('_') {
                    out.push('_');
                }
            }
            out.trim_matches('_').to_owned()
        }
    };
    format!("ST_{base}")
}

pub fn generate_struct(items: &[Item], slot: u16, name: &str) -> Result<StructPlan, String> {
    let name = name.trim();
    crate::add_device::valid_name(name, &[]).map_err(|e| format!("{name}: {e}"))?;
    let rows: Vec<&Item> = items
        .iter()
        .filter(|i| i.slot == slot && slot != 0)
        .collect();
    let first = rows.first().ok_or(crate::i18n::tr("Velg en modul i racken."))?;
    if rows.iter().any(|r| r.types.contains(&MapType::Bytes)) {
        return Err(format!(
            "{}: {}",
            first.model,
            crate::i18n::tr("komplekse moduler mappes som byteområde eller blokk")
        ));
    }
    let type_name = struct_type_name(&first.model);
    let mut fields = String::new();
    let mut generated = Generated::default();
    let mut names = vec![name.to_owned()];
    for row in &rows {
        let address = row.address.as_ref().ok_or_else(|| {
            format!("{name}: no address yet (a module of unknown size comes first)")
        })?;
        let iec_type = if row.types.contains(&MapType::Bool) {
            "BOOL"
        } else {
            "INT"
        };
        let helper = format!("{name}_{}", row.channel);
        crate::add_device::valid_name(&helper, &names).map_err(|e| format!("{helper}: {e}"))?;
        names.push(helper.clone());
        let note = row.note.map(|n| format!(" (* {n} *)")).unwrap_or_default();
        fields.push_str(&format!("    {} : {iec_type};{note}\n", row.channel));
        generated.declarations.push((
            helper.clone(),
            format!(
                "{helper} AT {address} : {iec_type}; (* slot {} {} {} *)",
                row.slot, row.model, row.channel
            ),
        ));
        if row.direction == Direction::Input {
            generated
                .first
                .push(format!("{name}.{} := {helper};", row.channel));
        } else {
            generated
                .last
                .push(format!("{helper} := {name}.{};", row.channel));
        }
    }
    generated.declarations.push((
        name.to_owned(),
        format!("{name} : {type_name}; (* slot {slot} {} *)", first.model),
    ));
    let dut = format!(
        "(* {} – {} *)\nTYPE {type_name} :\nSTRUCT\n{fields}END_STRUCT\nEND_TYPE\n",
        first.model,
        crate::i18n::tr("én post per kanal, laget av enhetsvisningen")
    );
    Ok(StructPlan {
        type_name,
        dut,
        generated,
    })
}

/// The module list from the K-bus table a runtime reports (plugin API v1.10), in the same
/// way as a coupler's list: project modules that fit their slot are kept. Also returns the
/// slots where the project differs, and the sizes of modules Studio has no size for (taken
/// from the bits the runtime reports, for example a 750-650 set to 4 or 6 bytes).
pub fn from_kbus(
    bus: &plc_runtime_client::IoBus,
    project: &[Module],
) -> (Vec<Module>, Vec<String>, Vec<Size>) {
    let mut reported: Vec<&plc_runtime_client::IoModule> = bus.modules.iter().collect();
    reported.sort_by_key(|m| m.position);
    let (modules, differences) = io_addresses::from_coupler(&module_codes(&reported), project);
    let sizes = modules
        .iter()
        .zip(&reported)
        .filter(|(m, _)| io_addresses::module_kind(&m.model).is_none())
        .map(|(m, r)| Size {
            slot: m.slot,
            input_bytes: r.input_bits.div_ceil(8),
            output_bytes: r.output_bits.div_ceil(8),
        })
        .collect();
    (modules, differences, sizes)
}

/// A module table in the coupler list format (0x2030): the head first (0 here), then one
/// code per module: the article number, or for a simple digital module bit 15, the channel
/// count in bits 8–14, bit 0 for inputs and bit 1 for outputs.
fn module_codes(reported: &[&plc_runtime_client::IoModule]) -> Vec<u16> {
    let mut codes = vec![0u16];
    for module in reported {
        codes.push(match module.number {
            Some(number) => number,
            None => {
                let bits = module.input_bits.max(module.output_bits).min(127);
                0x8000
                    | (bits << 8)
                    | u16::from(module.input_bits > 0)
                    | (u16::from(module.output_bits > 0) << 1)
            }
        });
    }
    codes
}

/// A coupler's module list from the runtime's status (plugin API v1.11), in the form
/// "Read from coupler" gives it. None without the size registers.
pub fn coupler_reading(bus: &plc_runtime_client::IoBus) -> Option<io_addresses::Reading> {
    let sizes = bus.sizes?;
    let mut reported: Vec<&plc_runtime_client::IoModule> = bus.modules.iter().collect();
    reported.sort_by_key(|m| m.position);
    // A coupler with an identifier list (runtime v0.54.0, Weidmüller UR20): each module's label
    // is its identifier, its offsets the coupler's.
    let identifier = |label: &str| {
        let hex = label.strip_prefix("0x")?;
        (hex.len() == 8).then(|| u32::from_str_radix(hex, 16).ok()).flatten()
    };
    let identified: Option<Vec<io_addresses::Identified>> = reported
        .iter()
        .map(|m| {
            Some(io_addresses::Identified {
                id: identifier(&m.label)?,
                input_offset: (m.input_bits > 0).then_some(u32::from(m.input_offset_bits)),
                output_offset: (m.output_bits > 0).then_some(u32::from(m.output_offset_bits)),
            })
        })
        .collect();
    let identified = identified.filter(|list| !list.is_empty()).unwrap_or_default();
    Some(io_addresses::Reading {
        identified,
        // The registers 0x1022–0x1025 in order.
        sizes: [
            sizes.output_word_bits as usize,
            sizes.input_word_bits as usize,
            sizes.output_digital_bits as usize,
            sizes.input_digital_bits as usize,
        ],
        modules: module_codes(&reported),
    })
}

/// The host of an address without a port: "192.168.10.225:502" → "192.168.10.225".
fn host_of(address: &str) -> &str {
    let address = endpoint_host(address.trim());
    match address.rsplit_once(':') {
        Some((host, port)) if port.parse::<u16>().is_ok() => host,
        _ => address,
    }
}

/// What the runtime reports for a coupler: with area 0 the coupler is the runtime's own I/O
/// (`io`), otherwise one of the couplers beside it (`remote_io`), found by its address.
pub fn runtime_bus_for<'a>(
    own: Option<&'a plc_runtime_client::IoBus>,
    remote: &'a [plc_runtime_client::IoBus],
    coupler: &crate::io_topology::Coupler,
) -> Option<&'a plc_runtime_client::IoBus> {
    let host = host_of(&coupler.endpoint);
    let fits = |bus: &&plc_runtime_client::IoBus| {
        bus.kind == "modbus"
            && bus.address.as_deref().is_none_or(|address| {
                host.is_empty() || host_of(address).eq_ignore_ascii_case(host)
            })
    };
    if coupler.input_offset == 0 && coupler.output_offset == 0 {
        own.filter(fits)
    } else {
        remote.iter().find(fits)
    }
}

/// The bit offset of an address: `%IX12.3` → 99, `%IW6` → 96, `%QB8` → 64.
pub(crate) fn bit_offset(address: &str) -> Option<usize> {
    let rest = address.get(2..)?;
    let (width, number) = rest.split_at(1);
    match width {
        "X" => {
            let (byte, bit) = number.split_once('.')?;
            Some(byte.parse::<usize>().ok()? * 8 + bit.parse::<usize>().ok()?)
        }
        "B" => Some(number.parse::<usize>().ok()? * 8),
        "W" => Some(number.parse::<usize>().ok()? * 16),
        "D" => Some(number.parse::<usize>().ok()? * 32),
        "L" => Some(number.parse::<usize>().ok()? * 64),
        _ => None,
    }
}

/// Compares where Studio puts each module's data with where the runtime's K-bus table says
/// it lies. One line per module that differs; empty when all match.
pub fn check_offsets(
    bus: &plc_runtime_client::IoBus,
    modules: &[Module],
    overrides: &Overrides,
) -> Vec<String> {
    let layout = io_addresses::layout(modules, overrides);
    let bits = |row: &io_addresses::Row| match row.iec_type.as_str() {
        "BOOL" => 1usize,
        "INT" => 16,
        other => array_bytes(other).unwrap_or(0) * 8,
    };
    let mut lines = Vec::new();
    for module in &bus.modules {
        for (direction, offset, size, area) in [
            (
                Direction::Input,
                module.input_offset_bits,
                module.input_bits,
                'I',
            ),
            (
                Direction::Output,
                module.output_offset_bits,
                module.output_bits,
                'Q',
            ),
        ] {
            let rows: Vec<&io_addresses::Row> = layout
                .rows
                .iter()
                .filter(|r| r.slot == module.position && r.direction == direction)
                .collect();
            let ours: usize = rows.iter().map(|r| bits(r)).sum();
            let first = rows
                .iter()
                .filter_map(|r| r.address.as_deref().and_then(bit_offset))
                .min();
            if size == 0 && rows.is_empty() {
                continue;
            }
            if first != Some(offset as usize) || ours != size as usize {
                let studio = first
                    .map(|bit| wago_dal_address(area, bit as u16, ours as u16))
                    .unwrap_or_else(|| "–".into());
                lines.push(format!(
                    "{} {} ({}): {} {} / {size} bit, {} {studio} / {ours} bit",
                    crate::i18n::tr("Plass"),
                    module.position,
                    module.label,
                    crate::i18n::tr("runtimen har"),
                    wago_dal_address(area, offset, size),
                    crate::i18n::tr("Studio har"),
                ));
            }
        }
    }
    lines
}

/// An address from a bit offset, as the runtime prints its K-bus table.
fn wago_dal_address(area: char, offset_bits: u16, bits: u16) -> String {
    if offset_bits.is_multiple_of(16) && bits >= 16 {
        format!("%{area}W{}", offset_bits / 16)
    } else if offset_bits.is_multiple_of(8) && bits >= 8 {
        format!("%{area}B{}", offset_bits / 8)
    } else {
        format!("%{area}X{}.{}", offset_bits / 8, offset_bits % 8)
    }
}

/// An address moved into a station's part of the process image: `%IX12.3` with input offset
/// 1000 is `%IX1012.3`, `%IW6` is `%IW506`. Offsets are even.
pub fn shift(address: &str, input_offset: u32, output_offset: u32) -> String {
    let (Some(area), Some(width), Some(number)) =
        (address.get(1..2), address.get(2..3), address.get(3..))
    else {
        return address.to_owned();
    };
    let offset = if area == "I" {
        input_offset
    } else {
        output_offset
    } as usize;
    let moved = match width {
        "X" => number.split_once('.').and_then(|(byte, bit)| {
            Some(format!("{}.{bit}", byte.parse::<usize>().ok()? + offset))
        }),
        "B" => number
            .parse::<usize>()
            .ok()
            .map(|n| (n + offset).to_string()),
        "W" => number
            .parse::<usize>()
            .ok()
            .map(|n| (n + offset / 2).to_string()),
        "D" => number
            .parse::<usize>()
            .ok()
            .map(|n| (n + offset / 4).to_string()),
        "L" => number
            .parse::<usize>()
            .ok()
            .map(|n| (n + offset / 8).to_string()),
        _ => None,
    };
    moved.map_or_else(|| address.to_owned(), |n| format!("%{area}{width}{n}"))
}

/// Like [`items`], with the addresses in the station's part of the image.
#[cfg(test)]
pub fn items_at(
    modules: &[Module],
    overrides: &Overrides,
    input_offset: u32,
    output_offset: u32,
) -> (io_addresses::Layout, Vec<Item>) {
    items_at_packed(None, modules, overrides, input_offset, output_offset)
}

/// The rows with the addresses in the station's part of the image, with its packing.
pub fn items_at_packed(
    packing: Option<&serde_json::Value>,
    modules: &[Module],
    overrides: &Overrides,
    input_offset: u32,
    output_offset: u32,
) -> (io_addresses::Layout, Vec<Item>) {
    let (layout, mut items) = items_packed(packing, modules, overrides);
    if input_offset != 0 || output_offset != 0 {
        for item in &mut items {
            if let Some(address) = &item.address {
                item.address = Some(shift(address, input_offset, output_offset));
            }
        }
    }
    (layout, items)
}

/// Bytes a station uses in the input and output area.
pub fn image_bytes(layout: &io_addresses::Layout) -> (usize, usize) {
    (
        layout.input_word_bytes + layout.input_bits.div_ceil(8),
        layout.output_word_bytes + layout.output_bits.div_ceil(8),
    )
}

/// Space between couplers: the first at byte 1000, the next at 2000 and so on.
pub const COUPLER_SPACING: u32 = 1000;

/// The address area for a new coupler: after the last one.
pub fn next_offset(couplers: &[crate::io_topology::Coupler]) -> u32 {
    couplers
        .iter()
        .map(|c| c.input_offset.max(c.output_offset))
        .max()
        .unwrap_or(0)
        .div_ceil(COUPLER_SPACING)
        * COUPLER_SPACING
        + COUPLER_SPACING
}

/// The variable name prefix for a station: none for the controller, `R1_` for coupler 1.
pub fn prefix(station: Station) -> String {
    match station {
        Station::Local => String::new(),
        Station::Coupler(id) => format!("R{id}_"),
    }
}

/// The couplers for the program package (`io.json`, runtime v0.6.0): every coupler with its
/// own address area. `None` when there is none; an error when one has no address, the areas
/// overlap or a station does not fit in its area.
pub fn io_sources(
    couplers: &[crate::io_topology::Coupler],
    local: Option<&LocalRack>,
) -> Option<Result<String, String>> {
    let remote = remote_in_order(couplers);
    if remote.is_empty() {
        return None;
    }
    let check = || -> Result<String, String> {
        check_areas(&remote, local)?;
        if let Some(other) = remote.iter().find(|c| !c.is_wago_750_362()) {
            return Err(format!(
                "{}: {}",
                other.name,
                crate::i18n::tr("io.json kan bare beskrive 750-362; runtimen må være v0.10.0 eller nyere (fieldbus.json)")
            ));
        }
        let entries = remote
            .iter()
            .map(|coupler| {
                serde_json::json!({
                    "kind": "modbus",
                    "address": coupler.endpoint,
                    "unit": coupler.unit,
                    "watchdog_ms": 500,
                    "input_offset": coupler.input_offset,
                    "output_offset": coupler.output_offset,
                })
            })
            .collect::<Vec<_>>();
        Ok(
            serde_json::to_string_pretty(&serde_json::json!({"format": 1, "remote": entries}))
                .unwrap_or_default(),
        )
    };
    Some(check())
}

/// The couplers with their own address area, in address order.
fn remote_in_order(couplers: &[crate::io_topology::Coupler]) -> Vec<&crate::io_topology::Coupler> {
    let mut remote: Vec<&crate::io_topology::Coupler> = couplers
        .iter()
        .filter(|c| c.input_offset != 0 || c.output_offset != 0)
        .collect();
    remote.sort_by_key(|c| (c.input_offset, c.output_offset));
    remote
}

/// Every coupler's area starts after the controller's own modules and the coupler before it,
/// and a Modbus coupler has an address.
fn check_areas(
    remote: &[&crate::io_topology::Coupler],
    local: Option<&LocalRack>,
) -> Result<(), String> {
    let local_bytes = local.map_or((0, 0), |rack| {
        image_bytes(&io_addresses::layout(&rack.modules, &rack.overrides()))
    });
    let mut previous: Option<(&str, u32, u32, (usize, usize))> =
        Some((crate::i18n::tr("PLS"), 0, 0, local_bytes));
    for coupler in remote {
        if coupler.input_offset == 0 || coupler.output_offset == 0 {
            return Err(format!(
                "{}: {}",
                coupler.name,
                crate::i18n::tr("både inn- og utområdet må starte etter byte 0")
            ));
        }
        if coupler.is_ip_device() && coupler.endpoint.trim().is_empty() {
            return Err(format!(
                "{}: {}",
                coupler.name,
                crate::i18n::tr("mangler IP-adresse")
            ));
        }
        if let Some((name, input, output, (used_in, used_out))) = previous {
            if coupler.input_offset <= input
                || coupler.output_offset <= output
                || (input as usize + used_in) > coupler.input_offset as usize
                || (output as usize + used_out) > coupler.output_offset as usize
            {
                return Err(format!(
                    "{}: {} {name}",
                    coupler.name,
                    crate::i18n::tr("adresseområdet overlapper med")
                ));
            }
        }
        let field = if coupler.is_eip() { None } else { crate::field_points::points(coupler) };
        let used = match field {
            // A field device: its points (F1); every value on a multiple of its size needs an
            // area on a multiple of 8.
            Some(points) => {
                if !coupler.input_offset.is_multiple_of(8) || !coupler.output_offset.is_multiple_of(8) {
                    return Err(format!(
                        "{}: {}",
                        coupler.name,
                        crate::i18n::tr("adresseområdet til en feltenhet må starte på et multiplum av 8")
                    ));
                }
                let (input, output) = crate::field_points::sizes(&crate::field_points::layout(&points).0);
                (input as usize, output as usize)
            }
            None if coupler.is_eip() => crate::eip_view::sizes(&crate::eip_view::settings(coupler)),
            None => image_bytes(&station_layout(
                packing(Some(coupler)).as_deref(),
                &coupler.modules,
                &Overrides::new(),
            )),
        };
        previous = Some((&coupler.name, coupler.input_offset, coupler.output_offset, used));
    }
    Ok(())
}

/// Adds a WAGO 750-362; with the Procerion runtime it gets its own address area. Returns its id.
#[cfg(test)]
pub fn add_coupler(couplers: &mut Vec<crate::io_topology::Coupler>, procerion: bool) -> u64 {
    let id = couplers.iter().map(|c| c.id).max().unwrap_or(0) + 1;
    let mut coupler = crate::io_topology::Coupler::wago(id);
    if procerion {
        let at = next_offset(couplers);
        coupler.input_offset = at;
        coupler.output_offset = at;
    }
    couplers.push(coupler);
    id
}

/// A coupler the "+ Enhet …" menu offers.
pub struct Offer {
    pub label: String,
    pub description: Option<String>,
    pub coupler: crate::io_topology::Coupler,
}

/// The couplers to add, by manufacturer: the device catalog's, or the 750-362 alone without
/// one (Studio's built-in table). `id` is the new coupler's.
pub fn coupler_offers(id: u64) -> Vec<(String, Vec<Offer>)> {
    // A Modbus TCP device with its own register list, with or without a catalog (F1).
    let generic = (
        crate::i18n::tr("Generisk").to_owned(),
        vec![
            Offer {
                label: crate::i18n::tr("Modbus TCP-enhet (egen registerliste)").to_owned(),
                description: Some(crate::i18n::tr("En varmepumpe, et aggregat eller en måler som ikke står i enhetskatalogen: importer registerlisten fra en CSV-fil.").to_owned()),
                coupler: crate::io_topology::Coupler::generic_modbus(id),
            },
            Offer {
                label: crate::i18n::tr("Modbus RTU-enhet (egen registerliste)").to_owned(),
                description: Some(crate::i18n::tr("En enhet på en seriell linje (RS-485), for eksempel en energimåler eller en frekvensomformer: velg porten på PLS-en og importer registerlisten fra en CSV-fil. Enhetene på én port deler linjen.").to_owned()),
                coupler: crate::io_topology::Coupler::generic_rtu(id),
            },
            Offer {
                label: crate::i18n::tr("BACnet/IP-enhet (egen objektliste)").to_owned(),
                description: Some(crate::i18n::tr("En romregulator, et aggregat eller en måler med BACnet/IP: skriv IP-adressen og importer objektlisten fra en EDE-fil. Runtimen leser verdiene og skriver utgangene med en prioritet du velger.").to_owned()),
                coupler: crate::io_topology::Coupler::generic_bacnet(id),
            },
            Offer {
                label: crate::i18n::tr("EtherNet/IP-enhet (egne assemblyer)").to_owned(),
                description: Some(crate::i18n::tr("En adapter, en frekvensomformer eller en ventilterminal med EtherNet/IP: skriv IP-adressen og assembly-instansene og -størrelsene fra manualen. Runtimen åpner en klasse 1-forbindelse, og inngangs- og utgangsbytene står i adresseområdet.").to_owned()),
                coupler: crate::io_topology::Coupler::generic_eip(id),
            },
        ],
    );
    let Some(catalog) = crate::device_catalog::active() else {
        let coupler = crate::io_topology::Coupler::wago(id);
        return vec![
            (
                "WAGO".into(),
                vec![Offer {
                    label: "750-362 · Fieldbus Coupler Modbus TCP".into(),
                    description: None,
                    coupler,
                }],
            ),
            generic,
        ];
    };
    let mut offers: Vec<(String, Vec<Offer>)> = catalog
        .couplers()
        .into_iter()
        .map(|(vendor, entries)| {
            let offers = entries
                .into_iter()
                .map(|entry| {
                    let coupler = crate::io_topology::Coupler::from_catalog(id, entry);
                    Offer {
                        label: format!("{} · {} ({})", entry.article, entry.name, coupler.network_name()),
                        description: entry.description().map(str::to_owned),
                        coupler,
                    }
                })
                .collect();
            (vendor, offers)
        })
        .collect();
    offers.push(generic);
    offers
}

/// Adds a coupler from the menu; with the Procerion runtime it gets its own address area.
/// Returns its id.
pub fn add_described(
    couplers: &mut Vec<crate::io_topology::Coupler>,
    mut coupler: crate::io_topology::Coupler,
    procerion: bool,
) -> u64 {
    coupler.id = couplers.iter().map(|c| c.id).max().unwrap_or(0) + 1;
    if procerion {
        let at = next_offset(couplers);
        coupler.input_offset = at;
        coupler.output_offset = at;
    }
    let id = coupler.id;
    couplers.push(coupler);
    id
}

/// Whether the couplers need `fieldbus.json`: one that `io.json` (750-362 only) cannot name.
pub fn needs_fieldbus(couplers: &[crate::io_topology::Coupler]) -> bool {
    couplers
        .iter()
        .any(|c| (c.input_offset != 0 || c.output_offset != 0) && !c.is_wago_750_362())
}

/// A coupler's `[identity.<protocol>]` from the device catalog, if it has one.
fn catalog_identity(coupler: &crate::io_topology::Coupler) -> Option<serde_json::Value> {
    let (vendor, article) = coupler.description()?;
    let catalog = crate::device_catalog::active()?;
    let identity = catalog.device(vendor, article)?.identity.get(coupler.fieldbus_protocol())?;
    serde_json::to_value(identity).ok()
}

/// A coupler's `[communication.<protocol>]` from the device catalog. The 750-362 without a
/// catalog: the process image with the runtime's built-in registers. Shared, not copied: a
/// PROFINET coupler's tables are over a MiB (every module, its records and their settings),
/// and the device view asks for them several times a frame.
fn communication(coupler: &crate::io_topology::Coupler) -> std::rc::Rc<serde_json::Value> {
    type Tables = HashMap<(String, String, String), std::rc::Rc<serde_json::Value>>;
    thread_local! {
        static CACHE: std::cell::RefCell<(std::sync::Weak<crate::device_catalog::Catalog>, Tables)> =
            std::cell::RefCell::new((std::sync::Weak::new(), HashMap::new()));
    }
    let from_catalog = coupler.description().and_then(|(vendor, article)| {
        let catalog = crate::device_catalog::active()?;
        let protocol = coupler.fieldbus_protocol();
        CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            // The weak reference keeps the old catalog's address taken, so a new catalog differs.
            let weak = std::sync::Arc::downgrade(&catalog);
            if !cache.0.ptr_eq(&weak) {
                *cache = (weak, HashMap::new());
            }
            let key = (vendor.to_owned(), article.to_owned(), protocol.to_owned());
            if let Some(tables) = cache.1.get(&key) {
                return Some(tables.clone());
            }
            let tables = std::rc::Rc::new(catalog.device(vendor, article)?.communication.get(protocol)?.clone());
            cache.1.insert(key, tables.clone());
            Some(tables)
        })
    });
    match from_catalog {
        Some(value) => value,
        None if coupler.is_wago_750_362() => std::rc::Rc::new(serde_json::json!({"profile": "process-image"})),
        None => std::rc::Rc::new(serde_json::Value::Null),
    }
}

/// A PROFINET coupler's name of station and placed modules for `fieldbus.json` (driver
/// procerion-profinet 0.7.0): `[{slot, module}]` with each module's article, which the driver
/// finds in the catalog's `[communication.profinet]` as Studio does for the addresses.
fn profinet_device(
    coupler: &crate::io_topology::Coupler,
    all: &[&crate::io_topology::Coupler],
    communication: &serde_json::Value,
) -> Result<(String, serde_json::Value, Vec<String>), String> {
    if communication.is_null() {
        return Err(crate::i18n::format(
            "{}: enhetskatalogen har ingen PROFINET-beskrivelse av {}. Importer produsentens GSDML-fil under Modulkatalog i enhetsvisningen.",
            &[&coupler.name, &coupler.product()],
        ));
    }
    let station = coupler.station_name();
    if let Some(other) = all.iter().find(|c| {
        c.id != coupler.id && c.fieldbus_protocol() == "profinet" && c.station_name() == station
    }) {
        return Err(crate::i18n::format(
            "{} og {} får samme stasjonsnavn ({}). Gi koblerne ulike navn.",
            &[&coupler.name, &other.name, &station],
        ));
    }
    // Floating-point values lie on multiples of 4 in the image.
    if !coupler.input_offset.is_multiple_of(4) || !coupler.output_offset.is_multiple_of(4) {
        return Err(crate::i18n::format(
            "{}: adresseområdet til en PROFINET-kobler må starte på et multiplum av 4.",
            &[&coupler.name],
        ));
    }
    let mut modules = Vec::new();
    let mut ids = Vec::new();
    // The coupler's own parameter records (slot 0).
    if !coupler.parameters.is_empty() {
        let records = crate::profinet_parameters::records_to_send(
            &crate::profinet_parameters::head_records(communication),
            &coupler.parameters,
            &coupler.name,
        )?;
        modules.push(serde_json::json!({"slot": 0, "records": records}));
    }
    let mut sorted: Vec<&Module> = coupler.modules.iter().collect();
    sorted.sort_by_key(|m| m.slot);
    for module in sorted {
        let Some(entry) = io_addresses::profinet_entry(communication, &module.model) else {
            return Err(crate::i18n::format(
                "{}: plass {} ({}) finnes ikke i PROFINET-beskrivelsen av {}.",
                &[&coupler.name, &module.slot.to_string(), &module.model, &coupler.product()],
            ));
        };
        // The catalog's module ID, which the driver finds first.
        let id = entry.get("id").and_then(|v| v.as_str()).unwrap_or(&module.model);
        ids.push(id.to_owned());
        let mut placed = serde_json::json!({"slot": module.slot, "module": id});
        if !module.submodule.is_empty() {
            if !io_addresses::profinet_offers(communication, &module.model, &module.submodule) {
                return Err(crate::i18n::format(
                    "{}: plass {} ({}) har ingen submodul {}. Velg en annen i enhetsvisningen.",
                    &[&coupler.name, &module.slot.to_string(), &module.model, &module.submodule],
                ));
            }
            placed["submodule"] = module.submodule.clone().into();
        }
        if !module.parameters.is_empty() {
            let owner = crate::i18n::format("{}: plass {} ({})", &[&coupler.name, &module.slot.to_string(), &module.model]);
            let records = crate::profinet_parameters::records_to_send(
                &crate::profinet_parameters::module_records(communication, &module.model, &module.submodule),
                &module.parameters,
                &owner,
            )?;
            placed["records"] = records.into();
        }
        modules.push(placed);
    }
    Ok((station, serde_json::Value::Array(modules), ids))
}

/// An EK1100's terminals for `fieldbus.json` (EtherCAT driver 0.2.0): per terminal in slot
/// order its catalog identity, its bytes and their alignment ([`io_addresses::alignment`]), as
/// [`io_addresses::ethercat_layout`] lays them out. A passive terminal the catalog knows
/// without an identity (end cap, potential feed) is no slave and is left out. The driver puts
/// the whole line's data from the first device's area, so the station must be alone on its
/// line, and its area must start on a multiple of 8 for the terminals' words to stay whole.
pub(crate) fn ethercat_terminals(
    coupler: &crate::io_topology::Coupler,
    all: &[&crate::io_topology::Coupler],
    find: impl Fn(&str) -> io_addresses::Found,
) -> Result<serde_json::Value, String> {
    if let Some(other) = all.iter().find(|c| c.id != coupler.id && c.fieldbus_protocol() == coupler.fieldbus_protocol()) {
        return Err(crate::i18n::format(
            "{} og {}: en EK1100 med klemmer må foreløpig være alene på EtherCAT-linjen.",
            &[&coupler.name, &other.name],
        ));
    }
    if !coupler.input_offset.is_multiple_of(8) || !coupler.output_offset.is_multiple_of(8) {
        return Err(crate::i18n::format(
            "{}: adresseområdet til en EtherCAT-kobler må starte på et multiplum av 8.",
            &[&coupler.name],
        ));
    }
    let mut sorted: Vec<&Module> = coupler.modules.iter().collect();
    sorted.sort_by_key(|m| m.slot);
    let mut terminals = Vec::new();
    for module in sorted {
        let terminal = match find(&module.model) {
            io_addresses::Found::Terminal(terminal) => terminal,
            io_addresses::Found::Passive => continue,
            io_addresses::Found::Unknown => return Err(crate::i18n::format(
                "{}: plass {} ({}) har ingen EtherCAT-beskrivelse i enhetskatalogen. Importer ESI-filen.",
                &[&coupler.name, &module.slot.to_string(), &module.model],
            )),
        };
        let (input_bytes, output_bytes) = terminal.bytes();
        terminals.push(serde_json::json!({
            "slot": module.slot,
            "module": module.model,
            "identity": {"vendor_id": terminal.vendor_id, "product_code": format!("0x{:08x}", terminal.product_code)},
            "input_bytes": input_bytes,
            "output_bytes": output_bytes,
            "input_align": io_addresses::alignment(&terminal.inputs),
            "output_align": io_addresses::alignment(&terminal.outputs),
        }));
    }
    Ok(serde_json::Value::Array(terminals))
}

/// The couplers for the program package as `fieldbus.json` (format 1, runtime v0.10.0): every
/// coupler with its own address area, grouped by protocol, each named by its description with
/// the description's communication section. The same checks as [`io_sources`].
pub fn fieldbus_sources(
    couplers: &[crate::io_topology::Coupler],
    local: Option<&LocalRack>,
) -> Option<Result<String, String>> {
    let remote = remote_in_order(couplers);
    if remote.is_empty() {
        return None;
    }
    let check = || -> Result<String, String> {
        check_areas(&remote, local)?;
        let mut buses: Vec<(String, Vec<serde_json::Value>, Option<String>)> = Vec::new();
        for coupler in &remote {
            let (vendor, article) = coupler.description().ok_or_else(|| {
                format!("{}: {}", coupler.name, crate::i18n::tr("ukjent enhetsbeskrivelse"))
            })?;
            let mut device = serde_json::json!({
                "name": coupler.name,
                "vendor": vendor,
                "article": article,
                "input_offset": coupler.input_offset,
                "output_offset": coupler.output_offset,
                "communication": (*communication(coupler)).clone(),
            });
            // What a driver checks the device on the bus against (EtherCAT vendor and product).
            if let Some(identity) = catalog_identity(coupler) {
                device["identity"] = identity;
            }
            if coupler.is_modbus() {
                device["address"] = coupler.endpoint.clone().into();
                device["unit"] = coupler.unit.into();
                device["watchdog_ms"] = 500.into();
            }
            // A device on a serial line (runtime v0.53.0): the port and the line's settings.
            if coupler.is_rtu() {
                if coupler.endpoint.is_empty() {
                    return Err(crate::i18n::format("{}: velg den serielle porten (for eksempel /dev/ttyO0)", &[&coupler.name]));
                }
                let line = coupler.line.clone().unwrap_or_default();
                for other in remote.iter().filter(|o| o.is_rtu() && o.id != coupler.id && o.endpoint == coupler.endpoint) {
                    if other.line.clone().unwrap_or_default() != line {
                        return Err(crate::i18n::format(
                            "{} og {}: enhetene på porten {} må ha samme baud, paritet og stoppbit",
                            &[&coupler.name, &other.name, &coupler.endpoint],
                        ));
                    }
                    if other.unit == coupler.unit {
                        return Err(crate::i18n::format(
                            "{} og {}: to enheter på porten {} har unit {}",
                            &[&coupler.name, &other.name, &coupler.endpoint, &coupler.unit.to_string()],
                        ));
                    }
                }
                device["address"] = coupler.endpoint.clone().into();
                device["unit"] = coupler.unit.into();
                device["line"] = serde_json::json!({"baud": line.baud, "parity": line.parity, "stop_bits": line.stop_bits});
            }
            // An EtherNet/IP adapter (F3, runtime v0.57.0): its address and its connection (the
            // project's settings, else the catalog's [communication.ethernetip]; every key the
            // runtime reads, and only those).
            if coupler.is_eip() {
                device["address"] = coupler.endpoint.clone().into();
                let settings = crate::eip_view::settings(coupler);
                crate::eip_view::check_settings(&settings).map_err(|e| format!("{}: {e}", coupler.name))?;
                device["communication"] = crate::eip_view::communication(&settings);
            } else
            // A BACnet/IP device (F4, runtime v0.55.0): its address and how it is written.
            if coupler.is_bacnet() {
                device["address"] = coupler.endpoint.clone().into();
                let settings = coupler.bacnet.clone().unwrap_or_default();
                crate::bacnet_list::check_settings(&settings).map_err(|e| format!("{}: {e}", coupler.name))?;
                if !coupler.objects.is_empty() {
                    crate::bacnet_list::check(&coupler.objects).map_err(|e| format!("{}: {e}", coupler.name))?;
                }
                if coupler.objects.is_empty() && coupler.definition == crate::io_topology::GENERIC_BACNET {
                    return Err(crate::i18n::format(
                        "{}: ingen punkter. Importer objektlisten (EDE) i enhetsvisningen.",
                        &[&coupler.name],
                    ));
                }
                // The catalog's [communication.bacnet], with the project's settings over it once
                // the device has its own.
                let mut tables = (*communication(coupler)).clone();
                let own = if coupler.bacnet.is_some() {
                    crate::bacnet_list::communication(&settings)
                } else {
                    serde_json::json!({})
                };
                match tables.as_object_mut() {
                    Some(table) => table.extend(own.as_object().cloned().unwrap_or_default()),
                    None => tables = own,
                }
                device["communication"] = tables;
                if let Some(points) = crate::field_points::points(coupler) {
                    let (laid, _) = crate::field_points::layout(&points);
                    device["points"] = crate::field_points::driver(&laid).into();
                }
            } else
            // A field device with points (F1, runtime v0.52.0): the points with their places.
            if let Some(points) = crate::field_points::points(coupler) {
                if points.is_empty() {
                    return Err(crate::i18n::format(
                        "{}: ingen punkter. Importer registerlisten (CSV) i enhetsvisningen.",
                        &[&coupler.name],
                    ));
                }
                if !coupler.points.is_empty() {
                    crate::field_list::check(&coupler.points).map_err(|e| format!("{}: {e}", coupler.name))?;
                }
                let (laid, _) = crate::field_points::layout(&points);
                device["points"] = crate::field_points::driver(&laid).into();
                if let Some(reading) = &coupler.reading {
                    crate::field_list::check_reading(reading).map_err(|e| format!("{}: {e}", coupler.name))?;
                    device["communication"] = crate::field_list::communication(reading);
                }
                if let Some(object) = device.as_object_mut() {
                    object.remove("watchdog_ms");
                }
            }
            if coupler.fieldbus_protocol() == "profinet" {
                let tables = communication(coupler);
                let (station, modules, ids) = profinet_device(coupler, &remote, &tables)?;
                device["address"] = station.into();
                device["modules"] = modules;
                // Only what the driver reads: the coupler's modules, without the settings' texts.
                let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
                device["communication"] = crate::profinet_parameters::for_driver(&tables, Some(&ids));
            }
            // An EK1100 with EL terminals (EtherCAT driver 0.2.0): the terminals, which the driver
            // checks on the line and places as Studio does.
            if packing(Some(coupler)).is_some_and(|c| io_addresses::packs_in_line_order(&c)) {
                device["modules"] = ethercat_terminals(coupler, &remote, io_addresses::Found::active)?;
                if let Some(object) = device["communication"].as_object_mut() {
                    object.remove("packing");
                }
            }
            let protocol = coupler.fieldbus_protocol().to_owned();
            // A fieldbus master's interface is the bus's: the first coupler on it that names one.
            let interface = (!coupler.is_ip_device() && !coupler.endpoint.is_empty())
                .then(|| coupler.endpoint.clone());
            match buses.iter_mut().find(|(p, _, _)| *p == protocol) {
                Some((_, devices, at)) => {
                    devices.push(device);
                    if at.is_none() {
                        *at = interface;
                    }
                }
                None => buses.push((protocol, vec![device], interface)),
            }
        }
        let buses: Vec<serde_json::Value> = buses
            .into_iter()
            .map(|(protocol, devices, interface)| {
                let mut bus = serde_json::json!({"protocol": protocol, "devices": devices});
                if let Some(interface) = interface {
                    bus["interface"] = interface.into();
                }
                bus
            })
            .collect();
        Ok(
            serde_json::to_string_pretty(&serde_json::json!({"format": 1, "buses": buses}))
                .unwrap_or_default(),
        )
    };
    Some(check())
}

/// What to ask the runtime for to scan a coupler (`bus.scan`, plugin API v1.14).
pub fn scan_request(
    coupler: &crate::io_topology::Coupler,
) -> Option<plc_runtime_client::bus::ScanRequest> {
    if coupler.is_modbus() && coupler.endpoint.is_empty() {
        return None;
    }
    // An EtherNet/IP adapter: ListIdentity to its address (or to the whole network).
    if coupler.is_eip() {
        return Some(plc_runtime_client::bus::ScanRequest {
            protocol: "ethernetip".into(),
            address: (!coupler.endpoint.is_empty()).then(|| coupler.endpoint.clone()),
            unit: None,
            interface: None,
            communication: serde_json::json!({}),
        });
    }
    // A BACnet/IP device: Who-Is to its address (or to the whole network without one).
    if coupler.is_bacnet() {
        let mut communication = serde_json::json!({});
        if let Some(instance) = coupler.bacnet.as_ref().and_then(|b| b.device_instance) {
            communication["device_instance"] = instance.into();
        }
        return Some(plc_runtime_client::bus::ScanRequest {
            protocol: "bacnet".into(),
            address: (!coupler.endpoint.is_empty()).then(|| coupler.endpoint.clone()),
            unit: None,
            interface: None,
            communication,
        });
    }
    Some(plc_runtime_client::bus::ScanRequest {
        protocol: coupler.fieldbus_protocol().to_owned(),
        // A PROFINET device by its name of station: the driver reads its real modules.
        address: if coupler.is_modbus() {
            Some(coupler.endpoint.clone())
        } else if coupler.fieldbus_protocol() == "profinet" {
            Some(coupler.station_name())
        } else {
            None
        },
        unit: coupler.is_modbus().then_some(coupler.unit),
        interface: (!coupler.is_modbus() && !coupler.endpoint.is_empty()).then(|| coupler.endpoint.clone()),
        communication: if coupler.fieldbus_protocol() == "profinet" {
            crate::profinet_parameters::for_driver(&communication(coupler), None)
        } else {
            (*communication(coupler)).clone()
        },
    })
}

/// A PROFINET coupler's scan of one device (driver 0.8.0): its modules as (slot, catalog
/// module ID or ident in hex) and a line about the device (I&M0, and whether its access point
/// is the catalog's). None when the scan was not of one device.
pub fn profinet_reading(
    result: &plc_runtime_client::bus::ScanResult,
) -> Option<ProfinetReading> {
    if result.protocol != "profinet" || result.devices.len() != 1 {
        return None;
    }
    let device = &result.devices[0];
    let text = |key: &str| device.identity.get(key).and_then(|v| v.as_str()).unwrap_or("").to_owned();
    if !device.identity.contains_key("access_point") {
        return None;
    }
    let mut line = crate::i18n::format(
        "{} ({}) melder {} moduler: {} serie {}, fastvare {}.",
        &[&text("name_of_station"), device.address.as_deref().unwrap_or(""), &device.modules.len().to_string(), &text("order"), &text("serial"), &text("firmware")],
    );
    if device.identity.get("access_point_matches").and_then(|v| v.as_bool()) == Some(false) {
        line.push(' ');
        line.push_str(&crate::i18n::format(
            "Tilgangspunktet {} er ikke det katalogen beskriver; sjekk fastvaren mot katalogen.",
            &[&text("access_point")],
        ));
    }
    let mut modules: Vec<(u16, String)> = device.modules.iter().map(|m| (m.position, m.label.clone())).collect();
    modules.sort_by_key(|(slot, _)| *slot);
    Some((modules, line))
}

/// A PROFINET coupler's modules as (slot, catalog module ID or ident in hex), and a line about it.
pub type ProfinetReading = (Vec<(u16, String)>, String);

/// A rack model from a PROFINET catalog order number: `75x-455(/0..-000)` gives `750-455`,
/// `75x-452/000-200` `750-452/000-200`.
pub fn model_from_order(order: &str) -> String {
    let mut base = String::new();
    let mut depth = 0;
    for c in order.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth == 0 => base.push(c),
            _ => {}
        }
    }
    let base = base.trim();
    match base.strip_prefix("75x-").or_else(|| base.strip_prefix("75X-")) {
        Some(rest) => format!("750-{rest}"),
        None => base.to_owned(),
    }
}

/// The modules a PROFINET coupler reported against the project's: the list to use (a project
/// module that is the same catalog module stays, so a 753 stays a 753) and one line per slot
/// that differs.
pub fn profinet_compare(
    reported: &[(u16, String)],
    project: &[Module],
    communication: &serde_json::Value,
) -> (Vec<Module>, Vec<String>) {
    let id_of = |m: &Module| {
        io_addresses::profinet_entry(communication, &m.model)
            .and_then(|e| e.get("id").and_then(|v| v.as_str()).map(str::to_owned))
    };
    let entries: Vec<&serde_json::Value> = communication
        .get("module")
        .and_then(|m| m.as_array())
        .map(|l| l.iter().collect())
        .unwrap_or_default();
    let slot_word = crate::i18n::tr("Plass");
    let mut modules = Vec::new();
    let mut differences = Vec::new();
    for (slot, label) in reported {
        let entry = entries.iter().find(|e| e.get("id").and_then(|v| v.as_str()) == Some(label.as_str()));
        let model = entry
            .and_then(|e| e.get("order").and_then(|v| v.as_str()))
            .map(model_from_order)
            .unwrap_or_else(|| label.clone());
        let own = project.iter().find(|m| m.slot == *slot);
        match own {
            Some(own) if id_of(own).as_deref() == Some(label.as_str()) => modules.push(own.clone()),
            own => {
                differences.push(match own {
                    Some(own) => format!(
                        "{slot_word} {slot}: {} {}, {} {model}",
                        crate::i18n::tr("prosjektet har"),
                        own.model,
                        crate::i18n::tr("kobleren melder")
                    ),
                    None => format!(
                        "{slot_word} {slot}: {} {model}",
                        crate::i18n::tr("ikke i prosjektet, kobleren melder")
                    ),
                });
                if entry.is_none() {
                    differences.push(crate::i18n::format(
                        "{} {}: identen {} finnes ikke i katalogen.",
                        &[slot_word, &slot.to_string(), label],
                    ));
                }
                modules.push(module(*slot, &model));
            }
        }
    }
    for own in project.iter().filter(|m| !reported.iter().any(|(s, _)| *s == m.slot)) {
        differences.push(format!(
            "{slot_word} {}: {} {}, {}",
            own.slot,
            crate::i18n::tr("prosjektet har"),
            own.model,
            crate::i18n::tr("kobleren melder ingen modul")
        ));
    }
    (modules, differences)
}

/// A Modbus coupler's scan in the form "Read from coupler" gives it: its modules, and the image
/// sizes the runtime puts in its identity (`sizes`). None without them.
pub fn scanned_reading(
    result: &plc_runtime_client::bus::ScanResult,
) -> Option<io_addresses::Reading> {
    let device = result.devices.first()?;
    let sizes: plc_runtime_client::IoSizes =
        serde_json::from_value(device.identity.get("sizes")?.clone()).ok()?;
    coupler_reading(&plc_runtime_client::IoBus {
        kind: result.protocol.clone(),
        modules: device.modules.clone(),
        address: device.address.clone(),
        sizes: Some(sizes),
        name: None,
        state: None,
        message: None,
    })
}

/// What a scan of a fieldbus line found, one device per line, named from the device catalog
/// when it knows the identity.
pub fn describe_scan(result: &plc_runtime_client::bus::ScanResult) -> String {
    let catalog = crate::device_catalog::active();
    let mut text = crate::i18n::format(
        "Skanningen fant {} enheter på {}:",
        &[&result.devices.len().to_string(), &result.protocol],
    );
    for device in &result.devices {
        let name = catalog
            .as_ref()
            .and_then(|c| {
                let entry = c.by_identity(&result.protocol, &device.identity)?;
                let vendor = c.vendors.get(&entry.vendor).map_or(entry.vendor.clone(), |v| v.name.clone());
                Some(format!("{vendor} {} · {}", entry.article, entry.name))
            })
            .or_else(|| device.label.clone())
            .unwrap_or_else(|| {
                let code = |key: &str| device.identity.get(key).map(|v| v.to_string()).unwrap_or_default();
                format!("{} {} {}", crate::i18n::tr("ukjent enhet"), code("vendor_id"), code("product_code"))
            });
        let state = device.identity.get("state").and_then(|s| s.as_str()).unwrap_or("");
        text.push_str(&format!("\n{}. {name} {state}", device.position));
    }
    text
}

/// The host part of a connection endpoint: "tls://192.168.10.90:7400" → "192.168.10.90:7400".
pub fn endpoint_host(endpoint: &str) -> &str {
    endpoint
        .split_once("://")
        .map_or(endpoint, |(_, rest)| rest)
}

/// The I/O-Check picture for a module, if that program is installed: the controller's or
/// coupler's own picture, generic pictures for the modules.
fn iocheck_file(model: &str, head: bool) -> Option<String> {
    if head {
        let article = io_addresses::article(model)?;
        let (series, number) = article.split_once('-')?;
        return Some(format!("Coupler/0{series}{number:0>4}.bmp"));
    }
    Some(
        match io_addresses::module_kind(model)? {
            ModuleKind::Digital { outputs: 0, .. } => "Terminal/0750_DI_01.bmp",
            ModuleKind::Digital { .. } => "Terminal/0750_DO_01.bmp",
            ModuleKind::Analog { outputs: 0, .. } => "Terminal/0750_AI_01.bmp",
            ModuleKind::Analog { .. } => "Terminal/0750_AO_01.bmp",
            ModuleKind::Bytes { .. } => return None,
        }
        .to_owned(),
    )
}

/// The device catalog's drawing of a module or head, if a catalog is fetched and has one.
fn catalog_drawing(model: &str) -> Option<crate::device_catalog::Drawing> {
    crate::device_catalog::active()?
        .find(model)?
        .drawing
        .clone()
}

/// The height of a card in the rack.
const CARD_HEIGHT: f32 = 200.0;

/// Where a drawing's view box starts on screen, and its scale, to fit centred in `area`.
fn fit_drawing(
    area: eframe::egui::Rect,
    drawing: &crate::device_catalog::Drawing,
) -> (eframe::egui::Pos2, f32) {
    use eframe::egui::Vec2;
    let scale = (area.width() / drawing.width).min(area.height() / drawing.height);
    let size = Vec2::new(drawing.width, drawing.height) * scale;
    (area.center() - size / 2.0, scale)
}

/// Paints a catalog drawing with its view box starting at `origin`.
fn paint_drawing(
    painter: &eframe::egui::Painter,
    origin: eframe::egui::Pos2,
    scale: f32,
    drawing: &crate::device_catalog::Drawing,
) {
    use crate::device_drawing::{Anchor, Shape};
    use eframe::egui::{epaint::Mesh, Align2, Color32, FontId, Stroke, Vec2};
    let at = |[x, y]: [f32; 2]| origin + Vec2::new(x - drawing.x, y - drawing.y) * scale;
    let colour = |[r, g, b]: [u8; 3]| Color32::from_rgb(r, g, b);
    for shape in &drawing.shapes {
        match shape {
            Shape::Fill {
                vertices,
                triangles,
            } => {
                let mut mesh = Mesh::default();
                for (p, c) in vertices {
                    mesh.colored_vertex(at(*p), colour(*c));
                }
                for [a, b, c] in triangles {
                    mesh.add_triangle(*a, *b, *c);
                }
                painter.add(mesh);
            }
            Shape::Line {
                points,
                closed,
                colour: c,
                width,
            } => {
                let points: Vec<_> = points.iter().map(|p| at(*p)).collect();
                let stroke = Stroke::new(width * scale, colour(*c));
                painter.add(if *closed {
                    eframe::egui::Shape::closed_line(points, stroke)
                } else {
                    eframe::egui::Shape::line(points, stroke)
                });
            }
            Shape::Text {
                at: p,
                size,
                colour: c,
                anchor,
                text,
                ..
            } => {
                // Text too small to read is left out, as the card names the module anyway.
                let size = size * scale;
                if size >= 6.0 {
                    let align = match anchor {
                        Anchor::Start => Align2::LEFT_BOTTOM,
                        Anchor::Middle => Align2::CENTER_BOTTOM,
                        Anchor::End => Align2::RIGHT_BOTTOM,
                    };
                    // Below the baseline lies roughly a fifth of the font.
                    let baseline = at(*p) + Vec2::new(0.0, size * 0.2);
                    painter.text(
                        baseline,
                        align,
                        text,
                        FontId::proportional(size),
                        colour(*c),
                    );
                }
            }
        }
    }
}

/// The colour of a module in Studio's own drawing, by kind.
fn kind_colour(model: &str) -> eframe::egui::Color32 {
    use eframe::egui::Color32;
    match io_addresses::module_kind(model) {
        Some(ModuleKind::Digital { outputs: 0, .. }) => Color32::from_rgb(222, 186, 52),
        Some(ModuleKind::Digital { .. }) => Color32::from_rgb(204, 78, 64),
        Some(ModuleKind::Analog { outputs: 0, .. }) => Color32::from_rgb(76, 160, 92),
        Some(ModuleKind::Analog { .. }) => Color32::from_rgb(66, 124, 196),
        Some(ModuleKind::Bytes { .. }) => Color32::from_rgb(132, 104, 172),
        None => Color32::from_gray(130),
    }
}

/// UI state of the device view.
#[derive(Default)]
pub struct View {
    pub station: HashMap<u64, Station>,
    pub selected: HashMap<(u64, Station), u16>,
    pub choices: HashMap<(u64, Station, u16, String), Choice>,
    pub overrides: HashMap<(u64, u64), Overrides>,
    pub reading: Option<((u64, Station), mpsc::Receiver<io_addresses::CouplerCheck>)>,
    pub reported: HashMap<(u64, Station), (io_addresses::Reading, String)>,
    /// What a PROFINET coupler reported through the runtime: (slot, catalog module ID or the
    /// ident in hex) and a line about the device.
    pub profinet_reported: HashMap<(u64, Station), ProfinetReading>,
    pub endpoints: HashMap<u64, String>,
    pub add_model: String,
    /// The head `add_model` was chosen for; another head picks its own first module.
    pub add_head: String,
    pub only_selected: bool,
    pub message: String,
    /// Devices shown as the network (controller and couplers) instead of one station.
    pub network: HashMap<u64, bool>,
    /// Names for "insert as structure", per module.
    pub structs: HashMap<(u64, Station, u16), String>,
    /// A coupler's address area before it was changed, until its declarations are moved
    /// (or kept): (device, coupler) -> (input offset, output offset).
    pub moved_from: HashMap<(u64, u64), (u32, u32)>,
    /// Where "Insert" writes, per station.
    pub targets: HashMap<(u64, Station), Target>,
    /// The K-bus table each device's runtime reported, and a status request in flight.
    pub kbus: HashMap<u64, plc_runtime_client::IoBus>,
    pub kbus_pending: Option<(u64, std::time::Instant)>,
    /// A status request for a coupler's module list through the runtime.
    pub coupler_pending: Option<((u64, Station), std::time::Instant)>,
    textures: HashMap<String, Option<eframe::egui::TextureHandle>>,
    /// The device catalog panel: shown, the settings being edited and a fetch in flight.
    pub catalog_open: bool,
    pub catalog_settings: Option<crate::device_catalog::Settings>,
    pub catalog_pending: Option<mpsc::Receiver<Result<crate::device_catalog::Catalog, String>>>,
    /// The toolbar's changes that can be undone and redone, per station (newest last).
    pub undo: HashMap<(u64, Station), Vec<RackSnapshot>>,
    pub redo: HashMap<(u64, Station), Vec<RackSnapshot>>,
    /// The window that finds, names and addresses the devices of a bus (PROFINET DCP).
    pub bus_devices: Option<crate::bus_devices::BusDevices>,
    /// The parameter window of a PROFINET coupler's module (device, station, slot; slot 0 =
    /// the coupler itself).
    pub parameters: Option<(u64, Station, u16)>,
    /// A field device's register list (F1): a message per device, the list before the last
    /// import (to take it back), and whether an imported list counts registers from 1.
    pub point_messages: HashMap<(u64, u64), String>,
    pub point_undo: HashMap<(u64, u64), Vec<crate::io_topology::FieldPoint>>,
    pub one_based: bool,
    /// A BACnet/IP device's object list before the last import (F4), and the devices a
    /// Who-Is (BACnet) or a ListIdentity (EtherNet/IP) through the runtime found.
    pub object_undo: HashMap<(u64, u64), Vec<crate::io_topology::BacnetPoint>>,
    pub bacnet_found: HashMap<(u64, u64), Vec<plc_runtime_client::bus::ScannedDevice>>,
    /// An EtherNet/IP device's imported EDS file (file name and contents), and whether its
    /// connection is taken without the electronic key.
    pub eip_eds: HashMap<(u64, u64), (String, crate::eds::Eds)>,
    pub eip_unkeyed: bool,
    /// An EtherCAT station's imported ESI file (file name, contents, the articles chosen to save).
    pub esi: HashMap<(u64, u64), (String, crate::esi::Esi, std::collections::BTreeSet<String>)>,
    /// A GSDML file being imported as an own device, until an access point is chosen.
    pub gsdml: Option<crate::own_devices::GsdmlImport>,
    /// What a device was before "Use the catalog device": its definition and settings.
    pub eip_undo: HashMap<(u64, u64), (String, Option<crate::io_topology::EipSettings>)>,
    /// A device asked to be removed, until the user confirms: (device, coupler).
    pub remove: Option<(u64, u64)>,
    /// The last device removed, to take back: (device, place in the list, the coupler).
    pub removed: Option<(u64, usize, crate::io_topology::Coupler)>,
}

/// Removes coupler `id` from `couplers`; its place and the coupler, to put it back.
pub fn take_coupler(
    couplers: &mut Vec<crate::io_topology::Coupler>,
    id: u64,
) -> Option<(usize, crate::io_topology::Coupler)> {
    let place = couplers.iter().position(|c| c.id == id)?;
    Some((place, couplers.remove(place)))
}

/// Puts a removed coupler back at its place, unless another coupler has its id now.
pub fn put_back_coupler(
    couplers: &mut Vec<crate::io_topology::Coupler>,
    place: usize,
    coupler: crate::io_topology::Coupler,
) -> bool {
    if couplers.iter().any(|c| c.id == coupler.id) {
        return false;
    }
    couplers.insert(place.min(couplers.len()), coupler);
    true
}

impl crate::Studio {
    /// Asks to remove a coupler or field device; the window asks the user first.
    pub(crate) fn request_coupler_removal(&mut self, device: u64, id: u64) {
        self.device_view.remove = Some((device, id));
    }

    /// Removes a coupler or field device from device `device` and forgets the view's state
    /// for it; it can be taken back until the next removal.
    pub(crate) fn remove_coupler(&mut self, device: u64, id: u64) {
        let Some(index) = self.instances.iter().position(|d| d.id == device) else {
            return;
        };
        let Some((place, coupler)) = take_coupler(&mut self.instances[index].remote_io, id) else {
            return;
        };
        let station = Station::Coupler(id);
        let view = &mut self.device_view;
        if view.station.get(&device) == Some(&station) {
            view.station.insert(device, Station::Local);
        }
        view.selected.retain(|k, _| *k != (device, station));
        view.choices.retain(|k, _| (k.0, k.1) != (device, station));
        view.overrides.retain(|k, _| *k != (device, id));
        view.reported.retain(|k, _| *k != (device, station));
        view.profinet_reported.retain(|k, _| *k != (device, station));
        view.endpoints.remove(&id);
        view.structs.retain(|k, _| (k.0, k.1) != (device, station));
        view.moved_from.retain(|k, _| *k != (device, id));
        view.targets.retain(|k, _| *k != (device, station));
        view.undo.retain(|k, _| *k != (device, station));
        view.redo.retain(|k, _| *k != (device, station));
        view.point_messages.retain(|k, _| *k != (device, id));
        view.point_undo.retain(|k, _| *k != (device, id));
        view.object_undo.retain(|k, _| *k != (device, id));
        view.bacnet_found.retain(|k, _| *k != (device, id));
        view.eip_eds.retain(|k, _| *k != (device, id));
        view.eip_undo.retain(|k, _| *k != (device, id));
        if view.parameters.is_some_and(|(d, s, _)| (d, s) == (device, station)) {
            view.parameters = None;
        }
        view.message = crate::i18n::format("{} er fjernet fra prosjektet.", &[&coupler.name]);
        view.removed = Some((device, place, coupler));
    }

    /// Takes the last removed device back.
    pub(crate) fn undo_coupler_removal(&mut self) {
        let Some((device, place, coupler)) = self.device_view.removed.take() else {
            return;
        };
        let Some(index) = self.instances.iter().position(|d| d.id == device) else {
            return;
        };
        let (id, name) = (coupler.id, coupler.name.clone());
        if put_back_coupler(&mut self.instances[index].remote_io, place, coupler) {
            self.device_view.station.insert(device, Station::Coupler(id));
            self.device_view.network.insert(device, false);
            self.device_view.message = crate::i18n::format("{} er tilbake.", &[&name]);
        }
    }

    /// The window that asks before a device is removed.
    pub(crate) fn coupler_removal_window(&mut self, ctx: &eframe::egui::Context) {
        use crate::i18n::tr;
        use eframe::egui;
        let Some((device, id)) = self.device_view.remove else {
            return;
        };
        let Some(coupler) = self
            .instances
            .iter()
            .find(|d| d.id == device)
            .and_then(|d| d.remote_io.iter().find(|c| c.id == id))
            .cloned()
        else {
            self.device_view.remove = None;
            return;
        };
        let (mut open, mut confirmed, mut cancelled) = (true, false, false);
        egui::Window::new(tr("Fjern enheten")).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center())
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(crate::i18n::format(
                    "Fjerne {} ({}) fra prosjektet?",
                    &[&coupler.name, &coupler.product()],
                ));
                ui.weak(tr("Modulene, adresseområdet og innstillingene forsvinner med enheten. Variabler i programmet som står på adressene, blir stående. «Angre fjerning» i enhetsvisningen tar den tilbake."));
                crate::page::dialog_buttons(ui, |ui| {
                    if crate::page::danger(ui, true, tr("Fjern enheten")).clicked() {
                        confirmed = true;
                    }
                    if ui.button(tr("Avbryt")).clicked() {
                        cancelled = true;
                    }
                });
            });
        if confirmed {
            self.remove_coupler(device, id);
        }
        if confirmed || cancelled || !open {
            self.device_view.remove = None;
        }
    }

    /// A Modbus RTU device's port, unit and line settings.
    fn serial_line_ui(&mut self, ui: &mut eframe::egui::Ui, index: usize, id: u64, coupler: &crate::io_topology::Coupler) {
        use eframe::egui;
        use crate::i18n::tr;
        ui.label(tr("Seriellport"));
        let text = self.device_view.endpoints.entry(id).or_insert_with(|| coupler.endpoint.clone());
        let response = ui
            .add(crate::theme::field(text).hint_text(crate::theme::hint("/dev/ttyO0")).desired_width(142.0))
            .on_hover_text(tr("Porten på PLS-en: /dev/ttyO0 for PFC200-ens serielle grensesnitt (RS-485 velges i WBM), /dev/ttyUSB0 for en USB-adapter, COM3 på Windows."));
        let valid = text.is_empty() || crate::io_topology::valid_serial_port(text);
        if response.changed() && valid {
            let value = text.clone();
            if let Some(c) = self.instances[index].remote_io.iter_mut().find(|c| c.id == id) {
                c.endpoint = value;
            }
        }
        if !valid {
            ui.colored_label(crate::theme::warning(), tr("/dev/… eller COMn"));
        }
        let mut changed = coupler.clone();
        ui.label(tr("Unit"));
        ui.add(egui::DragValue::new(&mut changed.unit).range(1..=247));
        let mut line = changed.line.clone().unwrap_or_default();
        egui::ComboBox::from_id_salt(("serial-baud", id))
            .selected_text(format!("{} baud", line.baud))
            .show_ui(ui, |ui| {
                for baud in crate::io_topology::BAUD_RATES {
                    ui.selectable_value(&mut line.baud, baud, format!("{baud} baud"));
                }
            });
        let parity_text = |p: &str| match p {
            "none" => tr("Ingen paritet"),
            "odd" => tr("Odde paritet"),
            _ => tr("Lik paritet"),
        };
        egui::ComboBox::from_id_salt(("serial-parity", id))
            .selected_text(parity_text(&line.parity))
            .show_ui(ui, |ui| {
                for parity in ["even", "odd", "none"] {
                    ui.selectable_value(&mut line.parity, parity.to_owned(), parity_text(parity));
                }
            });
        egui::ComboBox::from_id_salt(("serial-stop", id))
            .selected_text(crate::i18n::format("{} stoppbit", &[&line.stop_bits.to_string()]))
            .show_ui(ui, |ui| {
                for stop in [1u8, 2] {
                    ui.selectable_value(&mut line.stop_bits, stop, crate::i18n::format("{} stoppbit", &[&stop.to_string()]));
                }
            })
            .response
            .on_hover_text(tr("Alle enhetene på én port må ha samme baud, paritet og stoppbit."));
        changed.line = Some(line);
        if changed.unit != coupler.unit || changed.line != coupler.line {
            // The other devices on the same port follow the line's settings.
            let (port, line) = (coupler.endpoint.clone(), changed.line.clone());
            for c in self.instances[index].remote_io.iter_mut() {
                if c.id == id {
                    c.unit = changed.unit;
                    c.line = line.clone();
                } else if c.is_rtu() && !port.is_empty() && c.endpoint == port {
                    c.line = line.clone();
                }
            }
        }
        ui.weak(format!("{} · {}", coupler.product(), coupler.network_name()));
    }

    /// A field device's points (F1): where they come from, the register list's import and
    /// export, and how the runtime reads the device.
    #[allow(clippy::too_many_arguments)]
    fn field_device_ui(
        &mut self,
        ui: &mut eframe::egui::Ui,
        index: usize,
        device: u64,
        id: u64,
        product: &str,
        points: &[crate::device_catalog::Channel],
        skipped: &[String],
    ) {
        let Some(coupler) = self.instances[index].remote_io.iter().find(|c| c.id == id).cloned() else {
            return;
        };
        if coupler.is_bacnet() {
            self.bacnet_device_ui(ui, index, device, &coupler, product, points, skipped);
            return;
        }
        let own = !coupler.points.is_empty() || coupler.is_generic_modbus();
        let key = (device, id);
        if own {
            ui.label(crate::i18n::format(
                "{}: egen registerliste med {} punkter. Runtimen leser og skriver dem over Modbus (runtime v0.52.0 eller nyere).",
                &[product, &coupler.points.len().to_string()],
            ));
        } else {
            ui.label(crate::i18n::format(
                "{}: feltenhet med punkter fra enhetsbeskrivelsen. Runtimen leser og skriver dem over Modbus (runtime v0.52.0 eller nyere).",
                &[product],
            ));
        }
        if !skipped.is_empty() {
            ui.colored_label(
                crate::theme::warning(),
                crate::i18n::format("Punkter med typer runtimen ikke kan holde, er utelatt: {}", &[&skipped.join(", ")]),
            );
        }
        let mut new_points: Option<Vec<crate::io_topology::FieldPoint>> = None;
        let mut undoing = false;
        let mut message: Option<String> = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(crate::i18n::tr("Importer registerliste (CSV) …"))
                .on_hover_text(crate::i18n::tr("Leser registerlisten fra produsenten: en kolonne for navn og en for adresse, gjerne også funksjon (holding, input, coil, discrete), format, skala, enhet og retning. Erstatter punktene; Angre importen tar dem tilbake."))
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new().add_filter("CSV", &["csv", "txt", "tsv"]).pick_file() {
                    // UTF-8, or Windows-1252/Latin-1 as many makers' files are.
                    let text = std::fs::read(&path).map(|bytes| {
                        String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().iter().map(|&b| b as char).collect())
                    });
                    message = Some(match text.map_err(|e| e.to_string()).and_then(|text| crate::field_list::from_csv(&text, self.device_view.one_based)) {
                        Ok(import) => {
                            let mut text = crate::i18n::format("Importerte {} punkter.", &[&import.points.len().to_string()]);
                            for note in &import.notes {
                                text.push('\n');
                                text.push_str(note);
                            }
                            new_points = Some(import.points);
                            text
                        }
                        Err(error) => error,
                    });
                }
            }
            ui.checkbox(&mut self.device_view.one_based, crate::i18n::tr("Adressene starter på 1"))
                .on_hover_text(crate::i18n::tr("For lister der første register er 1 og ikke 0. Modicon-adresser som 40001 leses uansett riktig."));
            if !coupler.points.is_empty() {
                if ui.button(crate::i18n::tr("Eksporter CSV …")).clicked() {
                    if let Some(path) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).set_file_name(format!("{}.csv", coupler.name)).save_file() {
                        message = Some(match std::fs::write(&path, crate::field_list::csv(&coupler.points)) {
                            Ok(()) => crate::i18n::format("Lagret {}", &[&path.display().to_string()]),
                            Err(error) => error.to_string(),
                        });
                    }
                }
                if ui
                    .button(crate::i18n::tr("Eksporter til enhetskatalogen …"))
                    .on_hover_text(crate::i18n::tr("Skriver punktene som tabellene [[point]] og [communication.modbus] i en enhetsfil for procerion-devices (se FORMAT.md)."))
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new().add_filter("TOML", &["toml"]).set_file_name(format!("{}.toml", coupler.name)).save_file() {
                        let text = crate::field_list::catalog_toml(&coupler.points, coupler.reading.as_ref());
                        message = Some(match std::fs::write(&path, text) {
                            Ok(()) => crate::i18n::format("Lagret {}", &[&path.display().to_string()]),
                            Err(error) => error.to_string(),
                        });
                    }
                }
                if ui.button(crate::i18n::tr("Fjern registerlisten")).clicked() {
                    new_points = Some(Vec::new());
                }
            } else if !own
                    && ui
                    .button(crate::i18n::tr("Lag egen registerliste"))
                    .on_hover_text(crate::i18n::tr("Kopierer punktene fra enhetsbeskrivelsen til enheten i prosjektet, så de kan eksporteres, endres og importeres igjen."))
                    .clicked()
                {
                    new_points = Some(crate::field_list::from_channels(points));
                }
            if self.device_view.point_undo.contains_key(&key) && ui.button(crate::i18n::tr("Angre importen")).clicked() {
                new_points = self.device_view.point_undo.remove(&key);
                undoing = true;
            }
        });
        if let Some(message) = message {
            self.device_view.point_messages.insert(key, message);
        }
        if let Some(message) = self.device_view.point_messages.get(&key) {
            ui.label(message);
        }
        if let Some(points) = new_points {
            if let Some(c) = self.instances[index].remote_io.iter_mut().find(|c| c.id == id) {
                let old = std::mem::replace(&mut c.points, points);
                if !undoing {
                    self.device_view.point_undo.insert(key, old);
                }
            }
        }
        if !own {
            return;
        }
        eframe::egui::CollapsingHeader::new(crate::i18n::tr("Lesing"))
            .id_salt(("field-reading", device, id))
            .show(ui, |ui| {
                let mut reading = coupler.reading.clone().unwrap_or_default();
                let before = reading.clone();
                eframe::egui::Grid::new(("field-reading-grid", device, id)).num_columns(2).show(ui, |ui| {
                    ui.label(crate::i18n::tr("Største lesing (registre)"));
                    ui.add(eframe::egui::DragValue::new(&mut reading.max_registers).range(1..=120))
                        .on_hover_text(crate::i18n::tr("Noen enheter svarer bare på korte lesinger; sett tallet ned om enheten avviser lesingen."));
                    ui.end_row();
                    ui.label(crate::i18n::tr("Største hull (registre)"));
                    ui.add(eframe::egui::DragValue::new(&mut reading.max_gap).range(0..=64))
                        .on_hover_text(crate::i18n::tr("Ubrukte registre én lesing kan ta med for å slå sammen to punkter. 0 leser bare registrene i listen."));
                    ui.end_row();
                    ui.label(crate::i18n::tr("Ordrekkefølge"));
                    eframe::egui::ComboBox::from_id_salt(("field-word-order", device, id))
                        .selected_text(match reading.word_order.as_str() {
                            "little" => crate::i18n::tr("Lavt ord først (CDAB)"),
                            _ => crate::i18n::tr("Høyt ord først (ABCD)"),
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut reading.word_order, String::new(), crate::i18n::tr("Høyt ord først (ABCD)"));
                            ui.selectable_value(&mut reading.word_order, "little".to_owned(), crate::i18n::tr("Lavt ord først (CDAB)"));
                        })
                        .response
                        .on_hover_text(crate::i18n::tr("For 32-bits verdier der punktet ikke sier noe selv."));
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut reading.write_multiple, crate::i18n::tr("Skriv enkeltregistre med funksjon 16"))
                        .on_hover_text(crate::i18n::tr("For enheter som ikke kan funksjon 6."));
                    ui.end_row();
                });
                if reading != before {
                    if let Some(c) = self.instances[index].remote_io.iter_mut().find(|c| c.id == id) {
                        c.reading = (reading != crate::io_topology::PointReading::default()).then_some(reading);
                    }
                }
            });
    }
}

/// One box of the network view.
struct NetworkBox {
    station: Station,
    title: String,
    subtitle: String,
    address: String,
    modules: Vec<String>,
    warning: bool,
}

/// One network below the controller: its protocol (as a coupler's `protocol`), its name, a
/// warning when the runtime cannot drive it, and the devices on it in their order.
struct NetworkLine {
    protocol: String,
    label: String,
    warning: Option<String>,
    boxes: Vec<NetworkBox>,
}

/// The networks of a device: Ethernet (Modbus TCP) always, and one line for every other
/// protocol its couplers use (EtherCAT on its own port), plus EtherCAT when the connected
/// runtime drives it. `drives` tells whether the runtime drives a protocol (None: not known).
fn network_lines(
    couplers: &[crate::io_topology::Coupler],
    drives: impl Fn(&str) -> Option<bool>,
) -> Vec<NetworkLine> {
    let tr = crate::i18n::tr;
    let mut protocols = vec!["modbus-tcp".to_owned()];
    for coupler in couplers {
        if !protocols.contains(&coupler.protocol) {
            protocols.push(coupler.protocol.clone());
        }
    }
    for bus in ["ethercat", "profinet"] {
        if drives(bus) == Some(true) && !protocols.iter().any(|p| p == bus) {
            protocols.push(bus.into());
        }
    }
    if drives("bacnet") == Some(true) && !protocols.iter().any(|p| p == "bacnet-ip") {
        protocols.push("bacnet-ip".into());
    }
    if drives("ethernetip") == Some(true) && !protocols.iter().any(|p| p == "ethernet-ip") {
        protocols.push("ethernet-ip".into());
    }
    protocols
        .into_iter()
        .map(|protocol| {
            let on: Vec<&crate::io_topology::Coupler> =
                couplers.iter().filter(|c| c.protocol == protocol).collect();
            let label = match protocol.as_str() {
                "modbus-tcp" => "Ethernet · Modbus TCP".to_owned(),
                "ethercat" => format!("EtherCAT · {}", tr("eget nettverksgrensesnitt")),
                "bacnet-ip" => "Ethernet · BACnet/IP".to_owned(),
                "ethernet-ip" => "Ethernet · EtherNet/IP".to_owned(),
                other => crate::io_topology::bus_name(other),
            };
            let fieldbus = match protocol.as_str() {
                "modbus-tcp" => "modbus",
                "bacnet-ip" => "bacnet",
                "ethernet-ip" => "ethernetip",
                other => other,
            };
            // The 750-362 alone runs on any Procerion runtime (io.json).
            let needs_driver = on.iter().any(|c| !c.is_wago_750_362());
            let warning = (needs_driver && drives(fieldbus) == Some(false)).then(|| {
                crate::i18n::format("Den tilkoblede runtimen har ingen driver for {}.", &[fieldbus])
            });
            let boxes = on
                .iter()
                .map(|c| NetworkBox {
                    station: Station::Coupler(c.id),
                    title: c.name.clone(),
                    subtitle: if c.input_offset == 0 {
                        format!("{} · Unit {}", c.product(), c.unit)
                    } else {
                        format!("{} · %IB{}/%QB{}", c.product(), c.input_offset, c.output_offset)
                    },
                    address: if !c.is_ip_device() {
                        if c.endpoint.is_empty() { c.network_name() } else { format!("{} · {}", c.network_name(), c.endpoint) }
                    } else if c.endpoint.is_empty() {
                        tr("ingen IP-adresse").to_owned()
                    } else {
                        c.endpoint.clone()
                    },
                    modules: c.modules.iter().map(|m| m.model.clone()).collect(),
                    warning: c.is_ip_device() && c.endpoint.is_empty(),
                })
                .collect();
            NetworkLine { protocol, label, warning, boxes }
        })
        .collect()
}

/// Draws the networks: the controller on top, one line per network below it with its devices.
/// Returns the station that was clicked, and each line's "+ Device…" box with its protocol.
fn network_ui(
    ui: &mut eframe::egui::Ui,
    controller: &NetworkBox,
    lines: &[NetworkLine],
) -> (Option<Station>, Vec<(String, eframe::egui::Response)>) {
    use eframe::egui::{self, Pos2, Rect, Sense, Stroke, Vec2};
    const W: f32 = 220.0;
    const H: f32 = 118.0;
    const STEP: f32 = 240.0;
    const ROW: f32 = 190.0;
    // The networks leave the controller on their own ports and run down a channel on the
    // left; the devices start to the right of it, so no line crosses a box.
    const LANE: f32 = 16.0;
    let gutter = 24.0 + lines.len() as f32 * LANE;
    let slots = lines.iter().map(|l| l.boxes.len() + 1).max().unwrap_or(1);
    let width = (40.0 + gutter + slots as f32 * STEP).max(ui.available_width());
    let height = 160.0 + lines.len() as f32 * ROW;
    let (area, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter_at(area);
    let text = ui.visuals().text_color();
    let weak = ui.visuals().weak_text_color();
    let line = crate::theme::wire();
    let origin = area.min + Vec2::new(20.0, 10.0);
    let mut clicked = None;
    let mut adds = Vec::new();
    let draw = |rect: Rect, item: &NetworkBox, id: &str| -> bool {
        let response = ui.interact(rect, ui.scope_id().with(("network-box", id)), Sense::click());
        let border = if response.hovered() {
            crate::theme::accent()
        } else if item.warning {
            crate::theme::warning()
        } else {
            crate::theme::border()
        };
        painter.rect_filled(rect, 6.0, ui.visuals().extreme_bg_color);
        painter.rect_stroke(
            rect,
            6.0,
            Stroke::new(1.5_f32, border),
            egui::StrokeKind::Inside,
        );
        let left = rect.min + Vec2::new(10.0, 10.0);
        painter.text(
            left,
            egui::Align2::LEFT_TOP,
            &item.title,
            egui::FontId::proportional(14.0),
            text,
        );
        painter.text(
            left + Vec2::new(0.0, 20.0),
            egui::Align2::LEFT_TOP,
            &item.subtitle,
            egui::FontId::proportional(11.0),
            weak,
        );
        painter.text(
            left + Vec2::new(0.0, 36.0),
            egui::Align2::LEFT_TOP,
            &item.address,
            egui::FontId::monospace(11.0),
            if item.warning {
                crate::theme::warning()
            } else {
                text
            },
        );
        // A miniature of the rack: one bar per module in the kind's colour.
        let strip = Rect::from_min_size(
            rect.min + Vec2::new(10.0, 62.0),
            Vec2::new(rect.width() - 20.0, 30.0),
        );
        let bar = (strip.width() / item.modules.len().max(16) as f32).min(10.0);
        for (i, model) in item.modules.iter().enumerate() {
            let x = strip.min.x + i as f32 * bar;
            if x + bar > strip.max.x {
                break;
            }
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(x, strip.min.y),
                    Vec2::new(bar - 1.0, strip.height()),
                ),
                1.0,
                kind_colour(model),
            );
        }
        painter.text(
            rect.left_bottom() + Vec2::new(10.0, -8.0),
            egui::Align2::LEFT_BOTTOM,
            format!("{} {}", item.modules.len(), crate::i18n::tr("moduler")),
            egui::FontId::proportional(10.0),
            weak,
        );
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(crate::i18n::tr("Åpne enhetsvisningen for stasjonen"))
            .clicked()
    };
    let plc = Rect::from_min_size(origin, Vec2::new(W, H));
    if draw(plc, controller, "controller") {
        clicked = Some(controller.station);
    }
    let first_x = origin.x + gutter;
    for (row, network) in lines.iter().enumerate() {
        let bus_y = area.min.y + 160.0 + row as f32 * ROW;
        // The top network takes the innermost lane and the lower ones lanes further out, so
        // a line on its way down never crosses the line of a network above it.
        let port_x = origin.x + 16.0 + (lines.len() - 1 - row) as f32 * LANE;
        let end_x = first_x + network.boxes.len() as f32 * STEP + W / 2.0;
        painter.line_segment(
            [Pos2::new(port_x, plc.max.y), Pos2::new(port_x, bus_y)],
            Stroke::new(2.0_f32, line),
        );
        painter.line_segment(
            [Pos2::new(port_x, bus_y), Pos2::new(end_x, bus_y)],
            Stroke::new(3.0_f32, line),
        );
        painter.text(
            Pos2::new(first_x + 8.0, bus_y - 4.0),
            egui::Align2::LEFT_BOTTOM,
            &network.label,
            egui::FontId::proportional(10.0),
            weak,
        );
        if let Some(warning) = &network.warning {
            painter.text(
                Pos2::new(first_x + 8.0, bus_y + 4.0),
                egui::Align2::LEFT_TOP,
                warning,
                egui::FontId::proportional(10.0),
                crate::theme::warning(),
            );
        }
        for (i, item) in network.boxes.iter().enumerate() {
            let rect = Rect::from_min_size(
                Pos2::new(first_x + i as f32 * STEP, bus_y + 30.0),
                Vec2::new(W, H),
            );
            painter.line_segment(
                [
                    Pos2::new(rect.center().x, bus_y),
                    Pos2::new(rect.center().x, rect.min.y),
                ],
                Stroke::new(2.0_f32, line),
            );
            if draw(rect, item, &format!("{}-{i}", network.protocol)) {
                clicked = Some(item.station);
            }
        }
        let plus = Rect::from_min_size(
            Pos2::new(first_x + network.boxes.len() as f32 * STEP, bus_y + 30.0),
            Vec2::new(W, H),
        );
        let response = ui.interact(
            plus,
            ui.scope_id().with(("network-add", &network.protocol)),
            Sense::click(),
        );
        painter.line_segment(
            [
                Pos2::new(plus.center().x, bus_y),
                Pos2::new(plus.center().x, plus.min.y),
            ],
            Stroke::new(1.0_f32, weak),
        );
        painter.rect_stroke(
            plus,
            6.0,
            Stroke::new(
                1.0_f32,
                if response.hovered() {
                    crate::theme::accent()
                } else {
                    weak
                },
            ),
            egui::StrokeKind::Inside,
        );
        painter.text(
            plus.center(),
            egui::Align2::CENTER_CENTER,
            crate::i18n::tr("+ Enhet …"),
            egui::FontId::proportional(13.0),
            weak,
        );
        adds.push((
            network.protocol.clone(),
            response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(crate::i18n::tr("Legger til en enhet fra enhetskatalogen på dette nettverket.")),
        ));
    }
    (clicked, adds)
}

impl View {
    fn texture(
        &mut self,
        ctx: &eframe::egui::Context,
        file: &str,
    ) -> Option<eframe::egui::TextureHandle> {
        self.textures
            .entry(file.to_owned())
            .or_insert_with(|| {
                let root = std::env::var_os("ProgramFiles(x86)")?;
                let path = std::path::PathBuf::from(root)
                    .join("WAGO Software/WAGO-IO-CHECK 3/Image")
                    .join(file);
                let bytes = std::fs::read(path).ok()?;
                let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Bmp)
                    .ok()?
                    .into_rgba8();
                let size = [image.width() as usize, image.height() as usize];
                Some(ctx.load_texture(
                    file,
                    eframe::egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
                    eframe::egui::TextureOptions::LINEAR,
                ))
            })
            .clone()
    }

    /// Draws one rack card; returns its response.
    ///
    /// Cards are `CARD_HEIGHT` high; the drawing has that less 16 points above and below.
    fn card(
        &mut self,
        ui: &mut eframe::egui::Ui,
        model: &str,
        title: &str,
        head: bool,
        selected: bool,
    ) -> eframe::egui::Response {
        use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
        // A module drawn at real size takes its housing's width, sits against its neighbour,
        // and its latches reach over the module before it.
        let drawing = catalog_drawing(model);
        let real = drawing.as_ref().filter(|d| !head && d.millimetres);
        let scale = real.map(|d| (CARD_HEIGHT - 32.0) / d.height);
        let width = match (real, scale) {
            (Some(d), Some(scale)) => ((d.body().1 - d.body().0) * scale).max(8.0),
            _ if head => 92.0,
            _ => 34.0,
        };
        if real.is_some() {
            ui.add_space(-ui.spacing().item_spacing.x);
        }
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(width, CARD_HEIGHT), Sense::click());
        let painter = ui.painter();
        let border = if selected {
            crate::theme::accent()
        } else if response.hovered() {
            crate::theme::wire()
        } else {
            crate::theme::border()
        };
        let area = Rect::from_min_max(
            rect.min + Vec2::new(2.0, 16.0),
            rect.max - Vec2::new(2.0, 16.0),
        );
        // The device catalog's own drawing first, then the I/O-Check picture, then Studio's.
        let file = iocheck_file(model, head).filter(|_| drawing.is_none());
        let texture = file.and_then(|f| self.texture(ui.ctx(), &f));
        let painter = painter.clone();
        if let (Some(d), Some(scale)) = (real, scale) {
            let origin = Pos2::new(rect.min.x - (d.body().0 - d.x) * scale, rect.min.y + 16.0);
            paint_drawing(&painter, origin, scale, d);
        } else if let Some(drawing) = &drawing {
            let (origin, scale) = fit_drawing(area, drawing);
            paint_drawing(&painter, origin, scale, drawing);
        } else if let Some(texture) = texture {
            let size = texture.resolution_vec2();
            let scale = (area.width() / size.x).min(area.height() / size.y);
            painter.image(
                texture.id(),
                Rect::from_center_size(area.center(), size * scale),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            let body = Color32::from_gray(if ui.visuals().dark_mode { 70 } else { 214 });
            painter.rect_filled(area, 3.0, body);
            let colour = if head {
                Color32::from_rgb(60, 120, 60)
            } else {
                kind_colour(model)
            };
            painter.rect_filled(
                Rect::from_min_size(area.min, Vec2::new(area.width(), 10.0)),
                2.0,
                colour,
            );
            let terminals = if head { 4 } else { 8 };
            for row in 0..terminals {
                let y =
                    area.min.y + 30.0 + row as f32 * ((area.height() - 44.0) / terminals as f32);
                for x in [area.min.x + 9.0, area.max.x - 9.0] {
                    painter.circle_stroke(
                        Pos2::new(x, y),
                        4.0,
                        Stroke::new(1.2_f32, Color32::from_gray(110)),
                    );
                }
            }
            if head {
                painter.rect_filled(
                    Rect::from_min_size(
                        area.min + Vec2::new(12.0, 22.0),
                        Vec2::new(area.width() - 24.0, 26.0),
                    ),
                    2.0,
                    Color32::from_gray(40),
                );
            }
        }
        // Modules at real size stand together without a frame until hovered or selected.
        if real.is_none() || selected || response.hovered() {
            painter.rect_stroke(
                rect.shrink(if real.is_some() { 0.0 } else { 1.0 }),
                3.0,
                Stroke::new(if selected { 2.0_f32 } else { 1.0 }, border),
                egui::StrokeKind::Inside,
            );
        }
        let text = ui.visuals().text_color();
        painter.text(
            rect.center_top() + Vec2::new(0.0, 8.0),
            egui::Align2::CENTER_CENTER,
            title,
            egui::FontId::proportional(10.0),
            text,
        );
        let short = io_addresses::article(model)
            .map(|a| a.split_once('-').map_or(a.clone(), |(_, n)| n.to_owned()))
            .unwrap_or_else(|| model.chars().take(6).collect());
        painter.text(
            rect.center_bottom() - Vec2::new(0.0, 8.0),
            egui::Align2::CENTER_CENTER,
            if head { model.to_owned() } else { short },
            egui::FontId::proportional(10.0),
            text,
        );
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(model)
    }
}

impl super::Studio {
    pub(super) fn device_view_ui(&mut self, ui: &mut eframe::egui::Ui) {
        use eframe::egui;
        let tr = crate::i18n::tr;
        let Some(index) = self
            .active_device
            .and_then(|id| self.instances.iter().position(|d| d.id == id))
        else {
            ui.label(tr("Velg en enhet i prosjekttreet."));
            return;
        };
        let device = self.instances[index].id;
        self.device_view_poll(index, ui.ctx());
        // The bus devices window of this device, with its runtime connection.
        if let Some(window) = self.device_view.bus_devices.as_mut().filter(|w| w.device == device) {
            // The names of station the project's couplers on this bus expect.
            window.stations = self.instances[index]
                .remote_io
                .iter()
                .filter(|c| c.fieldbus_protocol() == window.protocol)
                .map(|c| (c.station_name(), c.name.clone()))
                .collect();
            window.show(ui.ctx(), &mut self.instances[index].runtime);
            if !window.open {
                self.device_view.bus_devices = None;
            }
        }
        crate::page::header(
            ui,
            crate::icons::Icon::Io,
            tr("Enhetsvisning"),
            &self.instances[index].name,
            "",
            |_| (),
        );
        // The addresses are the Procerion runtime's process image. OpenPLC maps remote I/O
        // through its own Modbus slave devices, with other addresses.
        let procerion = self.instances[index].entry.package.id == "org.procerion.runtime";
        if !procerion {
            ui.colored_label(
                crate::theme::warning(),
                tr("Adressene i oversikten gjelder Procerion-runtimen. Denne enheten bruker en annen runtime (OpenPLC mapper fjern-I/O gjennom egne Modbus-slaver med andre adresser): bruk «I/O-konfigurasjon (OpenPLC)» for mapping, eller legg til en enhet med Procerion-runtimen. Racken, modullisten og «Les fra kobleren» virker som vanlig."),
            );
        }

        // Station picker: the controller's own modules, then the couplers.
        let mut station = *self
            .device_view
            .station
            .entry(device)
            .or_insert(Station::Local);
        if let Station::Coupler(id) = station {
            if !self.instances[index].remote_io.iter().any(|c| c.id == id) {
                station = Station::Local;
            }
        }
        let mut network = self
            .device_view
            .network
            .get(&device)
            .copied()
            .unwrap_or(false);
        let mut remove: Option<u64> = None;
        let mut undo_removal = false;
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(network, tr("Nettverk"))
                .on_hover_text(tr("PLS-en og koblerne slik de henger sammen"))
                .clicked()
            {
                network = true;
            }
            ui.separator();
            ui.label(tr("Stasjon:"));
            let local = self.instances[index].local_io.as_ref().map_or_else(
                || tr("PLS (ingen lokale moduler)").to_owned(),
                |r| format!("{} · {}", tr("PLS"), r.head),
            );
            if ui
                .selectable_label(!network && station == Station::Local, local)
                .clicked()
            {
                station = Station::Local;
                network = false;
            }
            for coupler in &self.instances[index].remote_io {
                let label = if coupler.endpoint.is_empty() {
                    format!("{} · {}", coupler.name, coupler.product())
                } else {
                    format!("{} · {}", coupler.name, coupler.endpoint)
                };
                let this = Station::Coupler(coupler.id);
                let response = ui.selectable_label(!network && station == this, label);
                if response.clicked() {
                    station = this;
                    network = false;
                }
                procerion_ui::menu::context(&response, |ui| {
                    if ui.button(tr("Fjern enheten …")).clicked() {
                        remove = Some(coupler.id);
                        procerion_ui::menu::close(ui);
                    }
                });
            }
            let mut chosen: Option<crate::io_topology::Coupler> = None;
            procerion_ui::menu::button(ui, tr("+ Enhet …"), |ui| {
                ui.weak(tr("Koblere fra enhetskatalogen"));
                let next = self.instances[index].remote_io.iter().map(|c| c.id).max().unwrap_or(0) + 1;
                for (vendor, offers) in coupler_offers(next) {
                    ui.label(egui::RichText::new(vendor).strong());
                    for offer in offers {
                        let mut button = ui.button(&offer.label);
                        if let Some(description) = &offer.description {
                            button = button.on_hover_text(description);
                        }
                        if button.clicked() {
                            chosen = Some(offer.coupler);
                            procerion_ui::menu::close(ui);
                        }
                    }
                }
                if crate::device_catalog::active().is_none() {
                    ui.weak(tr("Hent enhetskatalogen (Modulkatalog) for koblere fra andre produsenter."));
                }
            })
            .response
            .on_hover_text(tr("Legger til en kobler eller feltbussenhet fra enhetskatalogen i nettverket til enheten."));
            if let Some(coupler) = chosen {
                let id = add_described(&mut self.instances[index].remote_io, coupler, procerion);
                station = Station::Coupler(id);
                network = false;
            }
            if let Some(name) = self
                .device_view
                .removed
                .as_ref()
                .filter(|(d, _, _)| *d == device)
                .map(|(_, _, c)| c.name.clone())
            {
                if ui
                    .button(tr("Angre fjerning"))
                    .on_hover_text(crate::i18n::format("Tar {} tilbake i prosjektet.", &[&name]))
                    .clicked()
                {
                    undo_removal = true;
                }
            }
            ui.separator();
            let label = match crate::device_catalog::active() {
                Some(catalog) => format!("{} {}", tr("Modulkatalog"), catalog.version),
                None => tr("Modulkatalog").to_owned(),
            };
            if ui
                .selectable_label(self.device_view.catalog_open, label)
                .on_hover_text(tr("Flere moduler, koblere og feltenheter enn de Studio kjenner fra før, med tegninger. Hent katalogen her, eller importer produsentens beskrivelsesfil (GSDML, ESI)."))
                .clicked()
            {
                self.device_view.catalog_open = !self.device_view.catalog_open;
            }
        });
        if let Some(id) = remove {
            self.request_coupler_removal(device, id);
        }
        if undo_removal {
            self.undo_coupler_removal();
            station = self.device_view.station.get(&device).copied().unwrap_or(station);
            network = false;
        }
        self.device_view_catalog_ui(ui);
        ui.separator();

        if network {
            let profile = self.instances[index].runtime.project_settings();
            let local = self.instances[index].local_io.clone();
            let controller = NetworkBox {
                station: Station::Local,
                title: self.instances[index].name.clone(),
                subtitle: format!(
                    "{} · {}",
                    self.instances[index].entry.model.name_in(crate::i18n::code()),
                    local.as_ref().map_or(tr("PLS"), |r| r.head.as_str())
                ),
                address: endpoint_host(&profile.endpoint).to_owned(),
                modules: local
                    .map(|r| r.modules.iter().map(|m| m.model.clone()).collect())
                    .unwrap_or_default(),
                warning: false,
            };
            let runtime = &self.instances[index].runtime;
            let lines = network_lines(&self.instances[index].remote_io, |p| runtime.drives(p));
            let (clicked, adds) = egui::ScrollArea::both()
                .id_salt(("device-view-network", device))
                .show(ui, |ui| network_ui(ui, &controller, &lines))
                .inner;
            ui.weak(tr(
                "Klikk en boks for å åpne stasjonen. Koblere uten IP-adresse er merket. Hvert nettverk har sin egen linje fra PLS-en.",
            ));
            // Buses whose devices are named over the bus (PROFINET): find and name them.
            for line in lines.iter().filter(|l| self.instances[index].runtime.can_configure(&l.protocol)) {
                let label = crate::i18n::format("{}: finn og navngi enheter …", &[&crate::io_topology::bus_name(&line.protocol)]);
                if ui.button(label).on_hover_text(tr("Runtimen skanner nettverket gjennom driveren og kan gi enhetene navn og IP-adresse.")).clicked() {
                    let interface = self.device_view.bus_devices.as_ref().map(|w| w.interface.clone()).unwrap_or_else(|| "br0".into());
                    self.device_view.bus_devices = Some(crate::bus_devices::BusDevices::new(device, &line.protocol, &interface));
                }
            }
            if let Some(clicked) = clicked {
                station = clicked;
                network = false;
            }
            // "+ Device…" on a line: the catalog's devices for that network.
            let next = self.instances[index].remote_io.iter().map(|c| c.id).max().unwrap_or(0) + 1;
            let mut chosen: Option<crate::io_topology::Coupler> = None;
            for (protocol, response) in adds {
                egui::Popup::from_toggle_button_response(&response).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                    ui.set_min_width(260.0);
                    let mut any = false;
                    for (vendor, offers) in coupler_offers(next) {
                        let offers: Vec<Offer> = offers.into_iter().filter(|o| o.coupler.protocol == protocol).collect();
                        if offers.is_empty() {
                            continue;
                        }
                        any = true;
                        ui.label(egui::RichText::new(vendor).strong());
                        for offer in offers {
                            let mut button = ui.button(&offer.label);
                            if let Some(description) = &offer.description {
                                button = button.on_hover_text(description);
                            }
                            if button.clicked() {
                                chosen = Some(offer.coupler);
                                egui::Popup::close_all(ui.ctx());
                            }
                        }
                    }
                    if !any {
                        ui.weak(tr("Enhetskatalogen har ingen enheter for dette nettverket. Hent katalogen (Modulkatalog)."));
                    }
                });
            }
            if let Some(coupler) = chosen {
                let id = add_described(&mut self.instances[index].remote_io, coupler, procerion);
                station = Station::Coupler(id);
                network = false;
            }
            self.device_view.station.insert(device, station);
            self.device_view.network.insert(device, network);
            self.device_view_message(ui);
            return;
        }
        self.device_view.station.insert(device, station);
        self.device_view.network.insert(device, network);

        // Station header and module list.
        let (modules, overrides) = match station {
            Station::Local => {
                let Some(rack) = self.instances[index].local_io.clone() else {
                    if crate::page::empty(
                        ui,
                        crate::icons::Icon::Io,
                        tr("Ingen lokale moduler"),
                        tr("Har PLS-en egne I/O-moduler (for eksempel en WAGO PFC200 med K-bus), legg dem inn her. Runtimen leser dem direkte."),
                        Some(tr("Legg til lokale moduler (K-bus)")),
                    ) {
                        self.instances[index].local_io = Some(LocalRack {
                            head: "750-8212".into(),
                            ..Default::default()
                        });
                    }
                    self.device_view_kbus(ui, index);
                    self.device_view_message(ui);
                    return;
                };
                ui.horizontal(|ui| {
                    ui.label(tr("Kontroller:"));
                    let mut head = rack.head.clone();
                    if ui
                        .add(crate::theme::field(&mut head).desired_width(132.0))
                        .changed()
                        && !head.trim().is_empty()
                    {
                        if let Some(rack) = &mut self.instances[index].local_io {
                            rack.head = head;
                        }
                    }
                    ui.weak(tr("Runtime-oppsett:"));
                    ui.monospace("\"io\": {\"kind\": \"kbus\"}");
                });
                self.device_view_kbus(ui, index);
                let rack = self.instances[index].local_io.clone().unwrap_or(rack);
                (rack.modules.clone(), rack.overrides())
            }
            Station::Coupler(id) => {
                let Some(coupler) = self.instances[index]
                    .remote_io
                    .iter()
                    .find(|c| c.id == id)
                    .cloned()
                else {
                    return;
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr("Navn:"));
                    let mut name = coupler.name.clone();
                    if ui
                        .add(crate::theme::field(&mut name).desired_width(162.0))
                        .changed()
                        && crate::add_device::valid_name(&name, &[]).is_ok()
                    {
                        if let Some(c) = self.instances[index]
                            .remote_io
                            .iter_mut()
                            .find(|c| c.id == id)
                        {
                            c.name = name;
                        }
                    }
                    if ui
                        .button(tr("Fjern …"))
                        .on_hover_text(tr("Fjerner enheten fra prosjektet (spør først)."))
                        .clicked()
                    {
                        self.request_coupler_removal(device, id);
                    }
                    if coupler.is_rtu() {
                        self.serial_line_ui(ui, index, id, &coupler);
                        return;
                    }
                    if coupler.is_bacnet() {
                        self.bacnet_address_ui(ui, index, id, &coupler);
                        return;
                    }
                    if coupler.is_eip() {
                        self.eip_address_ui(ui, index, id, &coupler);
                        return;
                    }
                    if !coupler.is_modbus() {
                        // The PLC's network interface the line is on; the driver sends there.
                        ui.label(tr("Nettverksgrensesnitt"));
                        let mut interface = coupler.endpoint.clone();
                        let response = ui.add(
                            crate::theme::field(&mut interface)
                                .hint_text(crate::theme::hint("eth1"))
                                .desired_width(102.0),
                        )
                        .on_hover_text(tr("Nettverkskortet på PLS-en som EtherCAT-linjen er koblet til. Det må være et eget kort, ikke det PLS-en bruker til nettverket sitt."));
                        if response.changed() && crate::io_topology::valid_interface(&interface) {
                            if let Some(c) = self.instances[index].remote_io.iter_mut().find(|c| c.id == id) {
                                c.endpoint = interface;
                            }
                        }
                        ui.weak(format!("{} · {}", coupler.product(), coupler.network_name()));
                        return;
                    }
                    ui.label(tr("IP:port"));
                    let text = self
                        .device_view
                        .endpoints
                        .entry(id)
                        .or_insert_with(|| coupler.endpoint.clone());
                    let response = ui.add(
                        crate::theme::field(text)
                            .hint_text(crate::theme::hint("192.168.1.10:502"))
                            .desired_width(162.0),
                    );
                    let valid = text.is_empty() || text.parse::<std::net::SocketAddr>().is_ok();
                    if response.changed() && valid {
                        let value = text.clone();
                        if let Some(c) = self.instances[index]
                            .remote_io
                            .iter_mut()
                            .find(|c| c.id == id)
                        {
                            c.endpoint = value;
                        }
                    }
                    if !valid {
                        ui.colored_label(
                            crate::theme::warning(),
                            tr("IP:port med tall, for eksempel 192.168.1.10:502"),
                        );
                    }
                    ui.label(tr("Unit"));
                    let mut unit = coupler.unit;
                    if ui
                        .add(egui::DragValue::new(&mut unit).range(1..=247))
                        .changed()
                    {
                        if let Some(c) = self.instances[index]
                            .remote_io
                            .iter_mut()
                            .find(|c| c.id == id)
                        {
                            c.unit = unit;
                        }
                    }
                });
                let profinet = coupler.fieldbus_protocol() == "profinet";
                if profinet {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Stasjonsnavn"));
                        ui.monospace(coupler.station_name());
                        ui.weak(tr("(navnet over med små bokstaver; gi enheten dette navnet med «PROFINET: finn og navngi enheter …» i nettverksvisningen)"));
                    });
                }
                if procerion {
                    // Where the coupler's data goes in the runtime's process image; a PROFINET
                    // coupler's from a multiple of 4 (its floating-point values).
                    // A field device's from a multiple of 8 (its 64-bit values).
                    let step = if crate::field_points::points(&coupler).is_some() {
                        8
                    } else if profinet {
                        4
                    } else {
                        2
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Adresseområde fra byte"));
                        let (mut input, mut output) = (coupler.input_offset, coupler.output_offset);
                        let a = ui
                            .add(egui::DragValue::new(&mut input).range(0..=64_000).speed(step as f64))
                            .on_hover_text(tr("Inngangene: %IB fra denne byten"))
                            .changed();
                        ui.label("/");
                        let b = ui
                            .add(egui::DragValue::new(&mut output).range(0..=64_000).speed(step as f64))
                            .on_hover_text(tr("Utgangene: %QB fra denne byten"))
                            .changed();
                        if a || b {
                            self.device_view
                                .moved_from
                                .entry((device, id))
                                .or_insert((coupler.input_offset, coupler.output_offset));
                            if let Some(c) =
                                self.instances[index].remote_io.iter_mut().find(|c| c.id == id)
                            {
                                c.input_offset = (input + step / 2) / step * step;
                                c.output_offset = (output + step / 2) / step * step;
                            }
                        }
                        if coupler.input_offset == 0 && coupler.output_offset == 0 {
                            let at = next_offset(&self.instances[index].remote_io);
                            if ui
                                .button(format!("{} {at}", tr("Gi eget område fra byte")))
                                .on_hover_text(tr("Kobleren får egne adresser etter PLS-ens egne moduler og de andre koblerne, og følger programpakken ved deploy. Deklarasjoner i Main med de gamle adressene må settes inn på nytt."))
                                .clicked()
                            {
                                self.device_view
                                    .moved_from
                                    .entry((device, id))
                                    .or_insert((0, 0));
                                if let Some(c) =
                                    self.instances[index].remote_io.iter_mut().find(|c| c.id == id)
                                {
                                    c.input_offset = at;
                                    c.output_offset = at;
                                }
                            }
                        }
                    });
                    if profinet && (coupler.input_offset == 0 || coupler.output_offset == 0) {
                        ui.colored_label(
                            crate::theme::warning(),
                            tr("En PROFINET-kobler trenger eget adresseområde; runtimen utveksler dataene gjennom PROFINET-driveren."),
                        );
                    } else if coupler.input_offset == 0 && coupler.output_offset == 0 {
                        ui.colored_label(
                            crate::theme::warning(),
                            tr("Område 0: kobleren er runtimens egen I/O-kilde og deler adresser med PLS-ens egne moduler. Den følger ikke programpakken; runtime.json må ha oppsettet under. Gi den eget område for å bruke den sammen med K-bus."),
                        );
                        ui.horizontal_wrapped(|ui| {
                            let io = io_addresses::runtime_io(&coupler);
                            ui.weak(tr("Runtime-oppsett:"));
                            ui.monospace(&io);
                            if ui.small_button(tr("Kopier")).clicked() {
                                ui.ctx().copy_text(io);
                            }
                        });
                    } else if needs_fieldbus(&self.instances[index].remote_io) {
                        ui.weak(tr(
                            "Kobleren følger programpakken ved deploy (fieldbus.json, runtime v0.10.0).",
                        ));
                    } else {
                        ui.weak(tr(
                            "Kobleren følger programpakken ved deploy (io.json, runtime v0.6.0; fieldbus.json til runtime v0.10.0 eller nyere).",
                        ));
                    }
                    self.device_view_relocation(ui, index, id);
                    if let Some(Err(error)) = fieldbus_sources(
                        &self.instances[index].remote_io,
                        self.instances[index].local_io.as_ref(),
                    ) {
                        ui.colored_label(crate::theme::warning(), error);
                    }
                    let runtime = &self.instances[index].runtime;
                    if let Some(missing) = runtime.missing_fieldbus(&self.instances[index].remote_io) {
                        ui.colored_label(
                            crate::theme::warning(),
                            crate::i18n::format("Den tilkoblede runtimen har ingen driver for {}. Installer enhetspakken med bussdriveren før opplasting.", &[&missing]),
                        );
                    }
                }
                let overrides = self
                    .device_view
                    .overrides
                    .get(&(device, id))
                    .cloned()
                    .unwrap_or_default();
                (coupler.modules.clone(), overrides)
            }
        };
        let (input_offset, output_offset) = match station {
            Station::Coupler(id) => self.instances[index]
                .remote_io
                .iter()
                .find(|c| c.id == id)
                .map_or((0, 0), |c| (c.input_offset, c.output_offset)),
            Station::Local => (0, 0),
        };
        let station_packing = match station {
            Station::Coupler(id) => packing(self.instances[index].remote_io.iter().find(|c| c.id == id)),
            Station::Local => None,
        };
        let name_prefix = prefix(station);
        let (layout, mut items) = items_at_packed(
            station_packing.as_deref(),
            &modules,
            &overrides,
            input_offset,
            output_offset,
        );
        // A field device (F1): its points are the rows, it has no modules.
        let field_device = match station {
            Station::Coupler(id) => self.instances[index]
                .remote_io
                .iter()
                .find(|c| c.id == id)
                .and_then(|c| crate::field_points::points(c).map(|points| (c.product(), points))),
            Station::Local => None,
        };
        // An EtherNet/IP adapter (F3): its assemblies are the rows.
        let eip_device = match station {
            Station::Coupler(id) => self.instances[index]
                .remote_io
                .iter()
                .find(|c| c.id == id && c.is_eip())
                .cloned(),
            Station::Local => None,
        };
        if let Some(coupler) = &eip_device {
            items = crate::eip_view::items(coupler, input_offset, output_offset);
        }
        let mut skipped_points = Vec::new();
        if let Some((product, points)) = &field_device {
            let (laid, skipped) = crate::field_points::layout(points);
            items = crate::field_points::items(&laid, product, input_offset, output_offset);
            skipped_points = skipped;
        }
        let key = (device, station);
        let mut selected = self.device_view.selected.get(&key).copied().unwrap_or(0);
        // The view's keys (Delete, Ctrl+Z, Ctrl+Y) while the pointer is over it and no text
        // field has the keyboard.
        let keys = ui.rect_contains_pointer(ui.max_rect()) && !ui.ctx().egui_wants_keyboard_input();

        if let (Some((product, points)), Station::Coupler(id)) = (&field_device, station) {
            self.field_device_ui(ui, index, device, id, product, points, &skipped_points);
        }
        if let Some(coupler) = &eip_device {
            self.eip_device_ui(ui, index, device, coupler);
        }
        if let Station::Coupler(id) = station {
            let ethercat = self.instances[index]
                .remote_io
                .iter()
                .find(|c| c.id == id && c.fieldbus_protocol() == "ethercat")
                .cloned();
            if let Some(coupler) = ethercat {
                self.esi_ui(ui, device, &coupler);
            }
        }
        // Toolbar: read from the device, add, move, remove.
        ui.horizontal_wrapped(|ui| {
            if field_device.is_some() || eip_device.is_some() {
                return;
            }
            if let Station::Coupler(id) = station {
                let this = self.instances[index].remote_io.iter().find(|c| c.id == id).cloned();
                // The registers from the coupler's description: any Modbus coupler with a
                // process image can be read directly.
                let registers = this
                    .as_ref()
                    .filter(|c| c.is_modbus())
                    .and_then(|c| io_addresses::CouplerRegisters::from_communication(&communication(c)));
                let endpoint = this
                    .as_ref()
                    .map(|c| (c.endpoint.clone(), c.unit))
                    .unwrap_or_default();
                let busy = self.device_view.reading.is_some();
                if ui
                    .add_enabled(registers.is_some() && !busy && !endpoint.0.is_empty(), egui::Button::new(tr("Les fra kobleren")))
                    .on_disabled_hover_text(tr("Direkte lesing trenger IP-adressen og en Modbus-kobler med prosessbilde i enhetsbeskrivelsen; les gjennom runtimen for andre koblere."))
                    .on_hover_text(tr("Leser modullisten (0x2030) og størrelsene (0x1022–0x1025) kobleren melder og sammenligner med prosjektet. Bare lesing."))
                    .clicked()
                {
                    let (sender, receiver) = mpsc::channel();
                    std::thread::spawn(move || {
                        let registers = registers.unwrap_or_default();
                        let _ = sender.send(io_addresses::read_coupler(&endpoint.0, endpoint.1, &registers));
                    });
                    self.device_view.reading = Some((key, receiver));
                }
                if busy {
                    ui.spinner();
                }
                if self.instances[index].entry.package.id == "org.procerion.runtime" {
                    let connected = self.instances[index].runtime.connected();
                    let pending = self.device_view.coupler_pending.is_some_and(|(k, _)| k == key);
                    let scan = this.as_ref().and_then(scan_request);
                    let scans = scan
                        .as_ref()
                        .is_some_and(|r| self.instances[index].runtime.can_scan(&r.protocol));
                    if ui
                        .add_enabled(connected && !pending, egui::Button::new(tr("Les gjennom runtimen")))
                        .on_hover_text(if scans {
                            tr("Runtimen skanner kobleren (bus.scan): modullisten og størrelsene etter enhetsbeskrivelsen, og sammenligner med prosjektet. Virker også når PC-en ikke når kobleren. Bare lesing.")
                        } else {
                            tr("Henter modullisten runtimen leste fra kobleren (0x2030) da den koblet til, og sammenligner med prosjektet. Virker også når PC-en ikke når kobleren. Bare lesing.")
                        })
                        .on_disabled_hover_text(tr("Koble til runtimen først (Tilkobling)."))
                        .clicked()
                    {
                        if scans {
                            if let Some(request) = scan {
                                self.instances[index].runtime.scan(request);
                                self.device_view.coupler_pending = Some((key, std::time::Instant::now()));
                            }
                        } else if self.instances[index].runtime.refresh_status() {
                            self.device_view.coupler_pending = Some((key, std::time::Instant::now()));
                        } else {
                            self.device_view.message = tr("Runtimen er opptatt. Prøv igjen om litt.").into();
                        }
                    }
                    if pending {
                        ui.spinner();
                    }
                }
            }
            ui.separator();
            let station_head = self.station_head(index, station);
            // With a catalog: the modules that fit on the head's backplane, with names.
            // Without one (or a head it does not know): the known articles.
            let catalog = crate::device_catalog::active();
            let fitting: Option<Vec<(String, String)>> = catalog.as_ref().and_then(|c| {
                let head = c.find(&station_head)?;
                Some(
                    c.modules_for(head)
                        .into_iter()
                        .map(|e| (e.article.clone(), format!("{} · {}", e.article, e.name)))
                        .collect(),
                )
            });
            let articles = fitting.unwrap_or_else(|| {
                ARTICLES.iter().map(|a| ((*a).to_owned(), (*a).to_owned())).collect()
            });
            if self.device_view.add_head != station_head {
                // A WAGO module is no suggestion for a Beckhoff head, and the other way round.
                self.device_view.add_head = station_head.clone();
                self.device_view.add_model = articles.first().map_or_else(String::new, |(a, _)| a.clone());
            }
            let add = &mut self.device_view.add_model;
            egui::ComboBox::from_id_salt(("device-view-add", device))
                .selected_text(add.clone())
                .width(110.0)
                .show_ui(ui, |ui| {
                    for (article, label) in articles {
                        ui.selectable_value(add, article, label);
                    }
                });
            ui.add(crate::theme::field(add).desired_width(102.0))
                .on_hover_text(tr("Artikkelnummer. Moduler Studio ikke kjenner får et felt for størrelsen."));
            let model = add.trim().to_owned();
            // A change from the toolbar: what it does to the list, which old position each new
            // position holds (for the addresses and the sizes of unknown modules), and what to
            // tell the user.
            let mut sorted = modules.clone();
            sorted.sort_by_key(|m| m.slot);
            let count = sorted.len();
            let mut change: Option<(ModuleEdit, Vec<Option<usize>>, String)> = None;
            let pressed = |ui: &egui::Ui, modifiers: egui::Modifiers, key: egui::Key| {
                keys && ui.ctx().input_mut(|i| i.consume_key(modifiers, key))
            };
            if ui
                .button(tr("Legg til modul"))
                .on_hover_text(tr("Etter valgt modul, ellers til slutt."))
                .clicked()
                && !model.is_empty()
            {
                let at = sorted.iter().position(|m| m.slot == selected).map_or(count, |i| i + 1);
                let what = crate::i18n::format("La til {} på plass {}.", &[&model, &(at + 1).to_string()]);
                let mapping = (0..=count).map(|j| match j.cmp(&at) {
                    std::cmp::Ordering::Less => Some(j),
                    std::cmp::Ordering::Equal => None,
                    std::cmp::Ordering::Greater => Some(j - 1),
                }).collect();
                let new = model.clone();
                change = Some((Box::new(move |list: &mut Vec<Module>| {
                    list.sort_by_key(|m| m.slot);
                    list.insert(at.min(list.len()), module(0, &new));
                    renumber(list);
                }), mapping, what));
                selected = at as u16 + 1;
            }
            let position = sorted.iter().position(|m| m.slot == selected);
            let swap = |i: usize, k: usize| {
                let mapping: Vec<Option<usize>> = (0..count).map(|j| Some(if j == i { k } else if j == k { i } else { j })).collect();
                let what = crate::i18n::format("Flyttet {} til plass {}.", &[&sorted[i].model, &(k + 1).to_string()]);
                let edit: ModuleEdit = Box::new(move |list: &mut Vec<Module>| {
                    list.sort_by_key(|m| m.slot);
                    list.swap(i, k);
                    renumber(list);
                });
                (edit, mapping, what)
            };
            if ui.add_enabled(position.is_some_and(|i| i > 0), egui::Button::new("◀")).on_hover_text(tr("Flytt valgt modul til venstre")).clicked() {
                let i = position.unwrap_or(0);
                change = Some(swap(i, i - 1));
                selected -= 1;
            }
            if ui.add_enabled(position.is_some_and(|i| i + 1 < count), egui::Button::new("▶")).on_hover_text(tr("Flytt valgt modul til høyre")).clicked() {
                let i = position.unwrap_or(0);
                change = Some(swap(i, i + 1));
                selected += 1;
            }
            let remove = ui
                .add_enabled(position.is_some(), egui::Button::new(tr("Fjern modul")))
                .on_hover_text(tr("Fjerner valgt modul (Delete). Ctrl+Z angrer."))
                .clicked()
                || (position.is_some() && pressed(ui, egui::Modifiers::NONE, egui::Key::Delete));
            if let (true, Some(i)) = (remove, position) {
                let what = crate::i18n::format("Fjernet {} fra plass {}.", &[&sorted[i].model, &(i + 1).to_string()]);
                let mapping = (0..count - 1).map(|j| Some(if j < i { j } else { j + 1 })).collect();
                change = Some((Box::new(move |list: &mut Vec<Module>| {
                    list.sort_by_key(|m| m.slot);
                    list.remove(i);
                    renumber(list);
                }), mapping, what));
                selected = if i + 1 < count { i as u16 + 1 } else { i as u16 };
            }
            // The submodule of a PROFINET module that offers several (750-430 as 1, 2 or 4 bytes).
            if let (Some(i), Some(communication), None) = (position, station_packing.as_deref(), change.as_ref()) {
                let choices = io_addresses::profinet_choices(communication, &sorted[i].model);
                if !choices.is_empty() {
                    let current = sorted[i].submodule.clone();
                    let is_current = |c: &io_addresses::ProfinetChoice| {
                        if current.is_empty() { c.preset } else { c.ident.eq_ignore_ascii_case(&current) }
                    };
                    let text = |c: &io_addresses::ProfinetChoice| {
                        crate::i18n::format("{} · {} byte inn, {} byte ut", &[&c.name, &c.input.to_string(), &c.output.to_string()])
                    };
                    let shown = choices.iter().find(|c| is_current(c)).map_or_else(|| current.clone(), text);
                    let mut picked = None;
                    ui.label(tr("Submodul"));
                    egui::ComboBox::from_id_salt(("device-view-submodule", device, sorted[i].slot))
                        .selected_text(shown)
                        .width(220.0)
                        .show_ui(ui, |ui| {
                            for c in &choices {
                                let mut label = text(c);
                                if c.preset {
                                    label = format!("{label} ({})", tr("forvalgt"));
                                }
                                if ui.selectable_label(is_current(c), label).clicked() && !is_current(c) {
                                    picked = Some((if c.preset { String::new() } else { c.ident.clone() }, c.name.clone()));
                                }
                            }
                        })
                        .response
                        .on_hover_text(tr("Hvilken datamengde modulen sender og tar over PROFINET. Adressene etter modulen kan flytte seg."));
                    if let Some((ident, name)) = picked {
                        let what = crate::i18n::format("Plass {} ({}) bruker nå {}.", &[&(i + 1).to_string(), &sorted[i].model, &name]);
                        // The settings the new submodule has too are kept.
                        let records = crate::profinet_parameters::module_records(communication, &sorted[i].model, &ident);
                        let kept: Vec<crate::io_topology::Parameter> = sorted[i]
                            .parameters
                            .iter()
                            .filter(|p| records.iter().any(|r| r.fields.iter().any(|f| f.is(r, p) && f.allows(p.value))))
                            .cloned()
                            .collect();
                        change = Some((Box::new(move |list: &mut Vec<Module>| {
                            list.sort_by_key(|m| m.slot);
                            if let Some(m) = list.get_mut(i) {
                                m.parameters = kept;
                                m.submodule = ident;
                            }
                        }), (0..count).map(Some).collect(), what));
                    }
                }
            }
            // The parameters of the selected PROFINET module, and of the coupler itself.
            if let (Station::Coupler(_), Some(communication)) = (station, station_packing.as_deref()) {
                if let Some(i) = position {
                    let records = crate::profinet_parameters::module_records(communication, &sorted[i].model, &sorted[i].submodule);
                    if !records.is_empty() {
                        let set = sorted[i].parameters.len();
                        let label = if set == 0 { tr("Parametre …").to_owned() } else { crate::i18n::format("Parametre ({}) …", &[&set.to_string()]) };
                        if ui.button(label).on_hover_text(tr("Innstillingene modulen får når runtimen starter forbindelsen (kanaldiagnose, måleområde, filter …).")).clicked() {
                            self.device_view.parameters = Some((device, station, sorted[i].slot));
                        }
                    }
                }
                if !crate::profinet_parameters::head_records(communication).is_empty()
                    && ui.button(tr("Koblerparametre …")).on_hover_text(tr("Innstillingene til kobleren selv, f.eks. hva utgangene gjør når forbindelsen brytes.")).clicked()
                {
                    self.device_view.parameters = Some((device, station, 0));
                }
            }
            // Undo and redo of the toolbar's changes, per station.
            let undo_what = self.device_view.undo.get(&key).and_then(|u| u.last()).map(|s| s.what.clone());
            let redo_what = self.device_view.redo.get(&key).and_then(|u| u.last()).map(|s| s.what.clone());
            let undo = ui.add_enabled(undo_what.is_some(), egui::Button::new(tr("Angre")))
                .on_hover_text(undo_what.as_deref().map_or_else(|| tr("Ingenting å angre").to_owned(), |w| format!("{w} (Ctrl+Z)")))
                .clicked()
                || (undo_what.is_some() && pressed(ui, egui::Modifiers::COMMAND, egui::Key::Z));
            let redo = ui.add_enabled(redo_what.is_some(), egui::Button::new(tr("Gjør om")))
                .on_hover_text(redo_what.as_deref().map_or_else(|| tr("Ingenting å gjøre om").to_owned(), |w| format!("{w} (Ctrl+Y)")))
                .clicked()
                || (redo_what.is_some()
                    && (pressed(ui, egui::Modifiers::COMMAND, egui::Key::Y)
                        || pressed(ui, egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z)));
            if change.is_none() && (undo || redo) {
                let from = if undo { &mut self.device_view.undo } else { &mut self.device_view.redo };
                if let Some(snapshot) = from.get_mut(&key).and_then(Vec::pop) {
                    let what = snapshot.what.clone();
                    let current = self.rack_snapshot(index, station, selected, what.clone());
                    let to = if undo { &mut self.device_view.redo } else { &mut self.device_view.undo };
                    to.entry(key).or_default().push(current);
                    selected = snapshot.selected;
                    self.rack_restore(index, station, snapshot);
                    self.device_view.message = crate::i18n::format(if undo { "Angret: {}" } else { "Gjort om: {}" }, &[&what]);
                }
            }
            if let Some((change, mapping, what)) = change {
                let before = station_layout(station_packing.as_deref(), &sorted, &overrides);
                let was_selected = self.device_view.selected.get(&key).copied().unwrap_or(0);
                let snapshot = self.rack_snapshot(index, station, was_selected, what.clone());
                let undo = self.device_view.undo.entry(key).or_default();
                undo.push(snapshot);
                if undo.len() > UNDO_STEPS {
                    undo.remove(0);
                }
                self.device_view.redo.remove(&key);
                // Sizes entered for unknown modules follow their modules to the new slots.
                let new_overrides: Overrides = mapping
                    .iter()
                    .enumerate()
                    .filter_map(|(j, i)| Some((j as u16 + 1, *overrides.get(&sorted[(*i)?].slot)?)))
                    .collect();
                let mut after_modules = Vec::new();
                match station {
                    Station::Local => {
                        if let Some(rack) = &mut self.instances[index].local_io {
                            change(&mut rack.modules);
                            rack.sizes = sizes_of(&new_overrides);
                            after_modules = rack.modules.clone();
                        }
                    }
                    Station::Coupler(id) => {
                        if let Some(c) = self.instances[index].remote_io.iter_mut().find(|c| c.id == id) {
                            change(&mut c.modules);
                            after_modules = c.modules.clone();
                        }
                        if new_overrides.is_empty() {
                            self.device_view.overrides.remove(&(device, id));
                        } else {
                            self.device_view.overrides.insert((device, id), new_overrides.clone());
                        }
                    }
                }
                let after = station_layout(station_packing.as_deref(), &after_modules, &new_overrides);
                let changed = moved_addresses(&before, &after, &mapping, &sorted);
                let mut message = what;
                if changed > 0 {
                    message.push(' ');
                    if changed == 1 {
                        message.push_str(tr("1 modul fikk ny adresse."));
                    } else {
                        message.push_str(&crate::i18n::format("{} moduler fikk nye adresser.", &[&changed.to_string()]));
                    }
                }
                message.push(' ');
                message.push_str(tr("Ctrl+Z angrer."));
                self.device_view.message = message;
            }
            if station == Station::Local
                && modules.is_empty()
                && ui.button(tr("Fjern lokale moduler")).clicked()
            {
                self.instances[index].local_io = None;
            }
        });
        self.device_view_parameters(ui.ctx(), index, station);

        // The module list through the runtime, once the status has come.
        if let Some((k, at)) = self.device_view.coupler_pending {
            if k == key {
                if at.elapsed() > std::time::Duration::from_millis(150)
                    && !self.instances[index].runtime.busy()
                {
                    self.device_view.coupler_pending = None;
                    let scanned = self.instances[index].runtime.take_scan();
                    let runtime = &self.instances[index].runtime;
                    let mut failed = false;
                    let reading = match scanned {
                        Some(Err(error)) => {
                            self.device_view.message = format!("{} {error}", tr("Skanningen gjennom runtimen feilet:"));
                            failed = true;
                            None
                        }
                        Some(Ok(result)) if profinet_reading(&result).is_some() => {
                            if let Some(reported) = profinet_reading(&result) {
                                self.device_view.profinet_reported.insert(key, reported);
                            }
                            failed = true;
                            None
                        }
                        Some(Ok(result)) if result.protocol == "ethernetip" => {
                            // A ListIdentity: the adapters found, to take one's address and key.
                            if let Station::Coupler(id) = station {
                                self.device_view.message = crate::i18n::format(
                                    "EtherNet/IP: {} adaptere svarte.",
                                    &[&result.devices.len().to_string()],
                                );
                                self.device_view.bacnet_found.insert((device, id), result.devices);
                            }
                            failed = true;
                            None
                        }
                        Some(Ok(result)) if result.protocol == "bacnet" => {
                            // A Who-Is: the devices found, to take one's address and instance.
                            if let Station::Coupler(id) = station {
                                self.device_view.message = crate::i18n::format(
                                    "BACnet: {} enheter svarte.",
                                    &[&result.devices.len().to_string()],
                                );
                                self.device_view.bacnet_found.insert((device, id), result.devices);
                            }
                            failed = true;
                            None
                        }
                        Some(Ok(result)) if result.protocol != "modbus" => {
                            // A fieldbus line: what was found, named from the catalog.
                            self.device_view.message = describe_scan(&result);
                            failed = true;
                            None
                        }
                        Some(Ok(result)) => scanned_reading(&result),
                        None => self.instances[index]
                            .remote_io
                            .iter()
                            .find(|c| Station::Coupler(c.id) == station)
                            .and_then(|c| {
                                runtime_bus_for(runtime.io_modules(), runtime.remote_io_modules(), c)
                            })
                            .and_then(coupler_reading),
                    };
                    match reading {
                        Some(reading) => self.device_view_reported(index, key, reading, true),
                        None if failed => {}
                        None => {
                            self.device_view.message = tr("Runtimen meldte ingen modulliste for denne kobleren. Runtimen må være v0.7.0 eller nyere med adapter v0.4.4, kobleren må ha svart, og adressen må være den samme som i runtimen.").into();
                        }
                    }
                } else {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }

        // What the coupler reported.
        if let Some((reading, text)) = self.device_view.reported.get(&key).cloned() {
            let (reported, differences) = if reading.identified.is_empty() {
                io_addresses::from_coupler(&reading.modules, &modules)
            } else {
                io_addresses::from_identifiers(&reading.identified, &modules, &overrides)
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(&text);
                if differences.is_empty() {
                    ui.colored_label(crate::theme::success(), tr("Modullisten stemmer med kobleren."));
                } else if let Station::Coupler(id) = station {
                    if ui
                        .button(tr("Bruk kobleren sin modulliste"))
                        .on_hover_text(tr("Erstatter modulene i prosjektet med dem kobleren melder. Moduler som passer, beholdes."))
                        .clicked()
                    {
                        if let Some(c) = self.instances[index].remote_io.iter_mut().find(|c| c.id == id) {
                            c.modules = reported;
                        }
                    }
                }
                if ui
                    .small_button("×")
                    .on_hover_text(tr("Skjul modullisten fra kobleren"))
                    .clicked()
                {
                    self.device_view.reported.remove(&key);
                }
            });
            for line in differences {
                ui.colored_label(crate::theme::warning(), line);
            }
        }

        // What a PROFINET coupler reported through the runtime.
        if let (Some((reported, text)), Station::Coupler(id)) =
            (self.device_view.profinet_reported.get(&key).cloned(), station)
        {
            let communication = station_packing.clone().unwrap_or_default();
            let (list, differences) = profinet_compare(&reported, &modules, &communication);
            ui.horizontal_wrapped(|ui| {
                ui.label(&text);
                if differences.is_empty() {
                    ui.colored_label(crate::theme::success(), tr("Modullisten stemmer med kobleren."));
                } else if ui
                    .button(tr("Bruk kobleren sin modulliste"))
                    .on_hover_text(tr("Erstatter modulene i prosjektet med dem kobleren melder. Moduler som passer, beholdes."))
                    .clicked()
                {
                    if let Some(c) = self.instances[index].remote_io.iter_mut().find(|c| c.id == id) {
                        c.modules = list;
                    }
                }
                if ui
                    .small_button("×")
                    .on_hover_text(tr("Skjul modullisten fra kobleren"))
                    .clicked()
                {
                    self.device_view.profinet_reported.remove(&key);
                }
            });
            for line in differences {
                ui.colored_label(crate::theme::warning(), line);
            }
        }

        // The rack.
        egui::ScrollArea::horizontal()
            .id_salt(("device-view-rack", device))
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 1.0;
                    let head = self.station_head(index, station);
                    if self
                        .device_view
                        .card(ui, &head, "", true, selected == 0)
                        .clicked()
                    {
                        selected = 0;
                    }
                    let mut sorted = modules.clone();
                    sorted.sort_by_key(|m| m.slot);
                    for m in &sorted {
                        if self
                            .device_view
                            .card(ui, &m.model, &m.slot.to_string(), false, selected == m.slot)
                            .clicked()
                        {
                            selected = m.slot;
                        }
                    }
                });
            });
        self.device_view.selected.insert(key, selected);
        // The selected module or head as the catalog describes it, with its buses, and a
        // warning when a module does not fit on the head's backplane.
        let station_head = self.station_head(index, station);
        let selected_model = if selected == 0 {
            Some(station_head.clone())
        } else {
            modules
                .iter()
                .find(|m| m.slot == selected)
                .map(|m| m.model.clone())
        };
        if let (Some(catalog), Some(model)) = (crate::device_catalog::active(), selected_model) {
            if let Some(entry) = catalog.find(&model) {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!("{} · {}", entry.article, entry.name));
                    if let Some(text) = entry.description() {
                        ui.label(text);
                    }
                    if let Some(source) = &entry.source {
                        ui.weak(format!("({}: {source})", tr("Kilde")));
                    }
                });
                let buses: Vec<String> = entry
                    .ports
                    .iter()
                    .filter_map(|p| catalog.buses.get(&p.bus))
                    .map(|b| format!("{}: {}", b.name, b.description().unwrap_or("")))
                    .collect();
                ui.weak(format!(
                    "{} {}",
                    tr("Busser:"),
                    catalog.port_names(entry).join(", ")
                ))
                .on_hover_text(buses.join(
                    "

",
                ));
                if selected != 0 {
                    if let Some(head) = catalog.find(&station_head) {
                        if catalog.link(entry, head).is_none() {
                            ui.colored_label(
                                crate::theme::warning(),
                                crate::i18n::format(
                                    "{} passer ikke på bussen til {} ifølge modulkatalogen.",
                                    &[&entry.article, &head.article],
                                ),
                            );
                        }
                    }
                }
            }
        }

        // The whole selected module as one structure.
        let structurable = selected != 0
            && items
                .iter()
                .any(|i| i.slot == selected && !i.types.contains(&MapType::Bytes));
        if structurable {
            let model = modules
                .iter()
                .find(|m| m.slot == selected)
                .map_or(String::new(), |m| m.model.clone());
            let mut apply_struct = false;
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{} {selected} ({model}) {}", tr("Plass"), tr("som struktur:")));
                let name = self
                    .device_view
                    .structs
                    .entry((device, station, selected))
                    .or_insert_with(|| format!("{name_prefix}S{selected}"));
                ui.add(crate::theme::field(name).desired_width(152.0));
                ui.weak(format!(": {}", struct_type_name(&model)));
                apply_struct = ui
                    .add_enabled(procerion, egui::Button::new(tr("Sett inn som struktur")))
                    .on_hover_text(tr("Lager datatypen (DUT) for modulen hvis den mangler, og legger strukturen, hjelpevariablene på adressene og kopieringen inn i Main."))
                    .clicked();
            });
            if apply_struct {
                let name = self
                    .device_view
                    .structs
                    .get(&(device, station, selected))
                    .cloned()
                    .unwrap_or_default();
                let target = self
                    .device_view
                    .targets
                    .get(&key)
                    .cloned()
                    .unwrap_or(Target::Main);
                self.device_view.message =
                    match generate_struct(&items, selected, &name).and_then(|plan| {
                        self.device_view_write(device, &target, &plan.generated)
                            .map(|place| (plan, place))
                    }) {
                        Ok((plan, place)) => {
                            let exists = self.objects.iter().any(|o| {
                                o.owner == Some(device)
                                    && o.name.eq_ignore_ascii_case(&plan.type_name)
                            });
                            if !exists {
                                let mut object = crate::objects::Object::new(
                                    Some(device),
                                    plan.type_name.clone(),
                                    crate::objects::Kind::Dut,
                                    crate::objects::Language::St,
                                    "BOOL",
                                );
                                object.source = plan.dut.clone();
                                self.objects.push(object);
                                self.project_dirty = true;
                                self.dirty_checked = None;
                            }
                            format!(
                                "{} {}: {name} : {}{}",
                                tr("Strukturen er lagt inn i"),
                                place.unwrap_or_else(|| "Main".into()),
                                plan.type_name,
                                if exists {
                                    String::new()
                                } else {
                                    format!(" ({})", tr("ny datatype"))
                                }
                            )
                        }
                        Err(error) => error,
                    };
            }
        }

        // Unknown sizes.
        for (slot, model) in &layout.unknown {
            ui.horizontal(|ui| {
                ui.colored_label(
                    crate::theme::warning(),
                    format!(
                        "{} {slot} ({model}): {}",
                        tr("Plass"),
                        tr("ukjent størrelse – oppgi byte inn/ut:")
                    ),
                );
                let (mut i, mut o) = overrides.get(slot).copied().unwrap_or((0, 0));
                let a = ui
                    .add(egui::DragValue::new(&mut i).range(0..=256))
                    .changed();
                let b = ui
                    .add(egui::DragValue::new(&mut o).range(0..=256))
                    .changed();
                if a || b {
                    match station {
                        Station::Local => {
                            if let Some(rack) = &mut self.instances[index].local_io {
                                rack.sizes.retain(|s| s.slot != *slot);
                                rack.sizes.push(Size {
                                    slot: *slot,
                                    input_bytes: i,
                                    output_bytes: o,
                                });
                            }
                        }
                        Station::Coupler(id) => {
                            self.device_view
                                .overrides
                                .entry((device, id))
                                .or_default()
                                .insert(*slot, (i, o));
                        }
                    }
                }
            });
        }
        ui.label(crate::i18n::format("{}: {} + {} bit inn, {} + {} bit ut", &[(tr("Prosessbilde")), &(layout.input_word_bytes * 8).to_string(), &layout.input_bits.to_string(), &(layout.output_word_bytes * 8).to_string(), &layout.output_bits.to_string()]));
        ui.separator();

        // The device overview.
        let declared = self.declared_on_addresses(device);
        let gvls = self.device_gvls(device);
        let default_gvl = match station {
            Station::Local => "IO_PLS".to_owned(),
            Station::Coupler(id) => format!("IO_R{id}"),
        };
        let mut target = self
            .device_view
            .targets
            .get(&key)
            .cloned()
            .unwrap_or(Target::Main);
        let mut insert = false;
        ui.horizontal_wrapped(|ui| {
            ui.strong(tr("Enhetsoversikt"));
            ui.checkbox(&mut self.device_view.only_selected, tr("Bare valgt modul"));
            if ui.button(tr("Fyll inn standardnavn")).on_hover_text(tr("Gir alle tomme kanalrader et navn som S1_DI1 (ikke de digitale byteradene).")).clicked() {
                // A module's outputs are only left out when its inputs are mapped as a block.
                let block_slots: BTreeSet<u16> = items
                    .iter()
                    .filter(|i| i.channel == "In")
                    .filter(|i| {
                        self.device_view
                            .choices
                            .get(&(device, station, i.slot, i.channel.clone()))
                            .is_some_and(|c| c.kind == MapType::Block)
                    })
                    .map(|i| i.slot)
                    .collect();
                for item in items.iter().filter(|i| i.slot != 0) {
                    let declared_here = item.address.as_ref().is_some_and(|a| declared.contains_key(&a.to_ascii_uppercase()));
                    let choice = self
                        .device_view
                        .choices
                        .entry((device, station, item.slot, item.channel.clone()))
                        .or_insert_with(|| Choice::new(item.types[0]));
                    if choice.name.trim().is_empty() && !declared_here && !(item.channel == "Out" && block_slots.contains(&item.slot)) {
                        choice.name = format!("{name_prefix}{}", item.default_name());
                    }
                }
            }
            ui.separator();
            ui.label(tr("Sett inn i"));
            let label = match &target {
                Target::Main => "Main".to_owned(),
                Target::Gvl(name) => format!("GVL {name}"),
            };
            egui::ComboBox::from_id_salt(("device-view-target", device))
                .selected_text(label)
                .width(150.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut target, Target::Main, "Main");
                    for (_, name) in &gvls {
                        ui.selectable_value(&mut target, Target::Gvl(name.clone()), format!("GVL {name}"));
                    }
                    if !gvls.iter().any(|(_, n)| n.eq_ignore_ascii_case(&default_gvl)) {
                        ui.selectable_value(
                            &mut target,
                            Target::Gvl(default_gvl.clone()),
                            format!("{} {default_gvl}", tr("Ny GVL")),
                        );
                    }
                });
            if let Target::Gvl(name) = &mut target {
                if !gvls.iter().any(|(_, n)| n.eq_ignore_ascii_case(name)) {
                    ui.add(crate::theme::field(name).desired_width(132.0))
                        .on_hover_text(tr("Navnet på den nye GVL-en"));
                }
            }
            insert = ui
                .add_enabled(procerion, eframe::egui::Button::new(tr("Sett inn")))
                .on_hover_text(tr("Legger deklarasjonene inn i Main eller GVL-en du har valgt. Skalering, blokkall og strukturkopiering legges alltid i Main. Variabler som finnes fra før, legges ikke inn på nytt."))
                .clicked();
        });
        self.device_view.targets.insert(key, target.clone());
        let blocks: BTreeSet<u16> = self
            .device_view
            .choices
            .iter()
            .filter(|((d, s, _, _), c)| {
                *d == device
                    && *s == station
                    && c.kind == MapType::Block
                    && !c.name.trim().is_empty()
            })
            .map(|((_, _, slot, _), _)| *slot)
            .collect();
        egui::ScrollArea::vertical()
            .id_salt(("device-view-table", device))
            .show(ui, |ui| {
                egui::Grid::new(("device-view-grid", device))
                    .striped(true)
                    .num_columns(7)
                    .show(ui, |ui| {
                        for title in [crate::i18n::tr("Plass"), crate::i18n::tr("Modul"), crate::i18n::tr("Kanal"), crate::i18n::tr("Adresse"), crate::i18n::tr("Type"), crate::i18n::tr("Variabel"), ""]
                        {
                            crate::theme::column(ui, tr(title));
                        }
                        ui.end_row();
                        for item in &items {
                            if self.device_view.only_selected
                                && selected != 0
                                && item.slot != selected
                            {
                                continue;
                            }
                            let highlight = selected != 0 && item.slot == selected;
                            let slot = if item.slot == 0 {
                                "–".to_owned()
                            } else {
                                item.slot.to_string()
                            };
                            if highlight {
                                ui.colored_label(crate::theme::accent(), slot);
                            } else {
                                ui.label(slot);
                            }
                            ui.label(&item.model);
                            let channel = ui.label(&item.channel);
                            if let Some(note) = item.note {
                                channel.on_hover_text(note);
                            }
                            ui.monospace(item.address.as_deref().unwrap_or("?"));
                            let existing = item
                                .address
                                .as_ref()
                                .and_then(|a| declared.get(&a.to_ascii_uppercase()))
                                .or_else(|| {
                                    item.address
                                        .as_ref()
                                        .and_then(|a| word_address(a))
                                        .and_then(|w| declared.get(&w.to_ascii_uppercase()))
                                });
                            if let Some((name, iec_type, place)) = existing {
                                ui.label(iec_type);
                                ui.label(name)
                                    .on_hover_text(format!("{} {place}", tr("Deklarert i")));
                                ui.weak(format!("{} {place}", tr("i")));
                                ui.end_row();
                                continue;
                            }
                            if item.channel == "Out" && blocks.contains(&item.slot) {
                                ui.weak(tr("i blokken"));
                                ui.label("");
                                ui.label("");
                                ui.end_row();
                                continue;
                            }
                            let choice = self
                                .device_view
                                .choices
                                .entry((device, station, item.slot, item.channel.clone()))
                                .or_insert_with(|| Choice::new(item.types[0]));
                            if item.types.len() > 1 {
                                egui::ComboBox::from_id_salt((
                                    "device-view-type",
                                    device,
                                    item.slot,
                                    &item.channel,
                                ))
                                .selected_text(tr(choice.kind.label()))
                                .width(120.0)
                                .show_ui(ui, |ui| {
                                    for t in &item.types {
                                        ui.selectable_value(&mut choice.kind, *t, tr(t.label()));
                                    }
                                });
                            } else {
                                ui.label(choice.kind.label());
                            }
                            ui.add(
                                crate::theme::field(&mut choice.name)
                                    .hint_text(crate::theme::hint(format!("{name_prefix}{}", item.default_name())))
                                    .desired_width(172.0),
                            );
                            match choice.kind {
                                MapType::Scaled => {
                                    ui.horizontal(|ui| {
                                        ui.weak(tr("rå"));
                                        ui.add(egui::DragValue::new(&mut choice.raw.0).speed(10.0));
                                        ui.add(egui::DragValue::new(&mut choice.raw.1).speed(10.0));
                                        ui.weak("→");
                                        ui.add(
                                            egui::DragValue::new(&mut choice.engineering.0)
                                                .speed(0.1),
                                        );
                                        ui.add(
                                            egui::DragValue::new(&mut choice.engineering.1)
                                                .speed(0.1),
                                        );
                                    });
                                }
                                MapType::Block => {
                                    let fb = block(&item.model).map_or("", |b| b.fb);
                                    ui.weak(format!("{fb} + {}", tr("kall i Main")));
                                }
                                _ => {
                                    ui.label("");
                                }
                            }
                            ui.end_row();
                        }
                    });
            });
        if insert {
            // The outputs of a module mapped as a block are part of the block (the row is hidden).
            let chosen: Vec<(&Item, Choice)> = items
                .iter()
                .filter(|item| !(item.channel == "Out" && blocks.contains(&item.slot)))
                .filter_map(|item| {
                    self.device_view
                        .choices
                        .get(&(device, station, item.slot, item.channel.clone()))
                        .filter(|c| !c.name.trim().is_empty())
                        .map(|c| (item, c.clone()))
                })
                .collect();
            self.device_view.message = match generate(&items, &chosen).and_then(|g| {
                self.device_view_write(device, &target, &g)
                    .map(|place| (place, g.libraries))
            }) {
                Ok((Some(place), libraries)) => {
                    for (item, _) in &chosen {
                        self.device_view.choices.remove(&(
                            device,
                            station,
                            item.slot,
                            item.channel.clone(),
                        ));
                    }
                    if libraries.is_empty() {
                        format!("{} {place}.", tr("I/O-variablene er lagt inn i"))
                    } else {
                        format!(
                            "{} {place}. {} {}",
                            tr("I/O-variablene er lagt inn i"),
                            tr("Blokkene trenger bibliotekene:"),
                            libraries.into_iter().collect::<Vec<_>>().join(", ")
                        )
                    }
                }
                Ok((None, _)) => tr("Variablene finnes allerede.").into(),
                Err(error) => error,
            };
        }
        self.device_view_message(ui);
    }

    /// "Read from device" for the controller's own modules: asks the connected Procerion
    /// runtime for its status, which carries the K-bus table (runtime v0.5.1, plugin API
    /// v1.10), and compares it with the project.
    fn device_view_kbus(&mut self, ui: &mut eframe::egui::Ui, index: usize) {
        use eframe::egui;
        let tr = crate::i18n::tr;
        if self.instances[index].entry.package.id != "org.procerion.runtime" {
            return;
        }
        let device = self.instances[index].id;
        let connected = self.instances[index].runtime.connected();
        let pending = self
            .device_view
            .kbus_pending
            .is_some_and(|(d, _)| d == device);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(connected && !pending, egui::Button::new(tr("Les fra enheten")))
                .on_hover_text(tr("Henter K-bus-tabellen runtimen leste da den startet (modulene, størrelsene og hvor dataene ligger) og sammenligner med prosjektet. Bare lesing."))
                .on_disabled_hover_text(tr("Koble til runtimen først (Tilkobling)."))
                .clicked()
            {
                if self.instances[index].runtime.refresh_status() {
                    self.device_view.kbus_pending = Some((device, std::time::Instant::now()));
                } else {
                    self.device_view.message = tr("Runtimen er opptatt. Prøv igjen om litt.").into();
                }
            }
            if pending {
                ui.spinner();
            }
            if !connected {
                ui.weak(tr("Koble til runtimen for å lese modulene fra enheten."));
            }
        });
        if let Some((d, at)) = self.device_view.kbus_pending {
            if d == device {
                if at.elapsed() > std::time::Duration::from_millis(150)
                    && !self.instances[index].runtime.busy()
                {
                    self.device_view.kbus_pending = None;
                    match self.instances[index]
                        .runtime
                        .io_modules()
                        .filter(|bus| bus.kind == "kbus")
                        .cloned()
                    {
                        Some(bus) => {
                            self.device_view.kbus.insert(device, bus);
                        }
                        None => {
                            self.device_view.message = tr("Runtimen meldte ingen K-bus-moduler. Den må være v0.5.1 eller nyere og kjøre med \"io\": {\"kind\": \"kbus\"}.").into();
                        }
                    }
                } else {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        let Some(bus) = self.device_view.kbus.get(&device).cloned() else {
            return;
        };
        let project = self.instances[index]
            .local_io
            .as_ref()
            .map(|r| r.modules.clone())
            .unwrap_or_default();
        let (reported, differences, sizes) = from_kbus(&bus, &project);
        let overrides: Overrides = sizes
            .iter()
            .map(|s| (s.slot, (s.input_bytes, s.output_bytes)))
            .collect();
        let offsets = check_offsets(&bus, &reported, &overrides);
        ui.horizontal_wrapped(|ui| {
            ui.label(format!(
                "{} {} {}",
                tr("Runtimen melder"),
                bus.modules.len(),
                tr("moduler på K-bus.")
            ));
            if differences.is_empty() && self.instances[index].local_io.is_some() {
                ui.colored_label(crate::theme::success(), tr("Modullisten stemmer med enheten."));
            } else if ui
                .button(tr("Bruk enhetens modulliste"))
                .on_hover_text(tr("Erstatter de lokale modulene i prosjektet med dem runtimen melder, med størrelsene for moduler Studio ikke kjenner. Moduler som passer, beholdes."))
                .clicked()
            {
                let rack = self.instances[index]
                    .local_io
                    .get_or_insert_with(|| LocalRack {
                        head: "750-8212".into(),
                        ..Default::default()
                    });
                rack.modules = reported.clone();
                rack.sizes = sizes.clone();
            }
            if ui
                .small_button("×")
                .on_hover_text(tr("Skjul modullisten fra K-bus"))
                .clicked()
            {
                self.device_view.kbus.remove(&device);
            }
        });
        for line in &differences {
            ui.colored_label(crate::theme::warning(), line);
        }
        if offsets.is_empty() {
            ui.colored_label(
                crate::theme::success(),
                tr("Adressene Studio regner ut, stemmer med runtimens K-bus-tabell."),
            );
        } else {
            ui.colored_label(
                crate::theme::warning(),
                tr("Adressene avviker fra runtimens K-bus-tabell:"),
            );
            for line in &offsets {
                ui.colored_label(crate::theme::warning(), line);
            }
        }
    }

    /// The moves for a coupler whose area changed from `old`: per source (None for Main, or
    /// the GVL's object index) the new text, the moves and the unsure names.
    #[allow(clippy::type_complexity)]
    fn relocation_plan(
        &self,
        index: usize,
        coupler_id: u64,
        old: (u32, u32),
    ) -> Vec<(Option<usize>, Option<String>, Vec<Moved>, Vec<String>)> {
        let device = self.instances[index].id;
        let Some(coupler) = self.instances[index]
            .remote_io
            .iter()
            .find(|c| c.id == coupler_id)
        else {
            return Vec::new();
        };
        let overrides = self
            .device_view
            .overrides
            .get(&(device, coupler_id))
            .cloned()
            .unwrap_or_default();
        let (layout, old_items) = items_at_packed(
            packing(Some(coupler)).as_deref(),
            &coupler.modules,
            &overrides,
            old.0,
            old.1,
        );
        let span = image_bytes(&layout);
        let new = (coupler.input_offset, coupler.output_offset);
        let mut plan = Vec::new();
        let (text, moves, unsure) = relocate(&self.source, &old_items, span, old, new);
        plan.push((None, text, moves, unsure));
        for (object, _) in self.device_gvls(device) {
            let (text, moves, unsure) =
                relocate(&self.objects[object].source, &old_items, span, old, new);
            plan.push((Some(object), text, moves, unsure));
        }
        plan
    }

    /// After a coupler's address area changed: offers to move the declarations that still use
    /// the old addresses.
    fn device_view_relocation(&mut self, ui: &mut eframe::egui::Ui, index: usize, coupler_id: u64) {
        let tr = crate::i18n::tr;
        let device = self.instances[index].id;
        let Some(old) = self
            .device_view
            .moved_from
            .get(&(device, coupler_id))
            .copied()
        else {
            return;
        };
        let current = self.instances[index]
            .remote_io
            .iter()
            .find(|c| c.id == coupler_id)
            .map(|c| (c.input_offset, c.output_offset));
        if current == Some(old) {
            self.device_view.moved_from.remove(&(device, coupler_id));
            return;
        }
        let plan = self.relocation_plan(index, coupler_id, old);
        let count: usize = plan.iter().map(|(_, _, moves, _)| moves.len()).sum();
        let unsure: Vec<String> = plan.iter().flat_map(|(_, _, _, u)| u.clone()).collect();
        if count == 0 && unsure.is_empty() {
            self.device_view.moved_from.remove(&(device, coupler_id));
            return;
        }
        let mut apply = false;
        let mut keep = false;
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                crate::theme::warning(),
                format!(
                    "{} %IB{}/%QB{}: {count} {}",
                    tr("Området er endret fra"),
                    old.0,
                    old.1,
                    tr("deklarasjoner bruker de gamle adressene.")
                ),
            );
            apply = ui
                .add_enabled(count > 0, eframe::egui::Button::new(tr("Flytt deklarasjonene")))
                .on_hover_text(tr("Gir deklarasjonene i Main og enhetens GVL-er de nye adressene. Navnene beholdes. Angre i ST-editoren gjenoppretter Main."))
                .clicked();
            keep = ui
                .button(tr("Behold"))
                .on_hover_text(tr("Lar deklarasjonene stå med de gamle adressene."))
                .clicked();
        });
        if !unsure.is_empty() {
            ui.colored_label(
                crate::theme::warning(),
                format!(
                    "{} {}",
                    tr("Ikke flyttet (deler adresse med PLS-ens egne moduler, uten Studios kommentar for kobleren):"),
                    unsure.join(", ")
                ),
            );
        }
        if keep {
            self.device_view.moved_from.remove(&(device, coupler_id));
        }
        if apply {
            self.device_view.message = self.apply_relocation(device, coupler_id, plan, count);
        }
    }

    /// Writes a relocation plan, unless a new address is taken by another declaration.
    #[allow(clippy::type_complexity)]
    fn apply_relocation(
        &mut self,
        device: u64,
        coupler_id: u64,
        plan: Vec<(Option<usize>, Option<String>, Vec<Moved>, Vec<String>)>,
        count: usize,
    ) -> String {
        let tr = crate::i18n::tr;
        let moved_from: BTreeSet<String> = plan
            .iter()
            .flat_map(|(_, _, moves, _)| moves.iter().map(|m| m.from.clone()))
            .collect();
        let taken: BTreeSet<String> = self
            .declared_on_addresses(device)
            .into_keys()
            .filter(|a| !moved_from.contains(a))
            .collect();
        let clashes: Vec<String> = plan
            .iter()
            .flat_map(|(_, _, moves, _)| moves.iter())
            .filter(|m| taken.contains(&m.to.to_ascii_uppercase()))
            .map(|m| format!("{} -> {}", m.name, m.to))
            .collect();
        if !clashes.is_empty() {
            return format!(
                "{} {}",
                tr("Ikke flyttet: de nye adressene er i bruk:"),
                clashes.join(", ")
            );
        }
        let mut places = Vec::new();
        for (object, text, moves, _) in plan {
            let Some(text) = text else {
                continue;
            };
            match object {
                None => {
                    self.editor.apply_source_edit(
                        self.source.clone(),
                        text,
                        0..0,
                        tr("I/O-adresser flyttet. Angre i ST-editoren gjenoppretter Main.").into(),
                    );
                    places.push(format!("Main ({})", moves.len()));
                }
                Some(object) => {
                    self.objects[object].source = text;
                    self.project_dirty = true;
                    self.dirty_checked = None;
                    places.push(format!("{} ({})", self.objects[object].name, moves.len()));
                }
            }
        }
        self.device_view.moved_from.remove(&(device, coupler_id));
        format!(
            "{} {count} {}: {}",
            tr("Flyttet"),
            tr("deklarasjoner"),
            places.join(", ")
        )
    }

    /// Keeps each device's runtime panel in step with the project: the couplers with their own
    /// address areas go into the program package (io.json), offline builds are for the
    /// controller in the tree, and the last build is remembered per project file and device.
    pub(crate) fn sync_device_settings(&mut self) {
        let project = self
            .project_path
            .as_ref()
            .map(|path| std::path::absolute(path).unwrap_or_else(|_| path.clone()));
        // Alarm lists that show the PLC's alarm configuration follow it (Studio 0.999.196).
        self.sync_hmi_alarm_rows();
        self.sync_hmi_recipe_rows();
        // The HMIs a gateway on the PLC serves: the project's visualizations.
        let hmis = plc_studio::visu_project::hmis(self.visualization_list()).map(|(hmis, _)| hmis);
        for device in &mut self.instances {
            let procerion = device.entry.package.id == "org.procerion.runtime";
            device.runtime.plc_hmi_hmis = hmis.clone();
            device.runtime.fieldbus_required = procerion && needs_fieldbus(&device.remote_io);
            device.runtime.remote_io_package = if procerion && !device.runtime.fieldbus_required {
                io_sources(&device.remote_io, device.local_io.as_ref())
            } else {
                None
            };
            device.runtime.fieldbus_package = if procerion {
                fieldbus_sources(&device.remote_io, device.local_io.as_ref())
            } else {
                None
            };
            device.runtime.device_target = device
                .local_io
                .as_ref()
                .and_then(|rack| platform(&rack.head))
                .map(str::to_owned);
            device.runtime.set_build_memory(
                project
                    .as_deref()
                    .map(|path| crate::build::last_build_key(path, device.id)),
            );
        }
        // The selected device's modules, for FBD blocks that take a module as port.
        let ports = self
            .active_device
            .and_then(|id| self.instances.iter().find(|device| device.id == id))
            .map(|device| {
                let main = if self.main_owner == Some(device.id) {
                    self.source.as_str()
                } else {
                    device.main.as_str()
                };
                crate::module_ports::device_ports(
                    device.local_io.as_ref(),
                    &device.remote_io,
                    |coupler| {
                        self.device_view
                            .overrides
                            .get(&(device.id, coupler))
                            .cloned()
                            .unwrap_or_default()
                    },
                    main,
                )
            })
            .unwrap_or_default();
        crate::module_ports::set_active(ports);
        // Function blocks of the project that Ladder networks can call (Studio 0.999.211).
        crate::ladder_blocks::update(&self.objects, self.active_device);
        // And its structures, whose members FBD can name (Studio 0.999.379).
        let types: Vec<&str> = self
            .objects
            .iter()
            .filter(|o| o.kind == crate::objects::Kind::Dut && (o.owner == self.active_device || o.owner.is_none()))
            .map(|o| o.source.as_str())
            .collect();
        procerion_codegen::structures::update_from(&types);
    }

    /// The global variable lists of a device: (object index, name).
    fn device_gvls(&self, device: u64) -> Vec<(usize, String)> {
        self.objects
            .iter()
            .enumerate()
            .filter(|(_, o)| o.owner == Some(device) && o.kind == crate::objects::Kind::Gvl)
            .map(|(i, o)| (i, o.name.clone()))
            .collect()
    }

    /// The variables on fixed addresses in Main and the device's GVLs:
    /// ADDRESS → (name, type, where).
    fn declared_on_addresses(&self, device: u64) -> HashMap<String, (String, String, String)> {
        let mut found: HashMap<String, (String, String, String)> = declared_addresses(&self.source)
            .into_iter()
            .map(|(address, (name, iec_type))| (address, (name, iec_type, "Main".to_owned())))
            .collect();
        for (index, name) in self.device_gvls(device) {
            for (address, (variable, iec_type)) in declared_addresses(&self.objects[index].source) {
                found.insert(address, (variable, iec_type, name.clone()));
            }
        }
        found
    }

    /// Writes the declarations to `target` and the statements to Main. Returns where it wrote,
    /// or `None` when everything was there already.
    fn device_view_write(
        &mut self,
        device: u64,
        target: &Target,
        generated: &Generated,
    ) -> Result<Option<String>, String> {
        let undo = crate::i18n::tr(
            "I/O-variabler lagt inn i Main. Angre i ST-editoren gjenoppretter Main.",
        );
        match target {
            Target::Main => match apply(&self.source, generated)? {
                Some(after) => {
                    self.editor
                        .apply_source_edit(self.source.clone(), after, 0..0, undo.into());
                    Ok(Some("Main".into()))
                }
                None => Ok(None),
            },
            Target::Gvl(name) => {
                let name = name.trim().to_owned();
                crate::add_device::valid_name(&name, &[]).map_err(|e| format!("{name}: {e}"))?;
                let in_main = crate::knx_setup::declared_names(&self.source);
                if let Some((clash, _)) = generated
                    .declarations
                    .iter()
                    .find(|(n, _)| in_main.contains(&n.to_ascii_uppercase()))
                {
                    return Err(format!(
                        "{clash}: {}",
                        crate::i18n::tr("finnes allerede i Main")
                    ));
                }
                let existing = self
                    .device_gvls(device)
                    .into_iter()
                    .find(|(_, n)| n.eq_ignore_ascii_case(&name))
                    .map(|(i, _)| i);
                if existing.is_none()
                    && self
                        .objects
                        .iter()
                        .any(|o| o.owner == Some(device) && o.name.eq_ignore_ascii_case(&name))
                {
                    return Err(format!(
                        "{name}: {}",
                        crate::i18n::tr("et annet objekt har dette navnet")
                    ));
                }
                let source = existing
                    .map(|i| self.objects[i].source.clone())
                    .unwrap_or_else(|| "VAR_GLOBAL\nEND_VAR\n".into());
                let gvl = insert_into_gvl(&source, &generated.declarations);
                let main = insert_statements(&self.source, &generated.first, &generated.last)?;
                if gvl.is_none() && main.is_none() {
                    return Ok(None);
                }
                if let Some(text) = gvl {
                    match existing {
                        Some(index) => self.objects[index].source = text,
                        None => {
                            let mut object = crate::objects::Object::new(
                                Some(device),
                                name.clone(),
                                crate::objects::Kind::Gvl,
                                crate::objects::Language::St,
                                "BOOL",
                            );
                            object.source = text;
                            self.objects.push(object);
                        }
                    }
                    self.project_dirty = true;
                    self.dirty_checked = None;
                }
                if let Some(after) = main {
                    self.editor
                        .apply_source_edit(self.source.clone(), after, 0..0, undo.into());
                }
                Ok(Some(name))
            }
        }
    }

    /// A station's modules and sizes as they are now.
    /// The parameter window of a PROFINET coupler's module or of the coupler itself: the
    /// catalog's settings per record and menu, changes from the defaults kept in the project
    /// (a module's with undo).
    pub(crate) fn device_view_parameters(&mut self, ctx: &egui::Context, index: usize, station: Station) {
        use crate::i18n::tr;
        use crate::profinet_parameters::{head_records, module_records, set, value_of};
        let device = self.instances[index].id;
        let Some((d, s, slot)) = self.device_view.parameters else {
            return;
        };
        if d != device || s != station {
            return;
        }
        let Station::Coupler(id) = station else {
            return;
        };
        let Some(coupler) = self.instances[index].remote_io.iter().find(|c| c.id == id) else {
            self.device_view.parameters = None;
            return;
        };
        let Some(tables) = packing(Some(coupler)) else {
            self.device_view.parameters = None;
            return;
        };
        let (title, records, current, model) = if slot == 0 {
            (
                crate::i18n::format("Parametre · {} (kobleren)", &[&coupler.name]),
                head_records(&tables),
                coupler.parameters.clone(),
                coupler.product(),
            )
        } else {
            let Some(module) = coupler.modules.iter().find(|m| m.slot == slot) else {
                self.device_view.parameters = None;
                return;
            };
            (
                crate::i18n::format("Parametre · plass {} ({})", &[&slot.to_string(), &module.model]),
                module_records(&tables, &module.model, &module.submodule),
                module.parameters.clone(),
                module.model.clone(),
            )
        };
        let mut parameters = current.clone();
        let mut open = true;
        egui::Window::new(title)
            .id(egui::Id::unique(("device-view-parameters", device, id, slot)))
            .open(&mut open)
            .default_width(520.0)
            .default_height(480.0)
            .vscroll(true)
            .show(ctx, |ui| {
                if records.is_empty() {
                    ui.label(tr("Katalogen har ingen innstillinger for denne modulen."));
                    return;
                }
                ui.weak(tr("Innstillingene skrives til modulen når runtimen starter forbindelsen (etter opplasting eller start). Bare det som er endret fra standard, lagres i prosjektet."));
                let stale = parameters
                    .iter()
                    .filter(|p| !records.iter().any(|r| r.fields.iter().any(|f| f.is(r, p))))
                    .count();
                if stale > 0 {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(
                            crate::theme::warning(),
                            crate::i18n::format("{} innstillinger finnes ikke i katalogen lenger.", &[&stale.to_string()]),
                        );
                        if ui.button(tr("Fjern dem")).clicked() {
                            parameters.retain(|p| records.iter().any(|r| r.fields.iter().any(|f| f.is(r, p))));
                        }
                    });
                }
                for record in &records {
                    ui.add_space(6.0);
                    let heading = if record.name.is_empty() {
                        crate::i18n::format("Post {}", &[&record.index.to_string()])
                    } else {
                        record.name.clone()
                    };
                    ui.strong(heading);
                    let mut groups: Vec<&str> = Vec::new();
                    for field in &record.fields {
                        if !groups.contains(&field.group.as_str()) {
                            groups.push(field.group.as_str());
                        }
                    }
                    let few = groups.len() <= 2;
                    for group in groups {
                        let draw = |ui: &mut egui::Ui, parameters: &mut Vec<crate::io_topology::Parameter>| {
                            egui::Grid::new(("device-view-parameter-grid", record.subslot, record.index, group))
                                .num_columns(3)
                                .striped(true)
                                .show(ui, |ui| {
                                    for field in record.fields.iter().filter(|f| f.group == group) {
                                        let value = value_of(parameters, record, field);
                                        let changed = value != field.default;
                                        let name = if changed {
                                            egui::RichText::new(&field.name).strong()
                                        } else {
                                            egui::RichText::new(&field.name)
                                        };
                                        ui.label(name).on_hover_text(crate::i18n::format(
                                            "Post {}, byte {}, bit {} · {}",
                                            &[&record.index.to_string(), &field.byte.to_string(), &field.bit.to_string(), &field.data_type],
                                        ));
                                        let mut new = value;
                                        if !field.values.is_empty() {
                                            egui::ComboBox::from_id_salt(("device-view-parameter", record.subslot, record.index, field.byte, field.bit))
                                                .selected_text(field.value_text(value))
                                                .width(220.0)
                                                .show_ui(ui, |ui| {
                                                    for (v, text) in &field.values {
                                                        ui.selectable_value(&mut new, *v, text);
                                                    }
                                                });
                                        } else if field.data_type == "Bit" {
                                            let mut on = value != 0;
                                            if ui.checkbox(&mut on, "").changed() {
                                                new = i64::from(on);
                                            }
                                        } else {
                                            let (low, high) = field.range();
                                            ui.add(egui::DragValue::new(&mut new).range(low..=high));
                                        }
                                        if changed {
                                            if ui
                                                .small_button("↺")
                                                .on_hover_text(crate::i18n::format("Standard: {}", &[&field.value_text(field.default)]))
                                                .clicked()
                                            {
                                                new = field.default;
                                            }
                                        } else {
                                            ui.label("");
                                        }
                                        ui.end_row();
                                        if new != value && field.allows(new) {
                                            set(parameters, record, field, new);
                                        }
                                    }
                                });
                        };
                        if group.is_empty() {
                            draw(ui, &mut parameters);
                        } else {
                            // A menu with changed settings opens by itself and says how many.
                            let changed = record
                                .fields
                                .iter()
                                .filter(|f| f.group == group && value_of(&parameters, record, f) != f.default)
                                .count();
                            let header = if changed == 0 {
                                egui::RichText::new(group)
                            } else {
                                egui::RichText::new(crate::i18n::format("{} ({} endret)", &[group, &changed.to_string()])).strong()
                            };
                            egui::CollapsingHeader::new(header)
                                .id_salt(("device-view-parameter-group", record.subslot, record.index, group))
                                .default_open(few || changed > 0)
                                .show(ui, |ui| draw(ui, &mut parameters));
                        }
                    }
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::format("{} endret fra standard.", &[&parameters.len().to_string()]));
                    if ui.add_enabled(!parameters.is_empty(), egui::Button::new(tr("Tilbakestill alle"))).clicked() {
                        parameters.clear();
                    }
                });
            });
        if !open {
            self.device_view.parameters = None;
        }
        if parameters == current {
            return;
        }
        let key = (device, station);
        if slot == 0 {
            if let Some(c) = self.instances[index].remote_io.iter_mut().find(|c| c.id == id) {
                c.parameters = parameters;
            }
            self.device_view.message = crate::i18n::format("Endret parametrene til {}.", &[&model]);
            return;
        }
        // A series of changes in one module's parameters is one undo step.
        let what = crate::i18n::format("Endret parametrene på plass {} ({}).", &[&slot.to_string(), &model]);
        if self.device_view.undo.get(&key).and_then(|u| u.last()).is_none_or(|s| s.what != what) {
            let selected = self.device_view.selected.get(&key).copied().unwrap_or(slot);
            let snapshot = self.rack_snapshot(index, station, selected, what.clone());
            let undo = self.device_view.undo.entry(key).or_default();
            undo.push(snapshot);
            if undo.len() > UNDO_STEPS {
                undo.remove(0);
            }
        }
        self.device_view.redo.remove(&key);
        if let Some(m) = self.instances[index]
            .remote_io
            .iter_mut()
            .find(|c| c.id == id)
            .and_then(|c| c.modules.iter_mut().find(|m| m.slot == slot))
        {
            m.parameters = parameters;
        }
        self.device_view.message = format!("{what} {}", tr("Ctrl+Z angrer."));
    }

    fn rack_snapshot(
        &self,
        index: usize,
        station: Station,
        selected: u16,
        what: String,
    ) -> RackSnapshot {
        let device = self.instances[index].id;
        let (modules, sizes) = match station {
            Station::Local => self.instances[index]
                .local_io
                .as_ref()
                .map(|r| (r.modules.clone(), r.overrides()))
                .unwrap_or_default(),
            Station::Coupler(id) => (
                self.instances[index]
                    .remote_io
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.modules.clone())
                    .unwrap_or_default(),
                self.device_view
                    .overrides
                    .get(&(device, id))
                    .cloned()
                    .unwrap_or_default(),
            ),
        };
        RackSnapshot {
            modules,
            sizes,
            selected,
            what,
        }
    }

    /// Puts a station's modules and sizes back as a snapshot has them.
    fn rack_restore(&mut self, index: usize, station: Station, snapshot: RackSnapshot) {
        let device = self.instances[index].id;
        match station {
            Station::Local => {
                if let Some(rack) = &mut self.instances[index].local_io {
                    rack.modules = snapshot.modules;
                    rack.sizes = sizes_of(&snapshot.sizes);
                }
            }
            Station::Coupler(id) => {
                if let Some(c) = self.instances[index]
                    .remote_io
                    .iter_mut()
                    .find(|c| c.id == id)
                {
                    c.modules = snapshot.modules;
                }
                if snapshot.sizes.is_empty() {
                    self.device_view.overrides.remove(&(device, id));
                } else {
                    self.device_view
                        .overrides
                        .insert((device, id), snapshot.sizes);
                }
            }
        }
    }

    /// The station's head: the controller's, or the coupler's article from its description.
    fn station_head(&self, index: usize, station: Station) -> String {
        match station {
            Station::Local => self.instances[index]
                .local_io
                .as_ref()
                .map_or("750-8212".to_owned(), |r| r.head.clone()),
            Station::Coupler(id) => self.instances[index]
                .remote_io
                .iter()
                .find(|c| c.id == id)
                .and_then(|c| c.description())
                .map_or("750-362", |(_, article)| article)
                .to_owned(),
        }
    }

    fn device_view_message(&self, ui: &mut eframe::egui::Ui) {
        if !self.device_view.message.is_empty() {
            ui.label(&self.device_view.message);
        }
    }

    /// Keeps what a coupler reported, directly or through the runtime, with the size check.
    fn device_view_reported(
        &mut self,
        index: usize,
        key: (u64, Station),
        reading: io_addresses::Reading,
        through_runtime: bool,
    ) {
        let modules = match key.1 {
            Station::Coupler(id) => self.instances[index]
                .remote_io
                .iter()
                .find(|c| c.id == id)
                .map(|c| c.modules.clone())
                .unwrap_or_default(),
            Station::Local => Vec::new(),
        };
        let overrides = match key.1 {
            Station::Coupler(id) => self
                .device_view
                .overrides
                .get(&(key.0, id))
                .cloned()
                .unwrap_or_default(),
            Station::Local => Overrides::new(),
        };
        let mut text = if reading.identified.is_empty() {
            let (reported, _) = io_addresses::from_coupler(&reading.modules, &modules);
            io_addresses::compare(&io_addresses::layout(&reported, &overrides), reading.sizes)
        } else {
            let (reported, _) = io_addresses::from_identifiers(&reading.identified, &modules, &overrides);
            io_addresses::compare_slot_order(&io_addresses::slot_layout(&reported, &overrides), reading.sizes)
        };
        if through_runtime {
            text = format!("{} {text}", crate::i18n::tr("Gjennom runtimen:"));
        }
        self.device_view.reported.insert(key, (reading, text));
    }

    /// The device catalog panel: address, version and "fetch", and the result of a fetch.
    fn device_view_catalog_ui(&mut self, ui: &mut eframe::egui::Ui) {
        self.device_catalog_result(ui.ctx());
        if self.device_view.catalog_open {
            self.device_catalog_settings(ui);
        }
    }

    /// The same in Preferences, where the result has no page of its own to stand on.
    pub(crate) fn device_catalog_page(&mut self, ui: &mut eframe::egui::Ui) {
        self.device_catalog_result(ui.ctx());
        crate::theme::note(ui, crate::i18n::tr("Racks, modules and field devices with their drawings, used in the device view of every project."));
        self.device_catalog_settings(ui);
        if !self.device_view.message.is_empty() {
            ui.label(&self.device_view.message);
        }
    }

    /// Takes a fetched catalog into use.
    fn device_catalog_result(&mut self, ctx: &eframe::egui::Context) {
        use crate::device_catalog;
        let tr = crate::i18n::tr;
        if let Some(error) = device_catalog::startup_error() {
            self.device_view.message = format!(
                "{} {error}",
                tr("Modulkatalogen kunne ikke brukes, Studio bruker den innebygde tabellen:")
            );
        }
        if let Some(receiver) = &self.device_view.catalog_pending {
            match receiver.try_recv() {
                Ok(Ok(catalog)) => {
                    self.device_view.message = crate::i18n::format(
                        "Modulkatalog {} er hentet og kontrollert ({} enheter).",
                        &[&catalog.version, &catalog.devices.len().to_string()],
                    );
                    device_catalog::set_active(Some(catalog));
                    self.device_view.catalog_pending = None;
                }
                Ok(Err(error)) => {
                    self.device_view.message =
                        format!("{} {error}", tr("Modulkatalogen ble ikke hentet:"));
                    self.device_view.catalog_pending = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(200));
                }
                Err(mpsc::TryRecvError::Disconnected) => self.device_view.catalog_pending = None,
            }
        }
    }

    fn device_catalog_settings(&mut self, ui: &mut eframe::egui::Ui) {
        use crate::device_catalog::{self, Settings};
        use eframe::egui;
        let tr = crate::i18n::tr;
        let busy = self.device_view.catalog_pending.is_some();
        let settings = self
            .device_view
            .catalog_settings
            .get_or_insert_with(Settings::read);
        let mut fetch = None;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(tr("Studio kjenner de vanligste WAGO-modulene fra før. Modulkatalogen gir flere produsenter, tegninger av modulene og koblere og feltenheter å legge til i prosjektet. Du henter den én gang."));
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!busy, egui::Button::new(tr("Hent katalog")))
                    .on_hover_text(tr("Henter katalogversjonen med Git, kontrollerer SHA-256 for hver fil og tar den i bruk. Katalogen er bare data; ingenting i den kjøres."))
                    .clicked()
                {
                    fetch = Some(settings.clone());
                }
                if busy {
                    ui.spinner();
                }
            });
            ui.collapsing(tr("Adresse og versjon"), |ui| ui.horizontal_wrapped(|ui| {
                ui.label(tr("Adresse:"));
                ui.add(crate::theme::field(&mut settings.url).desired_width(392.0));
                ui.label(tr("Versjon:"));
                ui.add(crate::theme::field(&mut settings.version).desired_width(82.0));
                if ui.small_button(tr("Standard")).on_hover_text(tr("Adressen og versjonen denne Studio-versjonen er laget for.")).clicked() {
                    *settings = Settings::default();
                }
            }));
            match device_catalog::active() {
                Some(catalog) => ui.label(crate::i18n::format(
                    "I bruk: katalog {} med {} enheter fra {} produsenter og {} busser. Moduler som ikke står i katalogen, bruker den innebygde tabellen.",
                    &[
                        &catalog.version,
                        &catalog.devices.len().to_string(),
                        &catalog.vendors.len().to_string(),
                        &catalog.buses.len().to_string(),
                    ],
                )),
                None => ui.label(tr("I bruk: Studios innebygde tabell. Hent katalogen for beskrivelser og tegninger.")),
            };
        });
        self.own_devices_ui(ui);
        if let Some(settings) = fetch {
            match settings.check().and_then(|()| settings.write()) {
                Ok(()) => {
                    let (sender, receiver) = mpsc::channel();
                    let ctx = ui.ctx().clone();
                    let started = std::thread::Builder::new()
                        .name("device-catalog".into())
                        .spawn(move || {
                            let _ = sender.send(device_catalog::fetch(&settings));
                            ctx.request_repaint();
                        });
                    match started {
                        Ok(_) => {
                            self.device_view.catalog_pending = Some(receiver);
                            self.device_view.message = tr("Henter modulkatalogen …").into();
                        }
                        Err(error) => self.device_view.message = error.to_string(),
                    }
                }
                Err(error) => self.device_view.message = error,
            }
        }
    }

    fn device_view_poll(&mut self, index: usize, ctx: &eframe::egui::Context) {
        let Some((key, receiver)) = &self.device_view.reading else {
            return;
        };
        let key = *key;
        match receiver.try_recv() {
            Ok(result) => {
                self.device_view.reading = None;
                match result {
                    Ok(reading) => self.device_view_reported(index, key, reading, false),
                    Err(error) => self.device_view.message = error,
                }
            }
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            }
            Err(mpsc::TryRecvError::Disconnected) => self.device_view.reading = None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_counts_the_modules_whose_addresses_move() {
        let rack = |articles: &[&str]| -> Vec<Module> {
            let mut list: Vec<Module> = articles.iter().map(|a| module(0, a)).collect();
            renumber(&mut list);
            list
        };
        let none = Overrides::new();
        let before = rack(&["750-400", "750-466", "750-400", "750-501"]);
        let old = io_addresses::layout(&before, &none);
        // Removing the analog module: the digital inputs lie after the word data, so both move;
        // the digital output has no words before it and stays.
        let after = rack(&["750-400", "750-400", "750-501"]);
        let mapping = [Some(0), Some(2), Some(3)];
        let new = io_addresses::layout(&after, &none);
        assert_eq!(moved_addresses(&old, &new, &mapping, &before), 2);
        // Removing the first input module moves the second one's bits; the output stays.
        let after = rack(&["750-466", "750-400", "750-501"]);
        let mapping = [Some(1), Some(2), Some(3)];
        let new = io_addresses::layout(&after, &none);
        assert_eq!(moved_addresses(&old, &new, &mapping, &before), 1);
        // An added module is not counted itself.
        let after = rack(&["750-400", "750-466", "750-400", "750-501", "750-400"]);
        let mapping = [Some(0), Some(1), Some(2), Some(3), None];
        let new = io_addresses::layout(&after, &none);
        assert_eq!(moved_addresses(&old, &new, &mapping, &before), 0);
    }

    #[test]
    fn sizes_are_stored_in_slot_order() {
        let overrides: Overrides = [(3, (4, 2)), (1, (8, 8))].into_iter().collect();
        let sizes = sizes_of(&overrides);
        assert_eq!(
            sizes
                .iter()
                .map(|s| (s.slot, s.input_bytes, s.output_bytes))
                .collect::<Vec<_>>(),
            [(1, 8, 8), (3, 4, 2)]
        );
    }

    fn lab() -> Vec<Module> {
        [
            "750-400", "750-400", "750-508", "750-508", "750-507", "750-508", "750-504", "750-466",
            "750-466", "753-1646",
        ]
        .iter()
        .enumerate()
        .map(|(i, m)| module(i as u16 + 1, m))
        .collect()
    }

    fn item<'a>(items: &'a [Item], slot: u16, channel: &str) -> &'a Item {
        items
            .iter()
            .find(|i| i.slot == slot && i.channel == channel)
            .unwrap()
    }

    fn named(kind: MapType, name: &str) -> Choice {
        Choice {
            name: name.into(),
            ..Choice::new(kind)
        }
    }

    #[test]
    fn every_offered_article_has_a_size() {
        for article in ARTICLES {
            assert!(io_addresses::module_kind(article).is_some(), "{article}");
        }
    }

    #[test]
    fn rows_offer_the_types_that_fit() {
        let (layout, items) = items(&lab(), &Overrides::new());
        assert_eq!(layout.coupler_sizes(), [192, 256, 12, 12]);
        assert_eq!(item(&items, 1, "DI1").types, [MapType::Bool]);
        assert_eq!(item(&items, 8, "AI1").types[0], MapType::Int);
        assert!(item(&items, 8, "AI1").types.contains(&MapType::Scaled));
        let knx = item(&items, 10, "In");
        assert_eq!(
            (knx.types.as_slice(), knx.bytes),
            ([MapType::Bytes].as_slice(), 24)
        );
        // The digital area byte by byte: inputs from %IB32, outputs from %QB24.
        let di = item(&items, 0, "DI byte 0");
        assert_eq!(di.address.as_deref(), Some("%IB32"));
        assert_eq!(di.types, [MapType::Byte, MapType::Word]);
        assert_eq!(item(&items, 0, "DI byte 1").types, [MapType::Byte]);
        assert_eq!(
            item(&items, 0, "DO byte 1").address.as_deref(),
            Some("%QB25")
        );
        assert!(items.iter().all(|i| i.channel != "DI byte 2"));
    }

    #[test]
    fn choices_become_declarations_and_statements() {
        let (_, items) = items(&lab(), &Overrides::new());
        let mut level = named(MapType::Scaled, "Level");
        level.raw = (0.0, 32767.0);
        level.engineering = (0.0, 2.5);
        let generated = generate(
            &items,
            &[
                (item(&items, 1, "DI1"), named(MapType::Bool, "Start")),
                (item(&items, 8, "AI1"), level),
                (item(&items, 9, "AI1"), named(MapType::Uint, "Raw2")),
                (item(&items, 0, "DI byte 0"), named(MapType::Word, "Inputs")),
                (item(&items, 10, "In"), named(MapType::Bytes, "Knx")),
                (item(&items, 3, "DO1"), named(MapType::Bool, " ")),
            ],
        )
        .unwrap();
        let lines: Vec<&str> = generated
            .declarations
            .iter()
            .map(|(_, l)| l.as_str())
            .collect();
        assert_eq!(
            lines,
            [
                "Start AT %IX32.0 : BOOL; (* slot 1 750-400 DI1 *)",
                "Level_Raw AT %IW0 : INT; (* slot 8 750-466 AI1 *)",
                "Level : REAL; (* 0.0 .. 2.5 from Level_Raw 0.0 .. 32767.0 *)",
                "Raw2 AT %IW2 : UINT; (* slot 9 750-466 AI1 *)",
                "Inputs AT %IW16 : WORD; (* DI byte 0 *)",
                "Knx AT %IB8 : ARRAY[0..23] OF BYTE; (* slot 10 753-1646 In *)",
            ]
        );
        assert_eq!(
            generated.first,
            ["Level := 0.0 + (INT_TO_REAL(Level_Raw) - 0.0) * (2.5 - 0.0) / (32767.0 - 0.0);"]
        );
        assert!(generated.last.is_empty());
        // Duplicates and empty ranges are refused.
        assert!(generate(
            &items,
            &[
                (item(&items, 1, "DI1"), named(MapType::Bool, "A")),
                (item(&items, 1, "DI2"), named(MapType::Bool, "a")),
            ]
        )
        .is_err());
        let mut flat = named(MapType::Scaled, "Flat");
        flat.raw = (5.0, 5.0);
        assert!(generate(&items, &[(item(&items, 8, "AI2"), flat)]).is_err());
    }

    #[test]
    fn a_block_gets_both_areas_and_a_call() {
        let modules = vec![
            module(1, "750-643"),
            module(2, "753-647"),
            module(3, "750-559"),
        ];
        let (_, items) = items(&modules, &Overrides::new());
        let mut speed = named(MapType::Scaled, "Speed");
        speed.raw = (0.0, 32760.0);
        speed.engineering = (0.0, 10.0);
        let generated = generate(
            &items,
            &[
                (item(&items, 1, "In"), named(MapType::Block, "Damper")),
                (item(&items, 2, "In"), named(MapType::Block, "Dali")),
                (item(&items, 3, "AO1"), speed),
            ],
        )
        .unwrap();
        let lines: Vec<&str> = generated
            .declarations
            .iter()
            .map(|(_, l)| l.as_str())
            .collect();
        assert_eq!(
            lines[0],
            "Damper_In AT %IB0 : ARRAY[0..7] OF BYTE; (* slot 1 750-643 In *)"
        );
        assert_eq!(
            lines[1],
            "Damper_Out AT %QB0 : ARRAY[0..7] OF BYTE; (* slot 1 750-643 Out *)"
        );
        assert_eq!(lines[2], "Damper : FB_MPBUS; (* libraries/wago-mpbus *)");
        assert_eq!(
            lines[4],
            "Dali_Out AT %QB8 : ARRAY[0..23] OF BYTE; (* slot 2 753-647 Out *)"
        );
        assert_eq!(
            generated.first,
            [
                "Damper(Inputs := Damper_In, Outputs := Damper_Out, Enable := TRUE);",
                "Dali(Inputs := Dali_In, Outputs := Dali_Out);",
            ]
        );
        assert_eq!(
            generated.last,
            ["Speed_Raw := REAL_TO_INT(0.0 + (Speed - 0.0) * (32760.0 - 0.0) / (10.0 - 0.0));"]
        );
        assert_eq!(
            generated.libraries.into_iter().collect::<Vec<_>>(),
            ["wago-dali", "wago-mpbus"]
        );
        // The outputs of a block module cannot be mapped on their own as well.
        assert!(generate(
            &items,
            &[
                (item(&items, 1, "In"), named(MapType::Block, "Damper")),
                (item(&items, 1, "Out"), named(MapType::Bytes, "Extra")),
            ]
        )
        .is_err());
    }

    #[test]
    fn main_is_read_back_and_written_once() {
        let main = "PROGRAM Main\nVAR\n    Start AT %IX32.0 : BOOL; (* slot 1 *)\n    X : INT;\nEND_VAR\nX := 1;\nEND_PROGRAM\n";
        let declared = declared_addresses(main);
        assert_eq!(
            declared.get("%IX32.0"),
            Some(&("Start".to_owned(), "BOOL".to_owned()))
        );
        assert_eq!(declared.len(), 1);
        let generated = Generated {
            declarations: vec![("Level_Raw".into(), "Level_Raw AT %IW0 : INT;".into())],
            first: vec!["Level := INT_TO_REAL(Level_Raw);".into()],
            last: vec!["Out_Raw := 1;".into()],
            libraries: BTreeSet::new(),
        };
        let after = apply(main, &generated).unwrap().unwrap();
        assert_eq!(
            after,
            "PROGRAM Main\nVAR\n    Level_Raw AT %IW0 : INT;\n    Start AT %IX32.0 : BOOL; (* slot 1 *)\n    X : INT;\nEND_VAR\nLevel := INT_TO_REAL(Level_Raw);\nX := 1;\nOut_Raw := 1;\nEND_PROGRAM\n"
        );
        assert!(apply(&after, &generated).unwrap().is_none());
        // CRLF is kept.
        let crlf = main.replace('\n', "\r\n");
        let after = apply(&crlf, &generated).unwrap().unwrap();
        assert!(after.contains("END_VAR\r\nLevel := INT_TO_REAL(Level_Raw);\r\nX := 1;\r\nOut_Raw := 1;\r\nEND_PROGRAM"));
    }

    #[test]
    fn the_local_rack_is_checked_and_saved() {
        let mut rack = LocalRack {
            head: "750-8212".into(),
            modules: lab(),
            sizes: vec![Size {
                slot: 2,
                input_bytes: 6,
                output_bytes: 6,
            }],
        };
        rack.validate().unwrap();
        let text = toml::to_string(&rack).unwrap();
        assert_eq!(toml::from_str::<LocalRack>(&text).unwrap(), rack);
        assert_eq!(rack.overrides().get(&2), Some(&(6, 6)));
        rack.modules[1].slot = 1;
        assert!(rack.validate().is_err());
        let mut list = vec![module(4, "a"), module(9, "b")];
        renumber(&mut list);
        assert_eq!((list[0].slot, list[1].slot), (1, 2));
        assert_eq!(
            iocheck_file("750-8212", true).as_deref(),
            Some("Coupler/07508212.bmp")
        );
        assert_eq!(
            iocheck_file("750-362", true).as_deref(),
            Some("Coupler/07500362.bmp")
        );
        assert_eq!(
            iocheck_file("750-466", false).as_deref(),
            Some("Terminal/0750_AI_01.bmp")
        );
        assert_eq!(iocheck_file("750-643", false), None);
    }

    #[test]
    fn the_power_measurement_module_is_driven_by_its_block() {
        assert_eq!(
            block("750-495"),
            Some(Block {
                fb: "FB_POWER_495",
                library: "wago-power",
                inputs: ", Enable := TRUE",
            })
        );
        assert_eq!(
            io_addresses::module_kind("750-495"),
            Some(io_addresses::ModuleKind::Bytes {
                input_bytes: 24,
                output_bytes: 24,
                block: Some("FB_POWER_495 (libraries/wago-power)"),
            })
        );
        assert!(ARTICLES.contains(&"750-495"));
    }

    fn studio_with_runtime_device() -> crate::Studio {
        let mut studio = crate::Studio::new();
        studio.runtimes = plc_catalog::RuntimeCatalog::discover(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"),
        );
        let model = studio
            .runtimes
            .models()
            .into_iter()
            .find(|m| m.model.id == "procerion-runtime")
            .unwrap();
        studio
            .add_instance(crate::add_device::DeviceSelection {
                name: "PFC200".into(),
                entry: model,
            })
            .unwrap();
        studio
    }

    #[test]
    fn the_local_rack_roundtrips_in_project_schema_fifteen() {
        let mut studio = studio_with_runtime_device();
        assert!(!studio
            .project_text()
            .unwrap()
            .contains("schema_version = 15"));
        let rack = LocalRack {
            head: "750-8212".into(),
            modules: lab(),
            sizes: Vec::new(),
        };
        studio.instances[0].local_io = Some(rack.clone());
        let text = studio.project_text().unwrap();
        assert!(text.contains("schema_version = 15"));
        let path = std::env::temp_dir().join(format!(
            "procerion-local-rack-{}.procerion",
            std::process::id()
        ));
        std::fs::write(&path, &text).unwrap();
        let devices = studio.prepare_project(&path).unwrap().3;
        assert_eq!(devices[0].local_io, Some(rack));
        std::fs::write(
            &path,
            text.replace("schema_version = 15", "schema_version = 14"),
        )
        .unwrap();
        let older = studio.prepare_project(&path);
        std::fs::remove_file(&path).unwrap();
        assert!(older.err().unwrap().contains("schema 15"));
    }

    #[test]
    fn offline_builds_are_for_the_controller_in_the_tree() {
        assert_eq!(platform("750-8212"), Some("linux-arm"));
        assert_eq!(platform("WAGO 750-8102"), Some("linux-arm"));
        assert_eq!(platform("750-362"), None);
        assert_eq!(platform("750-881"), None);
        let mut studio = studio_with_runtime_device();
        assert_eq!(studio.instances[0].runtime.build_target(), None);
        studio.instances[0].local_io = Some(LocalRack {
            head: "750-8212".into(),
            modules: Vec::new(),
            sizes: Vec::new(),
        });
        studio.sync_device_settings();
        assert_eq!(
            studio.instances[0].runtime.build_target().as_deref(),
            Some("linux-arm")
        );
    }

    #[test]
    fn couplers_with_areas_roundtrip_in_the_project_file() {
        let mut studio = studio_with_runtime_device();
        studio.instances[0].local_io = Some(LocalRack {
            head: "750-8212".into(),
            modules: lab(),
            sizes: Vec::new(),
        });
        let first = add_coupler(&mut studio.instances[0].remote_io, true);
        studio.instances[0].remote_io[0].endpoint = "192.168.10.225:502".into();
        studio.instances[0].remote_io[0].modules = lab();
        add_coupler(&mut studio.instances[0].remote_io, true);
        assert_eq!(first, 1);
        let text = studio.project_text().unwrap();
        let path = std::env::temp_dir().join(format!(
            "procerion-couplers-{}.procerion",
            std::process::id()
        ));
        std::fs::write(&path, &text).unwrap();
        let loaded = studio.prepare_project(&path);
        std::fs::remove_file(&path).unwrap();
        let devices = loaded.unwrap().3;
        assert_eq!(devices[0].remote_io, studio.instances[0].remote_io);
    }

    #[test]
    fn the_device_view_renders_every_station() {
        use eframe::egui;
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut studio = studio_with_runtime_device();
        let id = studio.instances[0].id;
        studio.select_device(Some(id));
        studio.open(crate::Tab::DeviceView);
        let render = |studio: &mut crate::Studio| {
            let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| studio.document(ui));
            });
        };
        render(&mut studio);
        studio.instances[0].local_io = Some(LocalRack {
            head: "750-8212".into(),
            modules: lab(),
            sizes: Vec::new(),
        });
        render(&mut studio);
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.endpoint = "192.168.10.225:502".into();
        coupler.modules = vec![
            module(1, "750-643"),
            module(2, "750-650"),
            module(3, "750-466"),
        ];
        studio.instances[0].remote_io.push(coupler);
        studio.device_view.station.insert(id, Station::Coupler(1));
        studio
            .device_view
            .selected
            .insert((id, Station::Coupler(1)), 1);
        let mut choice = Choice::new(MapType::Block);
        choice.name = "Damper".into();
        studio
            .device_view
            .choices
            .insert((id, Station::Coupler(1), 1, "In".into()), choice);
        render(&mut studio);
        render(&mut studio);
        assert_eq!(
            studio.device_view.station.get(&id),
            Some(&Station::Coupler(1))
        );
        assert_eq!(studio.instances[0].remote_io[0].modules.len(), 3);
    }

    fn texts(shapes: &[eframe::egui::epaint::ClippedShape]) -> String {
        fn walk(shape: &eframe::egui::Shape, out: &mut String) {
            match shape {
                eframe::egui::Shape::Text(text) => {
                    out.push_str(text.galley.text());
                    out.push('\n');
                }
                eframe::egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut out = String::new();
        shapes.iter().for_each(|s| walk(&s.shape, &mut out));
        out
    }

    /// Enheter med OpenPLC får også enhetsvisningen (racken og modullisten virker for alle),
    /// men oversikten varsler om adressene og lar ikke Main endres.
    #[test]
    fn an_openplc_device_has_the_device_view_too() {
        use eframe::egui;
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut studio = crate::Studio::new();
        studio.runtimes = plc_catalog::RuntimeCatalog::discover(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"),
        );
        let model = studio
            .runtimes
            .models()
            .into_iter()
            .find(|m| m.model.id == "openplc-v4")
            .unwrap();
        studio
            .add_instance(crate::add_device::DeviceSelection {
                name: "openplc_v4_1".into(),
                entry: model,
            })
            .unwrap();
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.modules = lab();
        studio.instances[0].remote_io.push(coupler);
        let id = studio.instances[0].id;
        let tree = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| studio.tree(ui));
        });
        let text = texts(&tree.shapes);
        assert!(
            text.contains(crate::i18n::tr("Enhetsvisning")),
            "tree: {text}"
        );
        assert!(text.contains("WAGO_750_362_1 · WAGO 750-362"), "tree: {text}");
        assert!(text.contains(crate::i18n::tr("I/O-konfigurasjon (OpenPLC)")));
        studio.select_device(Some(id));
        studio.device_view.station.insert(id, Station::Coupler(1));
        studio.open(crate::Tab::DeviceView);
        let view = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| studio.document(ui));
        });
        let text = texts(&view.shapes);
        assert!(
            text.contains("%IX32.0") || text.contains("%IX12.0"),
            "view: {text}"
        );
        assert!(text.contains("Procerion"));
    }

    #[test]
    fn a_module_becomes_a_structure() {
        assert_eq!(struct_type_name("750-466"), "ST_750_466");
        assert_eq!(struct_type_name("DI 2 (0x8201)"), "ST_DI_2");
        assert_eq!(
            endpoint_host("tls://192.168.10.90:7400"),
            "192.168.10.90:7400"
        );
        assert_eq!(endpoint_host("192.168.10.90"), "192.168.10.90");
        let (_, items) = items(&lab(), &Overrides::new());
        let plan = generate_struct(&items, 3, "Pump").unwrap();
        assert_eq!(plan.type_name, "ST_750_508");
        assert!(plan.dut.contains(
            "TYPE ST_750_508 :\nSTRUCT\n    Diag1 : BOOL; (* diagnostic bit of an output *)\n    Diag2 : BOOL; (* diagnostic bit of an output *)\n    DO1 : BOOL;\n    DO2 : BOOL;\nEND_STRUCT"
        ));
        let lines: Vec<&str> = plan
            .generated
            .declarations
            .iter()
            .map(|(_, l)| l.as_str())
            .collect();
        assert_eq!(
            lines[0],
            "Pump_Diag1 AT %IX32.4 : BOOL; (* slot 3 750-508 Diag1 *)"
        );
        assert!(lines.contains(&"Pump_DO1 AT %QX24.0 : BOOL; (* slot 3 750-508 DO1 *)"));
        assert_eq!(
            *lines.last().unwrap(),
            "Pump : ST_750_508; (* slot 3 750-508 *)"
        );
        assert_eq!(
            plan.generated.first,
            ["Pump.Diag1 := Pump_Diag1;", "Pump.Diag2 := Pump_Diag2;"]
        );
        assert_eq!(
            plan.generated.last,
            ["Pump_DO1 := Pump.DO1;", "Pump_DO2 := Pump.DO2;"]
        );
        let analog = generate_struct(&items, 8, "Tank").unwrap();
        assert!(analog.dut.contains("    AI1 : INT;\n    AI2 : INT;\n"));
        assert_eq!(
            analog.generated.first,
            ["Tank.AI1 := Tank_AI1;", "Tank.AI2 := Tank_AI2;"]
        );
        // Complex modules and bad names are refused.
        assert!(generate_struct(&items, 10, "Knx").is_err());
        assert!(generate_struct(&items, 8, "1Tank").is_err());
        assert!(generate_struct(&items, 0, "X").is_err());
    }

    #[test]
    fn the_network_view_renders_and_opens_stations() {
        use eframe::egui;
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut studio = studio_with_runtime_device();
        let id = studio.instances[0].id;
        studio.instances[0].local_io = Some(LocalRack {
            head: "750-8212".into(),
            modules: lab(),
            sizes: Vec::new(),
        });
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.endpoint = "192.168.10.225:502".into();
        coupler.modules = lab();
        studio.instances[0].remote_io.push(coupler);
        studio.instances[0]
            .remote_io
            .push(crate::io_topology::Coupler::wago(2));
        studio.select_device(Some(id));
        studio.device_view.network.insert(id, true);
        studio.open(crate::Tab::DeviceView);
        let output = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| studio.document(ui));
        });
        let text = texts(&output.shapes);
        assert!(text.contains("WAGO_750_362_1"), "{text}");
        assert!(text.contains("192.168.10.225:502"));
        assert!(text.contains(crate::i18n::tr("ingen IP-adresse")));
        assert!(text.contains("Ethernet"));
        assert_eq!(studio.device_view.network.get(&id), Some(&true));
    }

    /// The K-bus table the lab PFC200 (750-8212, 29 modules) printed on 20 Nov 2026.
    fn lab_kbus() -> plc_runtime_client::IoBus {
        // (label, number, input offset, output offset, input bits, output bits)
        type Row = (&'static str, Option<u16>, u16, u16, u16, u16);
        let rows: [Row; 29] = [
            ("2DI/2DO", None, 1344, 768, 2, 2),
            ("2DI/2DO", None, 1346, 770, 2, 2),
            ("2DI/2DO", None, 1348, 772, 2, 2),
            ("4DI", None, 1350, 0, 4, 0),
            ("4DI", None, 1354, 0, 4, 0),
            ("4DI", None, 1358, 0, 4, 0),
            ("750-459", Some(459), 0, 0, 64, 0),
            ("750-464", Some(464), 64, 0, 64, 0),
            ("750-464", Some(464), 128, 0, 64, 0),
            ("750-464", Some(464), 192, 0, 64, 0),
            ("8DI", None, 1362, 0, 8, 0),
            ("8DI", None, 1370, 0, 8, 0),
            ("750-643", Some(643), 256, 0, 64, 64),
            ("750-643", Some(643), 320, 64, 64, 64),
            ("750-643", Some(643), 384, 128, 64, 64),
            ("750-643", Some(643), 448, 192, 64, 64),
            ("750-455", Some(455), 512, 0, 64, 0),
            ("750-455", Some(455), 576, 0, 64, 0),
            ("750-455", Some(455), 640, 0, 64, 0),
            ("16DO", None, 0, 774, 0, 16),
            ("16DO", None, 0, 790, 0, 16),
            ("750-647", Some(647), 704, 256, 192, 192),
            ("750-646", Some(646), 896, 448, 192, 192),
            ("750-650", Some(650), 1088, 640, 32, 32),
            ("750-650", Some(650), 1120, 672, 48, 48),
            ("750-650", Some(650), 1168, 720, 48, 48),
            ("750-460", Some(460), 1216, 0, 64, 0),
            ("750-461", Some(461), 1280, 0, 32, 0),
            ("750-483", Some(483), 1312, 0, 32, 0),
        ];
        plc_runtime_client::IoBus {
            kind: "kbus".into(),
            modules: rows
                .iter()
                .enumerate()
                .map(
                    |(i, &(label, number, io, oo, ib, ob))| plc_runtime_client::IoModule {
                        position: i as u16 + 1,
                        label: label.into(),
                        number,
                        input_offset_bits: io,
                        output_offset_bits: oo,
                        input_bits: ib,
                        output_bits: ob,
                    },
                )
                .collect(),
            address: None,
            sizes: None,
            name: None,
            state: None,
            message: None,
        }
    }

    /// The lab coupler as the runtime reports it (plugin API v1.11): article numbers for the
    /// word modules, digital ones with their places after the words.
    fn lab_coupler_bus(address: &str) -> plc_runtime_client::IoBus {
        let [output_word_bits, input_word_bits, output_digital_bits, input_digital_bits] =
            io_addresses::layout(&lab(), &Overrides::new()).coupler_sizes();
        let digital =
            |position, label: &str, input_bits, output_bits| plc_runtime_client::IoModule {
                position,
                label: label.into(),
                number: None,
                input_offset_bits: 0,
                output_offset_bits: 0,
                input_bits,
                output_bits,
            };
        let numbered = |position, number: u16| plc_runtime_client::IoModule {
            position,
            label: format!("750-{number}"),
            number: Some(number),
            input_offset_bits: 0,
            output_offset_bits: 0,
            input_bits: 0,
            output_bits: 0,
        };
        plc_runtime_client::IoBus {
            kind: "modbus".into(),
            modules: vec![
                digital(1, "2DI", 2, 0),
                digital(2, "2DI", 2, 0),
                digital(3, "2DI/2DO", 2, 2),
                digital(4, "2DI/2DO", 2, 2),
                digital(5, "2DI/2DO", 2, 2),
                digital(6, "2DI/2DO", 2, 2),
                digital(7, "4DO", 0, 4),
                numbered(8, 466),
                numbered(9, 466),
                numbered(10, 1646),
            ],
            address: Some(address.into()),
            sizes: Some(plc_runtime_client::IoSizes {
                input_word_bits: input_word_bits as u16,
                output_word_bits: output_word_bits as u16,
                input_digital_bits: input_digital_bits as u16,
                output_digital_bits: output_digital_bits as u16,
            }),
            name: None,
            state: None,
            message: None,
        }
    }

    #[test]
    fn a_coupler_list_through_the_runtime_reads_like_the_coupler() {
        // Measured through the PFC runtime 22 Nov 2026: 192 / 256 word bits, 12 / 12 digital.
        assert_eq!(
            io_addresses::layout(&lab(), &Overrides::new()).coupler_sizes(),
            [192, 256, 12, 12]
        );
        let bus = lab_coupler_bus("192.168.10.225:502");
        let reading = coupler_reading(&bus).unwrap();
        // The codes the lab coupler gave (measured 1 Nov 2026), without its own number.
        assert_eq!(
            reading.modules[1..],
            [0x8201, 0x8201, 0x8203, 0x8203, 0x8203, 0x8203, 0x8402, 466, 466, 1646]
        );
        let (modules, differences) = io_addresses::from_coupler(&reading.modules, &lab());
        assert!(differences.is_empty(), "{differences:?}");
        assert_eq!(modules, lab());
        assert_eq!(
            io_addresses::compare(
                &io_addresses::layout(&lab(), &Overrides::new()),
                reading.sizes
            ),
            crate::i18n::tr("Stemmer med kobleren.")
        );
        // An empty project differs in every slot and gets the reported modules.
        let (modules, differences) = io_addresses::from_coupler(&reading.modules, &[]);
        assert_eq!(differences.len(), 10);
        assert_eq!(modules[0].model, "DI 2 (0x8201)");
        assert_eq!(modules[9].model, "753-1646");
        // Without the size registers (a K-bus table) there is no coupler reading.
        assert!(coupler_reading(&lab_kbus()).is_none());
    }

    #[test]
    fn the_runtime_list_is_found_for_each_coupler() {
        let own = lab_coupler_bus("192.168.10.225:502");
        let beside = [
            lab_coupler_bus("192.168.10.226:502"),
            lab_coupler_bus("192.168.10.225:502"),
        ];
        let kbus = lab_kbus();
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.endpoint = "192.168.10.225".into();
        // Area 0: the coupler is the runtime's own I/O.
        assert_eq!(runtime_bus_for(Some(&own), &beside, &coupler), Some(&own));
        assert_eq!(runtime_bus_for(Some(&kbus), &beside, &coupler), None);
        // Own area: one of the couplers beside the K-bus, by its address.
        coupler.input_offset = 1000;
        coupler.output_offset = 1000;
        assert_eq!(
            runtime_bus_for(Some(&kbus), &beside, &coupler),
            Some(&beside[1])
        );
        coupler.endpoint = "192.168.10.227:502".into();
        assert_eq!(runtime_bus_for(Some(&kbus), &beside, &coupler), None);
        assert_eq!(runtime_bus_for(None, &[], &coupler), None);
    }

    #[test]
    fn the_pfc_kbus_table_gives_the_same_addresses_as_studio() {
        let bus = lab_kbus();
        let (modules, differences, sizes) = from_kbus(&bus, &[]);
        assert_eq!(modules.len(), 29);
        assert_eq!(
            differences.len(),
            29,
            "an empty project differs in every slot"
        );
        assert_eq!(modules[0].model, "DI/DO 2 (0x8203)");
        assert_eq!(modules[19].model, "DO 16 (0x9002)");
        assert_eq!(modules[21].model, "753-647");
        assert_eq!(modules[22].model, "753-646");
        // The 750-650s have no size in Studio: they get the bits the runtime reports.
        assert_eq!(
            sizes,
            [
                Size {
                    slot: 24,
                    input_bytes: 4,
                    output_bytes: 4
                },
                Size {
                    slot: 25,
                    input_bytes: 6,
                    output_bytes: 6
                },
                Size {
                    slot: 26,
                    input_bytes: 6,
                    output_bytes: 6
                },
            ]
        );
        let overrides: Overrides = sizes
            .iter()
            .map(|s| (s.slot, (s.input_bytes, s.output_bytes)))
            .collect();
        // Every module starts where the PFC's own table says, with the same size.
        assert_eq!(
            check_offsets(&bus, &modules, &overrides),
            Vec::<String>::new()
        );
        let (layout, items) = items(&modules, &overrides);
        assert_eq!(layout.input_word_bytes, 168);
        assert_eq!(layout.output_word_bytes, 96);
        assert_eq!(item(&items, 13, "In").address.as_deref(), Some("%IB32"));
        assert_eq!(item(&items, 22, "Out").address.as_deref(), Some("%QB32"));
        assert_eq!(item(&items, 20, "DO1").address.as_deref(), Some("%QX96.6"));
        assert_eq!(item(&items, 12, "DI8").address.as_deref(), Some("%IX172.1"));
        // A project with the right modules keeps its own model texts and has no differences.
        let mut project = modules.clone();
        for slot in [1, 2, 3] {
            project[slot - 1].model = "750-508".into();
        }
        let (kept, differences, _) = from_kbus(&bus, &project);
        assert!(differences.is_empty(), "{differences:?}");
        assert_eq!(kept[0].model, "750-508");
        // A wrong size shows up.
        let mut wrong = overrides.clone();
        wrong.insert(24, (6, 6));
        let lines = check_offsets(&bus, &modules, &wrong);
        assert!(lines.iter().any(|l| l.contains("24")), "{lines:?}");
    }

    #[test]
    fn a_coupler_gets_its_own_part_of_the_image() {
        assert_eq!(shift("%IX32.0", 1000, 2000), "%IX1032.0");
        assert_eq!(shift("%QX24.1", 1000, 2000), "%QX2024.1");
        assert_eq!(shift("%IW3", 1000, 0), "%IW503");
        assert_eq!(shift("%QB8", 0, 1000), "%QB1008");
        let (_, items) = items_at(&lab(), &Overrides::new(), 1000, 1000);
        assert_eq!(item(&items, 1, "DI1").address.as_deref(), Some("%IX1032.0"));
        assert_eq!(item(&items, 3, "DO1").address.as_deref(), Some("%QX1024.0"));
        assert_eq!(item(&items, 8, "AI1").address.as_deref(), Some("%IW500"));
        assert_eq!(item(&items, 10, "In").address.as_deref(), Some("%IB1008"));
        assert_eq!(
            item(&items, 0, "DI byte 0").address.as_deref(),
            Some("%IB1032")
        );
        // WORD of the digital area still works on the moved address.
        let generated = generate(
            &items,
            &[(
                item(&items, 0, "DI byte 0"),
                named(MapType::Word, "R1_Inputs"),
            )],
        )
        .unwrap();
        assert!(generated.declarations[0]
            .1
            .starts_with("R1_Inputs AT %IW516 : WORD;"));
        assert_eq!(prefix(Station::Local), "");
        assert_eq!(prefix(Station::Coupler(1)), "R1_");
        // New couplers: 1000, 2000, …; with another runtime none.
        let mut couplers = Vec::new();
        let first = add_coupler(&mut couplers, true);
        let second = add_coupler(&mut couplers, true);
        add_coupler(&mut couplers, false);
        assert_eq!((first, second), (1, 2));
        assert_eq!(
            couplers.iter().map(|c| c.input_offset).collect::<Vec<_>>(),
            [1000, 2000, 0]
        );
    }

    #[test]
    fn the_couplers_go_into_the_package_when_their_areas_fit() {
        let rack = LocalRack {
            head: "750-8212".into(),
            modules: lab(),
            sizes: Vec::new(),
        };
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.modules = lab();
        // Area 0: the runtime's own source, not in the package.
        assert!(io_sources(&[coupler.clone()], Some(&rack)).is_none());
        coupler.input_offset = 1000;
        coupler.output_offset = 1000;
        assert!(io_sources(&[coupler.clone()], Some(&rack))
            .unwrap()
            .unwrap_err()
            .contains(crate::i18n::tr("mangler IP-adresse")));
        coupler.endpoint = "192.168.10.225:502".into();
        let json = io_sources(&[coupler.clone()], Some(&rack))
            .unwrap()
            .unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["format"], 1);
        assert_eq!(value["remote"][0]["address"], "192.168.10.225:502");
        assert_eq!(value["remote"][0]["input_offset"], 1000);
        // The runtime reads it.
        assert_eq!(
            procerion_runtime_io_json_fields(&json),
            [
                "address",
                "input_offset",
                "kind",
                "output_offset",
                "unit",
                "watchdog_ms"
            ]
        );
        // A second coupler inside the first one's area is refused; one after it is fine.
        let mut second = crate::io_topology::Coupler::wago(2);
        second.endpoint = "192.168.10.226:502".into();
        second.modules = lab();
        second.input_offset = 1010;
        second.output_offset = 1010;
        assert!(io_sources(&[coupler.clone(), second.clone()], Some(&rack))
            .unwrap()
            .is_err());
        second.input_offset = 2000;
        second.output_offset = 2000;
        let json = io_sources(&[second.clone(), coupler.clone()], Some(&rack))
            .unwrap()
            .unwrap();
        assert!(json.find("192.168.10.225").unwrap() < json.find("192.168.10.226").unwrap());
        // A controller image that reaches into the coupler's area is refused.
        coupler.input_offset = 20;
        assert!(io_sources(&[coupler], Some(&rack)).unwrap().is_err());
    }

    #[test]
    fn couplers_of_other_manufacturers_go_into_fieldbus_json() {
        let rack = LocalRack {
            head: "750-8212".into(),
            modules: lab(),
            sizes: Vec::new(),
        };
        let mut wago = crate::io_topology::Coupler::wago(1);
        wago.modules = lab();
        wago.endpoint = "192.168.10.225:502".into();
        wago.input_offset = 1000;
        wago.output_offset = 1000;
        // The 750-362 alone: io.json still names it, and fieldbus.json does too (without a
        // catalog, with the runtime's built-in registers).
        assert!(!needs_fieldbus(std::slice::from_ref(&wago)));
        assert!(io_sources(std::slice::from_ref(&wago), Some(&rack)).unwrap().is_ok());
        let json = fieldbus_sources(std::slice::from_ref(&wago), Some(&rack)).unwrap().unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["format"], 1);
        let device = &value["buses"][0]["devices"][0];
        assert_eq!(value["buses"][0]["protocol"], "modbus");
        assert_eq!((&device["vendor"], &device["article"]), (&"wago".into(), &"750-362".into()));
        assert_eq!(device["address"], "192.168.10.225:502");
        assert_eq!(device["communication"]["profile"], "process-image");
        let mut keys: Vec<&String> = device.as_object().unwrap().keys().collect();
        keys.sort();
        // The fields of the runtime's fieldbus::Device.
        assert_eq!(
            keys,
            ["address", "article", "communication", "input_offset", "name", "output_offset", "unit", "vendor", "watchdog_ms"]
        );

        // An EtherCAT coupler: only fieldbus.json can name it, on a bus of its own, without
        // an IP address.
        let mut ek = crate::io_topology::Coupler::wago(2);
        ek.definition = crate::io_topology::definition_for("beckhoff", "EK1100");
        ek.protocol = "ethercat".into();
        ek.bus = "beckhoff-ebus".into();
        ek.name = "EK1".into();
        ek.validate().unwrap();
        // Its endpoint is the PLC's network interface the line is on, not an IP address.
        ek.endpoint = "eth1".into();
        ek.validate().unwrap();
        let mut wrong = ek.clone();
        wrong.endpoint = "192.168.1.1:502 x".into();
        assert!(wrong.validate().is_err());
        ek.input_offset = 2000;
        ek.output_offset = 2000;
        let both = [wago.clone(), ek.clone()];
        assert!(needs_fieldbus(&both));
        assert!(io_sources(&both, Some(&rack)).unwrap().unwrap_err().contains("750-362"));
        let value: serde_json::Value =
            serde_json::from_str(&fieldbus_sources(&both, Some(&rack)).unwrap().unwrap()).unwrap();
        assert_eq!(value["buses"].as_array().unwrap().len(), 2);
        let ethercat = &value["buses"][1];
        assert_eq!(ethercat["protocol"], "ethercat");
        assert_eq!(ethercat["interface"], "eth1");
        assert_eq!(scan_request(&ek).unwrap().interface.as_deref(), Some("eth1"));
        assert_eq!(ethercat["devices"][0]["article"], "EK1100");
        assert!(ethercat["devices"][0].get("address").is_none());
        // A Modbus coupler still needs its address.
        wago.endpoint.clear();
        assert!(fieldbus_sources(&[wago, ek.clone()], Some(&rack)).unwrap().is_err());
        // A PROFINET coupler needs its PROFINET tables from the catalog (none in tests).
        let pn = profinet_coupler(ek.id);
        let error = fieldbus_sources(&[pn], Some(&rack)).unwrap().unwrap_err();
        assert!(error.contains("ingen PROFINET-beskrivelse") || error.contains("no PROFINET description"), "{error}");
    }

    #[test]
    fn a_field_device_sends_its_points_with_their_places() {
        use crate::device_catalog::Direction as Way;
        use crate::field_points::tests::point;
        crate::field_points::set_for_test(
            "acme",
            "HP-1",
            vec![
                point("Alarm", Way::Input, "BOOL", "discrete", 1),
                point("Supply", Way::Input, "REAL", "input", 5),
                point("Setpoint", Way::InOut, "INT", "holding", 40),
            ],
        );
        let mut pump = crate::io_topology::Coupler::wago(7);
        pump.definition = crate::io_topology::definition_for("acme", "HP-1");
        pump.name = "Varmepumpe".into();
        pump.endpoint = "192.168.10.230:502".into();
        pump.modules.clear();
        pump.input_offset = 2000;
        pump.output_offset = 2000;
        let value: serde_json::Value =
            serde_json::from_str(&fieldbus_sources(std::slice::from_ref(&pump), None).unwrap().unwrap()).unwrap();
        let device = &value["buses"][0]["devices"][0];
        assert_eq!(value["buses"][0]["protocol"], "modbus");
        assert_eq!(device["address"], "192.168.10.230:502");
        assert!(device.get("watchdog_ms").is_none());
        let points = device["points"].as_array().unwrap();
        assert_eq!(points.len(), 4);
        assert_eq!((&points[1]["name"], &points[1]["byte"]), (&"Supply".into(), &4.into()));
        assert_eq!(points[3]["direction"], "output");
        // A field device's area starts on a multiple of 8.
        pump.input_offset = 2004;
        let error = fieldbus_sources(&[pump], None).unwrap().unwrap_err();
        assert!(error.contains("multiplum av 8") || error.contains("multiple of 8"), "{error}");
    }

    #[test]
    fn a_generic_modbus_device_sends_its_own_register_list() {
        let mut device = crate::io_topology::Coupler::generic_modbus(3);
        device.endpoint = "192.168.10.231:502".into();
        device.input_offset = 3000;
        device.output_offset = 3000;
        device.validate().unwrap();
        assert!(coupler_offers(9).iter().any(|(_, offers)| offers.iter().any(|o| o.coupler.is_generic_modbus())));
        // Without points it cannot be built.
        let error = fieldbus_sources(std::slice::from_ref(&device), None).unwrap().unwrap_err();
        assert!(error.contains("ingen punkter") || error.contains("no points"), "{error}");
        let import = crate::field_list::from_csv(
            "Navn;Adresse;Retning;Format;Skala\nTilluft;30001;R;S16;0,1\nSettpunkt;40002;R/W;;\n",
            false,
        )
        .unwrap();
        device.points = import.points;
        device.reading = Some(crate::io_topology::PointReading { max_registers: 10, ..Default::default() });
        let value: serde_json::Value =
            serde_json::from_str(&fieldbus_sources(std::slice::from_ref(&device), None).unwrap().unwrap()).unwrap();
        let sent = &value["buses"][0]["devices"][0];
        assert_eq!((&sent["vendor"], &sent["article"]), (&"generic".into(), &"modbus-tcp".into()));
        assert_eq!(sent["communication"]["max_registers"], 10);
        let points = sent["points"].as_array().unwrap();
        // Tilluft, and Settpunkt as an input and an output.
        assert_eq!(points.len(), 3);
        assert_eq!(points[0]["modbus"]["format"], "int16");
        assert_eq!(points[0]["scale"], 0.1);
        // The project file keeps the list.
        let text = toml::to_string(&device).unwrap();
        let back: crate::io_topology::Coupler = toml::from_str(&text).unwrap();
        assert_eq!(back, device);
    }

    #[test]
    fn a_bacnet_device_sends_its_objects_address_and_priority() {
        let mut device = crate::io_topology::Coupler::generic_bacnet(4);
        device.input_offset = 3200;
        device.output_offset = 3200;
        device.validate().unwrap();
        assert!(coupler_offers(9).iter().any(|(_, offers)| offers.iter().any(|o| o.coupler.is_bacnet())));
        // Without an address or objects it cannot be built.
        let error = fieldbus_sources(std::slice::from_ref(&device), None).unwrap().unwrap_err();
        assert!(error.contains("IP"), "{error}");
        device.endpoint = "192.168.10.240".into();
        let error = fieldbus_sources(std::slice::from_ref(&device), None).unwrap().unwrap_err();
        assert!(error.contains("EDE"), "{error}");
        let ede = "VERSION_OF_LAYOUT;2.2\n# keyname;device obj.-instance;object-name;object-type;object-instance;description;present-value-default;min-present-value;max-present-value;settable;supports COV;hi-limit;low-limit;state-text-reference;unit-code\n\
            T;1030;Room temp;0;1;;;;;N;;;;;62\nSP;1030;Set point;2;2;;;;;Y;;;;;62\nFan;1030;Fan;4;1;;;;;Y;;;;;\n";
        device.objects = crate::bacnet_list::from_ede(ede, None).unwrap().points;
        let settings = device.bacnet.as_mut().unwrap();
        settings.device_instance = Some(1030);
        settings.priority = 12;
        settings.relinquish = true;
        let value: serde_json::Value =
            serde_json::from_str(&fieldbus_sources(std::slice::from_ref(&device), None).unwrap().unwrap()).unwrap();
        let bus = &value["buses"][0];
        assert_eq!(bus["protocol"], "bacnet");
        assert!(bus.get("interface").is_none());
        let sent = &bus["devices"][0];
        assert_eq!((&sent["vendor"], &sent["article"], &sent["address"]), (&"generic".into(), &"bacnet-ip".into(), &"192.168.10.240".into()));
        assert_eq!(sent["communication"]["priority"], 12);
        assert_eq!(sent["communication"]["on_stop"], "relinquish");
        assert_eq!(sent["communication"]["device_instance"], 1030);
        let points = sent["points"].as_array().unwrap();
        // Room temp; Set point and Fan as inputs and outputs.
        assert_eq!(points.len(), 5);
        assert_eq!(points[0]["bacnet"], serde_json::json!({"object": "analog-input", "instance": 1}));
        assert!(points.iter().all(|p| p.get("modbus").is_none()));
        assert!(crate::field_points::has_bacnet(&serde_json::to_string(&value).unwrap()));
        assert!(!crate::field_points::has_bacnet_cov(&serde_json::to_string(&value).unwrap()));
        device.bacnet.as_mut().unwrap().cov = true;
        let with_cov = fieldbus_sources(std::slice::from_ref(&device), None).unwrap().unwrap();
        assert!(crate::field_points::has_bacnet_cov(&with_cov));
        device.bacnet.as_mut().unwrap().cov = false;
        // A Who-Is asks for its instance at its address.
        let scan = scan_request(&device).unwrap();
        assert_eq!((scan.protocol.as_str(), scan.address.as_deref()), ("bacnet", Some("192.168.10.240")));
        assert_eq!(scan.communication["device_instance"], 1030);
        // The project file keeps the objects and the settings.
        let text = toml::to_string(&device).unwrap();
        let back: crate::io_topology::Coupler = toml::from_str(&text).unwrap();
        assert_eq!(back, device);
        // A BACnet line in the network view when the runtime drives it.
        let lines = network_lines(&[], |p| Some(p == "bacnet"));
        assert!(lines.iter().any(|l| l.protocol == "bacnet-ip"));
    }

    #[test]
    fn modbus_rtu_devices_share_their_port_with_one_line_setting() {
        let import = crate::field_list::from_csv("name;address\nEnergy;30001\n", false).unwrap();
        let meter = |id: u64, unit: u8, at: u32| {
            let mut m = crate::io_topology::Coupler::generic_rtu(id);
            m.endpoint = "/dev/ttyO0".into();
            m.unit = unit;
            m.points = import.points.clone();
            m.input_offset = at;
            m.output_offset = at;
            m.validate().unwrap();
            m
        };
        let (a, b) = (meter(1, 1, 3000), meter(2, 2, 3008));
        assert!(coupler_offers(5).iter().any(|(_, offers)| offers.iter().any(|o| o.coupler.is_rtu())));
        let text = fieldbus_sources(&[a.clone(), b.clone()], None).unwrap().unwrap();
        assert!(crate::field_points::has_serial_line(&text));
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        let bus = &value["buses"][0];
        assert_eq!(bus["protocol"], "modbus-rtu");
        assert_eq!(bus["devices"].as_array().unwrap().len(), 2);
        assert_eq!(bus["devices"][1]["address"], "/dev/ttyO0");
        assert_eq!(bus["devices"][1]["line"]["baud"], 19200);
        assert_eq!(bus["devices"][1]["line"]["parity"], "even");
        // Another baud on the same port, the same unit twice, or no port: refused.
        let mut slow = b.clone();
        slow.line = Some(crate::io_topology::SerialLine { baud: 9600, ..Default::default() });
        assert!(fieldbus_sources(&[a.clone(), slow], None).unwrap().is_err());
        let mut twin = b.clone();
        twin.unit = 1;
        assert!(fieldbus_sources(&[a.clone(), twin], None).unwrap().unwrap_err().contains("unit 1"));
        let mut portless = a.clone();
        portless.endpoint.clear();
        assert!(fieldbus_sources(&[portless], None).unwrap().is_err());
        // Port names.
        assert!(crate::io_topology::valid_serial_port("/dev/ttyUSB0"));
        assert!(crate::io_topology::valid_serial_port("COM12"));
        assert!(!crate::io_topology::valid_serial_port("/dev/../etc/passwd"));
        assert!(!crate::io_topology::valid_serial_port("192.168.1.2:502"));
        let mut wrong = a;
        wrong.line = Some(crate::io_topology::SerialLine { baud: 1000, ..Default::default() });
        assert!(wrong.validate().is_err());
    }

    /// A WAGO 750-375 as Studio adds it, with a DI8, an AI4 and a DO8.
    fn profinet_coupler(id: u64) -> crate::io_topology::Coupler {
        let mut pn = crate::io_topology::Coupler::wago(id);
        pn.definition = crate::io_topology::definition_for("wago", "750-375");
        pn.protocol = "profinet".into();
        pn.bus = "wago-kbus".into();
        pn.name = "Tilluft Øst".into();
        pn.endpoint = "eth1".into();
        pn.input_offset = 1000;
        pn.output_offset = 1000;
        pn.modules = vec![module(1, "750-430"), module(2, "750-455"), module(3, "750-530")];
        pn
    }

    /// The catalog's PROFINET tables for those modules, as the GSDML gives them (shortened).
    fn profinet_tables() -> serde_json::Value {
        serde_json::json!({
            "access_point": "DIM 41", "ident": "0x0b000177", "slots": "0..250",
            "submodule": [{"subslot": 1, "ident": "0x1a000000", "input": 0, "output": 0,
                "record": [{"index": 16384, "data": "0000", "name": "Coupler", "fields": "DAP/16384"}]}],
            "module": [
                {"id": "0430", "order": "75x-430", "ident": "0x8801", "submodule": [
                    {"subslot": 1, "ident": "0x45000003", "use": "alternative", "input": 4, "output": 0},
                    {"subslot": 1, "ident": "0x43000003", "use": "default", "input": 1, "output": 0}]},
                {"id": "0455", "order": "75x-455(/0..-000)", "ident": "0x9455", "submodule": [
                    {"subslot": 1, "ident": "0x54d20002", "use": "default", "input": 8, "output": 0,
                     "input_types": ["Integer16", "Integer16", "Integer16", "Integer16"],
                     "record": [{"index": 16384, "data": "00000000", "name": "General module/channel parameters",
                                 "fields": "AI4/16384"}]}]},
                {"id": "0530", "order": "75x-530", "ident": "0x8530", "submodule": [
                    {"subslot": 1, "ident": "0x23000000", "input": 0, "output": 1}]},
                {"id": "0652", "order": "75x-652", "ident": "0x9652", "submodule": [
                    {"subslot": 1, "ident": "0x61000000", "input": 24, "output": 24}]}
            ],
            "fields": {
                "AI4/16384": [
                    {"name": "Channel diagnosis", "group": "AI Instance 1 at connector 1", "byte": 3, "bit": 7,
                     "type": "Bit", "default": 0, "values": "IDV_DIAGNOSIS"}
                ],
                "DAP/16384": [{"name": "Behaviour on fieldbus failure", "byte": 1, "bit": 3, "type": "BitArea",
                               "bits": 2, "default": 0, "allowed": "0..2"}]
            },
            "values": {"IDV_DIAGNOSIS": [{"value": 0, "text": "deactivated"}, {"value": 1, "text": "activated"}]}
        })
    }

    #[test]
    fn a_profinet_couplers_parameters_go_to_its_driver_as_records() {
        let tables = profinet_tables();
        let mut pn = profinet_coupler(7);
        // Channel diagnosis on for the AI4's first channel, and the coupler's own setting.
        let records = crate::profinet_parameters::module_records(&tables, "750-455", "");
        let field = &records[0].fields[0];
        assert_eq!(field.value_text(1), "activated");
        crate::profinet_parameters::set(&mut pn.modules[1].parameters, &records[0], field, 1);
        let head = crate::profinet_parameters::head_records(&tables);
        crate::profinet_parameters::set(&mut pn.parameters, &head[0], &head[0].fields[0], 2);
        let (_, modules, _) = profinet_device(&pn, &[&pn], &tables).unwrap();
        assert_eq!(modules[0], serde_json::json!({"slot": 0, "records": [{"subslot": 1, "index": 16384, "data": "0010"}]}));
        assert_eq!(
            modules[2],
            serde_json::json!({"slot": 2, "module": "0455", "records": [{"subslot": 1, "index": 16384, "data": "00000080"}]})
        );
        assert!(modules[1].get("records").is_none());
        // The project keeps them; a value the catalog does not allow stops the build.
        let text = toml::to_string(&pn).unwrap();
        assert_eq!(toml::from_str::<crate::io_topology::Coupler>(&text).unwrap(), pn);
        pn.parameters[0].value = 3;
        let error = profinet_device(&pn, &[&pn], &tables).unwrap_err();
        assert!(error.contains("Behaviour on fieldbus failure"), "{error}");
        // The driver gets the modules the coupler uses, without the settings' texts.
        let sent = crate::profinet_parameters::for_driver(&tables, Some(&["0455"]));
        assert_eq!(sent["module"].as_array().unwrap().len(), 1);
        assert!(sent.get("fields").is_none());
    }

    #[test]
    fn a_profinet_coupler_lays_out_its_modules_as_its_driver_does() {
        let pn = profinet_coupler(7);
        let tables = profinet_tables();
        let (layout, items) = items_at_packed(Some(&tables), &pn.modules, &Overrides::new(), 1000, 1000);
        let at = |slot: u16, channel: &str| {
            items.iter().find(|i| i.slot == slot && i.channel == channel).and_then(|i| i.address.clone())
        };
        // DI8: its one byte (the preset submodule, not the 4-byte one) from 1000.
        assert_eq!(at(1, "DI1").as_deref(), Some("%IX1000.0"));
        assert_eq!(at(1, "DI8").as_deref(), Some("%IX1000.7"));
        // AI4: four Integer16 from the next even byte, one INT each.
        assert_eq!(at(2, "AI1").as_deref(), Some("%IW501"));
        assert_eq!(at(2, "AI4").as_deref(), Some("%IW504"));
        let ai = items.iter().find(|i| i.slot == 2).unwrap();
        assert_eq!(ai.types[0], MapType::Int);
        // DO8: the first output byte.
        assert_eq!(at(3, "DO1").as_deref(), Some("%QX1000.0"));
        assert_eq!(image_bytes(&layout), (10, 1));
        // A module the device does not take leaves the addresses after it unknown.
        let mut odd = pn.modules.clone();
        odd.insert(0, module(1, "750-999"));
        renumber(&mut odd);
        let (layout, items) = items_packed(Some(&tables), &odd, &Overrides::new());
        assert_eq!(layout.unknown, vec![(1, "750-999".to_owned())]);
        assert!(items.iter().filter(|i| i.slot > 1).all(|i| i.address.is_none()));
        // A complex module is its bytes.
        let (_, items) = items_packed(Some(&tables), &[module(1, "750-652")], &Overrides::new());
        assert_eq!(items[0].address.as_deref(), Some("%IB0"));
        assert_eq!(items[0].bytes, 24);
    }

    #[test]
    fn a_profinet_coupler_is_read_through_the_runtime_by_its_name_of_station() {
        let pn = profinet_coupler(7);
        let request = scan_request(&pn).unwrap();
        assert_eq!(request.address.as_deref(), Some("tilluft-ost"));
        assert_eq!(request.interface.as_deref(), Some("eth1"));
        // The driver's answer: slots with catalog IDs, one ident the catalog does not have.
        let module = |position: u16, label: &str| plc_runtime_client::IoModule {
            position,
            label: label.into(),
            number: None,
            input_offset_bits: 0,
            output_offset_bits: 0,
            input_bits: 0,
            output_bits: 0,
        };
        let result = plc_runtime_client::bus::ScanResult {
            protocol: "profinet".into(),
            devices: vec![plc_runtime_client::bus::ScannedDevice {
                position: 1,
                address: Some("192.168.10.61".into()),
                identity: [
                    ("name_of_station".to_owned(), "tilluft-ost".into()),
                    ("order".to_owned(), "750-375".into()),
                    ("serial".to_owned(), "123".into()),
                    ("firmware".to_owned(), "V2.8.1".into()),
                    ("access_point".to_owned(), "0x0b000177".into()),
                    ("access_point_matches".to_owned(), true.into()),
                ]
                .into(),
                label: Some("750-375".into()),
                modules: vec![module(1, "0430"), module(2, "0652"), module(3, "0x0bad0001")],
            }],
        };
        let (reported, line) = profinet_reading(&result).unwrap();
        assert!(line.contains("tilluft-ost") && line.contains("V2.8.1"), "{line}");
        assert_eq!(reported[1], (2, "0652".to_owned()));
        let (list, differences) = profinet_compare(&reported, &pn.modules, &profinet_tables());
        // Slot 1 stays the project's, slot 2 becomes the 750-652, slot 3 is unknown.
        assert_eq!(list[0], pn.modules[0]);
        assert_eq!(list[1].model, "750-652");
        assert_eq!(list[2].model, "0x0bad0001");
        assert_eq!(differences.len(), 3, "{differences:?}");
        // The same modules: nothing differs.
        let same = vec![(1, "0430".to_owned()), (2, "0455".to_owned()), (3, "0530".to_owned())];
        assert!(profinet_compare(&same, &pn.modules, &profinet_tables()).1.is_empty());
        // A project module the coupler does not have.
        assert_eq!(profinet_compare(&same[..2], &pn.modules, &profinet_tables()).1.len(), 1);
        assert_eq!(model_from_order("75x-455(/0..-000)"), "750-455");
        assert_eq!(model_from_order("75x-452/000-200"), "750-452/000-200");
        // A plain DCP scan of the network is not a reading of one coupler.
        let mut plain = result.clone();
        plain.devices[0].identity.remove("access_point");
        assert!(profinet_reading(&plain).is_none());
    }

    #[test]
    fn a_profinet_coupler_goes_to_its_driver_with_its_name_of_station_and_modules() {
        let pn = profinet_coupler(7);
        let tables = profinet_tables();
        let (station, modules, ids) = profinet_device(&pn, &[&pn], &tables).unwrap();
        assert_eq!(station, "tilluft-ost");
        assert_eq!(ids, ["0430", "0455", "0530"]);
        assert_eq!(
            modules,
            serde_json::json!([{"slot": 1, "module": "0430"}, {"slot": 2, "module": "0455"}, {"slot": 3, "module": "0530"}])
        );
        // Two couplers may not share a name of station.
        let mut twin = profinet_coupler(8);
        twin.name = "tilluft-ØST".into();
        assert!(profinet_device(&pn, &[&pn, &twin], &tables).unwrap_err().contains("tilluft-ost"));
        // A module the catalog does not know, and an area not on a multiple of 4.
        let mut odd = profinet_coupler(7);
        odd.modules.push(module(4, "750-999"));
        assert!(profinet_device(&odd, &[&odd], &tables).unwrap_err().contains("750-999"));
        let mut skew = profinet_coupler(7);
        skew.input_offset = 1002;
        assert!(profinet_device(&skew, &[&skew], &tables).is_err());
        assert!(profinet_device(&pn, &[&pn], &serde_json::Value::Null).is_err());
        // A chosen submodule goes with its module; one the module does not offer stops the build.
        let mut chosen = profinet_coupler(7);
        chosen.modules[0].submodule = "0x45000003".into();
        let (_, modules, _) = profinet_device(&chosen, &[&chosen], &tables).unwrap();
        assert_eq!(modules[0], serde_json::json!({"slot": 1, "module": "0430", "submodule": "0x45000003"}));
        chosen.modules[0].submodule = "0x99".into();
        assert!(profinet_device(&chosen, &[&chosen], &tables).unwrap_err().contains("0x99"));
    }

    #[test]
    fn a_profinet_module_takes_the_submodule_chosen_for_it() {
        let tables = profinet_tables();
        let choices = io_addresses::profinet_choices(&tables, "750-430");
        assert_eq!(choices.len(), 2);
        assert!(choices[1].preset && !choices[0].preset);
        assert_eq!((choices[0].ident.as_str(), choices[0].input), ("0x45000003", 4));
        // A module with one submodule per subslot has nothing to choose.
        assert!(io_addresses::profinet_choices(&tables, "750-455").is_empty());
        // 750-430 as four bytes: its channels from its first byte, the three after as bytes, and
        // the 750-455 after it moves on by three bytes.
        let mut pn = profinet_coupler(7);
        pn.modules[0].submodule = "0x45000003".into();
        let (layout, items) = items_at_packed(Some(&tables), &pn.modules, &Overrides::new(), 1000, 1000);
        let item = |slot: u16, channel: &str| items.iter().find(|i| i.slot == slot && i.channel == channel).unwrap();
        assert_eq!(item(1, "DI8").address.as_deref(), Some("%IX1000.7"));
        let extra = item(1, "In");
        assert_eq!((extra.address.as_deref(), extra.bytes), (Some("%IB1001"), 3));
        assert_eq!(extra.types, vec![MapType::Bytes]);
        assert_eq!(item(2, "AI1").address.as_deref(), Some("%IW502"));
        assert_eq!(image_bytes(&layout), (12, 1));
        // The choice by name works as well; the preset by name is the same as none.
        pn.modules[0].submodule = "0x43000003".into();
        let (layout, _) = items_packed(Some(&tables), &pn.modules, &Overrides::new());
        assert_eq!(image_bytes(&layout), (10, 1));
    }

    #[test]
    fn every_network_has_its_own_line() {
        let wago = crate::io_topology::Coupler::wago(1);
        let mut ek = crate::io_topology::Coupler::wago(2);
        ek.definition = crate::io_topology::definition_for("beckhoff", "BK1120");
        ek.protocol = "ethercat".into();
        ek.bus = "beckhoff-kbus".into();
        // Without a runtime: Ethernet always, EtherCAT because a coupler is on it.
        let lines = network_lines(&[wago.clone(), ek.clone()], |_| None);
        let protocols: Vec<&str> = lines.iter().map(|l| l.protocol.as_str()).collect();
        assert_eq!(protocols, ["modbus-tcp", "ethercat"]);
        assert_eq!(lines[0].boxes.len(), 1);
        assert_eq!(lines[1].boxes[0].station, Station::Coupler(2));
        assert!(lines.iter().all(|l| l.warning.is_none()));
        // A runtime without an EtherCAT driver: the line says so; the 750-362 needs none.
        let lines = network_lines(&[wago.clone(), ek], |p| Some(p == "modbus"));
        assert!(lines[0].warning.is_none());
        assert!(lines[1].warning.as_deref().unwrap().contains("ethercat"));
        // A runtime that drives EtherCAT offers its line before any device is on it.
        let lines = network_lines(&[wago], |p| Some(p == "ethercat" || p == "modbus"));
        assert_eq!(lines.len(), 2);
        assert!(lines[1].boxes.is_empty());
        // Only the Ethernet line otherwise.
        assert_eq!(network_lines(&[], |_| Some(false)).len(), 1);
        // A runtime with the PROFINET driver gets its line, named PROFINET.
        let lines = network_lines(&[], |p| Some(p == "modbus" || p == "profinet"));
        assert_eq!(lines.iter().map(|l| l.protocol.as_str()).collect::<Vec<_>>(), ["modbus-tcp", "profinet"]);
        assert_eq!(lines[1].label, "PROFINET");
    }

    #[test]
    fn a_scan_through_the_runtime_reads_like_the_coupler() {
        let mut coupler = crate::io_topology::Coupler::wago(1);
        assert!(scan_request(&coupler).is_none(), "a Modbus coupler needs its address");
        coupler.endpoint = "192.168.10.225:502".into();
        coupler.unit = 3;
        let request = scan_request(&coupler).unwrap();
        assert_eq!((request.protocol.as_str(), request.address.as_deref(), request.unit), ("modbus", Some("192.168.10.225:502"), Some(3)));
        request.validate().unwrap();
        let module = |position, number| plc_runtime_client::IoModule {
            position,
            label: format!("750-{number}"),
            number: Some(number),
            input_offset_bits: 0,
            output_offset_bits: 0,
            input_bits: 0,
            output_bits: 0,
        };
        let mut device = plc_runtime_client::bus::ScannedDevice {
            position: 1,
            address: request.address.clone(),
            identity: Default::default(),
            label: None,
            modules: vec![module(1, 459), module(2, 559)],
        };
        let result = |device: &plc_runtime_client::bus::ScannedDevice| plc_runtime_client::bus::ScanResult {
            protocol: "modbus".into(),
            devices: vec![device.clone()],
        };
        assert!(scanned_reading(&result(&device)).is_none(), "no image sizes, nothing to compare");
        device.identity.insert(
            "sizes".into(),
            serde_json::json!({"input_word_bits": 64, "output_word_bits": 32, "input_digital_bits": 0, "output_digital_bits": 0}),
        );
        let reading = scanned_reading(&result(&device)).unwrap();
        assert_eq!(reading.modules, [0, 459, 559]);
        assert_eq!(reading.sizes, [32, 64, 0, 0]);
    }

    fn procerion_runtime_io_json_fields(json: &str) -> Vec<String> {
        let value: serde_json::Value = serde_json::from_str(json).unwrap();
        let mut keys: Vec<String> = value["remote"][0]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        keys.sort();
        keys
    }

    #[test]
    fn declarations_go_into_a_gvl() {
        let lines = vec![
            (
                "R1_S1_DI1".to_owned(),
                "R1_S1_DI1 AT %IX1032.0 : BOOL;".to_owned(),
            ),
            (
                "R1_S3_DO1".to_owned(),
                "R1_S3_DO1 AT %QX1024.0 : BOOL;".to_owned(),
            ),
        ];
        let made = insert_into_gvl("", &lines).unwrap();
        assert_eq!(
            made,
            "VAR_GLOBAL\n    R1_S1_DI1 AT %IX1032.0 : BOOL;\n    R1_S3_DO1 AT %QX1024.0 : BOOL;\nEND_VAR\n"
        );
        assert!(insert_into_gvl(&made, &lines).is_none());
        let existing = "VAR_GLOBAL\n    Enable : BOOL := FALSE;\nEND_VAR\n";
        let after = insert_into_gvl(existing, &lines[..1]).unwrap();
        assert_eq!(
            after,
            "VAR_GLOBAL\n    R1_S1_DI1 AT %IX1032.0 : BOOL;\n    Enable : BOOL := FALSE;\nEND_VAR\n"
        );
        assert_eq!(
            declared_addresses(&after)
                .get("%IX1032.0")
                .map(|(n, _)| n.as_str()),
            Some("R1_S1_DI1")
        );
    }

    #[test]
    fn insert_writes_to_main_or_a_gvl() {
        let mut studio = studio_with_runtime_device();
        let id = studio.instances[0].id;
        studio.select_device(Some(id));
        studio.source = "PROGRAM Main\nVAR\n    X : INT;\nEND_VAR\nX := 1;\nEND_PROGRAM\n".into();
        let (_, items) = items_at(&lab(), &Overrides::new(), 1000, 1000);
        let mut level = named(MapType::Scaled, "R1_Level");
        level.engineering = (0.0, 10.0);
        let generated = generate(
            &items,
            &[
                (item(&items, 1, "DI1"), named(MapType::Bool, "R1_Start")),
                (item(&items, 8, "AI1"), level),
            ],
        )
        .unwrap();
        let target = Target::Gvl("IO_R1".into());
        assert_eq!(
            studio.device_view_write(id, &target, &generated).unwrap(),
            Some("IO_R1".into())
        );
        let gvl = studio
            .objects
            .iter()
            .find(|o| o.name == "IO_R1")
            .expect("the GVL is made");
        assert_eq!(gvl.kind, crate::objects::Kind::Gvl);
        assert_eq!(gvl.owner, Some(id));
        assert!(gvl.source.contains("R1_Start AT %IX1032.0 : BOOL;"));
        assert!(gvl.source.contains("R1_Level : REAL;"));
        // The scaling is code: it goes to Main (through the editor, applied on the next frame),
        // not into the GVL.
        assert!(!gvl.source.contains("INT_TO_REAL"));
        // The table reads the GVL back.
        let declared = studio.declared_on_addresses(id);
        assert_eq!(
            declared
                .get("%IX1032.0")
                .map(|(n, _, place)| (n.as_str(), place.as_str())),
            Some(("R1_Start", "IO_R1"))
        );
        // Names Main already has are refused for a GVL.
        let clash = Generated {
            declarations: vec![("X".into(), "X AT %IX1033.0 : BOOL;".into())],
            ..Generated::default()
        };
        assert!(studio.device_view_write(id, &target, &clash).is_err());
    }

    /// Main as in Blink on 21 Nov 2026: K-bus modules of the 750-8212 and the 750-362's rows
    /// inserted while the coupler still had area 0.
    const SHARED_MAIN: &str = "PROGRAM Main\nVAR\n    S1_DO1 AT %QX96.0 : BOOL; (* slot 1 DI/DO 2 (0x8203) DO1 *)\n    S13_In AT %IB32 : ARRAY[0..7] OF BYTE; (* slot 13 750-643 In *)\n    S1_DI1 AT %IX32.0 : BOOL; (* slot 1 750-400 DI1 *)\n    S3_DO1 AT %QX24.0 : BOOL; (* slot 3 750-508 DO1 *)\n    S8_AI1 AT %IW0 : INT; (* slot 8 750-466 AI1 *)\n    S10_In AT %IB8 : ARRAY[0..23] OF BYTE; (* slot 10 753-1646 In *)\n    Mine AT %IX32.1 : BOOL;\nEND_VAR\nS3_DO1 := S1_DI1;\nEND_PROGRAM\n";

    #[test]
    fn declarations_move_out_of_area_zero_by_their_comments() {
        let (layout, old) = items_at(&lab(), &Overrides::new(), 0, 0);
        let (text, moves, unsure) = relocate(
            SHARED_MAIN,
            &old,
            image_bytes(&layout),
            (0, 0),
            (1000, 1000),
        );
        let text = text.unwrap();
        let names: Vec<&str> = moves.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["S1_DI1", "S3_DO1", "S8_AI1", "S10_In"]);
        assert!(text.contains("    S1_DI1 AT %IX1032.0 : BOOL; (* slot 1 750-400 DI1 *)\n"));
        assert!(text.contains("    S3_DO1 AT %QX1024.0 : BOOL;"));
        assert!(text.contains("    S8_AI1 AT %IW500 : INT;"));
        assert!(text.contains("    S10_In AT %IB1008 : ARRAY[0..23] OF BYTE;"));
        // The controller's own modules stay, also on the coupler's old addresses.
        assert!(text.contains("    S1_DO1 AT %QX96.0 : BOOL;"));
        assert!(text.contains("    S13_In AT %IB32 : ARRAY[0..7] OF BYTE;"));
        // Without Studio's comment Studio cannot tell whose it is.
        assert_eq!(unsure, ["Mine"]);
        assert!(text.contains("    Mine AT %IX32.1 : BOOL;"));
        assert!(text.ends_with("S3_DO1 := S1_DI1;\nEND_PROGRAM\n"));
    }

    #[test]
    fn declarations_in_an_own_area_move_with_it() {
        let (_, items) = items_at(&lab(), &Overrides::new(), 1000, 1000);
        let mut level = named(MapType::Scaled, "R1_Level");
        level.engineering = (0.0, 10.0);
        let generated = generate(
            &items,
            &[
                (item(&items, 1, "DI1"), named(MapType::Bool, "R1_Start")),
                (item(&items, 8, "AI2"), level),
                (
                    item(&items, 0, "DI byte 0"),
                    named(MapType::Word, "R1_Bits"),
                ),
            ],
        )
        .unwrap();
        let gvl = insert_into_gvl("", &generated.declarations).unwrap();
        let gvl = format!("{gvl}VAR_GLOBAL\n    Other AT %IX999.0 : BOOL;\n    Far AT %QX5000.0 : BOOL;\nEND_VAR\n");
        let (layout, old) = items_at(&lab(), &Overrides::new(), 1000, 1000);
        let (text, moves, unsure) =
            relocate(&gvl, &old, image_bytes(&layout), (1000, 1000), (2000, 3000));
        let text = text.unwrap();
        assert!(unsure.is_empty());
        assert_eq!(moves.len(), 3);
        assert!(text.contains("R1_Start AT %IX2032.0 : BOOL;"));
        assert!(text.contains("R1_Level_Raw AT %IW1001 : INT;"));
        assert!(text.contains("R1_Bits AT %IW1016 : WORD;"));
        assert!(text.contains("Other AT %IX999.0 : BOOL;"));
        assert!(text.contains("Far AT %QX5000.0 : BOOL;"));
        // Back to a lower area works too; nothing to move gives no text.
        let (back, _, _) = relocate(
            &text,
            &old,
            image_bytes(&layout),
            (2000, 3000),
            (1000, 1000),
        );
        assert_eq!(back.unwrap(), gvl);
        assert!(relocate(
            "PROGRAM Main\nEND_PROGRAM\n",
            &old,
            (64, 64),
            (1000, 1000),
            (2000, 2000)
        )
        .0
        .is_none());
    }

    #[test]
    fn a_relocation_is_refused_when_a_new_address_is_taken() {
        let mut studio = studio_with_runtime_device();
        let id = studio.instances[0].id;
        studio.select_device(Some(id));
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.modules = lab();
        coupler.input_offset = 1000;
        coupler.output_offset = 1000;
        studio.instances[0].remote_io.push(coupler);
        studio.source = SHARED_MAIN.replace(
            "    Mine AT %IX32.1 : BOOL;\n",
            "    Taken AT %IX1032.0 : BOOL;\n",
        );
        let plan = studio.relocation_plan(0, 1, (0, 0));
        let count = plan.iter().map(|(_, _, m, _)| m.len()).sum();
        assert_eq!(count, 4);
        let message = studio.apply_relocation(id, 1, plan, count);
        assert!(message.contains("S1_DI1 -> %IX1032.0"), "{message}");
        // Without the clash it is written (Main goes through the editor; a GVL directly).
        studio.source = SHARED_MAIN.into();
        studio.objects.push({
            let mut gvl = crate::objects::Object::new(
                Some(id),
                "IO_R1".into(),
                crate::objects::Kind::Gvl,
                crate::objects::Language::St,
                "BOOL",
            );
            gvl.source =
                "VAR_GLOBAL\n    R1_S2_DI1 AT %IX32.2 : BOOL; (* slot 2 750-400 DI1 *)\nEND_VAR\n"
                    .into();
            gvl
        });
        let plan = studio.relocation_plan(0, 1, (0, 0));
        let count = plan.iter().map(|(_, _, m, _)| m.len()).sum();
        assert_eq!(count, 5);
        let message = studio.apply_relocation(id, 1, plan, count);
        assert!(message.contains("IO_R1 (1)"), "{message}");
        let gvl = studio.objects.iter().find(|o| o.name == "IO_R1").unwrap();
        assert!(gvl.source.contains("R1_S2_DI1 AT %IX1032.2 : BOOL;"));
    }

    #[test]
    fn a_device_is_removed_after_asking_and_can_be_taken_back() {
        let mut studio = studio_with_runtime_device();
        let device = studio.instances[0].id;
        for id in [1, 2, 3] {
            studio.instances[0]
                .remote_io
                .push(crate::io_topology::Coupler::generic_modbus(id));
        }
        studio.device_view.station.insert(device, Station::Coupler(2));
        studio.device_view.endpoints.insert(2, "10.0.0.2".into());
        studio.device_view.moved_from.insert((device, 2), (8, 8));
        // Asking does not remove it; the window does once confirmed.
        studio.request_coupler_removal(device, 2);
        assert_eq!(studio.instances[0].remote_io.len(), 3);
        assert_eq!(studio.device_view.remove, Some((device, 2)));
        studio.remove_coupler(device, 2);
        let ids: Vec<u64> = studio.instances[0].remote_io.iter().map(|c| c.id).collect();
        assert_eq!(ids, [1, 3]);
        assert_eq!(studio.device_view.station.get(&device), Some(&Station::Local));
        assert!(!studio.device_view.endpoints.contains_key(&2));
        assert!(studio.device_view.moved_from.is_empty());
        // Taken back at its place and opened.
        studio.undo_coupler_removal();
        let ids: Vec<u64> = studio.instances[0].remote_io.iter().map(|c| c.id).collect();
        assert_eq!(ids, [1, 2, 3]);
        assert_eq!(studio.device_view.station.get(&device), Some(&Station::Coupler(2)));
        assert!(studio.device_view.removed.is_none());
        // Not when another device has its id by now.
        let mut couplers = vec![crate::io_topology::Coupler::generic_modbus(5)];
        let taken = take_coupler(&mut couplers, 5).unwrap();
        couplers.push(crate::io_topology::Coupler::generic_bacnet(5));
        assert!(!put_back_coupler(&mut couplers, taken.0, taken.1));
        assert!(take_coupler(&mut couplers, 9).is_none());
    }

    #[test]
    fn the_relocation_banner_is_shown_after_an_area_change() {
        use eframe::egui;
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut studio = studio_with_runtime_device();
        let id = studio.instances[0].id;
        studio.select_device(Some(id));
        studio.source = SHARED_MAIN.into();
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.modules = lab();
        coupler.endpoint = "192.168.10.225:502".into();
        coupler.input_offset = 1000;
        coupler.output_offset = 1000;
        studio.instances[0].remote_io.push(coupler);
        studio.device_view.station.insert(id, Station::Coupler(1));
        studio.device_view.moved_from.insert((id, 1), (0, 0));
        studio.open(crate::Tab::DeviceView);
        let output = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| studio.document(ui));
        });
        let text = texts(&output.shapes);
        assert!(text.contains("%IB0/%QB0: 4"), "{text}");
        assert!(text.contains("Mine"));
        assert!(studio.device_view.moved_from.contains_key(&(id, 1)));
        // Back at the old area there is nothing to move.
        studio.instances[0].remote_io[0].input_offset = 0;
        studio.instances[0].remote_io[0].output_offset = 0;
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| studio.document(ui));
        });
        assert!(!studio.device_view.moved_from.contains_key(&(id, 1)));
    }
}
