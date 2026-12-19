//! Conservative native TC6 BOOL/INT/DINT/REAL graph export, with explicit execution order.
use crate::{
    fbd::{BlockKind, Graph},
    networks::Document,
    plcopen::escape,
};
use std::collections::{BTreeMap, BTreeSet};

fn documentation(text: &str) -> String {
    format!(
        "<documentation><xhtml:p>{}</xhtml:p></documentation>",
        escape(text)
    )
}

fn connection(
    graph: &Graph,
    ids: &BTreeMap<u64, u64>,
    to: u64,
    pin: usize,
    translation: (f32, f32),
) -> Result<(String, bool), String> {
    let wire = graph
        .wires
        .iter()
        .find(|w| w.to == to && w.pin == pin)
        .ok_or("PLCopen FBD: missing connection")?;
    let producer = graph
        .blocks
        .iter()
        .find(|b| b.id == wire.from)
        .ok_or("PLCopen FBD: missing producer")?;
    let formal = if producer.eno_pin() == Some(wire.from_pin) {
        " formalParameter=\"ENO\""
    } else if producer.kind==BlockKind::Ctud {
        match wire.from_pin {0=>" formalParameter=\"QU\"",1=>" formalParameter=\"QD\"",2=>" formalParameter=\"CV\"",_=>return Err("Invalid CTUD output pin.".into())}
    } else if wire.from_pin == 1 && matches!(producer.kind, BlockKind::Ctu | BlockKind::Ctd) {
        " formalParameter=\"CV\""
    } else if wire.from_pin == 1
        && matches!(
            producer.kind,
            BlockKind::Ton | BlockKind::Tof | BlockKind::Tp
        )
    {
        " formalParameter=\"ET\""
    } else if producer.kind == BlockKind::Input {
        ""
    } else if matches!(
        producer.kind,
        BlockKind::Rising
            | BlockKind::Ton
            | BlockKind::Tof
            | BlockKind::Tp
            | BlockKind::Ctu
            | BlockKind::Ctd
    ) {
        " formalParameter=\"Q\""
    } else if matches!(producer.kind, BlockKind::Sr | BlockKind::Rs) {
        " formalParameter=\"Q1\""
    } else {
        " formalParameter=\"OUT\""
    };
    let x = producer.x + translation.0 + 160.;
    let y = producer.y + translation.1 + 48. + wire.from_pin as f32 * 24.;
    let consumer = graph
        .blocks
        .iter()
        .find(|b| b.id == to)
        .ok_or("PLCopen FBD: missing consumer")?;
    let end_x = consumer.x + translation.0;
    let end_y = consumer.y + translation.1 + 48. + pin as f32 * 24.;
    // TC6 wire points run from the consuming input back to the producing output.
    Ok((format!("<connectionPointIn><relPosition x=\"0\" y=\"{}\"/><connection refLocalId=\"{}\"{formal}><position x=\"{end_x}\" y=\"{end_y}\"/><position x=\"{x}\" y=\"{y}\"/></connection></connectionPointIn>",48+pin*24,ids[&wire.from]),wire.inverted))
}

// Replace MUX with bounded EQ/SEL chains so invalid K returns the typed zero on every consumer.
// The original document is untouched; the final SEL retains the original output identity.
fn portable_muxes(document: &Document) -> Result<Document, String> {
    use crate::{
        fbd::{Block, Wire},
        fbd_types::SignalType,
    };
    let mut result = document.clone();
    for network in &mut result.networks {
        let graph = &mut network.graph;
        let muxes: Vec<_> = graph
            .blocks
            .iter()
            .filter(|b| b.kind == BlockKind::Mux)
            .cloned()
            .collect();
        let mut next = graph.blocks.iter().map(|b| b.id).max().unwrap_or(0);
        for mux in muxes {
            let count = mux.input_count;
            if graph.blocks.len() + 3 * count > 512 || graph.wires.len() + 4 * count - 1 > 1024 {
                return Err(
                    "PLCopen FBD: MUX expansion exceeds diagram limits. Use ST export.".into(),
                );
            }
            let incoming: BTreeMap<_, _> = graph
                .wires
                .iter()
                .filter(|w| w.to == mux.id)
                .map(|w| (w.pin, w.clone()))
                .collect();
            if incoming.len() != count + 1 {
                return Err("PLCopen FBD: missing MUX input.".into());
            }
            graph.blocks.retain(|b| b.id != mux.id);
            graph.wires.retain(|w| w.to != mux.id);
            let mut fresh = || -> Result<u64, String> {
                next = next
                    .checked_add(1)
                    .filter(|id| *id < u64::MAX)
                    .ok_or("PLCopen FBD: exhausted block IDs")?;
                Ok(next)
            };
            let make = |id: u64, kind: BlockKind, ty: SignalType, x: f32, y: f32| -> Block {
                let mut b = mux.clone();
                b.id = id;
                b.kind = kind;
                b.signal_type = ty;
                b.binding.clear();
                b.value = false;
                b.int_value = 0;
                b.numeric_value = "0".into();
                b.name = format!("Mux{}_Export{id}", mux.id);
                b.comment.clear();
                b.input_count = 2;
                b.x = x.clamp(0., 4000.);
                b.y = y.clamp(0., 3000.);
                b
            };
            let mut previous = fresh()?;
            graph.blocks.push(make(
                previous,
                BlockKind::Input,
                mux.signal_type,
                mux.x - 600.,
                mux.y + count as f32 * 180.,
            ));
            let connect = |from: u64, to: u64, pin: usize| Wire {
                from,
                from_pin: 0,
                to,
                pin,
                inverted: false,
                feedback: false,
            };
            for index in (0..count).rev() {
                let y = mux.y + index as f32 * 180.;
                let constant = fresh()?;
                let comparison = fresh()?;
                let selector = if index == 0 { mux.id } else { fresh()? };
                let mut c = make(constant, BlockKind::Input, SignalType::Int, mux.x - 600., y);
                c.int_value = index as i16;
                let eq = make(comparison, BlockKind::Eq, SignalType::Int, mux.x - 400., y);
                let mut sel = make(selector, BlockKind::Sel, mux.signal_type, mux.x, y);
                if index == 0 {
                    sel.name = mux.name.clone();
                    sel.comment = format!(
                        "{}\nMUX expanded to EQ/SEL for a portable zero fallback.",
                        mux.comment
                    );
                }
                graph.blocks.extend([c, eq, sel]);
                let mut k = incoming[&0].clone();
                k.to = comparison;
                k.pin = 0;
                let mut data = incoming[&(index + 1)].clone();
                data.to = selector;
                data.pin = 2;
                graph.wires.extend([
                    k,
                    connect(constant, comparison, 1),
                    connect(comparison, selector, 0),
                    connect(previous, selector, 1),
                    data,
                ]);
                previous = selector;
            }
        }
    }
    result.validate().map_err(|e| {
        format!("PLCopen FBD: MUX expansion cannot be represented ({e}). Use ST export.")
    })?;
    Ok(result)
}

// Some consumers ignore outVariable.negated during ST generation. Use an explicit NOT.
fn portable_output_inversions(document: &Document) -> Result<Document, String> {
    use crate::fbd::Wire;
    let mut result = document.clone();
    for network in &mut result.networks {
        let graph = &mut network.graph;
        let outputs: BTreeSet<_> = graph.blocks.iter().filter(|b| b.kind == BlockKind::Output).map(|b| b.id).collect();
        let targets: Vec<_> = graph.wires.iter().filter(|w| w.inverted && outputs.contains(&w.to)).cloned().collect();
        let mut next = graph.blocks.iter().map(|b| b.id).max().unwrap_or(0);
        for input in targets {
            if graph.blocks.len() + 1 > 512 || graph.wires.len() + 1 > 1024 {
                return Err("PLCopen FBD: output inversion expansion exceeds diagram limits. Use ST export.".into());
            }
            next = next.checked_add(1).filter(|id| *id < u64::MAX).ok_or("PLCopen FBD: exhausted block IDs")?;
            let mut not = graph.blocks.iter().find(|b| b.id == input.to).cloned().ok_or("Missing output")?;
            not.id = next; not.kind = BlockKind::Not; not.binding.clear(); not.input_count = 2;
            not.name = format!("OutputInvert{}_Export{next}",input.to); not.comment.clear();
            not.x = (not.x-200.).clamp(0.,4000.); not.y = not.y.clamp(0.,3000.);
            graph.blocks.push(not);
            let mut source = input.clone(); source.to = next; source.pin = 0; source.inverted = false;
            graph.wires.retain(|w| !(w.to == input.to && w.pin == input.pin));
            graph.wires.extend([source, Wire { from:next, from_pin:0, to:input.to, pin:input.pin, feedback:false, inverted:false }]);
        }
    }
    result.validate()?;
    Ok(result)
}

// R_TRIG(NOT CLK) needs a seen-TRUE latch to suppress an initial FALSE pulse.
// All generated nodes have standard first-scan behavior; raw F_TRIG is not reinterpreted.
fn portable_falling_edges(document: &Document) -> Result<Document, String> {
    use crate::fbd::Wire;
    let mut result = document.clone();
    for network in &mut result.networks {
        let graph = &mut network.graph;
        let edges: Vec<_> = graph.blocks.iter().filter(|b| b.kind == BlockKind::Falling).cloned().collect();
        let mut next = graph.blocks.iter().map(|b| b.id).max().unwrap_or(0);
        for edge in edges {
            if graph.blocks.len() + 4 > 512 || graph.wires.len() + 5 > 1024 {
                return Err("PLCopen FBD: falling-edge expansion exceeds diagram limits. Use ST export.".into());
            }
            let input = graph.wires.iter().find(|w| w.to == edge.id && w.pin == 0).cloned().ok_or("PLCopen FBD: missing falling-edge input")?;
            let mut fresh = || -> Result<u64, String> {
                next = next.checked_add(1).filter(|id| *id < u64::MAX).ok_or("PLCopen FBD: exhausted block IDs")?; Ok(next)
            };
            let not = fresh()?; let rising = fresh()?; let seen = fresh()?; let zero = fresh()?;
            let make = |id, kind, x: f32, y: f32| {
                let mut b = edge.clone(); b.id = id; b.kind = kind; b.input_count = 2;
                b.binding.clear(); b.value = false; b.name = format!("Falling{}_Export{id}", edge.id); b.comment.clear();
                b.x = x.clamp(0.,4000.); b.y = y.clamp(0.,3000.); b
            };
            let mut output = make(edge.id, BlockKind::And, edge.x, edge.y);
            output.name = edge.name.clone(); output.comment = format!("{}\nFalling edge expanded to NOT/R_TRIG/SR/AND; initial FALSE does not pulse.", edge.comment);
            graph.blocks.retain(|b| b.id != edge.id); graph.wires.retain(|w| w.to != edge.id);
            graph.blocks.extend([
                make(not,BlockKind::Not,edge.x-600.,edge.y),
                make(rising,BlockKind::Rising,edge.x-400.,edge.y),
                make(seen,BlockKind::Sr,edge.x-400.,edge.y+180.),
                make(zero,BlockKind::Input,edge.x-600.,edge.y+360.),output
            ]);
            let mut clock = input.clone(); clock.to = not;
            let mut set = input; set.to = seen;
            let wire = |from,to,pin| Wire { from,from_pin:0,to,pin,inverted:false,feedback:false };
            graph.wires.extend([clock,set,wire(zero,seen,1),wire(not,rising,0),wire(rising,edge.id,0),wire(seen,edge.id,1)]);
        }
    }
    result.validate()?;
    Ok(result)
}

// TIME LIMIT uses standard MIN/MAX/LE/SEL nodes with an explicit zero for reversed bounds.
// Export-only expansion preserves downstream identity and leaves the editable graph unchanged.
fn portable_time_limits(document: &Document) -> Result<Document, String> {
    use crate::{fbd::Wire, fbd_types::SignalType};
    let mut result = document.clone();
    for network in &mut result.networks {
        let graph = &mut network.graph;
        let limits: Vec<_> = graph.blocks.iter().filter(|b| b.kind == BlockKind::Limit && b.signal_type == SignalType::Time).cloned().collect();
        let mut next = graph.blocks.iter().map(|b| b.id).max().unwrap_or(0);
        for limit in limits {
            if graph.blocks.len() + 4 > 512 || graph.wires.len() + 6 > 1024 {
                return Err("PLCopen FBD: TIME LIMIT expansion exceeds diagram limits. Use ST export.".into());
            }
            let incoming: BTreeMap<_, _> = graph.wires.iter().filter(|w| w.to == limit.id).map(|w| (w.pin, w.clone())).collect();
            if incoming.len() != 3 { return Err("PLCopen FBD: missing TIME LIMIT input".into()); }
            let mut fresh = || -> Result<u64, String> {
                next = next.checked_add(1).filter(|id| *id < u64::MAX).ok_or("PLCopen FBD: exhausted block IDs")?;
                Ok(next)
            };
            let minimum = fresh()?; let maximum = fresh()?; let valid = fresh()?; let zero = fresh()?;
            let make = |id, kind, x: f32, y: f32| {
                let mut b = limit.clone(); b.id = id; b.kind = kind; b.input_count = 2;
                b.binding.clear(); b.numeric_value = "0".into(); b.int_value = 0;
                b.name = format!("Limit{}_Export{id}", limit.id); b.comment.clear();
                b.x = x.clamp(0.,4000.); b.y = y.clamp(0.,3000.); b
            };
            let mut output = make(limit.id, BlockKind::Sel, limit.x, limit.y);
            output.name = limit.name.clone(); output.comment = format!("{}\nTIME LIMIT expanded to MIN/MAX/LE/SEL; reversed bounds return T#0ms.", limit.comment);
            graph.blocks.retain(|b| b.id != limit.id); graph.wires.retain(|w| w.to != limit.id);
            graph.blocks.extend([
                make(minimum, BlockKind::Min, limit.x-600., limit.y),
                make(maximum, BlockKind::Max, limit.x-400., limit.y),
                make(valid, BlockKind::Le, limit.x-400., limit.y+180.),
                make(zero, BlockKind::Input, limit.x-200., limit.y+360.), output
            ]);
            let source = |pin, to, target| { let mut w = incoming[&pin].clone(); w.to = to; w.pin = target; w };
            let wire = |from, to, pin| Wire { from, from_pin:0, to, pin, feedback:false, inverted:false };
            graph.wires.extend([
                source(1,minimum,0), source(2,minimum,1),
                source(0,maximum,0), wire(minimum,maximum,1),
                source(0,valid,0), source(2,valid,1),
                wire(valid,limit.id,0), wire(zero,limit.id,1), wire(maximum,limit.id,2)
            ]);
        }
    }
    result.validate()?;
    Ok(result)
}

// Encode Procerion's fixed-zero contract without a runtime timer's first-scan behavior.
fn portable_zero_timers(document: &Document) -> Result<Document, String> {
    use crate::{
        fbd::{Block, Wire},
        fbd_types::SignalType,
    };
    let mut result = document.clone();
    for network in &mut result.networks {
        let graph = &mut network.graph;
        let timers: Vec<_> = graph
            .blocks
            .iter()
            .filter(|b| {
                matches!(b.kind, BlockKind::Ton | BlockKind::Tof | BlockKind::Tp) && b.delay_ms == 0 && !graph.wires.iter().any(|w|w.to==b.id&&Some(w.pin)==b.timer_pt_pin())
            })
            .cloned()
            .collect();
        let mut next = graph.blocks.iter().map(|b| b.id).max().unwrap_or(0);
        for timer in timers {
            let added = if timer.kind == BlockKind::Tp { 2 } else { 3 };
            if graph.blocks.len() + added > 512 || graph.wires.len() + 2 > 1024 {
                return Err(
                    "PLCopen FBD: zero-time timer expansion exceeds diagram limits. Use ST export."
                        .into(),
                );
            }
            let mut fresh = || -> Result<u64, String> {
                next = next
                    .checked_add(1)
                    .filter(|id| *id < u64::MAX)
                    .ok_or("PLCopen FBD: exhausted block IDs")?;
                Ok(next)
            };
            let make = |id: u64, ty: SignalType, value: bool, x: f32| -> Block {
                let mut b = timer.clone();
                b.id = id;
                b.kind = BlockKind::Input;
                b.signal_type = ty;
                b.binding.clear();
                b.value = value;
                b.int_value = 0;
                b.numeric_value = "0".into();
                b.input_count = 2;
                b.name = format!("ZeroTimer{}_Export{id}", timer.id);
                b.comment.clear();
                b.x = x.clamp(0., 4000.);
                b.y = timer.y.min(2500.)
                    + if ty == SignalType::Time {
                        280.
                    } else if value {
                        420.
                    } else {
                        140.
                    };
                b
            };
            let low = fresh()?;
            let elapsed = fresh()?;
            graph
                .blocks
                .push(make(low, SignalType::Bool, false, timer.x - 400.));
            graph
                .blocks
                .push(make(elapsed, SignalType::Time, false, timer.x - 200.));
            let high = if timer.kind == BlockKind::Tp {
                low
            } else {
                let id = fresh()?;
                graph
                    .blocks
                    .push(make(id, SignalType::Bool, true, timer.x - 600.));
                id
            };
            for wire in &mut graph.wires {
                if wire.from == timer.id && wire.from_pin == 1 {
                    wire.from = elapsed;
                    wire.from_pin = 0;
                }
            }
            let selector = graph
                .blocks
                .iter_mut()
                .find(|b| b.id == timer.id)
                .ok_or("Missing zero-time timer")?;
            selector.kind = BlockKind::Sel;
            selector.signal_type = SignalType::Bool;
            selector.input_count = 2;
            selector.binding.clear();
            selector.comment = format!(
                "{}\nFixed PT=0 {}: explicit Q selection and ET=T#0ms.",
                timer.comment,
                timer.kind.label()
            );
            graph.wires.extend([
                Wire {
                    from: low,
                    from_pin: 0,
                    to: timer.id,
                    pin: 1,
                    inverted: false,
                    feedback: false,
                },
                Wire {
                    from: high,
                    from_pin: 0,
                    to: timer.id,
                    pin: 2,
                    inverted: false,
                    feedback: false,
                },
            ]);
        }
    }
    result.validate().map_err(|e| {
        format!(
            "PLCopen FBD: zero-time timer expansion cannot be represented ({e}). Use ST export."
        )
    })?;
    Ok(result)
}

/// Positions within a network are retained up to translation; networks are stacked.
/// Stateful, wider numeric and feedback semantics must be mapped separately.
pub fn body(document: &Document, program: &str, declarations: &str) -> Result<String, String> {

    body_impl(document, program, declarations, true)
}
#[cfg(test)]
pub(super) fn raw_mux_fixture(
    document: &Document,
    program: &str,
    declarations: &str,
) -> Result<String, String> {
    body_impl(document, program, declarations, false)
}
fn body_impl(
    document: &Document,
    program: &str,
    declarations: &str,
    lower_mux: bool,
) -> Result<String, String> {
    document.validate()?;
    if document
        .networks
        .iter()
        .any(|n| n.graph.wires.iter().any(|w| w.feedback))
    {
        return Err(
            "PLCopen FBD: previous-scan feedback requires a dedicated mapping. Use ST export."
                .into(),
        );
    }
    crate::fbd_compile::with_declarations(document, program, declarations)?;
    // The portable rewrites below replace these blocks, which would lose their EN/ENO.
    for network in &document.networks {
        for b in network.graph.blocks.iter().filter(|b| b.en_eno) {
            let zero_timer = matches!(b.kind, BlockKind::Ton | BlockKind::Tof | BlockKind::Tp) && b.delay_ms == 0 && !network.graph.wires.iter().any(|w| w.to == b.id && Some(w.pin) == b.timer_pt_pin());
            if zero_timer || matches!(b.kind, BlockKind::Mux | BlockKind::Falling | BlockKind::Limit) {
                return Err(format!("PLCopen FBD: '{}' / '{}' has EN/ENO on a block native export rewrites (MUX, F_TRIG, LIMIT or a timer with PT 0). Use ST export.", network.name, b.name));
            }
        }
    }
    let portable = if lower_mux {
        portable_muxes(document)?
    } else {
        document.clone()
    };
    let portable = portable_zero_timers(&portable)?;
    let portable = portable_time_limits(&portable)?;
    let portable = portable_falling_edges(&portable)?;
    let portable = portable_output_inversions(&portable)?;
    let document = &portable;
    if document.networks.iter().any(|n| !n.enabled) {
        return Err("PLCopen FBD: disabled networks cannot yet be preserved. Use ST export or enable/remove the network explicitly.".into());
    }
    for network in &document.networks {
        for block in &network.graph.blocks {
            let supported = match block.kind {
                BlockKind::Input | BlockKind::Output => matches!(
                    block.signal_type,
                    crate::fbd_types::SignalType::Bool
                        | crate::fbd_types::SignalType::Time
                        | crate::fbd_types::SignalType::Int
                        | crate::fbd_types::SignalType::Dint
                        | crate::fbd_types::SignalType::Real
                ),
                BlockKind::Sel | BlockKind::Mux | BlockKind::Jump | BlockKind::Return => true,
                BlockKind::Add | BlockKind::Sub | BlockKind::Mul => {
                    block.signal_type == crate::fbd_types::SignalType::Real
                }
                kind @ (BlockKind::BoolToInt
                | BlockKind::IntToDint
                | BlockKind::IntToReal
                | BlockKind::DintToReal) => {
                    Some(block.signal_type) == kind.conversion_types().map(|(source, _)| source)
                }
                kind if (kind.comparison() || matches!(kind, BlockKind::Min | BlockKind::Max)) && block.signal_type == crate::fbd_types::SignalType::Time => true,
                kind if kind.comparison() || matches!(kind, BlockKind::Min | BlockKind::Max) => {
                    matches!(
                        block.signal_type,
                        crate::fbd_types::SignalType::Int
                            | crate::fbd_types::SignalType::Dint
                            | crate::fbd_types::SignalType::Real
                    )
                }
                BlockKind::Ctu
                | BlockKind::Ctd
                | BlockKind::Ctud
                | BlockKind::Ton
                | BlockKind::Tof
                | BlockKind::Tp
                | BlockKind::Rising
                | BlockKind::Sr
                | BlockKind::Rs
                | BlockKind::And
                | BlockKind::Or
                | BlockKind::Not
                | BlockKind::Xor
                | BlockKind::Nand
                | BlockKind::Nor => block.signal_type.is_bool(),
                _ => false,
            };
            if !block.input_values.is_empty() || !block.output_values.is_empty() {
                return Err(format!("PLCopen FBD: '{}' / '{}' has values written on its pins, which native export does not carry yet. Use ST export.",network.name,block.name));
            }
            if !supported || block.user_fb.is_some() || !block.execute_code.is_empty() {
                return Err(format!("PLCopen FBD: '{}' / '{}' uses a block/type not supported by native BOOL/INT/DINT/REAL export. Use ST export.",network.name,block.name));
            }
            if matches!(
                block.kind,
                BlockKind::Sr | BlockKind::Rs | BlockKind::Rising
            ) && block.value
            {
                return Err("Native SR/RS export requires default FALSE startup state.".into());
            }
            if block.kind == BlockKind::Output && block.binding.is_empty() {
                return Err(format!(
                    "PLCopen FBD: output '{}' must be bound to a declared BOOL/INT/DINT/REAL variable.",
                    block.name
                ));
            }
            if !block.x.is_finite()
                || !block.y.is_finite()
                || block.x.abs() > 1_000_000.
                || block.y.abs() > 1_000_000.
            {
                return Err("PLCopen FBD: invalid diagram coordinates.".into());
            }
        }
        if network.graph.wires.iter().any(|w| w.feedback) {
            return Err(
                "PLCopen FBD: previous-scan feedback requires a dedicated mapping. Use ST export."
                    .into(),
            );
        }
    }
    // Reuse established binding/type/writer/connection validation before emitting XML.
    crate::fbd_compile::with_declarations(document, program, declarations)?;
    let mut xml = String::from("<FBD>");
    let mut next = 1u64;
    let mut execution = 1u64;
    let mut offset = 0f32;
    for network in &document.networks {
        let graph = &network.graph;
        let min_x = graph.blocks.iter().map(|b| b.x).fold(0f32, f32::min);
        let min_y = graph
            .blocks
            .iter()
            .map(|b| b.y)
            .reduce(f32::min)
            .unwrap_or(0.);
        xml.push_str(&format!("<comment localId=\"{next}\" width=\"600\" height=\"40\"><position x=\"0\" y=\"{offset}\"/><content><xhtml:p>{}</xhtml:p></content></comment>",escape(&format!("{}: {}\n{}",network.id,network.name,network.comment))));
        next += 1;
        // A jump label first in its network's execution order.
        if !network.label.trim().is_empty() {
            xml.push_str(&format!("<label localId=\"{next}\" executionOrderId=\"{execution}\" label=\"{}\" width=\"160\" height=\"30\"><position x=\"0\" y=\"{}\"/></label>", escape(network.label.trim()), offset + 40.));
            next += 1;
            execution += 1;
        }
        let mut ids = BTreeMap::new();
        let blocks: BTreeMap<_, _> = graph.blocks.iter().map(|b| (b.id, b)).collect();
        for id in blocks.keys() {
            ids.insert(*id, next);
            next += 1;
        }
        let mut done = BTreeSet::new();
        while done.len() < blocks.len() {
            // Jumps and returns end the network, in their priority order.
            let (id, b) = blocks
                .iter()
                .map(|(id, b)| (*id, *b))
                .find(|(id, b)| {
                    !b.kind.flow()
                        && !done.contains(id)
                        && graph
                            .wires
                            .iter()
                            .filter(|w| w.to == *id)
                            .all(|w| done.contains(&w.from))
                })
                .or_else(|| graph.blocks.iter().find(|b| b.kind.flow() && !done.contains(&b.id)).map(|b| (b.id, b)))
                .ok_or("PLCopen FBD: cyclic graph")?;
            let timer = matches!(b.kind, BlockKind::Ton | BlockKind::Tof | BlockKind::Tp);
            let counter = b.counter_pv_pin().is_some();
            let preset_id = next;
            let fixed_preset =
                (timer && !graph.wires.iter().any(|w|w.to==id&&Some(w.pin)==b.timer_pt_pin())) || (counter && !graph.wires.iter().any(|w| w.to == id && Some(w.pin) == b.counter_pv_pin()));
            if fixed_preset {
                let x = (b.x - min_x - 180.).max(0.);
                let y = b.y - min_y + offset + 160.;
                let literal = if timer {
                    format!("T#{}ms", b.delay_ms)
                } else {
                    format!("INT#{}", b.preset)
                };
                xml.push_str(&format!("<inVariable localId=\"{preset_id}\" executionOrderId=\"{execution}\" width=\"160\" height=\"70\"><position x=\"{x}\" y=\"{y}\"/><connectionPointOut><relPosition x=\"160\" y=\"48\"/></connectionPointOut><expression>{literal}</expression></inVariable>"));
                next += 1;
                execution += 1;
            }
            let position = format!(
                "<position x=\"{}\" y=\"{}\"/>",
                b.x - min_x,
                b.y - min_y + offset + 60.
            );
            let attributes = format!(
                "localId=\"{}\" executionOrderId=\"{execution}\" width=\"160\" height=\"{}\"",
                ids[&id],
                b.height()
            );
            let doc = documentation(&format!("{}\n{}", b.name, b.comment));
            match b.kind {
                BlockKind::Input => {
                    let expression = if b.binding.is_empty() {
                        let literal = b.constant_literal()?;
                        if matches!(
                            b.signal_type,
                            crate::fbd_types::SignalType::Dint | crate::fbd_types::SignalType::Real
                        ) {
                            format!("{}#{literal}", b.signal_type.name())
                        } else {
                            literal
                        }
                    } else {
                        b.binding.clone()
                    };
                    xml.push_str(&format!("<inVariable {attributes}>{position}<connectionPointOut><relPosition x=\"160\" y=\"48\"/></connectionPointOut><expression>{}</expression>{doc}</inVariable>",escape(&expression)));
                }
                BlockKind::Jump | BlockKind::Return => {
                    let (connection, inverted) =
                        connection(graph, &ids, id, 0, (-min_x, -min_y + offset + 60.))?;
                    if inverted {
                        return Err(format!("PLCopen FBD: '{}' / '{}': an inverted connection into a jump or return needs a NOT block for native export.", network.name, b.name));
                    }
                    if b.kind == BlockKind::Jump {
                        xml.push_str(&format!("<jump {attributes} label=\"{}\">{position}{connection}{doc}</jump>", escape(b.target.trim())));
                    } else {
                        xml.push_str(&format!("<return {attributes}>{position}{connection}{doc}</return>"));
                    }
                }
                BlockKind::Output => {
                    let (connection, inverted) =
                        connection(graph, &ids, id, 0, (-min_x, -min_y + offset + 60.))?;
                    xml.push_str(&format!("<outVariable {attributes} negated=\"{inverted}\">{position}{connection}<expression>{}</expression>{doc}</outVariable>",escape(&b.binding)));
                }
                _ => {
                    let kind = match b.kind {
                        BlockKind::Nand => "AND",
                        BlockKind::Nor => "OR",
                        _ => b.kind.label(),
                    };
                    let instance = if counter {
                        format!(" instanceName=\"PLCopenCounter_{execution}\"")
                    } else if timer {
                        format!(" instanceName=\"PLCopenTimer_{execution}\"")
                    } else if b.kind == BlockKind::Rising {
                        format!(" instanceName=\"PLCopenEdge_{execution}\"")
                    } else if matches!(b.kind, BlockKind::Sr | BlockKind::Rs) {
                        format!(" instanceName=\"PLCopenLatch_{execution}\"")
                    } else {
                        String::new()
                    };
                    xml.push_str(&format!(
                        "<block {attributes} typeName=\"{kind}\"{instance}>{position}<inputVariables>"
                    ));
                    for pin in 0..b.inputs() {
                        if !b.input_required(pin)
                            && !graph.wires.iter().any(|w| w.to == id && w.pin == pin)
                        {
                            continue;
                        }
                        let (connection, inverted) =
                            connection(graph, &ids, id, pin, (-min_x, -min_y + offset + 60.))?;
                        let formal = if matches!(
                            b.kind,
                            BlockKind::Sel
                                | BlockKind::Mux
                                | BlockKind::Sr
                                | BlockKind::Rs
                                | BlockKind::Rising
                                | BlockKind::Ctu
                                | BlockKind::Ctd
                                | BlockKind::Ctud
                        ) {
                            b.input_name(pin)
                        } else if timer {b.input_name(pin)
                        } else if b.kind == BlockKind::Not
                            || b.kind.conversion_types().is_some()
                        {
                            "IN".into()
                        } else {
                            format!("IN{}", pin + 1)
                        };
                        xml.push_str(&format!("<variable formalParameter=\"{formal}\" negated=\"{inverted}\">{connection}</variable>"));
                    }
                    if fixed_preset {
                        let source_x = (b.x - min_x - 180.).max(0.) + 160.;
                        let source_y = b.y - min_y + offset + 208.;
                        let target_x = b.x - min_x;
                        let relative_y = if timer {72}else{48+b.counter_pv_pin().unwrap()*24};
                        let target_y = b.y - min_y + offset + 60. + relative_y as f32;
                        let formal = if timer { "PT" } else { "PV" };
                        xml.push_str(&format!("<variable formalParameter=\"{formal}\" negated=\"false\"><connectionPointIn><relPosition x=\"0\" y=\"{relative_y}\"/><connection refLocalId=\"{preset_id}\"><position x=\"{target_x}\" y=\"{target_y}\"/><position x=\"{source_x}\" y=\"{source_y}\"/></connection></connectionPointIn></variable>"));
                    }
                    // EN without a connection is TRUE, as without the pin.
                    if let Some(en) = b.en_pin().filter(|en| graph.wires.iter().any(|w| w.to == id && w.pin == *en)) {
                        let (connection, inverted) =
                            connection(graph, &ids, id, en, (-min_x, -min_y + offset + 60.))?;
                        xml.push_str(&format!("<variable formalParameter=\"EN\" negated=\"{inverted}\">{connection}</variable>"));
                    }
                    let eno = b.eno_pin().map_or(String::new(), |pin| format!("<variable formalParameter=\"ENO\" negated=\"false\"><connectionPointOut><relPosition x=\"160\" y=\"{}\"/></connectionPointOut></variable>", 48 + pin * 24));
                    let inverted = matches!(b.kind, BlockKind::Nand | BlockKind::Nor);
                    let output = if b.kind==BlockKind::Ctud {"QU"} else if timer || counter || b.kind == BlockKind::Rising {
                        "Q"
                    } else if matches!(b.kind, BlockKind::Sr | BlockKind::Rs) {
                        "Q1"
                    } else {
                        "OUT"
                    };
                    let cv = if b.kind==BlockKind::Ctud {
                        "<variable formalParameter=\"QD\" negated=\"false\"><connectionPointOut><relPosition x=\"160\" y=\"72\"/></connectionPointOut></variable><variable formalParameter=\"CV\" negated=\"false\"><connectionPointOut><relPosition x=\"160\" y=\"96\"/></connectionPointOut></variable>"
                    } else if counter {
                        "<variable formalParameter=\"CV\" negated=\"false\"><connectionPointOut><relPosition x=\"160\" y=\"72\"/></connectionPointOut></variable>"
                    } else if timer {
                        "<variable formalParameter=\"ET\" negated=\"false\"><connectionPointOut><relPosition x=\"160\" y=\"72\"/></connectionPointOut></variable>"
                    } else {
                        ""
                    };
                    xml.push_str(&format!("</inputVariables><inOutVariables/><outputVariables><variable formalParameter=\"{output}\" negated=\"{inverted}\"><connectionPointOut><relPosition x=\"160\" y=\"48\"/></connectionPointOut></variable>{cv}{eno}</outputVariables>{doc}</block>"));
                }
            }
            done.insert(id);
            execution += 1;
        }
        let height = graph
            .blocks
            .iter()
            .map(|b| b.y - min_y + b.height())
            .fold(0f32, f32::max);
        offset += height + 140.;
    }
    xml.push_str("</FBD>");
    if xml.chars().any(|c| {
        (c < ' ' && !matches!(c, '\n' | '\r' | '\t')) || c == '\u{fffe}' || c == '\u{ffff}'
    }) {
        return Err("PLCopen FBD: metadata contains invalid XML characters.".into());
    }
    Ok(xml)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Document {
        let mut document = Document::default();
        document.networks[0].graph = Graph::default();
        document.networks[0].graph.blocks[0].binding = "Enable".into();
        document.networks[0].graph.blocks[2].binding = "Lamp".into();
        document
    }
    const DECL: &str = "VAR Enable,Lamp:BOOL; END_VAR";
    #[test]
    fn zero_timer_lowering_keeps_q_et_fanout_and_input_polarity() {
        use crate::{fbd::Wire, fbd_types::SignalType};
        for kind in [BlockKind::Ton, BlockKind::Tof, BlockKind::Tp] {
            let mut d = fixture();
            let g = &mut d.networks[0].graph;
            g.blocks[1].kind = kind;
            g.blocks[1].delay_ms = 0;
            g.wires[0].inverted = true;
            g.wires[1].inverted = true;
            for id in [4, 5] {
                let mut out = g.blocks[2].clone();
                out.id = id;
                out.signal_type = SignalType::Time;
                out.name = format!("Elapsed{id}");
                out.binding = format!("Elapsed{id}");
                g.blocks.push(out);
                g.wires.push(Wire {
                    from: 2,
                    from_pin: 1,
                    to: id,
                    pin: 0,
                    inverted: false,
                    feedback: false,
                });
            }
            d.validate().unwrap();
            let before = d.clone();
            let normalized = portable_zero_timers(&d).unwrap();
            assert_eq!(d, before);
            assert_eq!(portable_zero_timers(&normalized).unwrap(), normalized);
            let g = &normalized.networks[0].graph;
            assert!(g
                .wires
                .iter()
                .any(|w| w.from == 1 && w.to == 2 && w.pin == 0 && w.inverted));
            assert!(g
                .wires
                .iter()
                .any(|w| w.from == 2 && w.to == 3 && w.inverted));
            let et = g.wires.iter().find(|w| w.to == 4).unwrap();
            assert_eq!(et.from_pin, 0);
            assert_eq!(g.wires.iter().find(|w| w.to == 5).unwrap().from, et.from);
            let constant = g.blocks.iter().find(|b| b.id == et.from).unwrap();
            assert_eq!(constant.signal_type, SignalType::Time);
            assert_eq!(constant.constant_literal().unwrap(), "T#0ms");
            let high = g.wires.iter().find(|w| w.to == 2 && w.pin == 2).unwrap();
            assert_eq!(
                g.blocks.iter().find(|b| b.id == high.from).unwrap().value,
                kind != BlockKind::Tp
            );
            crate::fbd_compile::with_declarations(
                &normalized,
                "ZeroTimer",
                "VAR Enable,Lamp:BOOL; Elapsed4,Elapsed5:TIME; END_VAR",
            )
            .unwrap();
            let mut full = d.clone();
            let template = full.networks[0].graph.blocks[0].clone();
            for id in 6..=512 {
                let mut b = template.clone();
                b.id = id;
                full.networks[0].graph.blocks.push(b);
            }
            full.validate().unwrap();
            assert!(portable_zero_timers(&full)
                .unwrap_err()
                .contains("ST export"));
            let mut exhausted = d.clone();
            exhausted.networks[0].graph.blocks[0].id = u64::MAX - 1;
            for w in &mut exhausted.networks[0].graph.wires {
                if w.from == 1 {
                    w.from = u64::MAX - 1;
                }
            }
            assert!(portable_zero_timers(&exhausted).is_err());
        }
    }
    #[test]
    fn time_mux_expansion_is_bounded_and_idempotent() {
        use crate::{
            fbd::{Block, Wire},
            fbd_types::SignalType,
        };
        let mut d = fixture();
        let g = &mut d.networks[0].graph;
        for b in &mut g.blocks {
            b.signal_type = SignalType::Time;
        }
        g.blocks[1].kind = BlockKind::Mux;
        g.wires[0].pin = 1;
        let mut right = g.blocks[0].clone();
        right.id = 4;
        right.binding = "Right".into();
        right.name = "Right".into();
        let mut k = right.clone();
        k.id = 5;
        k.binding = "Index".into();
        k.name = "Index".into();
        k.signal_type = SignalType::Int;
        g.blocks.extend([right, k]);
        g.wires.extend([
            Wire {
                from: 4,
                from_pin: 0,
                to: 2,
                pin: 2,
                inverted: false,
                feedback: false,
            },
            Wire {
                from: 5,
                from_pin: 0,
                to: 2,
                pin: 0,
                inverted: false,
                feedback: false,
            },
        ]);
        g.validate().unwrap();
        let before = d.clone();
        let lowered = portable_muxes(&d).unwrap();
        assert_eq!(d, before);
        assert_eq!(portable_muxes(&lowered).unwrap(), lowered);
        assert_eq!(
            lowered.networks[0]
                .graph
                .blocks
                .iter()
                .find(|b| b.id == 2)
                .unwrap()
                .kind,
            BlockKind::Sel
        );
        assert!(lowered.networks[0]
            .graph
            .wires
            .iter()
            .any(|w| w.from == 2 && w.to == 3));
        let mut chained = d.clone();
        let graph = &mut chained.networks[0].graph;
        let mut second = graph.blocks.iter().find(|b| b.id == 2).unwrap().clone();
        second.id = 6;
        second.name = "SecondMux".into();
        graph.blocks.push(second);
        graph.wires.iter_mut().find(|w| w.to == 3).unwrap().from = 6;
        graph.wires.extend([
            Wire {
                from: 5,
                from_pin: 0,
                to: 6,
                pin: 0,
                inverted: false,
                feedback: false,
            },
            Wire {
                from: 2,
                from_pin: 0,
                to: 6,
                pin: 1,
                inverted: false,
                feedback: false,
            },
            Wire {
                from: 4,
                from_pin: 0,
                to: 6,
                pin: 2,
                inverted: false,
                feedback: false,
            },
        ]);
        let expanded = portable_muxes(&chained).unwrap();
        assert_eq!(
            expanded.networks[0]
                .graph
                .blocks
                .iter()
                .filter(|b| b.kind == BlockKind::Sel)
                .count(),
            4
        );
        assert_eq!(portable_muxes(&expanded).unwrap(), expanded);
        assert!(expanded.networks[0]
            .graph
            .wires
            .iter()
            .any(|w| w.from == 6 && w.to == 3));
        let mut large = d.clone();
        let template: Block = large.networks[0].graph.blocks[0].clone();
        for id in 6..=512 {
            let mut b = template.clone();
            b.id = id;
            large.networks[0].graph.blocks.push(b);
        }
        large.validate().unwrap();
        assert!(portable_muxes(&large).unwrap_err().contains("ST export"));
        let mut exhausted = d.clone();
        exhausted.networks[0].graph.blocks[0].id = u64::MAX - 1;
        for w in &mut exhausted.networks[0].graph.wires {
            if w.from == 1 {
                w.from = u64::MAX - 1;
            }
        }
        assert!(portable_muxes(&exhausted).is_err());
    }
    #[test]
    fn wire_endpoint_tracks_producer_and_network_translation() {
        let mut d = fixture();
        let graph = &mut d.networks[0].graph;
        let wire = graph.wires[0].clone();
        let producer = graph.blocks.iter_mut().find(|b| b.id == wire.from).unwrap();
        producer.x = -25.;
        producer.y = 17.;
        let ids = graph.blocks.iter().map(|b| (b.id, b.id + 10)).collect();
        let (xml, _) = connection(graph, &ids, wire.to, wire.pin, (80., 200.)).unwrap();
        assert!(xml.contains("<position x=\"215\" y=\"265\"/></connection>"));
    }
    #[test]
    fn native_graph_preserves_connections_positions_and_polarity() {
        let mut d = fixture();
        d.networks[0].graph.wires[0].inverted = true;
        d.networks[0].graph.blocks[1].comment = "A < B & C".into();
        let native = body(&d, "Diagram", DECL).unwrap();
        assert!(native.contains("<FBD>"));
        assert!(native.contains("typeName=\"NOT\""));
        assert!(native.contains("formalParameter=\"IN\" negated=\"true\""));
        assert!(native.contains("<connection refLocalId=\"3\" formalParameter=\"OUT\"><position "));
        assert!(native.contains("<position x=\"280\" y=\"60\"/>"));
        assert!(native.contains("A &lt; B &amp; C"));
        let xml = crate::plcopen::export_graphical(
            &format!("PROGRAM Diagram {DECL} END_PROGRAM"),
            "2026-11-09T12:00:00Z",
            "Diagram",
            &native,
        )
        .unwrap();
        assert!(!xml.contains("<body><ST>"));
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("native-fbd.xml"), xml).unwrap();
    }
    #[test]
    fn unsupported_semantics_are_rejected() {
        let mut d = fixture();
        d.networks[0].enabled = false;
        assert!(body(&d, "Diagram", DECL).is_err());
        let mut d = fixture();
        d.networks[0].graph.wires[0].feedback = true;
        assert!(body(&d, "Diagram", DECL).is_err());
        let mut d = fixture();
        d.networks[0].graph.blocks[1].kind = BlockKind::Falling;
        assert!(body(&d, "Diagram", DECL).is_ok());
        let mut d = fixture();
        d.networks[0].graph.blocks[2].binding.clear();
        assert!(body(&d, "Diagram", DECL).is_err());
        let mut d = fixture();
        d.networks[0].graph.blocks[0].x = f32::NAN;
        assert!(body(&d, "Diagram", DECL).is_err());
    }
    #[test]
    fn local_ids_and_execution_order_are_global_across_networks() {
        let mut d = fixture();
        let mut second = d.networks[0].clone();
        second.id = 2;
        second.name = "Second".into();
        second.graph.blocks[2].binding = "Other".into();
        d.networks.push(second);
        let xml = body(&d, "Diagram", "VAR Enable,Lamp,Other:BOOL; END_VAR").unwrap();
        assert!(xml.contains("executionOrderId=\"6\""));
        assert!(xml.contains("refLocalId=\"7\""));
        assert!(xml.contains("localId=\"8\""));
    }
    #[test]
    fn boolean_operator_fixtures_cover_inversion_and_non_id_execution_order() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for kind in [
            BlockKind::Not,
            BlockKind::And,
            BlockKind::Or,
            BlockKind::Xor,
            BlockKind::Nand,
            BlockKind::Nor,
        ] {
            for inverted in [false, true] {
                let mut d = fixture();
                let graph = &mut d.networks[0].graph;
                graph.blocks[1].kind = kind;
                graph.wires[0].inverted = inverted;
                if kind != BlockKind::Not {
                    let mut right = graph.blocks[0].clone();
                    right.id = 4;
                    right.binding = "Right".into();
                    right.y += 150.;
                    graph.blocks.push(right);
                    graph.wires.push(crate::fbd::Wire {
                        from: 4,
                        from_pin: 0,
                        to: 2,
                        pin: 1,
                        feedback: false,
                        inverted: false,
                    });
                }
                let declarations = "VAR Enable,Right,Lamp:BOOL; END_VAR";
                let native = body(&d, "Diagram", declarations).unwrap();
                let xml = crate::plcopen::export_graphical(
                    &format!("PROGRAM Diagram {declarations} END_PROGRAM"),
                    "2026-11-09T12:00:00Z",
                    "Diagram",
                    &native,
                )
                .unwrap();
                std::fs::write(
                    folder.join(format!("native-{}-{inverted}.xml", kind.id())),
                    xml,
                )
                .unwrap();
            }
        }
    }
}
