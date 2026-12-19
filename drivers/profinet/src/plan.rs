//! The controller's plan of a device from the catalog's `[communication.profinet]` (written
//! from the GSDML, docs/PROFINET.md) and the modules placed in its slots.
use crate::cm::{Plan, PlannedModule, PlannedSubmodule, RT_CLASS_1};
use serde_json::Value;

/// A module placed in a slot: its GSDML ID, order number or article (`750-430` finds
/// `75x-430`), and optionally which submodule to use where the module offers several (its
/// ident number or name), and parameter records to write instead of the catalog's default
/// bytes. Slot 0 is the head itself: only its records count, `module` is left empty.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Placement {
    pub slot: u16,
    pub module: String,
    pub submodule: Option<String>,
    pub records: Vec<RecordData>,
}

/// The bytes of one parameter record, set in the project (Studio fills in the settings).
#[derive(Clone, Debug, PartialEq)]
pub struct RecordData {
    /// The subslot of the submodule; the first submodule with the record when `None`.
    pub subslot: Option<u16>,
    pub index: u16,
    pub data: Vec<u8>,
}

impl RecordData {
    /// `{"subslot": 1, "index": 16384, "data": "0001…"}` (subslot optional).
    pub fn from_json(value: &Value, owner: &str) -> Result<RecordData, String> {
        let index = value
            .get("index")
            .and_then(number)
            .filter(|i| *i <= 0xffff)
            .ok_or_else(|| format!("{owner}: a parameter record without its index"))?
            as u16;
        let data = hex(&text(value, "data")).ok_or_else(|| {
            format!("{owner}: parameter record {index} has data that is not hexadecimal")
        })?;
        Ok(RecordData {
            subslot: value
                .get("subslot")
                .and_then(number)
                .map(|s| s.min(0xffff) as u16),
            index,
            data,
        })
    }
}

fn hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len() / 2)
        .map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok())
        .collect()
}

/// Puts records set in the project into a module's submodules in place of the default bytes.
fn apply_records(
    module: &mut PlannedModule,
    records: &[RecordData],
    owner: &str,
) -> Result<(), String> {
    for wanted in records {
        let found = module
            .submodules
            .iter_mut()
            .filter(|s| wanted.subslot.is_none_or(|n| n == s.subslot))
            .flat_map(|s| s.records.iter_mut())
            .find(|(index, _, _)| *index == wanted.index)
            .ok_or_else(|| {
                format!(
                    "{owner}: the module has no parameter record {}{}.",
                    wanted.index,
                    wanted
                        .subslot
                        .map_or_else(String::new, |s| format!(" in subslot {s}"))
                )
            })?;
        if found.2.len() != wanted.data.len() {
            return Err(format!(
                "{owner}: parameter record {} has {} bytes, not {}.",
                wanted.index,
                found.2.len(),
                wanted.data.len()
            ));
        }
        found.2 = wanted.data.clone();
    }
    Ok(())
}

impl Placement {
    /// `SLOT=MODULE` or `SLOT=MODULE:SUBMODULE`.
    pub fn parse(text: &str) -> Result<Placement, String> {
        let (slot, rest) = text
            .split_once('=')
            .ok_or_else(|| format!("{text}: write SLOT=MODULE, for example 1=750-430"))?;
        let slot = slot
            .trim()
            .parse()
            .map_err(|_| format!("{text}: {slot} is not a slot number"))?;
        let (module, submodule) = match rest.split_once(':') {
            Some((m, s)) => (m.trim().to_owned(), Some(s.trim().to_owned())),
            None => (rest.trim().to_owned(), None),
        };
        Ok(Placement {
            slot,
            module,
            submodule,
            records: Vec::new(),
        })
    }
}

fn number(value: &Value) -> Option<u64> {
    match value {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
            Some(hex) => u64::from_str_radix(hex, 16).ok(),
            None => s.parse().ok(),
        },
        _ => None,
    }
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

fn field(value: &Value, key: &str, owner: &str) -> Result<u64, String> {
    value
        .get(key)
        .and_then(number)
        .ok_or_else(|| format!("{owner}: {key} is missing"))
}

/// Whether a slot list (`1..250`, `1 3 5..8`) holds `slot`; an empty list holds every slot.
fn holds(list: &str, slot: u16) -> bool {
    list.trim().is_empty()
        || list.split_whitespace().any(|part| match part.split_once("..") {
            Some((a, b)) => matches!((a.parse::<u16>(), b.parse::<u16>()), (Ok(a), Ok(b)) if (a..=b).contains(&slot)),
            None => part.parse() == Ok(slot),
        })
}

/// An order number without the variants in brackets: WAGO writes `75x-455(/0..-000)` for the
/// 750-455 and its variants ending in -000.
fn order_base(order: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in order.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.trim().to_ascii_lowercase()
}

/// Whether a catalog order number names this article: equal, or `75x-` standing for 750-/753-
/// (variants in brackets left out).
fn same_order(order: &str, article: &str) -> bool {
    let order = order_base(order);
    let article = article.trim().to_ascii_lowercase();
    if order == article {
        return true;
    }
    match (
        order.strip_prefix("75x-"),
        article.get(..4),
        article.get(4..),
    ) {
        (Some(rest), Some("750-" | "753-"), Some(tail)) => rest == tail,
        _ => false,
    }
}

fn types(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn submodule(value: &Value, owner: &str) -> Result<PlannedSubmodule, String> {
    let records = value
        .get("record")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .map(|r| {
                    let index = field(r, "index", owner)? as u16;
                    let hex = text(r, "data");
                    let data = (0..hex.len() / 2)
                        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16))
                        .collect::<Result<Vec<u8>, _>>()
                        .map_err(|_| {
                            format!("{owner}: record {index} has data that is not hexadecimal")
                        })?;
                    Ok((
                        index,
                        r.get("transfer").and_then(number).unwrap_or(0) as u32,
                        data,
                    ))
                })
                .collect::<Result<Vec<_>, String>>()
        })
        .transpose()?
        .unwrap_or_default();
    Ok(PlannedSubmodule {
        subslot: field(value, "subslot", owner)? as u16,
        ident: field(value, "ident", owner)? as u32,
        api: value.get("api").and_then(number).unwrap_or(0) as u32,
        input: field(value, "input", owner)? as u16,
        output: field(value, "output", owner)? as u16,
        records,
        input_types: types(value, "input_types"),
        output_types: types(value, "output_types"),
    })
}

/// The settings of a plan that do not come from the catalog.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub station: String,
    pub controller: String,
    pub controller_mac: [u8; 6],
    /// The wanted cycle in milliseconds; the nearest the device allows is used.
    pub cycle_ms: u32,
    pub watchdog: u16,
}

/// The plan of a device: the access point from `communication` and the placed modules.
pub fn plan(
    identity: &Value,
    communication: &Value,
    placements: &[Placement],
    settings: &Settings,
) -> Result<Plan, String> {
    let owner = text(communication, "access_point");
    let id = |key: &str| -> Result<u16, String> {
        identity
            .get(key)
            .and_then(number)
            .map(|n| n as u16)
            .ok_or_else(|| format!("{owner}: identity {key} is missing"))
    };
    let mut dap = PlannedModule {
        slot: 0,
        ident: field(communication, "ident", &owner)? as u32,
        name: owner.clone(),
        submodules: Vec::new(),
    };
    for s in communication
        .get("submodule")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        dap.submodules.push(submodule(s, &owner)?);
    }
    let slots = text(communication, "slots");
    let mut modules = vec![dap];
    let catalog = communication
        .get("module")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for p in placements.iter().filter(|p| p.slot == 0) {
        apply_records(&mut modules[0], &p.records, &owner)?;
    }
    for p in placements.iter().filter(|p| p.slot != 0) {
        if !holds(&slots, p.slot) {
            return Err(format!(
                "Slot {} is not one of the device's slots ({slots}).",
                p.slot
            ));
        }
        if modules.iter().any(|m| m.slot == p.slot) {
            return Err(format!("Slot {} has two modules.", p.slot));
        }
        let found = catalog
            .iter()
            .find(|m| text(m, "id") == p.module)
            .or_else(|| {
                catalog
                    .iter()
                    .find(|m| same_order(&text(m, "order"), &p.module))
            })
            .ok_or_else(|| format!("Slot {}: the device takes no module {}.", p.slot, p.module))?;
        let name = format!("{} {}", text(found, "order"), text(found, "name"))
            .trim()
            .to_owned();
        if !holds(&text(found, "slots"), p.slot) {
            return Err(format!(
                "Slot {}: {name} may only go in slots {}.",
                p.slot,
                text(found, "slots")
            ));
        }
        // Per subslot: the fixed submodules, and of those to choose from the one asked for or the preset.
        let all: Vec<&Value> = found
            .get("submodule")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .collect();
        let mut chosen = Vec::new();
        let mut subslots: Vec<u64> = all
            .iter()
            .filter_map(|s| s.get("subslot").and_then(number))
            .collect();
        subslots.sort_unstable();
        subslots.dedup();
        for subslot in subslots {
            let here: Vec<&&Value> = all
                .iter()
                .filter(|s| s.get("subslot").and_then(number) == Some(subslot))
                .collect();
            let choice = |s: &Value| text(s, "use");
            let wanted = p.submodule.as_deref().filter(|_| here.len() > 1);
            let pick = match wanted {
                Some(w) => here
                    .iter()
                    .find(|s| {
                        text(s, "name").eq_ignore_ascii_case(w)
                            || s.get("ident").and_then(number)
                                == number(&Value::String(w.to_owned()))
                    })
                    .ok_or_else(|| {
                        let offered: Vec<String> = here
                            .iter()
                            .map(|s| format!("{} ({})", text(s, "ident"), text(s, "name")))
                            .collect();
                        format!(
                            "Slot {}: {name} has no submodule {w}; it offers {}.",
                            p.slot,
                            offered.join(", ")
                        )
                    })?,
                None => here
                    .iter()
                    .find(|s| choice(s).is_empty() || choice(s) == "default")
                    .unwrap_or(&here[0]),
            };
            chosen.push(submodule(pick, &name)?);
        }
        let mut module = PlannedModule {
            slot: p.slot,
            ident: field(found, "ident", &name)? as u32,
            submodules: chosen,
            name,
        };
        let owner = format!("Slot {} ({})", p.slot, module.name);
        apply_records(&mut module, &p.records, &owner)?;
        modules.push(module);
    }
    // The cycle: send clock × reduction ratio, the smallest the device allows at or above the
    // wanted cycle (and its minimum device interval).
    let clocks: Vec<u64> = communication
        .get("send_clock")
        .and_then(Value::as_array)
        .map(|l| l.iter().filter_map(number).collect())
        .filter(|l: &Vec<u64>| !l.is_empty())
        .unwrap_or(vec![32]);
    let ratios: Vec<u64> = communication
        .get("reduction_ratios")
        .and_then(Value::as_array)
        .map(|l| l.iter().filter_map(number).collect())
        .filter(|l: &Vec<u64>| !l.is_empty())
        .unwrap_or(vec![1, 2, 4, 8, 16, 32, 64, 128, 256, 512]);
    let minimum = communication
        .get("min_device_interval")
        .and_then(number)
        .unwrap_or(32);
    let wanted = u64::from(settings.cycle_ms.max(1)) * 32; // in 31.25 µs
    let mut options: Vec<(u64, u64, u64)> = clocks
        .iter()
        .flat_map(|c| ratios.iter().map(move |r| (c * r, *c, *r)))
        .filter(|(t, _, _)| *t >= minimum)
        .collect();
    options.sort_unstable();
    let &(_, send_clock, reduction_ratio) = options
        .iter()
        .find(|(t, _, _)| *t >= wanted)
        .or(options.last())
        .ok_or("The device allows no cycle.")?;
    Ok(Plan {
        vendor_id: id("vendor_id")?,
        device_id: id("device_id")?,
        instance: communication
            .get("object_index")
            .and_then(number)
            .map_or(1, |n| n as u16),
        station: settings.station.clone(),
        controller: settings.controller.clone(),
        controller_mac: settings.controller_mac,
        send_clock: send_clock as u16,
        reduction_ratio: reduction_ratio as u16,
        watchdog: settings.watchdog,
        rt_class: RT_CLASS_1,
        modules,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gsdml::Gsdml;

    fn settings() -> Settings {
        Settings {
            station: "ex-1".into(),
            controller: "procerion".into(),
            controller_mac: [2, 0, 0, 0, 0, 1],
            cycle_ms: 4,
            watchdog: 3,
        }
    }

    #[test]
    fn a_plan_has_the_access_point_and_the_placed_modules() {
        let g = Gsdml::parse(crate::gsdml::tests::SAMPLE).unwrap();
        let communication = g.communication(g.dap(None).unwrap());
        let placements = [
            Placement::parse("1=EX-DI8").unwrap(),
            Placement::parse("2 = AI2").unwrap(),
            Placement::parse("3=EX-AI2:2 analog inputs, packed").unwrap(),
        ];
        let plan = plan(&g.identity(), &communication, &placements, &settings()).unwrap();
        assert_eq!(
            (plan.vendor_id, plan.device_id, plan.instance),
            (0xfff0, 0x42, 1)
        );
        assert_eq!(plan.modules.len(), 4);
        assert_eq!(plan.modules[0].submodules.len(), 4); // DAP, interface, two ports
        assert_eq!(plan.modules[1].submodules[0].input, 1);
        // Slot 2: the preset (5 bytes and its record); slot 3: the packed one asked for.
        assert_eq!(plan.modules[2].submodules[0].input, 5);
        assert_eq!(
            plan.modules[2].submodules[0].records[0].2,
            vec![0x10, 0x52, 0x03, 0xe8]
        );
        assert_eq!(plan.modules[3].submodules[0].ident, 4);
        assert_eq!((plan.send_clock, plan.reduction_ratio), (32, 4));
        plan.connect_blocks(crate::rpc::Uuid::NIL, 1).unwrap();
    }

    #[test]
    fn records_set_in_the_project_take_the_place_of_the_default_bytes() {
        let g = Gsdml::parse(crate::gsdml::tests::SAMPLE).unwrap();
        let communication = g.communication(g.dap(None).unwrap());
        let record = |value: serde_json::Value| RecordData::from_json(&value, "AI2").unwrap();
        let mut ai2 = Placement::parse("2=AI2").unwrap();
        ai2.records = vec![record(
            serde_json::json!({"index": 128, "data": "10120064"}),
        )];
        let made = plan(&g.identity(), &communication, &[ai2.clone()], &settings()).unwrap();
        assert_eq!(
            made.modules[1].submodules[0].records[0].2,
            [0x10, 0x12, 0x00, 0x64]
        );
        // The record must be the module's, with its length, in the subslot named.
        let refuse = |records: Vec<RecordData>| {
            let mut p = ai2.clone();
            p.records = records;
            plan(&g.identity(), &communication, &[p], &settings()).unwrap_err()
        };
        let error = refuse(vec![record(
            serde_json::json!({"index": 129, "data": "00"}),
        )]);
        assert!(error.contains("no parameter record 129"), "{error}");
        let error = refuse(vec![record(
            serde_json::json!({"index": 128, "data": "10"}),
        )]);
        assert!(error.contains("has 4 bytes, not 1"), "{error}");
        let error = refuse(vec![record(
            serde_json::json!({"subslot": 2, "index": 128, "data": "10120064"}),
        )]);
        assert!(error.contains("in subslot 2"), "{error}");
        assert!(
            RecordData::from_json(&serde_json::json!({"index": 1, "data": "xyz"}), "AI2").is_err()
        );
        // Slot 0 is the head: its records only (the example's head has none).
        let head = Placement {
            records: vec![record(serde_json::json!({"index": 128, "data": "00"}))],
            ..Placement::default()
        };
        let error = plan(&g.identity(), &communication, &[head], &settings()).unwrap_err();
        assert!(
            error.contains("DAP 1: the module has no parameter record 128"),
            "{error}"
        );
    }

    #[test]
    fn wrong_placements_are_refused_with_the_reason() {
        let g = Gsdml::parse(crate::gsdml::tests::SAMPLE).unwrap();
        let communication = g.communication(g.dap(None).unwrap());
        let refuse = |p: &str| {
            plan(
                &g.identity(),
                &communication,
                &[Placement::parse(p).unwrap()],
                &settings(),
            )
            .unwrap_err()
        };
        assert!(refuse("9=EX-DI8").contains("slots (0..8)"));
        assert!(refuse("1=EX-NOTHING").contains("no module EX-NOTHING"));
        assert!(refuse("1=EX-AI2:none").contains("offers"));
        assert!(Placement::parse("x").is_err());
        let two = [
            Placement::parse("1=EX-DI8").unwrap(),
            Placement::parse("1=EX-DO8").unwrap(),
        ];
        assert!(plan(&g.identity(), &communication, &two, &settings())
            .unwrap_err()
            .contains("two modules"));
    }

    #[test]
    fn wago_orders_name_both_750_and_753_and_the_cycle_is_rounded_up() {
        assert!(same_order("75x-430", "750-430"));
        assert!(same_order("75x-430", "753-430"));
        assert!(!same_order("75x-430", "750-4301"));
        assert!(same_order("750-375", "750-375"));
        // WAGO writes the variants in brackets.
        assert!(same_order("75x-455(/0..-000)", "750-455"));
        assert!(!same_order("75x-452/000-200", "750-452"));
        assert!(same_order("75x-452/000-200", "750-452/000-200"));
        assert!(
            holds("1..250", 250)
                && !holds("1..250", 251)
                && holds("1 3 5..8", 6)
                && !holds("1 3", 2)
        );
        let g = Gsdml::parse(crate::gsdml::tests::SAMPLE).unwrap();
        let communication = g.communication(g.dap(None).unwrap());
        let mut s = settings();
        s.cycle_ms = 3;
        let p = plan(&g.identity(), &communication, &[], &s).unwrap();
        assert_eq!(p.cycle_us(), 4000);
        s.cycle_ms = 10_000;
        assert_eq!(
            plan(&g.identity(), &communication, &[], &s)
                .unwrap()
                .reduction_ratio,
            16
        );
    }
}
