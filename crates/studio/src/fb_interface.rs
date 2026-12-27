//! Reviewable project-FB updates; ports are identified by name and exact type.
use crate::{fbd::BlockKind, networks::Network, user_fb::Definition};
#[derive(Clone)]
pub(super) struct Plan {
    pub before: Network,
    pub after: Network,
    pub definition: Definition,
    pub removed: Vec<String>,
    pub kept: usize,
    pub block: u64,
    /// Values written on pins that were carried to a renamed port (REAL seconds to TIME) or
    /// dropped because their port is gone.
    pub values: Vec<String>,
}
pub(super) fn plan(
    network: &Network,
    block_id: u64,
    definition: &Definition,
) -> Result<Plan, String> {
    network.graph.validate()?;
    definition.validate()?;
    let block = network
        .graph
        .blocks
        .iter()
        .find(|block| block.id == block_id && block.kind == BlockKind::UserFb)
        .ok_or(crate::i18n::tr("Select a project function block."))?;
    let old = block
        .user_fb
        .as_ref()
        .ok_or(crate::i18n::tr("Missing existing interface."))?;
    if !old
        .object_name
        .eq_ignore_ascii_case(&definition.object_name)
    {
        return Err(crate::i18n::tr("The replacement belongs to another project block.").into());
    }
    let mut after = network.clone();
    let mut removed = Vec::new();
    let mut kept = 0;
    after.graph.wires.retain_mut(|wire| {
        if wire.from != block_id && wire.to != block_id {
            return true;
        }
        let mut valid = true;
        let mut ports = Vec::new();
        if wire.from == block_id {
            if let Some(port) = old.output_at(wire.from_pin) {
                ports.push(crate::i18n::format("output {} ({})", &[&port.name, port.kind.name()]));
                if let Some(pin) = definition.outputs().position(|new| {
                    new.name.eq_ignore_ascii_case(&port.name) && new.kind == port.kind
                }) {
                    wire.from_pin = pin;
                } else {
                    valid = false;
                }
            } else {
                valid = false;
            }
        }
        if wire.to == block_id {
            if let Some(port) = old.inputs.get(wire.pin) {
                ports.push(crate::i18n::format("input {} ({})", &[&port.name, port.kind.name()]));
                if let Some(pin) = definition.inputs.iter().position(|new| {
                    new.name.eq_ignore_ascii_case(&port.name) && new.kind == port.kind
                }) {
                    wire.pin = pin;
                } else {
                    valid = false;
                }
            } else {
                valid = false;
            }
        }
        if valid {
            kept += 1;
        } else {
            removed.push(format!(
                "{} → {} · {}",
                network
                    .graph
                    .blocks
                    .iter()
                    .find(|block| block.id == wire.from)
                    .map_or("?", |block| block.name.as_str()),
                network
                    .graph
                    .blocks
                    .iter()
                    .find(|block| block.id == wire.to)
                    .map_or("?", |block| block.name.as_str()),
                ports.join(" / ")
            ));
        }
        valid
    });
    let block = after
        .graph
        .blocks
        .iter_mut()
        .find(|block| block.id == block_id)
        .unwrap();
    // Variable bindings stay where the port keeps its name, direction and type.
    block.port_bindings.retain(|port, _| {
        let old = old.bound.iter().find(|p| &p.name == port);
        definition.bound.iter().any(|p| Some(p) == old)
    });
    let mut values = Vec::new();
    let name = block.name.clone();
    block.input_values = carry_values(
        std::mem::take(&mut block.input_values),
        &old.inputs.iter().collect::<Vec<_>>(),
        &definition.inputs.iter().collect::<Vec<_>>(),
        true,
        &name,
        &mut values,
    );
    block.output_values = carry_values(
        std::mem::take(&mut block.output_values),
        &old.outputs().collect::<Vec<_>>(),
        &definition.outputs().collect::<Vec<_>>(),
        false,
        &name,
        &mut values,
    );
    block.user_fb = Some(definition.clone());
    after.graph.validate()?;
    Ok(Plan {
        before: network.clone(),
        after,
        definition: definition.clone(),
        removed,
        kept,
        block: block_id,
        values,
    })
}

/// Values written on pins follow their port by name. A constant on an input given in REAL
/// seconds follows to the TIME port of the same name without the trailing S (TimeoutS = 5 →
/// Timeout = T#5s) or to the same port turned TIME. Anything else whose port is gone or changed
/// type is dropped; `notes` says what happened.
fn carry_values(
    values: std::collections::BTreeMap<String, String>,
    old: &[&crate::user_fb::Port],
    new: &[&crate::user_fb::Port],
    input: bool,
    block: &str,
    notes: &mut Vec<String>,
) -> std::collections::BTreeMap<String, String> {
    use crate::fbd_types::SignalType;
    let mut kept = std::collections::BTreeMap::new();
    for (name, text) in values {
        let before = old.iter().find(|port| port.name.eq_ignore_ascii_case(&name));
        let same = new.iter().find(|port| port.name.eq_ignore_ascii_case(&name));
        if let Some(port) = same.filter(|port| before.is_none_or(|old| old.kind == port.kind)) {
            kept.insert(port.name.clone(), text);
            continue;
        }
        let renamed = name
            .strip_suffix(['S', 's'])
            .and_then(|stem| new.iter().find(|port| port.name.eq_ignore_ascii_case(stem)));
        let target = same.or(renamed).filter(|port| port.kind == SignalType::Time);
        let seconds = before.is_some_and(|old| old.kind == SignalType::Real);
        if let (true, Some(port), true, Some(time)) = (input, target, seconds, seconds_to_time(&text)) {
            notes.push(format!("{block} · {name} = {text} → {} = {time}", port.name));
            kept.insert(port.name.clone(), time);
        } else {
            notes.push(crate::i18n::format("{} · {} = {} removed (no matching port)", &[block, &name, &text]));
        }
    }
    kept
}

/// A REAL number of seconds as a TIME literal, if it is a whole number of milliseconds.
fn seconds_to_time(text: &str) -> Option<String> {
    let value: f64 = text.trim().parse().ok()?;
    if !value.is_finite() || !(0.0..=86_400.0).contains(&value) {
        return None;
    }
    let ms = (value * 1000.0).round();
    if (value * 1000.0 - ms).abs() > 1e-6 {
        return None;
    }
    let ms = ms as u64;
    Some(match ms {
        0 => "T#0s".into(),
        ms if ms % 3_600_000 == 0 => format!("T#{}h", ms / 3_600_000),
        ms if ms % 60_000 == 0 => format!("T#{}m", ms / 60_000),
        ms if ms % 1000 == 0 => format!("T#{}s", ms / 1000),
        ms => format!("T#{ms}ms"),
    })
}

/// How many project FB blocks in `document` differ from the analyzed interface of their FB.
pub(super) fn outdated(document: &crate::networks::Document, latest: &[Definition]) -> usize {
    document
        .networks
        .iter()
        .flat_map(|network| &network.graph.blocks)
        .filter(|block| block.kind == BlockKind::UserFb)
        .filter(|block| {
            block.user_fb.as_ref().is_some_and(|old| {
                latest
                    .iter()
                    .find(|new| new.object_name.eq_ignore_ascii_case(&old.object_name))
                    .is_some_and(|new| new != old)
            })
        })
        .count()
}

/// Every outdated project FB block of a document updated at once.
#[derive(Clone)]
pub(super) struct BulkPlan {
    pub before: Vec<Network>,
    pub after: Vec<Network>,
    pub blocks: Vec<String>,
    pub kept: usize,
    pub removed: Vec<String>,
    pub values: Vec<String>,
}

pub(super) fn plan_all(
    document: &crate::networks::Document,
    latest: &[Definition],
) -> Result<BulkPlan, String> {
    let mut bulk = BulkPlan {
        before: document.networks.clone(),
        after: Vec::new(),
        blocks: Vec::new(),
        kept: 0,
        removed: Vec::new(),
        values: Vec::new(),
    };
    for network in &document.networks {
        let mut current = network.clone();
        let ids: Vec<_> = network.graph.blocks.iter().map(|block| block.id).collect();
        for id in ids {
            let Some(block) = current.graph.blocks.iter().find(|block| block.id == id) else {
                continue;
            };
            let Some(old) = block.user_fb.as_ref().filter(|_| block.kind == BlockKind::UserFb) else {
                continue;
            };
            let Some(new) = latest
                .iter()
                .find(|new| new.object_name.eq_ignore_ascii_case(&old.object_name))
                .filter(|new| *new != old)
            else {
                continue;
            };
            let name = format!("{} / {}", network.name, block.name);
            let plan = plan(&current, id, new).map_err(|error| format!("{name}: {error}"))?;
            bulk.blocks.push(name);
            bulk.kept += plan.kept;
            bulk.removed.extend(plan.removed);
            bulk.values.extend(plan.values);
            current = plan.after;
        }
        bulk.after.push(current);
    }
    Ok(bulk)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reorder_ports_preserves_named_signals_and_flags() {
        let old = crate::user_fb::tests::pump_definition();
        let mut document = crate::user_fb::tests::pump_diagram(&old);
        document.networks[0]
            .graph
            .wires
            .last_mut()
            .unwrap()
            .feedback = true;
        let network = &document.networks[0];
        let mut new = old.clone();
        new.inputs.swap(0, 2);
        std::mem::swap(&mut new.output, &mut new.additional_outputs[0]);
        let plan = plan(network, 4, &new).unwrap();
        assert_eq!(plan.kept, 5);
        assert!(plan.removed.is_empty());
        assert_eq!(
            plan.after
                .graph
                .wires
                .iter()
                .find(|w| w.from == 1)
                .unwrap()
                .pin,
            2
        );
        let alarm = plan.after.graph.wires.iter().find(|w| w.to == 6).unwrap();
        assert_eq!(alarm.from_pin, 0);
        assert!(alarm.feedback);
        assert_eq!(
            plan.after
                .graph
                .wires
                .iter()
                .find(|w| w.to == 5)
                .unwrap()
                .from_pin,
            1
        );
        assert_eq!(network, &plan.before);
    }
    #[test]
    fn removed_or_changed_type_ports_are_disconnected_without_retargeting() {
        let old = crate::user_fb::tests::pump_definition();
        let document = crate::user_fb::tests::pump_diagram(&old);
        let mut new = old.clone();
        new.inputs[1].kind = crate::fbd_types::SignalType::Int;
        new.additional_outputs.clear();
        let result = plan(&document.networks[0], 4, &new).unwrap();
        assert_eq!(result.kept, 3);
        assert_eq!(result.removed.len(), 2);
        assert!(!result
            .after
            .graph
            .wires
            .iter()
            .any(|w| w.from == 2 || w.to == 6));
        assert!(result.removed.iter().any(|m| m.contains("Pressure (REAL)")));
        assert!(result.removed.iter().any(|m| m.contains("Alarm (BOOL)")));
    }
}
#[cfg(test)]
mod value_tests {
    use super::*;
    use crate::fbd_types::SignalType;
    use crate::user_fb::Port;
    #[test]
    fn update_all_carries_seconds_to_time_and_reports_dropped_values() {
        let mut old = crate::user_fb::tests::pump_definition();
        old.inputs.push(Port { name: "TimeoutS".into(), kind: SignalType::Real });
        old.inputs.push(Port { name: "Gain".into(), kind: SignalType::Real });
        old.inputs.push(Port { name: "Mode".into(), kind: SignalType::Int });
        let mut document = crate::user_fb::tests::pump_diagram(&old);
        let block = document.networks[0].graph.blocks.iter_mut().find(|b| b.id == 4).unwrap();
        block.set_pin_value(false, 3, "1.5");
        block.set_pin_value(false, 4, "2.5");
        block.set_pin_value(false, 5, "3");
        let mut new = old.clone();
        new.inputs[3] = Port { name: "Timeout".into(), kind: SignalType::Time };
        new.inputs.remove(4);
        let latest = vec![new.clone()];
        assert_eq!(outdated(&document, &latest), 1);
        let bulk = plan_all(&document, &latest).unwrap();
        assert_eq!(bulk.blocks.len(), 1);
        assert!(bulk.removed.is_empty(), "{:?}", bulk.removed);
        let block = bulk.after[0].graph.blocks.iter().find(|b| b.id == 4).unwrap();
        assert_eq!(block.input_values.get("Timeout").map(String::as_str), Some("T#1500ms"));
        assert_eq!(block.input_values.get("Mode").map(String::as_str), Some("3"));
        assert!(!block.input_values.contains_key("Gain") && !block.input_values.contains_key("TimeoutS"));
        assert!(block.stale_pin_values().is_empty());
        assert!(bulk.values.iter().any(|n| n.contains("TimeoutS = 1.5 → Timeout = T#1500ms")));
        assert!(bulk.values.iter().any(|n| n.contains("Gain = 2.5 removed")));
        document.networks = bulk.after;
        assert_eq!(outdated(&document, &latest), 0);
        assert!(plan_all(&document, &latest).unwrap().blocks.is_empty());
    }
    #[test]
    fn seconds_become_time_literals_only_when_exact() {
        assert_eq!(seconds_to_time("5").as_deref(), Some("T#5s"));
        assert_eq!(seconds_to_time("0.01").as_deref(), Some("T#10ms"));
        assert_eq!(seconds_to_time("3600").as_deref(), Some("T#1h"));
        assert_eq!(seconds_to_time("90").as_deref(), Some("T#90s"));
        assert_eq!(seconds_to_time("120").as_deref(), Some("T#2m"));
        assert_eq!(seconds_to_time("0").as_deref(), Some("T#0s"));
        assert_eq!(seconds_to_time("0.0001"), None);
        assert_eq!(seconds_to_time("-1"), None);
        assert_eq!(seconds_to_time("Delay"), None);
    }
}
