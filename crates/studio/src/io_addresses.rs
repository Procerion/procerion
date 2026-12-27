//! I/O addresses of a WAGO 750-362 rack for the Procerion runtime's Modbus I/O source
//! (runtime v0.5.0, `"io": {"kind": "modbus", "address": ...}`).
//!
//! The runtime puts the coupler's own process image in `%I`/`%Q` (register n = `%IWn`), the
//! same layout as the K-bus on a PFC: word-based modules (analog and complex) first in slot
//! order, then the digital bits packed in slot order. Every channel therefore has a fixed
//! address that follows from the module list, and mapping a channel is just a declaration
//! `Name AT %IX12.0 : BOOL;` in Main. No per-channel Modbus setup.
//!
//! Module sizes come from the device catalog when one is fetched, else from a table of articles
//! below. A module that is in neither stops the calculation unless its size is entered. "Read
//! from coupler" reads the module list the coupler reports (the 750-362's 0x2030–0x2033, or
//! where its description says, [`CouplerRegisters`]), builds the table from it, lists the slots
//! where the project differs and compares the totals with the sizes the coupler reports.
use crate::io_topology::{Coupler, Module};
use std::collections::HashMap;

/// What a module occupies in the process image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleKind {
    /// Digital channels: input bits (including diagnostic bits) and output bits.
    Digital {
        inputs: u8,
        outputs: u8,
        /// Input bits that are diagnostics of the outputs (750-507/508/532/537).
        diagnostics: bool,
    },
    /// Analog channels, one word each.
    Analog { inputs: u8, outputs: u8 },
    /// A complex module seen as bytes, with the Procerion block that drives it.
    Bytes {
        input_bytes: u16,
        output_bytes: u16,
        block: Option<&'static str>,
    },
}

/// The article number in a model text: "750-466", "750-466/000-000" and "WAGO 750-466#04"
/// give "750-466"; "753-1646" stays.
pub fn article(model: &str) -> Option<String> {
    let bytes = model.as_bytes();
    for start in 0..bytes.len() {
        if model[start..].starts_with("75") && bytes.get(start + 3) == Some(&b'-') {
            if start > 0 && bytes[start - 1].is_ascii_digit() {
                continue;
            }
            let series = &model[start..start + 3];
            let digits: String = model[start + 4..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if (3..=4).contains(&digits.len()) && series.chars().all(|c| c.is_ascii_digit()) {
                return Some(format!("{series}-{digits}"));
            }
        }
    }
    None
}

/// Process image of the modules Studio knows, from the module manuals.
pub fn module_kind(model: &str) -> Option<ModuleKind> {
    if let Some(code) = reported_code(model) {
        return digital_code(code);
    }
    let article = article(model)?;
    // The device catalog, when one is fetched, comes before the table below.
    if let Some(kind) = crate::device_catalog::kind(&article) {
        return Some(kind);
    }
    let digital = |inputs, outputs| ModuleKind::Digital {
        inputs,
        outputs,
        diagnostics: false,
    };
    let diagnostic = |n| ModuleKind::Digital {
        inputs: n,
        outputs: n,
        diagnostics: true,
    };
    let analog = |inputs, outputs| ModuleKind::Analog { inputs, outputs };
    let bytes = |n, block| ModuleKind::Bytes {
        input_bytes: n,
        output_bytes: n,
        block: Some(block),
    };
    Some(match article.as_str() {
        "750-400" | "750-401" | "750-405" | "750-406" | "750-407" | "750-410" | "750-411"
        | "750-412" | "750-421" | "750-424" | "750-427" => digital(2, 0),
        "750-402" | "750-403" | "750-408" | "750-409" | "750-414" | "750-415" | "750-432"
        | "750-433" | "750-1420" | "750-1421" | "750-1422" | "750-1423" => digital(4, 0),
        "750-430" | "750-431" | "750-436" | "750-437" | "750-1415" | "750-1416" | "750-1417"
        | "750-1418" => digital(8, 0),
        "750-1400" | "750-1402" | "750-1405" | "750-1406" | "750-1407" => digital(16, 0),
        "750-501" | "750-502" | "750-509" | "750-512" | "750-513" | "750-514" | "750-517" => {
            digital(0, 2)
        }
        "750-504" | "750-516" | "750-519" | "750-531" => digital(0, 4),
        "750-530" | "750-536" | "750-1515" | "750-1516" => digital(0, 8),
        "750-1500" | "750-1501" | "750-1504" | "750-1505" => digital(0, 16),
        "750-507" | "750-508" => diagnostic(2),
        "750-532" => diagnostic(4),
        "750-537" => diagnostic(8),
        "750-452" | "750-454" | "750-456" | "750-461" | "750-465" | "750-466" | "750-467"
        | "750-469" | "750-472" | "750-474" | "750-475" | "750-476" | "750-477" | "750-478"
        | "750-479" | "750-480" | "750-481" | "750-483" | "750-485" | "750-487" | "750-492" => {
            analog(2, 0)
        }
        "750-453" | "750-455" | "750-457" | "750-459" | "750-460" | "750-464" | "750-468" => {
            analog(4, 0)
        }
        "750-451" | "750-496" | "750-497" => analog(8, 0),
        "750-550" | "750-552" | "750-554" | "750-556" | "750-560" | "750-562" | "750-563"
        | "750-585" => analog(0, 2),
        "750-553" | "750-555" | "750-557" | "750-559" => analog(0, 4),
        "750-495" => bytes(24, "FB_POWER_495 (libraries/wago-power)"),
        "750-643" => bytes(8, "FB_MPBUS (libraries/wago-mpbus)"),
        "750-652" => bytes(24, "FB_SERIAL_24 (libraries/wago-serial, Layout := 1)"),
        "753-647" => bytes(24, "FB_DALI_EASY (libraries/wago-dali)"),
        "753-646" | "753-1646" => ModuleKind::Bytes {
            input_bytes: 24,
            output_bytes: 24,
            block: Some(KNX_NOTE),
        },
        _ => return None,
    })
}

/// Shown on the KNX modules: there is no Procerion block for them.
pub const KNX_NOTE: &str = "KNX module (WAGO Mailbox 2.0, not public): no Procerion block. \
WAGO supports 753-1646 on controllers only, not on fieldbus couplers. Use KNX over IP.";

/// A digital module as the coupler reports it (bit 15 set): bit 0 input, bit 1 output,
/// bits 8–14 the number of channels.
fn digital_code(code: u16) -> Option<ModuleKind> {
    if code & 0x8000 == 0 {
        return None;
    }
    let bits = ((code >> 8) & 0x7f) as u8;
    Some(ModuleKind::Digital {
        inputs: if code & 1 != 0 { bits } else { 0 },
        outputs: if code & 2 != 0 { bits } else { 0 },
        diagnostics: false,
    })
}

/// The model text for a module read from the coupler: "750-466", "753-1646" or, for a
/// digital module whose article the coupler does not tell, "DI 2 (0x8201)".
pub fn reported_model(code: u16) -> String {
    if code & 0x8000 != 0 {
        let bits = (code >> 8) & 0x7f;
        let kind = match code & 3 {
            1 => "DI",
            2 => "DO",
            3 => "DI/DO",
            _ => "Digital",
        };
        format!("{kind} {bits} (0x{code:04X})")
    } else {
        // Only these numbers exist in the 753 series alone.
        let series = if matches!(code, 646 | 647 | 1646) {
            753
        } else {
            750
        };
        format!("{series}-{code}")
    }
}

/// The digital code in a model text from `reported_model`.
fn reported_code(model: &str) -> Option<u16> {
    let start = model.find("(0x")? + 3;
    let code = u16::from_str_radix(model.get(start..start + 4)?, 16).ok()?;
    (code & 0x8000 != 0).then_some(code)
}

/// Whether `model` is a digital module only known by what the bus reports, "DI 4 (0x8401)".
pub(crate) fn is_reported(model: &str) -> bool {
    reported_code(model).is_some()
}

/// Whether the bus reports the article as `reported`: a 750-402 as "DI 4 (0x8401)".
pub(crate) fn reported_as(reported: &str, article: &str) -> bool {
    reported_code(reported)
        .is_some_and(|code| fits(&crate::device_view::module(1, article), code))
}

/// Whether a project module fits what the coupler reports in its slot.
fn fits(module: &Module, code: u16) -> bool {
    if code & 0x8000 != 0 {
        let Some(ModuleKind::Digital {
            inputs, outputs, ..
        }) = module_kind(&module.model)
        else {
            return false;
        };
        let bits = ((code >> 8) & 0x7f) as u8;
        inputs == if code & 1 != 0 { bits } else { 0 }
            && outputs == if code & 2 != 0 { bits } else { 0 }
    } else {
        // The coupler gives the number without the series (750/753).
        article(&module.model)
            .and_then(|a| a.split_once('-').map(|(_, n)| n.to_owned()))
            .is_some_and(|number| number == code.to_string())
    }
}

/// The modules in slot order from the coupler's module list (the first entry is the coupler
/// itself, the list ends at the first 0). A project module that fits its slot is kept, so its
/// model text (and diagnostic bits) stay; other slots get the reported model. Also returns
/// one line per slot where the project differs.
pub fn from_coupler(codes: &[u16], project: &[Module]) -> (Vec<Module>, Vec<String>) {
    let reported: Vec<u16> = codes
        .iter()
        .skip(1)
        .copied()
        .take_while(|&c| c != 0)
        .collect();
    let mut modules = Vec::new();
    let mut differences = Vec::new();
    let slot_word = crate::i18n::tr("Plass");
    for (index, &code) in reported.iter().enumerate() {
        let slot = index as u16 + 1;
        let model = reported_model(code);
        match project.iter().find(|m| m.slot == slot) {
            Some(own) if fits(own, code) => modules.push(own.clone()),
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
                modules.push(Module { submodule: String::new(), parameters: Vec::new(),
                    slot,
                    model,
                    version: String::new(),
                    source_hash: "0".repeat(64),
                    channels: Vec::new(),
                });
            }
        }
    }
    for own in project.iter().filter(|m| m.slot as usize > reported.len()) {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Input,
    Output,
}

/// One addressable item: a channel, a diagnostic bit or a complex module's byte area.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub slot: u16,
    pub model: String,
    /// "DI1", "DO2", "Diag1", "AI1", "AO1", "In", "Out".
    pub channel: String,
    pub direction: Direction,
    /// `%IX12.0`, `%IW3`, `%IB24`; `None` while an unknown module comes before it.
    pub address: Option<String>,
    pub iec_type: String,
    pub note: Option<&'static str>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    pub rows: Vec<Row>,
    /// Bytes of word-based data, then digital bits, per area.
    pub input_word_bytes: usize,
    pub output_word_bytes: usize,
    pub input_bits: usize,
    pub output_bits: usize,
    /// Modules without a known size (slot, model).
    pub unknown: Vec<(u16, String)>,
}

impl Layout {
    /// The sizes the coupler reports in 0x1022–0x1025, in bits.
    pub fn coupler_sizes(&self) -> [usize; 4] {
        [
            self.output_word_bytes * 8,
            self.input_word_bytes * 8,
            self.output_bits,
            self.input_bits,
        ]
    }
}

/// Sizes the user entered for modules Studio does not know: (input bytes, output bytes).
pub type Overrides = HashMap<u16, (u16, u16)>;

pub fn layout(modules: &[Module], overrides: &Overrides) -> Layout {
    let mut modules: Vec<&Module> = modules.iter().collect();
    modules.sort_by_key(|m| m.slot);
    let kinds: Vec<Option<ModuleKind>> = modules
        .iter()
        .map(|m| {
            overrides
                .get(&m.slot)
                .map(|&(i, o)| ModuleKind::Bytes {
                    input_bytes: i,
                    output_bytes: o,
                    block: None,
                })
                .or_else(|| module_kind(&m.model))
        })
        .collect();
    let mut result = Layout::default();
    let mut certain = true;
    let (mut inb, mut outb) = (0usize, 0usize);
    let mut word_rows = Vec::new();
    for (module, kind) in modules.iter().zip(&kinds) {
        let row = |channel: String, direction, address: Option<String>, iec_type: &str, note| Row {
            slot: module.slot,
            model: module.model.clone(),
            channel,
            direction,
            address,
            iec_type: iec_type.into(),
            note,
        };
        match kind {
            None => {
                certain = false;
                result.unknown.push((module.slot, module.model.clone()));
            }
            Some(ModuleKind::Analog { inputs, outputs }) => {
                for n in 0..*inputs as usize {
                    let at = certain.then(|| format!("%IW{}", inb / 2 + n));
                    word_rows.push(row(
                        format!("AI{}", n + 1),
                        Direction::Input,
                        at,
                        "INT",
                        None,
                    ));
                }
                for n in 0..*outputs as usize {
                    let at = certain.then(|| format!("%QW{}", outb / 2 + n));
                    word_rows.push(row(
                        format!("AO{}", n + 1),
                        Direction::Output,
                        at,
                        "INT",
                        None,
                    ));
                }
                inb += 2 * *inputs as usize;
                outb += 2 * *outputs as usize;
            }
            Some(ModuleKind::Bytes {
                input_bytes,
                output_bytes,
                block,
            }) => {
                let (i, o) = (*input_bytes as usize, *output_bytes as usize);
                if i > 0 {
                    let at = certain.then(|| format!("%IB{inb}"));
                    word_rows.push(row(
                        "In".into(),
                        Direction::Input,
                        at,
                        &format!("ARRAY[0..{}] OF BYTE", i - 1),
                        *block,
                    ));
                }
                if o > 0 {
                    let at = certain.then(|| format!("%QB{outb}"));
                    word_rows.push(row(
                        "Out".into(),
                        Direction::Output,
                        at,
                        &format!("ARRAY[0..{}] OF BYTE", o - 1),
                        *block,
                    ));
                }
                // Word-based areas are whole words.
                inb += i.div_ceil(2) * 2;
                outb += o.div_ceil(2) * 2;
            }
            Some(ModuleKind::Digital { .. }) => {}
        }
    }
    result.input_word_bytes = inb;
    result.output_word_bytes = outb;
    // Digital bits after all word-based data; uncertain if any module size is unknown.
    let (mut inbit, mut outbit) = (inb * 8, outb * 8);
    let mut digital_rows = Vec::new();
    for (module, kind) in modules.iter().zip(&kinds) {
        if let Some(ModuleKind::Digital {
            inputs,
            outputs,
            diagnostics,
        }) = kind
        {
            let bit =
                |at: usize, area: char| certain.then(|| format!("%{area}X{}.{}", at / 8, at % 8));
            for n in 0..*inputs as usize {
                let (channel, note) = if *diagnostics {
                    (
                        format!("Diag{}", n + 1),
                        Some("diagnostic bit of an output"),
                    )
                } else {
                    (format!("DI{}", n + 1), None)
                };
                digital_rows.push(Row {
                    slot: module.slot,
                    model: module.model.clone(),
                    channel,
                    direction: Direction::Input,
                    address: bit(inbit, 'I'),
                    iec_type: "BOOL".into(),
                    note,
                });
                inbit += 1;
            }
            for n in 0..*outputs as usize {
                digital_rows.push(Row {
                    slot: module.slot,
                    model: module.model.clone(),
                    channel: format!("DO{}", n + 1),
                    direction: Direction::Output,
                    address: bit(outbit, 'Q'),
                    iec_type: "BOOL".into(),
                    note: None,
                });
                outbit += 1;
            }
        }
    }
    result.input_bits = inbit - inb * 8;
    result.output_bits = outbit - outb * 8;
    result.rows = word_rows;
    result.rows.extend(digital_rows);
    result.rows.sort_by_key(|r| r.slot);
    result
}

/// A number in a catalog table: 12 or "0x0c".
pub(crate) fn catalog_number(value: &serde_json::Value) -> Option<u64> {
    match value {
        serde_json::Value::Number(n) => n.as_u64(),
        serde_json::Value::String(s) => match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
            Some(hex) => u64::from_str_radix(hex, 16).ok(),
            None => s.parse().ok(),
        },
        _ => None,
    }
}

/// Whether a PROFINET catalog order number names this article: equal, or `75x-` standing for
/// 750-/753-, variants in brackets left out (`75x-455(/0..-000)` is the 750-455), as the
/// PROFINET driver matches it.
pub fn same_order(order: &str, article: &str) -> bool {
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
    let order = base.trim().to_ascii_lowercase();
    let article = article.trim().to_ascii_lowercase();
    if order == article {
        return true;
    }
    match (order.strip_prefix("75x-"), article.get(..4), article.get(4..)) {
        (Some(rest), Some("750-" | "753-"), Some(tail)) => rest == tail,
        _ => false,
    }
}

/// The bytes a number of this GSDML type takes, when its byte order matters (the driver turns
/// it around); `Float32+Status8` counts its four.
fn turned(data_type: &str) -> Option<usize> {
    match data_type {
        "Integer16" | "Unsigned16" | "Integer16_S" | "Unsigned16_S" => Some(2),
        "Integer32" | "Unsigned32" | "Float32" | "Float32+Unsigned8" | "Float32+Status8" => Some(4),
        "Integer64" | "Unsigned64" | "Float64" => Some(8),
        _ => None,
    }
}

/// One submodule's data in a PROFINET device's image: bytes and item types.
#[derive(Clone, Debug, PartialEq)]
pub struct ProfinetData {
    pub bytes: usize,
    pub types: Vec<String>,
}

impl ProfinetData {
    /// Where the driver puts it: at a multiple of its widest number, at most 4.
    pub fn align(&self) -> usize {
        self.types
            .iter()
            .filter_map(|t| turned(t))
            .map(|w| w.min(4))
            .max()
            .unwrap_or(1)
    }
}

/// The catalog module (`[[communication.profinet.module]]`) a rack module is: by its GSDML ID,
/// its whole model (`750-452/000-200`), then its article (`750-455`).
pub fn profinet_entry<'a>(
    communication: &'a serde_json::Value,
    model: &str,
) -> Option<&'a serde_json::Value> {
    let modules = communication.get("module")?.as_array()?;
    let text = |m: &serde_json::Value, key: &str| m.get(key).and_then(|v| v.as_str()).unwrap_or("").to_owned();
    let model = model.trim();
    modules
        .iter()
        .find(|m| text(m, "id") == model)
        .or_else(|| modules.iter().find(|m| same_order(&text(m, "order"), model)))
        .or_else(|| {
            let wanted = article(model)?;
            modules.iter().find(|m| same_order(&text(m, "order"), &wanted))
        })
}

/// The submodules a PROFINET module from the catalog uses: per subslot the fixed one, else the
/// one chosen (`submodule`, its ident or name, where the subslot offers several), else the
/// preset (`use = "default"`), else the first; (input, output) data of each in subslot order.
/// None when the device takes no such module.
pub fn profinet_module(
    communication: &serde_json::Value,
    model: &str,
    submodule: &str,
) -> Option<Vec<(Option<ProfinetData>, Option<ProfinetData>)>> {
    profinet_entry(communication, model).map(|entry| profinet_submodules(entry, submodule))
}

/// A submodule to choose from where a PROFINET module offers several for one subslot (750-430
/// as 1, 2 or 4 bytes): its ident as the catalog writes it, its name, its data and whether it
/// is the preset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfinetChoice {
    pub ident: String,
    pub name: String,
    pub input: u64,
    pub output: u64,
    pub preset: bool,
}

/// The submodules to choose from for a PROFINET module of the catalog (empty when it has none
/// to choose: every subslot holds one), presets first in each subslot as the catalog lists them.
pub fn profinet_choices(communication: &serde_json::Value, model: &str) -> Vec<ProfinetChoice> {
    let Some(entry) = profinet_entry(communication, model) else {
        return Vec::new();
    };
    let all: Vec<&serde_json::Value> = entry
        .get("submodule")
        .and_then(|s| s.as_array())
        .into_iter()
        .flatten()
        .collect();
    let subslot = |s: &serde_json::Value| s.get("subslot").and_then(catalog_number);
    let text = |s: &serde_json::Value, key: &str| s.get(key).and_then(|v| v.as_str()).unwrap_or("").to_owned();
    all.iter()
        .filter(|s| all.iter().filter(|o| subslot(o) == subslot(s)).count() > 1)
        .map(|s| ProfinetChoice {
            ident: text(s, "ident"),
            name: text(s, "name"),
            input: s.get("input").and_then(catalog_number).unwrap_or(0),
            output: s.get("output").and_then(catalog_number).unwrap_or(0),
            preset: matches!(text(s, "use").as_str(), "" | "default"),
        })
        .collect()
}

/// Whether a catalog submodule is the one asked for: by ident (any way of writing the number)
/// or by name.
pub(crate) fn is_submodule(s: &serde_json::Value, wanted: &str) -> bool {
    let wanted = wanted.trim();
    !wanted.is_empty()
        && (s.get("name").and_then(|n| n.as_str()).is_some_and(|n| n.eq_ignore_ascii_case(wanted))
            || (s.get("ident").and_then(catalog_number).is_some()
                && s.get("ident").and_then(catalog_number) == catalog_number(&serde_json::Value::String(wanted.to_owned()))))
}

/// Whether a chosen submodule is one the PROFINET module offers (an empty choice always is).
pub fn profinet_offers(communication: &serde_json::Value, model: &str, submodule: &str) -> bool {
    submodule.trim().is_empty()
        || profinet_entry(communication, model)
            .and_then(|e| e.get("submodule"))
            .and_then(|s| s.as_array())
            .is_some_and(|l| l.iter().any(|s| is_submodule(s, submodule)))
}

fn profinet_submodules(
    owner: &serde_json::Value,
    wanted: &str,
) -> Vec<(Option<ProfinetData>, Option<ProfinetData>)> {
    let all: Vec<&serde_json::Value> = owner
        .get("submodule")
        .and_then(|s| s.as_array())
        .into_iter()
        .flatten()
        .collect();
    let subslot = |s: &serde_json::Value| s.get("subslot").and_then(catalog_number);
    let mut subslots: Vec<u64> = all.iter().filter_map(|s| subslot(s)).collect();
    subslots.sort_unstable();
    subslots.dedup();
    subslots
        .into_iter()
        .filter_map(|n| {
            let here: Vec<&&serde_json::Value> = all.iter().filter(|s| subslot(s) == Some(n)).collect();
            let choice = |s: &serde_json::Value| s.get("use").and_then(|u| u.as_str()).unwrap_or("").to_owned();
            let pick = here
                .iter()
                .find(|s| here.len() > 1 && is_submodule(s, wanted))
                .or_else(|| here.iter().find(|s| choice(s).is_empty() || choice(s) == "default"))
                .or(here.first())?;
            let data = |bytes: &str, types: &str| {
                let bytes = pick.get(bytes).and_then(catalog_number).unwrap_or(0) as usize;
                let types = pick
                    .get(types)
                    .and_then(|t| t.as_array())
                    .map(|l| l.iter().filter_map(|t| t.as_str()).map(str::to_owned).collect())
                    .unwrap_or_default();
                (bytes > 0).then_some(ProfinetData { bytes, types })
            };
            Some((data("input", "input_types"), data("output", "output_types")))
        })
        .collect()
}

/// The addresses of a PROFINET device's modules, as its driver lays out the process image:
/// every submodule's data after the one before in slot order (the head's own first), at a
/// multiple of its widest number, numbers in the runtime's byte order. Digital modules give
/// their channels as bits from their first byte, analog modules whose data are only 16-bit
/// numbers one INT per channel, the others their bytes. A module the device's catalog does
/// not know (without a size entered) leaves the addresses after it unknown.
pub fn profinet_layout(
    modules: &[Module],
    overrides: &Overrides,
    communication: &serde_json::Value,
) -> Layout {
    let mut modules: Vec<&Module> = modules.iter().collect();
    modules.sort_by_key(|m| m.slot);
    let mut result = Layout::default();
    let mut certain = true;
    let (mut inb, mut outb) = (0usize, 0usize);
    let place = |data: &ProfinetData, at: &mut usize| -> usize {
        let align = data.align();
        let start = at.div_ceil(align) * align;
        *at = start + data.bytes;
        start
    };
    // The head's own submodules (none with data on a WAGO 750-375, but placed if they have).
    for (input, output) in profinet_submodules(communication, "") {
        if let Some(d) = &input {
            place(d, &mut inb);
        }
        if let Some(d) = &output {
            place(d, &mut outb);
        }
    }
    for module in modules {
        let submodules = match overrides.get(&module.slot) {
            Some(&(i, o)) => Some(vec![(
                (i > 0).then(|| ProfinetData { bytes: i as usize, types: Vec::new() }),
                (o > 0).then(|| ProfinetData { bytes: o as usize, types: Vec::new() }),
            )]),
            None => profinet_module(communication, &module.model, &module.submodule),
        };
        let Some(submodules) = submodules else {
            certain = false;
            result.unknown.push((module.slot, module.model.clone()));
            continue;
        };
        // (start, data) per direction, in subslot order.
        let mut inputs = Vec::new();
        let mut outputs = Vec::new();
        for (input, output) in submodules {
            if let Some(d) = input {
                inputs.push((place(&d, &mut inb), d));
            }
            if let Some(d) = output {
                outputs.push((place(&d, &mut outb), d));
            }
        }
        let row = |channel: String, direction, address: Option<String>, iec_type: String, note| Row {
            slot: module.slot,
            model: module.model.clone(),
            channel,
            direction,
            address: if certain { address } else { None },
            iec_type,
            note,
        };
        let kind = if overrides.contains_key(&module.slot) {
            None
        } else {
            module_kind(&module.model)
        };
        let total = |list: &[(usize, ProfinetData)]| list.iter().map(|(_, d)| d.bytes).sum::<usize>();
        let words = |list: &[(usize, ProfinetData)], channels: u8| {
            matches!(list, [(at, d)] if at % 2 == 0
                && d.types.len() == channels as usize
                && d.types.iter().all(|t| matches!(t.as_str(), "Integer16" | "Unsigned16")))
        };
        match kind {
            Some(ModuleKind::Digital { inputs: i, outputs: o, diagnostics })
                if total(&inputs) * 8 >= i as usize && total(&outputs) * 8 >= o as usize =>
            {
                let first = |list: &[(usize, ProfinetData)]| list.first().map_or(0, |(at, _)| *at);
                for n in 0..i as usize {
                    let at = first(&inputs) * 8 + n;
                    let (channel, note) = if diagnostics {
                        (format!("Diag{}", n + 1), Some("diagnostic bit of an output"))
                    } else {
                        (format!("DI{}", n + 1), None)
                    };
                    result.rows.push(row(channel, Direction::Input, Some(format!("%IX{}.{}", at / 8, at % 8)), "BOOL".into(), note));
                }
                for n in 0..o as usize {
                    let at = first(&outputs) * 8 + n;
                    result.rows.push(row(format!("DO{}", n + 1), Direction::Output, Some(format!("%QX{}.{}", at / 8, at % 8)), "BOOL".into(), None));
                }
                // A submodule with more data than the channels (750-430 as "8DI (+ 8 BIT I)"):
                // the bytes after them.
                for (list, channels, name, direction, area) in [
                    (&inputs, i, "In", Direction::Input, 'I'),
                    (&outputs, o, "Out", Direction::Output, 'Q'),
                ] {
                    let used = (channels as usize).div_ceil(8);
                    let bytes = total(list);
                    if channels > 0 && bytes > used {
                        result.rows.push(row(
                            name.into(),
                            direction,
                            Some(format!("%{area}B{}", first(list) + used)),
                            format!("ARRAY[0..{}] OF BYTE", bytes - used - 1),
                            Some("data of the submodule after the channels"),
                        ));
                    }
                }
            }
            Some(ModuleKind::Analog { inputs: i, outputs: o })
                if (i == 0 || words(&inputs, i)) && (o == 0 || words(&outputs, o)) =>
            {
                for n in 0..i as usize {
                    let at = inputs[0].0 / 2 + n;
                    result.rows.push(row(format!("AI{}", n + 1), Direction::Input, Some(format!("%IW{at}")), "INT".into(), None));
                }
                for n in 0..o as usize {
                    let at = outputs[0].0 / 2 + n;
                    result.rows.push(row(format!("AO{}", n + 1), Direction::Output, Some(format!("%QW{at}")), "INT".into(), None));
                }
            }
            _ => {
                let block = match kind {
                    Some(ModuleKind::Bytes { block, .. }) => block,
                    _ => None,
                };
                for (list, channel, direction, area) in [
                    (&inputs, "In", Direction::Input, 'I'),
                    (&outputs, "Out", Direction::Output, 'Q'),
                ] {
                    if let (Some((at, _)), bytes) = (list.first(), total(list)) {
                        result.rows.push(row(
                            channel.into(),
                            direction,
                            Some(format!("%{area}B{at}")),
                            format!("ARRAY[0..{}] OF BYTE", bytes - 1),
                            block,
                        ));
                    }
                }
            }
        }
    }
    result.input_word_bytes = inb;
    result.output_word_bytes = outb;
    result
}

/// Whether a coupler's Modbus description packs its modules in slot order
/// (`packing = "slot-order"`, a Weidmüller UR20) instead of the K-bus way.
pub fn packs_in_slot_order(communication: &serde_json::Value) -> bool {
    communication.get("packing").and_then(|p| p.as_str()) == Some("slot-order")
}

/// A module's process image for a slot-order station: Studio's own table, else the device
/// catalog's entry of any manufacturer (`UR20-4DI-P`).
pub fn catalog_kind(model: &str) -> Option<ModuleKind> {
    module_kind(model).or_else(|| crate::device_catalog::active()?.find(model)?.kind)
}

/// The bytes a module's data takes in a slot-order image: (inputs, outputs). A digital module
/// takes whole bytes.
fn slot_bytes(kind: &ModuleKind) -> (usize, usize) {
    match *kind {
        ModuleKind::Digital { inputs, outputs, .. } => ((inputs as usize).div_ceil(8), (outputs as usize).div_ceil(8)),
        ModuleKind::Analog { inputs, outputs } => (2 * inputs as usize, 2 * outputs as usize),
        ModuleKind::Bytes { input_bytes, output_bytes, .. } => (input_bytes as usize, output_bytes as usize),
    }
}

/// Where the next area starts in a slot-order image: a module with two bytes or more on a whole
/// register (the next even byte), one byte at the next free byte (Weidmüller UR20 manual,
/// "Packed process data": a 4DI takes the low byte of a register, an 8DI after it the high
/// byte, a 16DI a register of its own). Inputs and outputs are counted apart.
fn slot_place(bytes: usize, at: &mut usize) -> usize {
    let start = if bytes >= 2 { at.div_ceil(2) * 2 } else { *at };
    *at = start + bytes;
    start
}

/// A slot-order station's layout: each module's data in slot order, as [`slot_place`] puts it.
pub fn slot_layout(modules: &[Module], overrides: &Overrides) -> Layout {
    let mut modules: Vec<&Module> = modules.iter().collect();
    modules.sort_by_key(|m| m.slot);
    let mut result = Layout::default();
    let mut certain = true;
    let (mut inb, mut outb) = (0usize, 0usize);
    for module in modules {
        let kind = match overrides.get(&module.slot) {
            Some(&(i, o)) => Some(ModuleKind::Bytes { input_bytes: i, output_bytes: o, block: None }),
            None => catalog_kind(&module.model),
        };
        let Some(kind) = kind else {
            certain = false;
            result.unknown.push((module.slot, module.model.clone()));
            continue;
        };
        let (i, o) = slot_bytes(&kind);
        let input = slot_place(i, &mut inb);
        let output = slot_place(o, &mut outb);
        let row = |channel: String, direction, address: String, iec_type: String, note| Row {
            slot: module.slot,
            model: module.model.clone(),
            channel,
            direction,
            address: certain.then_some(address),
            iec_type,
            note,
        };
        match kind {
            ModuleKind::Digital { inputs, outputs, diagnostics } => {
                for n in 0..inputs as usize {
                    let at = input * 8 + n;
                    let (channel, note) = if diagnostics {
                        (format!("Diag{}", n + 1), Some("diagnostic bit of an output"))
                    } else {
                        (format!("DI{}", n + 1), None)
                    };
                    result.rows.push(row(channel, Direction::Input, format!("%IX{}.{}", at / 8, at % 8), "BOOL".into(), note));
                }
                for n in 0..outputs as usize {
                    let at = output * 8 + n;
                    result.rows.push(row(format!("DO{}", n + 1), Direction::Output, format!("%QX{}.{}", at / 8, at % 8), "BOOL".into(), None));
                }
            }
            ModuleKind::Analog { inputs, outputs } => {
                for n in 0..inputs as usize {
                    result.rows.push(row(format!("AI{}", n + 1), Direction::Input, format!("%IW{}", input / 2 + n), "INT".into(), None));
                }
                for n in 0..outputs as usize {
                    result.rows.push(row(format!("AO{}", n + 1), Direction::Output, format!("%QW{}", output / 2 + n), "INT".into(), None));
                }
            }
            ModuleKind::Bytes { block, .. } => {
                if i > 0 {
                    result.rows.push(row("In".into(), Direction::Input, format!("%IB{input}"), format!("ARRAY[0..{}] OF BYTE", i - 1), block));
                }
                if o > 0 {
                    result.rows.push(row("Out".into(), Direction::Output, format!("%QB{output}"), format!("ARRAY[0..{}] OF BYTE", o - 1), block));
                }
            }
        }
    }
    result.input_word_bytes = inb;
    result.output_word_bytes = outb;
    result
}

/// Whether a coupler's description packs its modules as an EtherCAT line does
/// (`packing = "line-order"`, an EK1100 with EL terminals): each terminal is a slave of its own.
pub fn packs_in_line_order(communication: &serde_json::Value) -> bool {
    communication.get("packing").and_then(|p| p.as_str()) == Some("line-order")
}

/// An EtherCAT terminal as the catalog describes it from its ESI file: its identity, its PDO
/// entries and where its data starts (its alignment), per direction.
#[derive(Clone, Debug, PartialEq)]
pub struct Terminal {
    pub vendor_id: u64,
    pub product_code: u64,
    pub inputs: Vec<crate::esi::Entry>,
    pub outputs: Vec<crate::esi::Entry>,
}

/// What the catalog says about a module of an EtherCAT station.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    Terminal(Terminal),
    /// Known without an EtherCAT identity or process data: a passive terminal (end cap,
    /// potential feed) that is no slave on the line.
    Passive,
    Unknown,
}

impl Found {
    /// The module in `catalog` ("EL1008").
    pub fn in_catalog(catalog: &crate::device_catalog::Catalog, model: &str) -> Found {
        match catalog.find(model) {
            None => Found::Unknown,
            Some(entry) => match Terminal::from_entry(entry) {
                Some(terminal) => Found::Terminal(terminal),
                None if entry.kind.is_none() => Found::Passive,
                None => Found::Unknown,
            },
        }
    }

    /// The module in the catalog in use.
    pub fn active(model: &str) -> Found {
        match crate::device_catalog::active() {
            Some(catalog) => Found::in_catalog(&catalog, model),
            None => Found::Unknown,
        }
    }
}

impl Terminal {
    /// A catalog entry's terminal, when it has an EtherCAT identity.
    pub fn from_entry(entry: &crate::device_catalog::Entry) -> Option<Terminal> {
        let identity = entry.identity.get("ethercat")?;
        let number = |key: &str| match identity.get(key)? {
            serde_json::Value::Number(n) => n.as_u64(),
            serde_json::Value::String(s) => s
                .strip_prefix("0x")
                .and_then(|h| u64::from_str_radix(h, 16).ok())
                .or_else(|| s.parse().ok()),
            _ => None,
        };
        let (vendor_id, product_code) = (number("vendor_id")?, number("product_code")?);
        let (inputs, outputs) = entry
            .communication
            .get("ethercat")
            .and_then(crate::esi::entries_of)
            .unwrap_or_else(|| entry.kind.as_ref().map(entries_of_kind).unwrap_or_default());
        Some(Terminal { vendor_id, product_code, inputs, outputs })
    }

    /// Its bytes: (inputs, outputs).
    pub fn bytes(&self) -> (usize, usize) {
        (crate::esi::bytes_of(&self.inputs), crate::esi::bytes_of(&self.outputs))
    }
}

/// Entries for a catalog entry without PDO entries (written before the ESI import): its digital
/// channels as bits, analog ones as INT words, a byte module's bytes.
fn entries_of_kind(kind: &ModuleKind) -> (Vec<crate::esi::Entry>, Vec<crate::esi::Entry>) {
    let make = |prefix: &str, count: usize, bits: u32, data_type: &str| -> Vec<crate::esi::Entry> {
        (1..=count)
            .map(|n| crate::esi::Entry {
                pdo: String::new(),
                name: format!("{prefix}{n}"),
                index: 1,
                sub: n as u8,
                bits,
                data_type: data_type.into(),
            })
            .collect()
    };
    match *kind {
        ModuleKind::Digital { inputs, outputs, .. } => (make("DI", inputs as usize, 1, "BOOL"), make("DO", outputs as usize, 1, "BOOL")),
        ModuleKind::Analog { inputs, outputs } => (make("AI", inputs as usize, 16, "INT"), make("AO", outputs as usize, 16, "INT")),
        ModuleKind::Bytes { input_bytes, output_bytes, .. } => (make("In", input_bytes as usize, 8, "BYTE"), make("Out", output_bytes as usize, 8, "BYTE")),
    }
}

/// Where a terminal's data must start so that its words and double words lie on whole IEC
/// addresses: the widest entry of 16, 32 or 64 bits that starts on a byte boundary, in bytes
/// (1 without one).
pub fn alignment(entries: &[crate::esi::Entry]) -> usize {
    let mut at = 0u32;
    let mut widest = 1;
    for entry in entries {
        if !entry.padding() && at.is_multiple_of(8) && matches!(entry.bits, 16 | 32 | 64) {
            widest = widest.max(entry.bits as usize / 8);
        }
        at += entry.bits;
    }
    widest
}

/// A short name for a PDO entry: `Ch1 Value` for the entry `Value` of the PDO
/// `AI Standard Channel 1`, otherwise the PDO and the entry; `__` (Beckhoff's group mark) as a
/// space.
fn entry_label(entry: &crate::esi::Entry) -> String {
    let name = entry.name.replace("__", " ");
    let words: Vec<&str> = entry.pdo.split_whitespace().collect();
    let channel = words
        .windows(2)
        .find(|w| w[0].eq_ignore_ascii_case("channel") && w[1].parse::<u32>().is_ok())
        .map(|w| format!("Ch{}", w[1]));
    match channel {
        Some(channel) => format!("{channel} {name}"),
        None if entry.pdo.is_empty() => name,
        None => format!("{} {name}", entry.pdo),
    }
}

/// An EK1100 station's layout (EtherCAT driver 0.2.0): the terminals in slot order, each one's
/// data from the next multiple of its [`alignment`] (as the driver puts them), one row per PDO
/// entry: a bit as BOOL (a field of several bits as one BOOL per bit), a byte, word, double word
/// or long word on its own IEC address when it lies on a multiple of its size, otherwise its
/// bytes as an array. A terminal without entries in the catalog gives its bytes as `In`/`Out`.
pub fn ethercat_layout(modules: &[Module], overrides: &Overrides) -> Layout {
    ethercat_layout_with(modules, overrides, Found::active)
}

/// [`ethercat_layout`] with the catalog's answer for each module from `find`.
pub fn ethercat_layout_with(modules: &[Module], overrides: &Overrides, find: impl Fn(&str) -> Found) -> Layout {
    let mut modules: Vec<&Module> = modules.iter().collect();
    modules.sort_by_key(|m| m.slot);
    let mut result = Layout::default();
    let mut certain = true;
    let (mut inb, mut outb) = (0usize, 0usize);
    let up = |at: usize, align: usize| at.div_ceil(align) * align;
    for module in modules {
        let found = find(&module.model);
        let terminal = match &found {
            Found::Terminal(t) => Some(t.clone()),
            _ => None,
        };
        // The catalog's terminal comes before a size entered by hand (which only shows the
        // addresses of a terminal the catalog lacks; the driver needs its identity).
        let (inputs, outputs) = match (&terminal, overrides.get(&module.slot)) {
            (Some(t), _) => (t.inputs.clone(), t.outputs.clone()),
            (None, Some(_)) => (Vec::new(), Vec::new()),
            (None, None) => {
                // A passive terminal (EL9011 end cap) takes no place.
                if found == Found::Passive {
                    continue;
                }
                certain = false;
                result.unknown.push((module.slot, module.model.clone()));
                continue;
            }
        };
        let (bytes_in, bytes_out) = match (&terminal, overrides.get(&module.slot)) {
            (None, Some(&(i, o))) => (i as usize, o as usize),
            _ => (crate::esi::bytes_of(&inputs), crate::esi::bytes_of(&outputs)),
        };
        let start_in = if bytes_in > 0 { up(inb, alignment(&inputs)) } else { inb };
        let start_out = if bytes_out > 0 { up(outb, alignment(&outputs)) } else { outb };
        inb = start_in + bytes_in;
        outb = start_out + bytes_out;
        for (direction, entries, start, bytes, area, whole) in [
            (Direction::Input, &inputs, start_in, bytes_in, 'I', "In"),
            (Direction::Output, &outputs, start_out, bytes_out, 'Q', "Out"),
        ] {
            let row = |channel: String, address: String, iec_type: String, note| Row {
                slot: module.slot,
                model: module.model.clone(),
                channel,
                direction,
                address: certain.then_some(address),
                iec_type,
                note,
            };
            if entries.is_empty() {
                if bytes > 0 {
                    result.rows.push(row(whole.into(), format!("%{area}B{start}"), format!("ARRAY[0..{}] OF BYTE", bytes - 1), None));
                }
                continue;
            }
            let mut bit = start * 8;
            for entry in entries.iter() {
                let at = bit;
                bit += entry.bits as usize;
                if entry.padding() {
                    continue;
                }
                let label = entry_label(entry);
                let width = entry.bits as usize;
                if width == 1 {
                    result.rows.push(row(label, format!("%{area}X{}.{}", at / 8, at % 8), "BOOL".into(), None));
                } else if width < 8 {
                    for n in 0..width {
                        let b = at + n;
                        result.rows.push(row(format!("{label}.{n}"), format!("%{area}X{}.{}", b / 8, b % 8), "BOOL".into(), Some("one bit of a field of several bits")));
                    }
                } else if at.is_multiple_of(8) && matches!(width, 8 | 16 | 32 | 64) && (at / 8).is_multiple_of(width / 8) {
                    let letter = match width {
                        8 => 'B',
                        16 => 'W',
                        32 => 'D',
                        _ => 'L',
                    };
                    let iec = crate::esi::iec_type(&entry.data_type, entry.bits).unwrap_or(match width {
                        8 => "BYTE",
                        16 => "WORD",
                        32 => "DWORD",
                        _ => "LWORD",
                    });
                    result.rows.push(row(label, format!("%{area}{letter}{}", at / width), iec.into(), None));
                } else {
                    let first = at / 8;
                    let count = (at + width).div_ceil(8) - first;
                    result.rows.push(row(label, format!("%{area}B{first}"), format!("ARRAY[0..{}] OF BYTE", count - 1), Some("not on a whole address of its size: its bytes")));
                }
            }
        }
    }
    result.input_word_bytes = inb;
    result.output_word_bytes = outb;
    result
}

/// One module of a coupler's identifier list (Weidmüller UR20): its identifier and the bit
/// offsets of its outputs and inputs, none when it has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identified {
    pub id: u32,
    pub output_offset: Option<u32>,
    pub input_offset: Option<u32>,
}

/// The catalog module a coupler's identifier names (`[identity.modbus] module_id`).
pub fn identified_model(id: u32) -> Option<String> {
    let catalog = crate::device_catalog::active()?;
    let entry = catalog.devices.values().find(|e| {
        e.identity
            .get("modbus")
            .and_then(|i| i.get("module_id"))
            .and_then(catalog_number)
            == Some(u64::from(id))
    })?;
    Some(entry.article.clone())
}

/// The modules in slot order from a coupler's identifier list, with the differences from the
/// project: a project module the identifier names is kept; then where the coupler puts each
/// module's data against where Studio does.
pub fn from_identifiers(identified: &[Identified], project: &[Module], overrides: &Overrides) -> (Vec<Module>, Vec<String>) {
    let slot_word = crate::i18n::tr("Plass");
    let mut modules = Vec::new();
    let mut differences = Vec::new();
    for (index, found) in identified.iter().enumerate() {
        let slot = index as u16 + 1;
        let model = identified_model(found.id).unwrap_or_else(|| format!("0x{:08X}", found.id));
        match project.iter().find(|m| m.slot == slot) {
            Some(own) if own.model.trim().eq_ignore_ascii_case(&model) => modules.push(own.clone()),
            own => {
                differences.push(match own {
                    Some(own) => format!("{slot_word} {slot}: {} {}, {} {model}", crate::i18n::tr("prosjektet har"), own.model, crate::i18n::tr("kobleren melder")),
                    None => format!("{slot_word} {slot}: {} {model}", crate::i18n::tr("ikke i prosjektet, kobleren melder")),
                });
                modules.push(Module {
                    submodule: String::new(),
                    parameters: Vec::new(),
                    slot,
                    model,
                    version: String::new(),
                    source_hash: "0".repeat(64),
                    channels: Vec::new(),
                });
            }
        }
    }
    for own in project.iter().filter(|m| m.slot as usize > identified.len()) {
        differences.push(format!("{slot_word} {}: {} {}, {}", own.slot, crate::i18n::tr("prosjektet har"), own.model, crate::i18n::tr("kobleren melder ingen modul")));
    }
    if differences.is_empty() {
        let layout = slot_layout(&modules, overrides);
        for (index, found) in identified.iter().enumerate() {
            let slot = index as u16 + 1;
            for (direction, reported, area) in [(Direction::Input, found.input_offset, 'I'), (Direction::Output, found.output_offset, 'Q')] {
                let ours = layout
                    .rows
                    .iter()
                    .filter(|r| r.slot == slot && r.direction == direction)
                    .filter_map(|r| r.address.as_deref().and_then(start_bit))
                    .min();
                if ours != reported.map(|b| b as usize) {
                    let text = |bit: Option<usize>| bit.map_or_else(|| "–".to_owned(), |b| format!("%{area}X{}.{}", b / 8, b % 8));
                    differences.push(format!(
                        "{slot_word} {slot}: {} {}, {} {}",
                        crate::i18n::tr("kobleren har"),
                        text(reported.map(|b| b as usize)),
                        crate::i18n::tr("Studio har"),
                        text(ours)
                    ));
                }
            }
        }
    }
    (modules, differences)
}

/// The first bit of an address: `%IX3.2` → 26, `%IW1` → 16, `%QB4` → 32.
fn start_bit(address: &str) -> Option<usize> {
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
        _ => None,
    }
}

/// The size check of a slot-order station: the coupler's image lengths in bits (outputs,
/// inputs) against the layout's.
pub fn compare_slot_order(layout: &Layout, coupler: [usize; 4]) -> String {
    let ours = [layout.output_word_bytes * 8, layout.input_word_bytes * 8];
    let theirs = [coupler[0] + coupler[2], coupler[1] + coupler[3]];
    if ours == theirs {
        return crate::i18n::tr("Stemmer med kobleren.").into();
    }
    format!(
        "{} {}",
        crate::i18n::tr("Avviker fra kobleren – sjekk modullisten:"),
        crate::i18n::format("kobleren {} bit ut og {} bit inn, Studio {} og {}", &[&theirs[0].to_string(), &theirs[1].to_string(), &ours[0].to_string(), &ours[1].to_string()])
    )
}

/// The runtime configuration's I/O part for this coupler.
pub fn runtime_io(coupler: &Coupler) -> String {
    let address = if coupler.endpoint.is_empty() {
        "<IP>:502".to_owned()
    } else {
        coupler.endpoint.clone()
    };
    format!(
        "\"io\": {{\"kind\": \"modbus\", \"address\": \"{address}\", \"unit\": {}, \"watchdog_ms\": 500}}",
        coupler.unit
    )
}

fn read_registers(
    endpoint: std::net::SocketAddr,
    unit: u8,
    address: u16,
    count: u16,
) -> Result<Vec<u16>, String> {
    let values = procerion_modbus::read_once(
        endpoint,
        procerion_modbus::Request {
            transaction: 1,
            unit,
            function: procerion_modbus::Function::HoldingRegisters,
            address,
            count,
        },
        std::time::Duration::from_secs(2),
    )
    .map_err(|e| format!("{endpoint}: {e}"))?;
    match values {
        procerion_modbus::Values::Registers(words) if words.len() == count as usize => Ok(words),
        _ => Err("Unexpected answer from the coupler.".into()),
    }
}

fn endpoint(text: &str) -> Result<std::net::SocketAddr, String> {
    text.parse()
        .map_err(|_| "The coupler has no numeric IP:PORT.".to_owned())
}

/// The registers "Read from coupler" reads, from the coupler's description
/// (`[communication.modbus]` in the device catalog, profile `process-image`); the 750-362's
/// when the description leaves them out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CouplerRegisters {
    /// Word outputs, word inputs, digital outputs, digital inputs: their sizes in bits.
    pub image_sizes: [u16; 4],
    /// Where the module list starts; none for a coupler without one.
    pub module_list: Option<u16>,
    /// An identifier list in place of the module list (Weidmüller UR20): count, start,
    /// offsets and the output offsets' base.
    pub module_ids: Option<[u16; 4]>,
}

impl Default for CouplerRegisters {
    fn default() -> Self {
        Self {
            image_sizes: [0x1022, 0x1023, 0x1024, 0x1025],
            module_list: Some(0x2030),
            module_ids: None,
        }
    }
}

impl CouplerRegisters {
    /// From a description's Modbus section; none unless it is a coupler with a process image.
    /// Registers are numbers or texts ("0x2030"), read as the runtime reads them.
    pub fn from_communication(communication: &serde_json::Value) -> Option<Self> {
        if communication.get("profile").and_then(|p| p.as_str()) != Some("process-image") {
            return None;
        }
        let register = |value: &serde_json::Value| -> Option<u16> {
            let number = match value {
                serde_json::Value::Number(n) => n.as_u64(),
                serde_json::Value::String(s) => match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
                    Some(hex) => u64::from_str_radix(hex, 16).ok(),
                    None => s.parse().ok(),
                },
                _ => None,
            };
            u16::try_from(number?).ok()
        };
        let mut registers = Self::default();
        if let Some(sizes) = communication.get("image_sizes") {
            for (index, key) in ["analog_out_bits", "analog_in_bits", "digital_out_bits", "digital_in_bits"]
                .iter()
                .enumerate()
            {
                if let Some(value) = sizes.get(key) {
                    registers.image_sizes[index] = register(value)?;
                }
            }
        }
        if let Some(sizes) = communication.get("image_sizes") {
            // Two registers, outputs and inputs (0: no such register).
            if let (Some(output), Some(input)) = (sizes.get("out_bits"), sizes.get("in_bits")) {
                registers.image_sizes = [register(output)?, register(input)?, 0, 0];
            }
        }
        match communication.get("module_list") {
            Some(serde_json::Value::Bool(false)) => registers.module_list = None,
            Some(list) if list.get("kind").and_then(|k| k.as_str()) == Some("identifiers") => {
                registers.module_list = None;
                registers.module_ids = Some([
                    register(list.get("count")?)?,
                    register(list.get("start")?)?,
                    list.get("offsets").map_or(Some(0), register)?,
                    list.get("output_base").map_or(Some(0), register)?,
                ]);
            }
            Some(list) => {
                if let Some(start) = list.get("start") {
                    registers.module_list = Some(register(start)?);
                }
            }
            None => {}
        }
        Some(registers)
    }
}

/// Reads the image size registers from the coupler, one register per request.
pub fn read_coupler_sizes(
    endpoint_text: &str,
    unit: u8,
    registers: &CouplerRegisters,
) -> Result<[usize; 4], String> {
    let endpoint = endpoint(endpoint_text)?;
    let mut sizes = [0usize; 4];
    for (i, address) in registers.image_sizes.iter().enumerate() {
        if *address != 0 {
            sizes[i] = read_registers(endpoint, unit, *address, 1)?[0] as usize;
        }
    }
    Ok(sizes)
}

/// Reads the module list (its first register, then the next three while the list is full, as
/// the 750-362's 0x2030–0x2033): the coupler's own number first, then one word per module, 0
/// after the last.
pub fn read_coupler_modules(endpoint_text: &str, unit: u8, start: u16) -> Result<Vec<u16>, String> {
    let endpoint = endpoint(endpoint_text)?;
    let mut codes = Vec::new();
    for (step, count) in [(0u16, 65u16), (1, 64), (2, 64), (3, 63)] {
        let words = read_registers(endpoint, unit, start + step, count)?;
        let full = words.iter().all(|&w| w != 0);
        codes.extend(words);
        if !full {
            break;
        }
    }
    Ok(codes)
}

/// Reads an identifier list (Weidmüller UR20: count 0x27FE, identifiers 0x2A00, offsets 0x2B00),
/// as the runtime does.
pub fn read_coupler_identifiers(endpoint_text: &str, unit: u8, [count, start, offsets, base]: [u16; 4]) -> Result<Vec<Identified>, String> {
    let endpoint = endpoint(endpoint_text)?;
    let n = read_registers(endpoint, unit, count, 1)?[0].min(64);
    if n == 0 {
        return Ok(Vec::new());
    }
    let ids = read_registers(endpoint, unit, start, 2 * n)?;
    let places = if offsets == 0 { vec![0xFFFF; 2 * n as usize] } else { read_registers(endpoint, unit, offsets, 2 * n)? };
    let offset = |value: u16, base: u16| (value != 0xFFFF).then(|| u32::from(value.wrapping_sub(base)));
    Ok((0..n as usize)
        .map(|i| Identified {
            id: (u32::from(ids[2 * i]) << 16) | u32::from(ids[2 * i + 1]),
            output_offset: offset(places[2 * i], base),
            input_offset: offset(places[2 * i + 1], 0),
        })
        .collect())
}

/// What "Read from coupler" got: the size registers and the module list, or the identifier
/// list of a coupler that has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub sizes: [usize; 4],
    pub modules: Vec<u16>,
    pub identified: Vec<Identified>,
}

pub fn read_coupler(endpoint: &str, unit: u8, registers: &CouplerRegisters) -> Result<Reading, String> {
    Ok(Reading {
        sizes: read_coupler_sizes(endpoint, unit, registers)?,
        modules: match registers.module_list {
            Some(start) => read_coupler_modules(endpoint, unit, start)?,
            None => Vec::new(),
        },
        identified: match registers.module_ids {
            Some(list) => read_coupler_identifiers(endpoint, unit, list)?,
            None => Vec::new(),
        },
    })
}

/// The comparison shown after "Check against coupler".
pub fn compare(layout: &Layout, coupler: [usize; 4]) -> String {
    let ours = layout.coupler_sizes();
    let labels = [
        "word outputs",
        "word inputs",
        "digital outputs",
        "digital inputs",
    ];
    let differences: Vec<String> = (0..4)
        .filter(|&i| ours[i] != coupler[i])
        .map(|i| {
            format!(
                "{}: coupler {} bits, table {}",
                labels[i], coupler[i], ours[i]
            )
        })
        .collect();
    if differences.is_empty() {
        crate::i18n::tr("Stemmer med kobleren.").into()
    } else {
        format!(
            "{} {}",
            crate::i18n::tr("Avviker fra kobleren – sjekk modullisten:"),
            differences.join("; ")
        )
    }
}

/// The answer of "Read from coupler", or why reading failed.
pub type CouplerCheck = Result<Reading, String>;
#[cfg(test)]
mod tests {
    use super::*;

    fn module(slot: u16, model: &str) -> Module {
        Module { submodule: String::new(), parameters: Vec::new(),
            slot,
            model: model.into(),
            version: String::new(),
            source_hash: "0".repeat(64),
            channels: Vec::new(),
        }
    }

    /// The lab rack at 192.168.10.225 (RACK.md).
    fn lab() -> Vec<Module> {
        [
            "750-400", "750-400", "750-508", "750-508", "750-507", "750-508", "750-504", "750-466",
            "750-466", "750-466",
        ]
        .iter()
        .enumerate()
        .map(|(i, m)| module(i as u16 + 1, m))
        .collect()
    }

    fn address(layout: &Layout, slot: u16, channel: &str) -> String {
        layout
            .rows
            .iter()
            .find(|r| r.slot == slot && r.channel == channel)
            .and_then(|r| r.address.clone())
            .unwrap()
    }

    #[test]
    fn articles_are_found_in_model_texts() {
        assert_eq!(article("750-466").as_deref(), Some("750-466"));
        assert_eq!(article("WAGO 750-466#04").as_deref(), Some("750-466"));
        assert_eq!(article("750-652/000-000").as_deref(), Some("750-652"));
        assert_eq!(article("753-1646").as_deref(), Some("753-1646"));
        assert_eq!(article("1750-400"), None);
        assert_eq!(article("module"), None);
    }

    #[test]
    fn the_lab_rack_matches_what_the_coupler_reports() {
        let layout = layout(&lab(), &Overrides::new());
        // Measured 1 Nov 2026: 0 / 96 word bits, 12 / 12 digital bits.
        assert_eq!(layout.coupler_sizes(), [0, 96, 12, 12]);
        assert_eq!(address(&layout, 8, "AI1"), "%IW0");
        assert_eq!(address(&layout, 10, "AI2"), "%IW5");
        // Digital inputs after the six words: register 6 = bytes 12 and 13.
        assert_eq!(address(&layout, 1, "DI1"), "%IX12.0");
        assert_eq!(address(&layout, 2, "DI2"), "%IX12.3");
        assert_eq!(address(&layout, 3, "Diag1"), "%IX12.4");
        assert_eq!(address(&layout, 6, "Diag2"), "%IX13.3");
        // Outputs: slot 3 first (the blink test used %QX0.0 and %QX0.1).
        assert_eq!(address(&layout, 3, "DO1"), "%QX0.0");
        assert_eq!(address(&layout, 3, "DO2"), "%QX0.1");
        assert_eq!(address(&layout, 7, "DO4"), "%QX1.3");
        assert!(layout.unknown.is_empty());
    }

    #[test]
    fn complex_modules_take_bytes_in_slot_order() {
        // As in WAGO's example: MP-Bus 4 words, then 12-word modules.
        let modules = vec![
            module(1, "750-643"),
            module(2, "753-646"),
            module(3, "753-647"),
            module(4, "750-652"),
            module(5, "750-400"),
        ];
        let layout = layout(&modules, &Overrides::new());
        assert_eq!(address(&layout, 1, "In"), "%IB0");
        assert_eq!(address(&layout, 2, "In"), "%IB8"); // register 4
        assert_eq!(address(&layout, 3, "Out"), "%QB32"); // register 16
        assert_eq!(address(&layout, 4, "In"), "%IB56"); // register 28
        assert_eq!(address(&layout, 5, "DI1"), "%IX80.0");
        let mpbus = layout.rows.iter().find(|r| r.slot == 1).unwrap();
        assert_eq!(mpbus.iec_type, "ARRAY[0..7] OF BYTE");
        assert!(mpbus.note.unwrap().contains("FB_MPBUS"));
    }

    #[test]
    fn an_unknown_module_needs_its_size() {
        let modules = vec![
            module(1, "750-650"),
            module(2, "750-466"),
            module(3, "750-400"),
        ];
        let unknown = layout(&modules, &Overrides::new());
        assert_eq!(unknown.unknown, [(1, "750-650".to_owned())]);
        assert!(unknown.rows.iter().all(|r| r.address.is_none()));
        let mut overrides = Overrides::new();
        overrides.insert(1, (6, 6));
        let known = layout(&modules, &overrides);
        assert_eq!(address(&known, 1, "In"), "%IB0");
        assert_eq!(address(&known, 2, "AI1"), "%IW3");
        assert_eq!(address(&known, 3, "DI1"), "%IX10.0");
    }

    #[test]
    fn the_runtime_configuration_names_the_coupler() {
        let mut coupler = Coupler::wago(1);
        assert!(runtime_io(&coupler).contains("<IP>:502"));
        coupler.endpoint = "192.168.10.225:502".into();
        assert_eq!(
            runtime_io(&coupler),
            "\"io\": {\"kind\": \"modbus\", \"address\": \"192.168.10.225:502\", \"unit\": 1, \"watchdog_ms\": 500}"
        );
    }

    /// The lab rack since 20 Nov 2026: the third 750-466 replaced by a 753-1646.
    fn lab_with_knx() -> Vec<Module> {
        let mut modules = lab();
        modules[9].model = "753-1646".into();
        modules
    }

    /// The module list the lab coupler reported on 20 Nov 2026 (0x2030).
    const LAB_CODES: [u16; 12] = [
        362, 0x8201, 0x8201, 0x8203, 0x8203, 0x8203, 0x8203, 0x8402, 466, 466, 1646, 0,
    ];

    #[test]
    fn reported_modules_get_model_texts() {
        assert_eq!(reported_model(466), "750-466");
        assert_eq!(reported_model(1646), "753-1646");
        assert_eq!(reported_model(647), "753-647");
        assert_eq!(reported_model(0x8201), "DI 2 (0x8201)");
        assert_eq!(reported_model(0x8402), "DO 4 (0x8402)");
        assert_eq!(reported_model(0x8203), "DI/DO 2 (0x8203)");
        assert_eq!(
            module_kind("DI/DO 2 (0x8203)"),
            Some(ModuleKind::Digital {
                inputs: 2,
                outputs: 2,
                diagnostics: false
            })
        );
        assert!(module_kind("750-466 (0x1234)").is_some());
    }

    #[test]
    fn the_coupler_list_keeps_fitting_project_modules() {
        // The project still has the old rack: slot 10 differs.
        let (modules, differences) = from_coupler(&LAB_CODES, &lab());
        assert_eq!(modules.len(), 10);
        assert_eq!(modules[2].model, "750-508"); // kept: diagnostics stay
        assert_eq!(modules[9].model, "753-1646");
        assert_eq!(differences.len(), 1);
        assert!(differences[0].contains("10"));
        assert!(differences[0].contains("750-466"));
        assert!(differences[0].contains("753-1646"));
        let layout = layout(&modules, &Overrides::new());
        // Measured 20 Nov 2026: 192 / 256 word bits, 12 / 12 digital bits.
        assert_eq!(layout.coupler_sizes(), [192, 256, 12, 12]);
        assert_eq!(address(&layout, 9, "AI2"), "%IW3");
        assert_eq!(address(&layout, 10, "In"), "%IB8"); // register 4
        assert_eq!(address(&layout, 10, "Out"), "%QB0");
        assert_eq!(address(&layout, 1, "DI1"), "%IX32.0"); // register 16
        assert_eq!(address(&layout, 3, "DO1"), "%QX24.0"); // register 12
        let knx = layout.rows.iter().find(|r| r.slot == 10).unwrap();
        assert_eq!(knx.note, Some(KNX_NOTE));

        // A project that matches has no differences; an empty one gets one line per slot.
        assert!(from_coupler(&LAB_CODES, &lab_with_knx()).1.is_empty());
        let (modules, differences) = from_coupler(&LAB_CODES, &[]);
        assert_eq!(differences.len(), 10);
        assert_eq!(modules[0].model, "DI 2 (0x8201)");
        assert_eq!(
            super::layout(&modules, &Overrides::new()).coupler_sizes(),
            [192, 256, 12, 12]
        );
        // A project module beyond the reported ones.
        let mut longer = lab_with_knx();
        longer.push(module(11, "750-400"));
        let differences = from_coupler(&LAB_CODES, &longer).1;
        assert_eq!(differences.len(), 1);
        assert!(differences[0].contains("11"));
    }

    #[test]
    fn the_registers_to_read_come_from_the_couplers_description() {
        // The 750-362 as the catalog describes it gives the registers Studio always read.
        let wago = serde_json::json!({
            "profile": "process-image",
            "image_sizes": { "analog_out_bits": "0x1022", "analog_in_bits": "0x1023", "digital_out_bits": "0x1024", "digital_in_bits": "0x1025" },
            "module_list": { "start": "0x2030", "count": 4 }
        });
        assert_eq!(CouplerRegisters::from_communication(&wago), Some(CouplerRegisters::default()));
        assert_eq!(
            CouplerRegisters::from_communication(&serde_json::json!({"profile": "process-image"})),
            Some(CouplerRegisters::default())
        );
        // Another coupler: its own registers, and none without a module list.
        let other = serde_json::json!({
            "profile": "process-image",
            "image_sizes": { "analog_out_bits": 4096, "analog_in_bits": "4097", "digital_out_bits": "0x1002", "digital_in_bits": "0x1003" },
            "module_list": false
        });
        assert_eq!(
            CouplerRegisters::from_communication(&other),
            Some(CouplerRegisters { image_sizes: [0x1000, 0x1001, 0x1002, 0x1003], module_list: None, module_ids: None })
        );
        // A device with points, or a register that is no number, cannot be read this way.
        assert_eq!(CouplerRegisters::from_communication(&serde_json::json!({"unit": 1})), None);
        let wrong = serde_json::json!({"profile": "process-image", "module_list": {"start": "x"}});
        assert_eq!(CouplerRegisters::from_communication(&wrong), None);
    }

    /// With PROCERION_LAB_COUPLER=IP:PORT, reads the real coupler: the module list must match
    /// the lab rack (with 753-1646) and the table must give the sizes the coupler reports.
    #[test]
    fn the_lab_coupler_reports_the_same_sizes() {
        let Ok(endpoint) = std::env::var("PROCERION_LAB_COUPLER") else {
            eprintln!("skipped: set PROCERION_LAB_COUPLER");
            return;
        };
        let reading = read_coupler(&endpoint, 1, &CouplerRegisters::default()).unwrap();
        let (modules, differences) = from_coupler(&reading.modules, &lab_with_knx());
        assert!(differences.is_empty(), "{differences:?}");
        assert_eq!(
            layout(&modules, &Overrides::new()).coupler_sizes(),
            reading.sizes
        );
    }

    /// The UR20 manual's example: a 4DI takes the low byte of a register, an 8DI after it the
    /// high byte, a module of two bytes or more starts on a whole register.
    #[test]
    fn a_slot_order_station_puts_each_module_after_the_last() {
        let modules: Vec<Module> = ["A", "B", "C", "D", "E"].iter().enumerate().map(|(i, m)| module(i as u16 + 1, m)).collect();
        let overrides: Overrides = [(1, (1, 0)), (2, (8, 0)), (3, (1, 0)), (4, (0, 1)), (5, (0, 2))].into();
        let layout = slot_layout(&modules, &overrides);
        let at: Vec<(u16, &str)> = layout.rows.iter().map(|r| (r.slot, r.address.as_deref().unwrap())).collect();
        assert_eq!(at, [(1, "%IB0"), (2, "%IB2"), (3, "%IB10"), (4, "%QB0"), (5, "%QB2")]);
        assert_eq!((layout.input_word_bytes, layout.output_word_bytes), (11, 4));
        assert!(packs_in_slot_order(&serde_json::json!({"packing": "slot-order"})));
        assert!(!packs_in_slot_order(&serde_json::json!({"profile": "process-image"})));
        // Two one-byte modules share a register.
        let two: Overrides = [(1, (1, 0)), (2, (1, 0)), (3, (2, 0))].into();
        let layout = slot_layout(&modules[..3], &two);
        let at: Vec<&str> = layout.rows.iter().map(|r| r.address.as_deref().unwrap()).collect();
        assert_eq!(at, ["%IB0", "%IB1", "%IB2"]);
        // A module Studio does not know leaves the rest without addresses.
        let layout = slot_layout(&modules[..2], &[(2, (2, 0))].into());
        assert_eq!(layout.unknown, [(1, "A".to_owned())]);
        assert_eq!(layout.rows[0].address, None);
    }

    #[test]
    fn an_identifier_list_is_compared_with_the_project_and_its_places() {
        let ids = [0x0009_1F84u32, 0x0401_15C4, 0x0013_1FC1];
        let project: Vec<Module> = ids.iter().enumerate().map(|(i, id)| module(i as u16 + 1, &format!("0x{id:08X}"))).collect();
        let overrides: Overrides = [(1, (1, 0)), (2, (8, 0)), (3, (1, 0))].into();
        let identified = |offsets: [u32; 3]| -> Vec<Identified> {
            ids.iter().zip(offsets).map(|(&id, at)| Identified { id, output_offset: None, input_offset: Some(at) }).collect()
        };
        let (modules, differences) = from_identifiers(&identified([0, 16, 80]), &project, &overrides);
        assert_eq!((modules, differences), (project.clone(), Vec::<String>::new()));
        // The coupler puts the third module elsewhere than Studio does.
        let (_, differences) = from_identifiers(&identified([0, 16, 88]), &project, &overrides);
        assert_eq!(differences.len(), 1, "{differences:?}");
        assert!(differences[0].contains("%IX11.0") && differences[0].contains("%IX10.0"), "{differences:?}");
        // A module more on the coupler, one fewer in the project.
        let (modules, differences) = from_identifiers(&identified([0, 16, 80]), &project[..2], &overrides);
        assert_eq!(modules.len(), 3);
        assert_eq!(differences.len(), 1, "{differences:?}");
        // The size check counts outputs and inputs.
        let layout = slot_layout(&project, &overrides);
        assert_eq!(compare_slot_order(&layout, [0, 88, 0, 0]), crate::i18n::tr("Stemmer med kobleren."));
        assert_ne!(compare_slot_order(&layout, [0, 96, 0, 0]), crate::i18n::tr("Stemmer med kobleren."));
    }

    #[test]
    fn a_ur20_description_names_two_size_registers_and_an_identifier_list() {
        let ur20 = serde_json::json!({
            "profile": "process-image",
            "image_sizes": {"out_bits": "0x1010", "in_bits": "0x1011"},
            "module_list": {"kind": "identifiers", "count": "0x27FE", "start": "0x2A00", "offsets": "0x2B00", "output_base": "0x8000"}
        });
        let registers = CouplerRegisters::from_communication(&ur20).unwrap();
        assert_eq!(registers.image_sizes, [0x1010, 0x1011, 0, 0]);
        assert_eq!((registers.module_list, registers.module_ids), (None, Some([0x27FE, 0x2A00, 0x2B00, 0x8000])));
    }
}
