//! Native BOOL/INT/DINT/REAL import. Explicit execution IDs become block IDs to retain ST order.
use crate::{
    fbd::{Block, BlockKind, Graph, Wire},
    networks::{Document, Network},
    plcopen_import::Node,
};
use std::collections::{BTreeMap, BTreeSet};

fn integer(n: &Node, key: &str) -> Result<u64, String> {
    let value = n
        .attr(key)?
        .parse::<u64>()
        .map_err(|_| format!("Invalid {key}"))?;
    if (value == 0 && key == "executionOrderId") || value == u64::MAX {
        return Err(format!("Invalid {key}"));
    }
    Ok(value)
}
fn number(n: &Node, key: &str) -> Result<f32, String> {
    let value = n
        .attr(key)?
        .parse::<f32>()
        .map_err(|_| format!("Invalid {key}"))?;
    if !value.is_finite() {
        return Err(format!("Invalid {key}"));
    }
    Ok(value)
}
fn flag(n: &Node, key: &str) -> Result<bool, String> {
    match n.attrs.get(key).map(String::as_str).unwrap_or("false") {
        "false" | "0" => Ok(false),
        "true" | "1" => Ok(true),
        _ => Err(format!("Invalid boolean {key}")),
    }
}
fn position(n: &Node) -> Result<(f32, f32), String> {
    n.attrs(&["x", "y"])?;
    n.empty()?;
    Ok((number(n, "x")?, number(n, "y")?))
}
fn formatted(n: &Node) -> Result<String, String> {
    n.attrs(&[])?;
    if !n.text.trim().is_empty() || n.children.len() != 1 {
        return Err("Expected one plain XHTML paragraph.".into());
    }
    let p = &n.children[0];
    p.attrs(&[])?;
    if p.ns != "http://www.w3.org/1999/xhtml" || p.name != "p" || !p.children.is_empty() {
        return Err("Unsupported formatted FBD text.".into());
    }
    Ok(p.text.clone())
}
fn port(n: &Node, incoming: bool) -> Result<(), String> {
    n.attrs(&[])?;
    n.children(if incoming {
        &["relPosition", "connection"]
    } else {
        &["relPosition"]
    })?;
    if n.children.iter().any(|c| c.name == "relPosition") {
        position(n.one("relPosition")?)?;
    }
    Ok(())
}
fn polarity(n: &Node) -> Result<(), String> {
    if n.attrs.get("edge").is_some_and(|s| s != "none")
        || n.attrs.get("storage").is_some_and(|s| s != "none")
        || flag(n, "hidden")?
    {
        return Err("Edge, storage and hidden pins are not supported in BOOL FBD import.".into());
    }
    Ok(())
}
fn wire(
    n: &Node,
    to: u64,
    pin: usize,
    inverted: bool,
    ids: &BTreeMap<u64, (u64, BlockKind)>,
) -> Result<Wire, String> {
    port(n, true)?;
    let c = n.one("connection")?;
    c.attrs(&["refLocalId", "formalParameter"])?;
    c.children(&["position"])?;
    for p in &c.children {
        position(p)?;
    }
    let (from, kind) = ids
        .get(&integer(c, "refLocalId")?)
        .ok_or("FBD connection references a missing producer")?;
    let formal = c.attrs.get("formalParameter").map(String::as_str);
    if kind.flow() {
        return Err("A jump or return has no output to connect.".into());
    }
    if formal.is_some_and(|s| s.eq_ignore_ascii_case("ENO")) {
        if *from >= to {
            return Err("FBD connection contradicts explicit execution order (or requires feedback).".into());
        }
        // The ENO pin follows the block's own outputs; it is set when the block is known.
        return Ok(Wire { from: *from, from_pin: ENO_PLACEHOLDER, to, pin, feedback: false, inverted });
    }
    if *kind==BlockKind::Ctud {
        let from_pin=match formal.map(str::to_ascii_uppercase).as_deref() {Some("QU")=>0,Some("QD")=>1,Some("CV")=>2,_=>return Err("CTUD connections must explicitly name QU, QD or CV.".into())};
        if *from>=to {return Err("FBD connection contradicts explicit execution order (or requires feedback).".into());}
        return Ok(Wire {from:*from,from_pin,to,pin,feedback:false,inverted});
    }
    let output = if matches!(
        kind,
        BlockKind::Rising
            | BlockKind::Falling
            | BlockKind::Ton
            | BlockKind::Tof
            | BlockKind::Tp
            | BlockKind::Ctu
            | BlockKind::Ctd
    ) {
        "Q"
    } else if matches!(kind, BlockKind::Sr | BlockKind::Rs) {
        "Q1"
    } else {
        "OUT"
    };
    let cv = matches!(kind, BlockKind::Ctu | BlockKind::Ctd)
        && formal.is_some_and(|s| s.eq_ignore_ascii_case("CV"));
    let et = matches!(kind, BlockKind::Ton | BlockKind::Tof | BlockKind::Tp)
        && formal.is_some_and(|s| s.eq_ignore_ascii_case("ET"));
    if *kind == BlockKind::Output
        || (*kind == BlockKind::Input && formal.is_some())
        || (*kind != BlockKind::Input
            && formal.is_some_and(|s| !s.eq_ignore_ascii_case(output))
            && !cv
            && !et)
    {
        return Err("Unsupported FBD output reference.".into());
    }
    if *from >= to {
        return Err(
            "FBD connection contradicts explicit execution order (or requires feedback).".into(),
        );
    }
    Ok(Wire {
        from: *from,
        from_pin: usize::from(cv || et),
        to,
        pin,
        feedback: false,
        inverted,
    })
}

pub(super) fn duration_milliseconds(expression: &str) -> Result<u32, String> {
    let literal = expression.trim().to_ascii_uppercase();
    let mut remaining = literal
        .strip_prefix("TIME#")
        .or_else(|| literal.strip_prefix("T#"))
        .ok_or("Timer PT requires a TIME literal.")?;
    if remaining.is_empty() {
        return Err("Empty TIME literal.".into());
    }
    let component =
        regex::Regex::new(r"^([0-9]+)(?:\.([0-9]+))?(MS|D|H|M|S)").map_err(|e| e.to_string())?;
    let mut total = 0u64;
    let mut previous_scale = u64::MAX;
    while !remaining.is_empty() {
        let part = component
            .captures(remaining)
            .ok_or("Unsupported TIME component.")?;
        let scale = match &part[3] {
            "D" => 86_400_000u64,
            "H" => 3_600_000,
            "M" => 60_000,
            "S" => 1000,
            "MS" => 1,
            _ => unreachable!(),
        };
        if scale >= previous_scale {
            return Err("TIME units must be unique and descending.".into());
        }
        previous_scale = scale;
        let whole = part[1]
            .parse::<u64>()
            .map_err(|_| "TIME component overflow")?;
        let mut value = whole.checked_mul(scale).ok_or("TIME component overflow")?;
        let matched = part.get(0).unwrap().end();
        if let Some(fraction) = part.get(2) {
            let digits = fraction.as_str();
            if digits.len() > 9 {
                return Err("TIME supports at most nine fractional digits.".into());
            }
            let divisor = 10u64.pow(digits.len() as u32);
            let numerator = digits
                .parse::<u64>()
                .map_err(|_| "Invalid TIME fraction")?
                .checked_mul(scale)
                .ok_or("TIME fraction overflow")?;
            if numerator % divisor != 0 {
                return Err(
                    "Timer precision is whole milliseconds; TIME cannot be rounded.".into(),
                );
            }
            value = value
                .checked_add(numerator / divisor)
                .ok_or("TIME component overflow")?;
            if matched != remaining.len() {
                return Err("Only the final TIME component may be fractional.".into());
            }
        }
        total = total
            .checked_add(value)
            .filter(|v| *v <= 86_400_000)
            .ok_or("Timer PT exceeds 24 hours.")?;
        remaining = &remaining[matched..];
        if let Some(rest) = remaining.strip_prefix('_') {
            if rest.is_empty() {
                return Err("Trailing TIME separator.".into());
            }
            remaining = rest;
        }
    }
    Ok(total as u32)
}

fn fixed_presets(
    fbd: &Node,
    ids: &BTreeMap<u64, (u64, BlockKind)>,
    timer_source:Option<crate::plcopen_import::TimerSource>,
) -> Result<(BTreeMap<u64, u32>, BTreeSet<u64>), String> {
    let mut presets = BTreeMap::new();
    let mut expected_uses = BTreeMap::<u64, usize>::new();
    let mut counter_sources = BTreeMap::<u64, Vec<u64>>::new();
    for timer in fbd.children.iter().filter(|n| {
        n.name == "block"
            && n.attrs.get("typeName").is_some_and(|name| {
                ["TON", "TOF", "TP", "CTU", "CTD", "CTUD"]
                    .iter()
                    .any(|kind| name.eq_ignore_ascii_case(kind))
            })
    }) {
        let counter = timer.attr("typeName")?.eq_ignore_ascii_case("CTU")
            || timer.attr("typeName")?.eq_ignore_ascii_case("CTD") || timer.attr("typeName")?.eq_ignore_ascii_case("CTUD");
        let parameter = if counter { "PV" } else { "PT" };
        let parameters = timer.one("inputVariables")?;
        let matches: Vec<_> = parameters
            .children
            .iter()
            .filter(|v| {
                v.attrs
                    .get("formalParameter")
                    .is_some_and(|name| name.eq_ignore_ascii_case(parameter))
            })
            .collect();
        if matches.len() != 1 {
            return Err("Stateful block requires exactly one constant preset input.".into());
        }
        let pin = matches[0];
        pin.attrs(&["formalParameter", "negated", "edge", "storage", "hidden"])?;
        pin.children(&["connectionPointIn"])?;
        polarity(pin)?;
        if flag(pin, "negated")? {
            return Err("Preset input cannot be negated.".into());
        }
        let input = pin.one("connectionPointIn")?;
        port(input, true)?;
        let connection = input.one("connection")?;
        connection.attrs(&["refLocalId","formalParameter"])?;
        connection.children(&["position"])?;
        for point in &connection.children {
            position(point)?;
        }
        let source_id = integer(connection, "refLocalId")?;
        let timer_id = integer(timer, "localId")?;
        let source = fbd
            .children
            .iter()
            .find(|n| integer(n, "localId").ok() == Some(source_id))
            .ok_or("Missing fixed preset source")?;
        if !counter {
            let literal=if source.name=="inVariable" {Some(source.one("expression")?.text.trim())}else{None};
            let duration=literal.filter(|text|text.to_ascii_uppercase().starts_with("T#") || text.to_ascii_uppercase().starts_with("TIME#")).map(duration_milliseconds).transpose()?;
            let runtime_defined=duration.is_none() || duration==Some(0) || source.children.iter().any(|n|n.name=="documentation");
            if runtime_defined {
                if timer_source.is_none() {return Err(crate::plcopen_import::TIMER_SOURCE_REQUIRED.into());}
                continue;
            }
            if connection.attrs.contains_key("formalParameter") {return Err("Input-variable preset cannot name a formal output.".into());}
        }
        if counter {
            if source.name != "inVariable" {
                continue;
            }
            if connection.attrs.contains_key("formalParameter") {
                return Err("Input-variable preset cannot name a formal output.".into());
            }
            let literal = source.one("expression")?.text.trim().to_ascii_uppercase();
            if literal
                .strip_prefix("INT#")
                .unwrap_or(&literal)
                .parse::<i16>()
                .ok()
                .filter(|v| *v >= 0)
                .is_none()
                || source.children.iter().any(|n| n.name == "documentation")
            {
                continue;
            }
        }
        if source.name != "inVariable" || ids[&source_id].0 >= ids[&timer_id].0 {
            return Err("Preset requires a preceding constant input.".into());
        }
        source.attrs(&[
            "localId",
            "executionOrderId",
            "width",
            "height",
            "negated",
            "edge",
            "storage",
        ])?;
        source.children(&["position", "connectionPointOut", "expression"])?;
        polarity(source)?;
        if flag(source, "negated")? {
            return Err("Preset constant cannot be negated.".into());
        }
        let (x, y) = position(source.one("position")?)?;
        if !(0. ..=4000.).contains(&x) || !(0. ..=3000. * 129.).contains(&y) {
            return Err("Preset constant exceeds the supported canvas.".into());
        }
        if source
            .children
            .iter()
            .any(|n| n.name == "connectionPointOut")
        {
            port(source.one("connectionPointOut")?, false)?;
        }
        let expression = source.one("expression")?;
        expression.attrs(&[])?;
        if !expression.children.is_empty() {
            return Err("Nested preset expressions are unsupported.".into());
        }
        let preset = if counter {
            let literal = expression.text.trim().to_ascii_uppercase();
            literal
                .strip_prefix("INT#")
                .unwrap_or(&literal)
                .parse::<i16>()
                .ok()
                .filter(|value| *value >= 0)
                .map(|value| value as u32)
                .ok_or("Counter PV requires a constant INT in 0..32767.")?
        } else {
            duration_milliseconds(&expression.text)?
        };
        presets.insert(timer_id, preset);
        counter_sources.entry(source_id).or_default().push(timer_id);
        *expected_uses.entry(source_id).or_default() += 1;
    }
    // A folded preset node must have no other uses that would silently disappear.
    let mut actual_uses = BTreeMap::<u64, usize>::new();
    let mut pending = vec![fbd];
    while let Some(node) = pending.pop() {
        if node.name == "connection" {
            let reference = integer(node, "refLocalId")?;
            if expected_uses.contains_key(&reference) {
                *actual_uses.entry(reference).or_default() += 1;
            }
        }
        pending.extend(&node.children);
    }
    let shared: Vec<_> = expected_uses
        .keys()
        .filter(|id| expected_uses.get(id) != actual_uses.get(id))
        .copied()
        .collect();
    for source in shared {
        if let Some(counters) = counter_sources.get(&source) {
            for counter in counters {
                if ids[counter].1!=BlockKind::Ctu && ids[counter].1!=BlockKind::Ctd && ids[counter].1!=BlockKind::Ctud && timer_source.is_none() {return Err(crate::plcopen_import::TIMER_SOURCE_REQUIRED.into());}
                presets.remove(counter);
            }
            expected_uses.remove(&source);
            actual_uses.remove(&source);
        }
    }
    if expected_uses != actual_uses {
        return Err("Fixed presets cannot also feed ordinary inputs.".into());
    }
    Ok((presets, expected_uses.keys().copied().collect()))
}

/// A wire from an ENO output, until the producer's ENO pin is known.
const ENO_PLACEHOLDER: usize = usize::MAX;

pub(super) fn parse(fbd: &Node, program: &str, declarations: &str, startup: Option<crate::plcopen_import::FTrigStartup>, timer_source:Option<crate::plcopen_import::TimerSource>) -> Result<Document, String> {
    fbd.attrs(&[])?;
    fbd.children(&["inVariable", "outVariable", "block", "comment", "label", "jump", "return"])?;
    // Jump labels with their execution order; a label starts a network.
    let mut labels: Vec<(u64, String)> = Vec::new();
    let mut ids = BTreeMap::new();
    let mut locals = BTreeSet::new();
    let mut orders = BTreeSet::new();
    let mut notes = Vec::new();
    let mut negated_inputs = BTreeSet::new();
    for n in &fbd.children {
        let local = integer(n, "localId")?;
        if !locals.insert(local) {
            return Err("Duplicate FBD localId.".into());
        }
        if n.name == "comment" {
            n.attrs(&["localId", "width", "height"])?;
            n.children(&["position", "content", "documentation"])?;
            position(n.one("position")?)?;
            notes.push(formatted(n.one("content")?)?);
            if n.children.iter().any(|c| c.name == "documentation") {
                notes.push(formatted(n.one("documentation")?)?);
            }
            continue;
        }
        let order = integer(n, "executionOrderId")?;
        if !orders.insert(order) {
            return Err("Duplicate FBD executionOrderId.".into());
        }
        if n.name == "label" {
            n.attrs(&["localId", "executionOrderId", "width", "height", "label"])?;
            n.children(&["position"])?;
            position(n.one("position")?)?;
            labels.push((order, n.attr("label")?.trim().to_owned()));
            continue;
        }
        let kind = match n.name.as_str() {
            "inVariable" => BlockKind::Input,
            "outVariable" => BlockKind::Output,
            "jump" => BlockKind::Jump,
            "return" => BlockKind::Return,
            "block" => match n.attr("typeName")?.to_ascii_uppercase().as_str() {
                "NOT" => BlockKind::Not,
                "SR" => BlockKind::Sr,
                "RS" => BlockKind::Rs,
                "R_TRIG" => BlockKind::Rising,
                "F_TRIG" => { if startup.is_none() { return Err(crate::plcopen_import::F_TRIG_STARTUP_REQUIRED.into()); } BlockKind::Falling },
                "TON" => BlockKind::Ton,
                "TOF" => BlockKind::Tof,
                "TP" => BlockKind::Tp,
                "CTU" => BlockKind::Ctu,
                "CTD" => BlockKind::Ctd,
                "CTUD" => BlockKind::Ctud,
                "AND" => BlockKind::And,
                "OR" => BlockKind::Or,
                "XOR" => BlockKind::Xor,
                "EQ" => BlockKind::Eq,
                "NE" => BlockKind::Ne,
                "LT" => BlockKind::Lt,
                "LE" => BlockKind::Le,
                "GT" => BlockKind::Gt,
                "GE" => BlockKind::Ge,
                "SEL" => BlockKind::Sel,
                "MUX" => BlockKind::Mux,
                "MIN" => BlockKind::Min,
                "MAX" => BlockKind::Max,
                "BOOL_TO_INT" => BlockKind::BoolToInt,
                "INT_TO_DINT" => BlockKind::IntToDint,
                "INT_TO_REAL" => BlockKind::IntToReal,
                "DINT_TO_REAL" => BlockKind::DintToReal,
                "ADD" => BlockKind::Add,
                "SUB" => BlockKind::Sub,
                "MUL" => BlockKind::Mul,
                _ => return Err(
                    "Only native BOOL gates, standard SR/RS, numeric comparisons, MIN/MAX, SEL/MUX, REAL ADD/SUB/MUL and supported explicit conversions are currently supported."
                        .into(),
                ),
            },
            _ => unreachable!(),
        };
        ids.insert(local, (order, kind));
    }
    if ids.is_empty() || ids.len() > 512 {
        return Err("Native FBD import requires 1–512 blocks.".into());
    }
    let rank: BTreeMap<_, _> = orders
        .iter()
        .enumerate()
        .map(|(i, id)| (*id, i as u64 + 1))
        .collect();
    for (order, _) in ids.values_mut() {
        *order = rank[order];
    }
    for (order, _) in &mut labels {
        *order = rank[order];
    }
    let splits = labels.len() + ids.values().filter(|(_, kind)| kind.flow()).count();
    let (presets, preset_sources) = fixed_presets(fbd, &ids, timer_source)?;
    let variables = crate::bindings::variables(declarations)?;
    let binding_type = |name: &str| -> Result<crate::fbd_types::SignalType, String> {
        let kind = variables
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, kind)| kind.as_str())
            .ok_or("FBD expression requires a declared BOOL/INT/DINT/REAL variable")?;
        match crate::fbd_types::SignalType::parse(kind) {
            Some(
                kind @ (crate::fbd_types::SignalType::Bool
                | crate::fbd_types::SignalType::Int
                | crate::fbd_types::SignalType::Dint
                | crate::fbd_types::SignalType::Real
                | crate::fbd_types::SignalType::Time),
            ) => Ok(kind),
            _ => Err("Native FBD currently supports only BOOL/INT/DINT/REAL bindings.".into()),
        }
    };
    let mut instances = BTreeSet::new();
    let mut cv_outputs = BTreeSet::new();
    let mut graph = Graph {
        schema_version: 1,
        blocks: Vec::new(),
        wires: Vec::new(),
    };
    for n in fbd.children.iter().filter(|n| n.name != "comment" && n.name != "label") {
        let local = integer(n, "localId")?;
        if preset_sources.contains(&local) {
            continue;
        }
        let (id, mut kind) = ids[&local];
        let mut target = String::new();
        let mut en_eno = false;
        let mut en_wire: Option<Wire> = None;
        let timer = matches!(kind, BlockKind::Ton | BlockKind::Tof | BlockKind::Tp);
        let counter = matches!(kind, BlockKind::Ctu | BlockKind::Ctd | BlockKind::Ctud);
        n.attrs(if kind == BlockKind::Jump {
            &["localId", "executionOrderId", "width", "height", "label"]
        } else if kind == BlockKind::Return {
            &["localId", "executionOrderId", "width", "height"]
        } else if kind == BlockKind::Input || kind == BlockKind::Output {
            &[
                "localId",
                "executionOrderId",
                "width",
                "height",
                "negated",
                "edge",
                "storage",
            ]
        } else if matches!(
            kind,
            BlockKind::Sr
                | BlockKind::Rs
                | BlockKind::Rising
                | BlockKind::Falling
                | BlockKind::Ton
                | BlockKind::Tof
                | BlockKind::Tp
                | BlockKind::Ctu
                | BlockKind::Ctd
                | BlockKind::Ctud
        ) {
            &[
                "localId",
                "executionOrderId",
                "width",
                "height",
                "typeName",
                "instanceName",
            ]
        } else {
            &["localId", "executionOrderId", "width", "height", "typeName"]
        })?;
        if matches!(
            kind,
            BlockKind::Sr
                | BlockKind::Rs
                | BlockKind::Rising
                | BlockKind::Falling
                | BlockKind::Ton
                | BlockKind::Tof
                | BlockKind::Tp
                | BlockKind::Ctu
                | BlockKind::Ctd
                | BlockKind::Ctud
        ) {
            let instance = n.attr("instanceName")?;
            crate::add_device::valid_name(instance, &[]).map_err(str::to_owned)?;
            if !instances.insert(instance.to_ascii_uppercase()) {
                return Err(
                    "Shared stateful instances require an explicit alias/call-order mapping."
                        .into(),
                );
            }
            let declared = variables.iter().any(|(name, ty)| {
                name.eq_ignore_ascii_case(instance) && ty.eq_ignore_ascii_case(kind.label())
            });
            // Use tokens so comments cannot masquerade as an uninitialized local declaration.
            let tokens: Vec<_> = st_language::lex(declarations, st_language::Dialect::Portable)
                .into_iter()
                .filter(|t| {
                    !matches!(
                        t.kind,
                        st_language::Kind::Comment | st_language::Kind::Whitespace
                    )
                })
                .map(|t| &declarations[t.bytes])
                .collect();
            let default_local = tokens.windows(4).enumerate().any(|(index, words)| {
                words[0].eq_ignore_ascii_case(instance)
                    && words[1] == ":"
                    && words[2].eq_ignore_ascii_case(kind.label())
                    && words[3] == ";"
                    && tokens[..index]
                        .iter()
                        .rev()
                        .find(|word| {
                            word.eq_ignore_ascii_case("VAR")
                                || word.eq_ignore_ascii_case("VAR_EXTERNAL")
                        })
                        .is_some_and(|word| word.eq_ignore_ascii_case("VAR"))
            });
            if !declared
                || !default_local
                || tokens.iter().any(|word| {
                    word.eq_ignore_ascii_case("RETAIN") || word.eq_ignore_ascii_case("PERSISTENT")
                })
            {
                return Err("Stateful FBD blocks require a separate local instance declaration with default non-retained state.".into());
            }
        }
        n.children(match kind {
            BlockKind::Input => &[
                "position",
                "connectionPointOut",
                "expression",
                "documentation",
            ],
            BlockKind::Output => &[
                "position",
                "connectionPointIn",
                "expression",
                "documentation",
            ],
            BlockKind::Jump | BlockKind::Return => &["position", "connectionPointIn", "documentation"],
            _ => &[
                "position",
                "inputVariables",
                "inOutVariables",
                "outputVariables",
                "documentation",
            ],
        })?;
        polarity(n)?;
        let (x, y) = position(n.one("position")?)?;
        // Networks split at labels and jumps are placed one under the other.
        if !(0. ..=4000.).contains(&x) || !(0. ..=3000. * (splits + 1) as f32).contains(&y) {
            return Err("FBD placement exceeds the supported 4000 × 3000 canvas.".into());
        }
        let mut name = format!("Block_{id}");
        let mut comment = String::new();
        if n.children.iter().any(|c| c.name == "documentation") {
            let doc = formatted(n.one("documentation")?)?;
            if let Some((label, note)) = doc.split_once('\n') {
                if !label.trim().is_empty() {
                    name = label.into();
                }
                comment = note.into();
            } else {
                comment = doc;
            }
        }
        let mut binding = String::new();
        let mut value = false;
        let mut int_value = 0;
        let mut numeric_value = String::new();
        let mut signal_type = if kind.comparison() {
            crate::fbd_types::SignalType::Int
        } else {
            crate::fbd_types::SignalType::Bool
        };
        if let Some((source, _)) = kind.conversion_types() {
            signal_type = source;
        }
        let mut count = 2;
        if kind.flow() {
            if kind == BlockKind::Jump {
                target = n.attr("label")?.trim().to_owned();
            }
            graph.wires.push(wire(n.one("connectionPointIn")?, id, 0, false, &ids)?);
        } else if kind == BlockKind::Input || kind == BlockKind::Output {
            let expr = n.one("expression")?;
            expr.attrs(&[])?;
            if !expr.children.is_empty() {
                return Err("Nested FBD expressions are not supported.".into());
            }
            let expression = expr.text.trim();
            if kind == BlockKind::Input {
                if expression
                    .get(..5)
                    .is_some_and(|p| p.eq_ignore_ascii_case("BOOL#"))
                {
                    value = match &expression[5..] {
                        v if v.eq_ignore_ascii_case("TRUE") || v == "1" => true,
                        v if v.eq_ignore_ascii_case("FALSE") || v == "0" => false,
                        _ => return Err("BOOL constant must be TRUE, FALSE, 0 or 1.".into()),
                    };
                } else if expression
                    .get(..4)
                    .is_some_and(|p| p.eq_ignore_ascii_case("INT#"))
                {
                    int_value = expression[4..]
                        .parse::<i16>()
                        .map_err(|_| "INT constant must be signed decimal in the 16-bit range")?;
                    signal_type = crate::fbd_types::SignalType::Int;
                } else if expression.eq_ignore_ascii_case("TRUE") {
                    value = true;
                } else if !expression.eq_ignore_ascii_case("FALSE") {
                    if expression
                        .get(..5)
                        .is_some_and(|p| p.eq_ignore_ascii_case("DINT#"))
                    {
                        numeric_value = expression[5..]
                            .parse::<i32>()
                            .map_err(|_| {
                                "DINT constant must be signed decimal in the 32-bit range"
                            })?
                            .to_string();
                        signal_type = crate::fbd_types::SignalType::Dint;
                    } else if expression
                        .get(..5)
                        .is_some_and(|p| p.eq_ignore_ascii_case("REAL#"))
                    {
                        numeric_value = expression[5..].into();
                        signal_type = crate::fbd_types::SignalType::Real;
                    } else if expression.to_ascii_uppercase().starts_with("T#")
                        || expression.to_ascii_uppercase().starts_with("TIME#")
                    {
                        numeric_value = duration_milliseconds(expression)?.to_string();
                        signal_type = crate::fbd_types::SignalType::Time;
                    } else if let Ok(number) = expression.parse::<i16>() {
                        int_value = number;
                        signal_type = crate::fbd_types::SignalType::Int;
                    } else {
                        crate::add_device::valid_name(expression, &[]).map_err(str::to_owned)?;
                        binding = expression.into();
                        signal_type = binding_type(expression)?;
                    }
                }
                if flag(n, "negated")? {
                    if signal_type != crate::fbd_types::SignalType::Bool {
                        return Err("Only BOOL input expressions can be negated.".into());
                    }
                    negated_inputs.insert(id);
                }
                if n.children.iter().any(|c| c.name == "connectionPointOut") {
                    port(n.one("connectionPointOut")?, false)?;
                }
            } else {
                crate::add_device::valid_name(expression, &[]).map_err(str::to_owned)?;
                binding = expression.into();
                signal_type = binding_type(expression)?;
                graph.wires.push(wire(
                    n.one("connectionPointIn")?,
                    id,
                    0,
                    flag(n, "negated")?,
                    &ids,
                )?);
            }
        } else {
            let inputs = n.one("inputVariables")?;
            inputs.attrs(&[])?;
            inputs.children(&["variable"])?;
            // EN follows the block's own inputs; without a connection it is TRUE.
            let is_en = |v: &&Node| v.attrs.get("formalParameter").is_some_and(|f| f.eq_ignore_ascii_case("EN"));
            for v in inputs.children.iter().filter(is_en) {
                if en_eno || !kind.takes_en_eno() {
                    return Err("Duplicate or unsupported FBD EN input.".into());
                }
                en_eno = true;
                v.attrs(&["formalParameter", "negated", "edge", "storage", "hidden"])?;
                v.children(&["connectionPointIn"])?;
                polarity(v)?;
                let point = v.one("connectionPointIn")?;
                if point.children.iter().any(|c| c.name == "connection") {
                    en_wire = Some(wire(point, id, 0, flag(v, "negated")?, &ids)?);
                } else {
                    port(point, true)?;
                }
            }
            let mut own = inputs.clone();
            own.children.retain(|v| !is_en(&v));
            let inputs = &own;
            count = inputs.children.len();
            if kind == BlockKind::Mux {
                if !(3..=17).contains(&count) {
                    return Err("MUX requires K and 2-16 data inputs.".into());
                }
            } else if kind == BlockKind::Sel {
                if count != 3 {
                    return Err("SEL requires exactly G, IN0 and IN1.".into());
                }
            } else if kind==BlockKind::Ctud {
                if count!=5 {return Err("CTUD requires exactly CU, CD, R, LD and PV.".into());}
            } else if counter {
                if count != 3 {
                    return Err("Counter requires two BOOL inputs and PV.".into());
                }
            } else if timer {
                if count != 2 {
                    return Err("Timer requires exactly IN and PT.".into());
                }
            } else if matches!(kind, BlockKind::Rising | BlockKind::Falling) {
                if count != 1 {
                    return Err("Edge blocks require exactly CLK.".into());
                }
            } else if matches!(kind, BlockKind::Sr | BlockKind::Rs) {
                if count != 2 {
                    return Err("SR/RS requires exactly two inputs.".into());
                }
            } else if kind.comparison() || kind == BlockKind::Sub {
                if count != 2 {
                    return Err("Comparisons and SUB require exactly IN1 and IN2.".into());
                }
            } else if kind == BlockKind::Not || kind.conversion_types().is_some() {
                if count != 1 {
                    return Err("NOT/conversions require exactly one IN input.".into());
                }
            } else if !(2..=16).contains(&count) {
                return Err("BOOL gates require 2–16 inputs.".into());
            }
            let mut pins = BTreeSet::new();
            for v in &inputs.children {
                v.attrs(&["formalParameter", "negated", "edge", "storage", "hidden"])?;
                v.children(&["connectionPointIn"])?;
                polarity(v)?;
                let formal = v.attr("formalParameter")?.to_ascii_uppercase();
                if (timer && formal == "PT" && presets.contains_key(&local))
                    || (counter && formal == "PV" && presets.contains_key(&local))
                {
                    continue;
                }
                let pin = if kind==BlockKind::Ctud {
                    (0..5).find(|&pin|formal==kind.input_name(pin)).ok_or("Unsupported CTUD input pin")?
                } else if counter && formal == "PV" {
                    2
                } else if timer && formal=="PT" {1
                } else if timer {
                    if formal != "IN" {
                        return Err("Unsupported timer input.".into());
                    }
                    0
                } else if matches!(kind, BlockKind::Rising | BlockKind::Falling) {
                    if formal != "CLK" {
                        return Err("Edge blocks require CLK.".into());
                    }
                    0
                } else if matches!(
                    kind,
                    BlockKind::Sr | BlockKind::Rs | BlockKind::Ctu | BlockKind::Ctd
                ) {
                    if formal == kind.input_name(0) {
                        0
                    } else if formal == kind.input_name(1) {
                        1
                    } else {
                        return Err("Unsupported SR/RS input pin.".into());
                    }
                } else if kind == BlockKind::Mux {
                    if formal == "K" {
                        0
                    } else {
                        formal
                            .strip_prefix("IN")
                            .ok_or("MUX requires K and IN0-INn")?
                            .parse::<usize>()
                            .map_err(|_| "Invalid MUX data pin")?
                            .checked_add(1)
                            .ok_or("Invalid MUX data pin")?
                    }
                } else if kind == BlockKind::Sel {
                    match formal.as_str() {
                        "G" => 0,
                        "IN0" => 1,
                        "IN1" => 2,
                        _ => return Err("SEL requires G, IN0 and IN1.".into()),
                    }
                } else if kind == BlockKind::Not || kind.conversion_types().is_some() {
                    if formal != "IN" {
                        return Err("NOT/conversions require IN.".into());
                    }
                    0
                } else {
                    formal
                        .strip_prefix("IN")
                        .ok_or("Expected IN1…INn")?
                        .parse::<usize>()
                        .map_err(|_| "Invalid input pin")?
                        .checked_sub(1)
                        .ok_or("Invalid input pin")?
                };
                if kind == BlockKind::Mux && pin != 0 && formal != format!("IN{}", pin - 1) {
                    return Err("MUX data pins require canonical IN0-INn names.".into());
                }
                if matches!(
                    kind,
                    BlockKind::Min
                        | BlockKind::Max
                        | BlockKind::Add
                        | BlockKind::Sub
                        | BlockKind::Mul
                ) && formal != format!("IN{}", pin + 1)
                {
                    return Err("Numeric operators require canonical IN1-INn pins.".into());
                }
                if pin >= count || !pins.insert(pin) {
                    return Err("Duplicate or missing FBD input parameter.".into());
                }
                graph.wires.push(wire(
                    v.one("connectionPointIn")?,
                    id,
                    pin,
                    flag(v, "negated")?,
                    &ids,
                )?);
            }
            if n.children
                .iter()
                .any(|child| child.name == "inOutVariables")
            {
                let inout = n.one("inOutVariables")?;
                inout.attrs(&[])?;
                inout.empty()?;
            }
            let outputs = n.one("outputVariables")?;
            outputs.attrs(&[])?;
            outputs.children(&["variable"])?;
            let is_eno = |v: &&Node| v.attrs.get("formalParameter").is_some_and(|f| f.eq_ignore_ascii_case("ENO"));
            for eno in outputs.children.iter().filter(is_eno) {
                if !kind.takes_en_eno() || outputs.children.iter().filter(is_eno).count() > 1 {
                    return Err("Duplicate or unsupported FBD ENO output.".into());
                }
                en_eno = true;
                eno.attrs(&["formalParameter", "negated", "edge", "storage", "hidden"])?;
                eno.children(&["connectionPointOut"])?;
                polarity(eno)?;
                if flag(eno, "negated")? {
                    return Err("ENO negation requires an explicit NOT block.".into());
                }
                if eno.children.iter().any(|c| c.name == "connectionPointOut") {
                    port(eno.one("connectionPointOut")?, false)?;
                }
            }
            let mut own = outputs.clone();
            own.children.retain(|v| !is_eno(&v));
            let outputs = &own;
            if kind==BlockKind::Ctud {
                let mut declared=BTreeSet::new();
                for output in &outputs.children {
                    output.attrs(&["formalParameter","negated","edge","storage","hidden"])?;output.children(&["connectionPointOut"])?;polarity(output)?;
                    let name=output.attr("formalParameter")?.to_ascii_uppercase();
                    if !["QU","QD","CV"].contains(&name.as_str()) || !declared.insert(name) {return Err("Invalid or duplicate CTUD output.".into());}
                    if flag(output,"negated")? {return Err("CTUD output negation requires an explicit NOT block.".into());}
                    if output.children.iter().any(|c|c.name=="connectionPointOut") {port(output.one("connectionPointOut")?,false)?;}
                }
                if declared.len()!=3 {return Err("CTUD requires declared QU, QD and CV outputs.".into());}
                cv_outputs.insert(id);
            } else {
            let secondary = if timer { "ET" } else { "CV" };
            let primary: Vec<_> = outputs
                .children
                .iter()
                .filter(|v| {
                    !v.attrs
                        .get("formalParameter")
                        .is_some_and(|f| f.eq_ignore_ascii_case(secondary))
                })
                .collect();
            if primary.len() != 1 {
                return Err("Expected one primary FBD output.".into());
            }
            let cv_pins: Vec<_> = outputs
                .children
                .iter()
                .filter(|v| {
                    v.attrs
                        .get("formalParameter")
                        .is_some_and(|f| f.eq_ignore_ascii_case(secondary))
                })
                .collect();
            if !cv_pins.is_empty() && (!(counter || timer) || cv_pins.len() != 1) {
                return Err("Unsupported or duplicate secondary output.".into());
            }
            for cv in cv_pins {
                cv_outputs.insert(id);
                cv.attrs(&["formalParameter", "negated", "edge", "storage", "hidden"])?;
                cv.children(&["connectionPointOut"])?;
                polarity(cv)?;
                if flag(cv, "negated")? {
                    return Err("Secondary numeric outputs cannot be negated.".into());
                }
                if cv.children.iter().any(|c| c.name == "connectionPointOut") {
                    port(cv.one("connectionPointOut")?, false)?;
                }
            }
            let out = primary[0];
            out.attrs(&["formalParameter", "negated", "edge", "storage", "hidden"])?;
            out.children(&["connectionPointOut"])?;
            polarity(out)?;
            let output = if timer || counter || matches!(kind, BlockKind::Rising | BlockKind::Falling) {
                "Q"
            } else if matches!(kind, BlockKind::Sr | BlockKind::Rs) {
                "Q1"
            } else {
                "OUT"
            };
            if !out.attr("formalParameter")?.eq_ignore_ascii_case(output) {
                return Err("Only OUT is supported.".into());
            }
            if out.children.iter().any(|c| c.name == "connectionPointOut") {
                port(out.one("connectionPointOut")?, false)?;
            }
            if flag(out, "negated")? {
                kind = match kind {
                    BlockKind::And => BlockKind::Nand,
                    BlockKind::Or => BlockKind::Nor,
                    _ => return Err("Negation of this gate output is not supported.".into()),
                };
            }
            }
        }
        let block = Block {
            execute_code: String::new(),
            signal_type,
            int_value,
            numeric_value,
            id,
            kind,
            name,
            comment,
            x,
            y,
            value,
            delay_ms: if timer {presets.get(&local).copied().unwrap_or(1000)}else{1000},
            preset: if counter {
                presets.get(&local).copied().unwrap_or(10) as u16
            } else {
                10
            },
            binding,
            input_count: if counter {
                2
            } else if kind == BlockKind::Mux {
                count - 1
            } else {
                count.max(2)
            },
            user_fb: None,
            port_bindings: Default::default(),
        input_values: Default::default(),
        output_values: Default::default(),
        module: String::new(),
        target,
        en_eno,
        };
        if block.kind == BlockKind::Input && block.binding.is_empty() {
            block.constant_literal()?;
        }
        if let (Some(mut wire), Some(pin)) = (en_wire, block.en_pin()) {
            wire.pin = pin;
            graph.wires.push(wire);
        }
        graph.blocks.push(block);
    }
    for wire in &mut graph.wires {
        if wire.from_pin == ENO_PLACEHOLDER {
            wire.from_pin = graph
                .blocks
                .iter()
                .find(|b| b.id == wire.from)
                .and_then(|b| b.eno_pin())
                .ok_or("Connection references an undeclared ENO output.")?;
        }
    }
    // The network of each block: a label starts one, a jump or return ends one.
    let mut network_of: BTreeMap<u64, usize> = BTreeMap::new();
    let mut network_labels = vec![String::new()];
    {
        let mut events: Vec<(u64, Option<&str>)> = labels.iter().map(|(rank, label)| (*rank, Some(label.as_str()))).collect();
        events.extend(graph.blocks.iter().map(|b| (b.id, None)));
        events.sort_by_key(|(rank, _)| *rank);
        let (mut filled, mut ended) = (false, false);
        for (rank, label) in events {
            let flow = label.is_none() && graph.blocks.iter().any(|b| b.id == rank && b.kind.flow());
            if label.is_some() && (filled || !network_labels.last().unwrap().is_empty()) || label.is_none() && ended && !flow {
                network_labels.push(String::new());
                (filled, ended) = (false, false);
            }
            match label {
                Some(label) => *network_labels.last_mut().unwrap() = label.into(),
                None => {
                    network_of.insert(rank, network_labels.len() - 1);
                    filled = true;
                    ended |= flow;
                }
            }
        }
        if !filled {
            return Err("An FBD jump label must be followed by blocks.".into());
        }
    }
    if graph.blocks.iter().any(|b|b.timer_pt_pin().is_some_and(|pin|graph.wires.iter().any(|w|w.to==b.id&&w.pin==pin))) {
        timer_source.ok_or(crate::plcopen_import::TIMER_SOURCE_REQUIRED)?;
        let note="Timer source profile: verified STruC++ 0.7.0 runtime-defined PT. Standard timer calls and TIME connections preserved without zero-time normalization; target qualification remains separate.";
        if !notes.iter().any(|n|n.contains(note)) {notes.push(note.into());}
    }
    if graph.blocks.iter().any(|b| b.kind == BlockKind::Falling) {
        let profile = startup.ok_or(crate::plcopen_import::F_TRIG_STARTUP_REQUIRED)?;
        notes.push(format!("F_TRIG source startup profile selected at import: {}. Applied to all native FBD F_TRIG instances in this file; represented explicitly in the editable graph.", match profile {
            crate::plcopen_import::FTrigStartup::InitialPulse => "first FALSE produces one pulse",
            crate::plcopen_import::FTrigStartup::WaitForTransition => "wait for a TRUE-to-FALSE transition",
        }));
        if profile == crate::plcopen_import::FTrigStartup::InitialPulse {
            let ids: Vec<_> = graph.blocks.iter().filter(|b| b.kind == BlockKind::Falling).map(|b| b.id).collect();
            let mut next = graph.blocks.iter().map(|b| b.id).max().unwrap_or(0);
            for id in ids {
                if graph.blocks.len() + 1 > 512 || graph.wires.len() + 1 > 1024 { return Err("F_TRIG expansion exceeds supported diagram limits.".into()); }
                next = next.checked_add(1).filter(|id| *id < u64::MAX).ok_or("F_TRIG expansion exhausted block IDs")?;
                let edge = graph.blocks.iter_mut().find(|b| b.id == id).ok_or("Missing F_TRIG")?;
                edge.kind = BlockKind::Rising;
                let mut not = edge.clone(); not.id = next; not.kind = BlockKind::Not; not.name = format!("FTrigInput_{id}");
                not.comment = "Explicit source profile: first FALSE produces one pulse.".into(); not.binding.clear();
                not.x = (not.x-200.).clamp(0.,4000.); not.y = not.y.clamp(0.,3000.);
                let input = graph.wires.iter_mut().find(|w| w.to == id && w.pin == 0).ok_or("Missing F_TRIG CLK")?;
                input.to = next;
                graph.blocks.push(not); graph.wires.push(Wire { from:next,from_pin:0,to:id,pin:0,feedback:false,inverted:false });
            }
        }
    }
    if graph
        .wires
        .iter()
        .any(|w| w.from_pin == 1 && !cv_outputs.contains(&w.from) && !graph.blocks.iter().any(|b| b.id == w.from && b.eno_pin() == Some(1)))
    {
        return Err("Connection references an undeclared secondary output.".into());
    }
    // Resolve overloads in explicit execution order, so selectors may feed
    // other selectors/comparisons. Exact wire validation checks all other pins.
    graph.blocks.sort_by_key(|b| b.id);
    let mut outputs = BTreeMap::new();
    for block in &mut graph.blocks {
        if block.kind.comparison()
            || matches!(
                block.kind,
                BlockKind::Sel
                    | BlockKind::Mux
                    | BlockKind::Min
                    | BlockKind::Max
                    | BlockKind::Add
                    | BlockKind::Sub
                    | BlockKind::Mul
            )
        {
            let pin = usize::from(matches!(block.kind, BlockKind::Sel | BlockKind::Mux));
            let input = graph
                .wires
                .iter()
                .find(|w| w.to == block.id && w.pin == pin)
                .ok_or("Missing overloaded FBD data input")?;
            let kind = *outputs
                .get(&(input.from, input.from_pin))
                .ok_or("Missing preceding FBD producer type")?;
            if (block.kind.comparison() || matches!(block.kind, BlockKind::Min | BlockKind::Max))
                && !matches!(
                    kind,
                    crate::fbd_types::SignalType::Int
                        | crate::fbd_types::SignalType::Dint
                        | crate::fbd_types::SignalType::Real
                )
                && !((block.kind.comparison() || matches!(block.kind, BlockKind::Min | BlockKind::Max)) && kind == crate::fbd_types::SignalType::Time)
            {
                return Err(
                    "Native FBD inputs require matching numeric types; comparisons and MIN/MAX also support TIME.".into(),
                );
            }
            if matches!(block.kind, BlockKind::Add | BlockKind::Sub | BlockKind::Mul)
                && kind != crate::fbd_types::SignalType::Real
            {
                return Err("Native arithmetic currently supports REAL only; use ST export to retain integer overflow behavior.".into());
            }
            block.signal_type = kind;
        }
        for pin in 0..block.outputs() {
            if let Some(kind) = block.output_type_at(pin) {
                outputs.insert((block.id, pin), kind);
            }
        }
    }
    // Each fan-out inherits producer polarity; consumer polarity composes by XOR.
    for wire in &mut graph.wires {
        if negated_inputs.contains(&wire.from) {
            wire.inverted = !wire.inverted;
        }
    }
    // Blocks added above (F_TRIG profile) join the network of a block they connect to.
    while graph.blocks.iter().any(|b| !network_of.contains_key(&b.id)) {
        let found = graph.wires.iter().find_map(|w| match (network_of.get(&w.from), network_of.get(&w.to)) {
            (Some(n), None) => Some((w.to, *n)),
            (None, Some(n)) => Some((w.from, *n)),
            _ => None,
        });
        let (id, network) = found.ok_or("FBD block without a network")?;
        network_of.insert(id, network);
    }
    if graph.wires.iter().any(|w| network_of[&w.from] != network_of[&w.to]) {
        return Err("An FBD connection crosses a jump label or a jump; networks must not share connections.".into());
    }
    let count = network_labels.len();
    let mut networks = Vec::new();
    for (index, label) in network_labels.into_iter().enumerate() {
        let mut part = Graph {
            schema_version: graph.schema_version,
            blocks: graph.blocks.iter().filter(|b| network_of[&b.id] == index).cloned().collect(),
            wires: graph.wires.iter().filter(|w| network_of[&w.from] == index).cloned().collect(),
        };
        if count > 1 {
            // Each network starts at the top, as exported.
            let top = part.blocks.iter().map(|b| b.y).fold(f32::INFINITY, f32::min);
            for block in &mut part.blocks {
                block.y -= top - 60.;
                if block.y > 3000. {
                    return Err("FBD placement exceeds the supported 4000 × 3000 canvas.".into());
                }
            }
        }
        networks.push(Network { uid: String::new(),
            label,
            enabled: true,
            id: index as u64 + 1,
            name: if count > 1 { format!("Imported FBD {}", index + 1) } else { "Imported FBD".into() },
            comment: if index == 0 { notes.join("\n\n") } else { String::new() },
            graph: part,
        });
    }
    let document = Document { schema_version: 2, networks };
    document.validate()?;
    crate::fbd_compile::with_declarations(&document, program, declarations)?;
    Ok(document)
}

#[cfg(test)]
mod tests {
    use super::*;
    const DECL: &str = "VAR Enable,Right,Lamp:BOOL; END_VAR";
    fn fixture(kind: BlockKind, inverted: bool) -> Document {
        let mut d = Document::default();
        d.networks[0].graph = Graph::default();
        let g = &mut d.networks[0].graph;
        g.blocks[0].binding = "Enable".into();
        g.blocks[2].binding = "Lamp".into();
        g.blocks[1].kind = kind;
        g.blocks[1].comment = "Logic & <note>".into();
        g.wires[0].inverted = inverted;
        if kind != BlockKind::Not {
            let mut right = g.blocks[0].clone();
            right.id = 4;
            right.binding = "Right".into();
            right.y += 150.;
            g.blocks.push(right);
            g.wires.push(Wire {
                from: 4,
                from_pin: 0,
                to: 2,
                pin: 1,
                feedback: false,
                inverted: false,
            });
        }
        d
    }
    #[test]
    fn time_comparisons_preserve_typed_inputs_and_bool_results() {
        use crate::fbd_types::SignalType;
        let decl = "VAR Left,Right:TIME; Lamp:BOOL; END_VAR";
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-time-comparison-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for kind in [BlockKind::Eq, BlockKind::Ne, BlockKind::Lt, BlockKind::Le, BlockKind::Gt, BlockKind::Ge] {
            assert!(kind.numeric_types().contains(&SignalType::Time));
            let mut d = fixture(kind, false);
            for block in &mut d.networks[0].graph.blocks {
                if block.kind != BlockKind::Output { block.signal_type = SignalType::Time; }
                if block.id == 1 { block.binding = "Left".into(); }
            }
            let source = crate::fbd_compile::with_declarations(&d, "TimeCompare", decl).unwrap();
            assert!(source.contains(": TIME"));
            let body = crate::plcopen_fbd::body(&d, "TimeCompare", decl).unwrap();
            let xml = crate::plcopen::export_graphical(&format!("PROGRAM TimeCompare {decl} END_PROGRAM"), "2026-11-10T12:00:00Z", "TimeCompare", &body).unwrap();
            std::fs::write(folder.join(format!("{}.xml", kind.label().to_ascii_lowercase())), &xml).unwrap();
            let imported = crate::plcopen_import::parse(&xml).unwrap();
            let restored = imported[0].fbd.as_ref().unwrap();
            assert!(restored.networks[0].graph.blocks.iter().any(|b| b.kind == kind && b.signal_type == SignalType::Time));
            crate::fbd_compile::with_declarations(restored, "TimeCompare", decl).unwrap();
            let mut wrong = d.clone();
            wrong.networks[0].graph.blocks.iter_mut().find(|b| b.id == 4).unwrap().signal_type = SignalType::Int;
            assert!(crate::fbd_compile::with_declarations(&wrong, "TimeCompare", decl).is_err());
            d.networks[0].graph.wires[0].inverted = true;
            assert!(crate::fbd_compile::with_declarations(&d, "TimeCompare", decl).is_err());
        }
        // A real timer ET producer must retain its secondary TIME output pin.
        let decl = "VAR Enable:BOOL; Right:TIME; Lamp:BOOL; END_VAR";
        let mut d = fixture(BlockKind::Gt, false);
        for b in &mut d.networks[0].graph.blocks {
            if b.id == 1 { b.kind = BlockKind::Ton; b.binding.clear(); b.delay_ms = 1500; }
            if b.id == 2 || b.id == 4 { b.signal_type = SignalType::Time; }
        }
        d.networks[0].graph.wires[0].from_pin = 1;
        let mut input = d.networks[0].graph.blocks.iter().find(|b| b.id == 4).unwrap().clone();
        input.id = 5; input.signal_type = SignalType::Bool; input.binding = "Enable".into();
        d.networks[0].graph.blocks.push(input);
        d.networks[0].graph.wires.push(Wire { from:5, from_pin:0, to:1, pin:0, feedback:false, inverted:false });
        for kind in [BlockKind::Eq, BlockKind::Ne, BlockKind::Lt, BlockKind::Le, BlockKind::Gt, BlockKind::Ge] {
            d.networks[0].graph.blocks.iter_mut().find(|b| b.id == 2).unwrap().kind = kind;
            let body = crate::plcopen_fbd::body(&d, "TimeCompare", decl).unwrap();
            let xml = crate::plcopen::export_graphical(&format!("PROGRAM TimeCompare {decl} END_PROGRAM"), "2026-11-10T12:00:00Z", "TimeCompare", &body).unwrap();
            std::fs::write(folder.join(format!("et-{}.xml", kind.label().to_ascii_lowercase())), &xml).unwrap();
            let imported = crate::plcopen_import::parse(&xml).unwrap();
            let graph = &imported[0].fbd.as_ref().unwrap().networks[0].graph;
            let timer = graph.blocks.iter().find(|b| b.kind == BlockKind::Ton).unwrap();
            let comparison = graph.blocks.iter().find(|b| b.kind == kind).unwrap();
            assert!(graph.wires.iter().any(|w| w.from == timer.id && w.from_pin == 1 && w.to == comparison.id));
        }
        for kind in [BlockKind::Add, BlockKind::Sub, BlockKind::Mul] {
            assert!(!kind.numeric_types().contains(&SignalType::Time));
        }
    }
    #[test]
    fn standard_f_trig_requires_an_explicit_startup_profile() {
        let decl = "VAR Enable,Lamp:BOOL; END_VAR";
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-falling-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for inverted in [false,true] {
            let mut d = fixture(BlockKind::Not,inverted);
            d.networks[0].graph.blocks[1].kind = BlockKind::Rising;
            let raw = crate::plcopen_fbd::body(&d,"FallingTest",decl).unwrap().replace("R_TRIG","F_TRIG");
            let xml = crate::plcopen::export_graphical(&format!("PROGRAM FallingTest {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingTest",&raw).unwrap();
            let error = match crate::plcopen_import::parse(&xml) { Err(e) => e, Ok(_) => panic!("Ambiguous F_TRIG must not be imported") };
            assert!(error.contains("startup behavior"));
            assert!(error.contains("explicit verified startup profile"));
            std::fs::write(folder.join(format!("raw-{inverted}.xml")), &xml).unwrap();
            for profile in [crate::plcopen_import::FTrigStartup::InitialPulse, crate::plcopen_import::FTrigStartup::WaitForTransition] {
                for bad in [xml.replace("formalParameter=\"CLK\"","formalParameter=\"IN\""),xml.replace("formalParameter=\"Q\"","formalParameter=\"Q1\""),xml.replace("<derived name=\"F_TRIG\"/>","<derived name=\"R_TRIG\"/>")] {
                    assert!(crate::plcopen_import::parse_with_startup(&bad,Some(profile)).is_err());
                }
                let imported = crate::plcopen_import::parse_with_startup(&xml,Some(profile)).unwrap();
                let restored = imported[0].fbd.as_ref().unwrap();
                let pulse = profile == crate::plcopen_import::FTrigStartup::InitialPulse;
                assert!(restored.networks[0].comment.contains("F_TRIG source startup profile selected at import"));
                assert!(restored.networks[0].graph.blocks.iter().any(|b| b.kind == if pulse { BlockKind::Rising } else { BlockKind::Falling }));
                let native = crate::plcopen_fbd::body(restored,"FallingTest",&imported[0].declarations).unwrap();
                let exported = crate::plcopen::export_graphical(&format!("PROGRAM FallingTest {} END_PROGRAM",imported[0].declarations),"2026-11-10T12:00:00Z","FallingTest",&native).unwrap();
                crate::plcopen_import::parse(&exported).unwrap();
                let source = crate::fbd_compile::with_declarations(restored,"FallingTest",&imported[0].declarations).unwrap();
                let prefix = if pulse { "pulse" } else { "raw" };
                for (suffix, content) in [("native",exported),("st",crate::plcopen::export(&source,"2026-11-10T12:00:00Z").unwrap())] {
                    std::fs::write(folder.join(format!("{prefix}-{inverted}-{suffix}.xml")),content).unwrap();
                }
                assert_eq!(toml::from_str::<Document>(&toml::to_string(restored).unwrap()).unwrap(),*restored);
            }
        }
    }
    #[test]
    fn falling_edge_exports_preserve_initial_state_polarity_and_instances() {
        let decl = "VAR Enable,Right,Lamp,Other:BOOL; END_VAR";
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-falling-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for input in [false,true] { for output in [false,true] {
            let mut d = fixture(BlockKind::Not, input);
            d.networks[0].graph.blocks[1].kind = BlockKind::Falling;
            d.networks[0].graph.wires.iter_mut().find(|w| w.to == 3).unwrap().inverted = output;
            let original = d.clone();
            let body = crate::plcopen_fbd::body(&d,"FallingTest",decl).unwrap();
            assert_eq!(d,original);
            assert!(!body.contains("typeName=\"F_TRIG\""));
            for kind in ["NOT","R_TRIG","SR","AND"] { assert!(body.contains(&format!("typeName=\"{kind}\""))); }
            let xml = crate::plcopen::export_graphical(&format!("PROGRAM FallingTest {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingTest",&body).unwrap();
            std::fs::write(folder.join(format!("falling-{input}-{output}.xml")),&xml).unwrap();
            let imported = crate::plcopen_import::parse(&xml).unwrap();
            crate::fbd_compile::with_declarations(imported[0].fbd.as_ref().unwrap(),"FallingTest",decl).unwrap();
            if !input && !output {
                let mut second = d.networks[0].clone(); second.id = 2; second.name = "Independent".into();
                second.graph.blocks[0].binding = "Right".into(); second.graph.blocks[2].binding = "Other".into();
                d.networks.push(second);
                let body = crate::plcopen_fbd::body(&d,"FallingTest",decl).unwrap();
                let xml = crate::plcopen::export_graphical(&format!("PROGRAM FallingTest {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingTest",&body).unwrap();
                crate::plcopen_import::parse(&xml).unwrap();
                std::fs::write(folder.join("dual.xml"),xml).unwrap();
            }
        }}
    }
    #[test]
    #[ignore = "requires independent Beremiz falling-edge resaves"]
    fn falling_edge_consumer_resaves_preserve_graphs() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        for name in ["falling-false-false.xml","falling-false-true.xml","falling-true-false.xml","falling-true-true.xml","dual.xml","raw-false-native.xml","raw-true-native.xml","pulse-false-native.xml","pulse-true-native.xml"] {
            let before = crate::plcopen_import::parse(&std::fs::read_to_string(root.join("fbd-falling-tests").join(name)).unwrap()).unwrap();
            let after = crate::plcopen_import::parse(&std::fs::read_to_string(root.join("fbd-falling-beremiz").join(name)).unwrap()).unwrap();
            assert_eq!(before[0].fbd,after[0].fbd,"{name}"); assert_eq!(before[0].declarations,after[0].declarations,"{name}");
        }
        for name in ["raw-false.xml","raw-true.xml"] {
            for profile in [crate::plcopen_import::FTrigStartup::InitialPulse,crate::plcopen_import::FTrigStartup::WaitForTransition] {
                let before = crate::plcopen_import::parse_with_startup(&std::fs::read_to_string(root.join("fbd-falling-tests").join(name)).unwrap(),Some(profile)).unwrap();
                let after = crate::plcopen_import::parse_with_startup(&std::fs::read_to_string(root.join("fbd-falling-beremiz").join(name)).unwrap(),Some(profile)).unwrap();
                assert_eq!(before[0].fbd,after[0].fbd,"{name} {profile:?}");
                assert_eq!(before[0].declarations,after[0].declarations,"{name} {profile:?}");
            }
        }
    }
    #[test]
    fn time_limit_retains_explicit_invalid_range_contract() {
        use crate::fbd_types::SignalType;
        let decl = "VAR Low,Value,High,Lamp:TIME; END_VAR";
        let mut d = fixture(BlockKind::Limit, false);
        let g = &mut d.networks[0].graph;
        for b in &mut g.blocks {
            b.signal_type = SignalType::Time;
            if b.id == 1 { b.binding = "Low".into(); }
            if b.id == 4 { b.binding = "Value".into(); }
        }
        let mut high = g.blocks[0].clone(); high.id = 5; high.binding = "High".into(); high.name = "Upper".into(); high.y += 300.;
        g.blocks.push(high);
        g.wires.push(Wire { from:5, from_pin:0, to:2, pin:2, feedback:false, inverted:false });
        let original = d.clone();
        let source = crate::fbd_compile::with_declarations(&d, "TimeLimit", decl).unwrap();
        assert!(source.contains(":= T#0ms;"));
        let body = crate::plcopen_fbd::body(&d, "TimeLimit", decl).unwrap();
        assert_eq!(d, original);
        assert!(!body.contains("typeName=\"LIMIT\""));
        for kind in ["MIN", "MAX", "LE", "SEL"] { assert!(body.contains(&format!("typeName=\"{kind}\""))); }
        let xml = crate::plcopen::export_graphical(&format!("PROGRAM TimeLimit {decl} END_PROGRAM"), "2026-11-10T12:00:00Z", "TimeLimit", &body).unwrap();
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-time-comparison-tests");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("limit.xml"), &xml).unwrap();
        std::fs::write(folder.join("limit-st.xml"), crate::plcopen::export(&source, "2026-11-10T12:00:00Z").unwrap()).unwrap();
        let imported = crate::plcopen_import::parse(&xml).unwrap();
        let restored = imported[0].fbd.as_ref().unwrap();
        let body2 = crate::plcopen_fbd::body(restored, "TimeLimit", decl).unwrap();
        assert!(!body2.contains("typeName=\"LIMIT\""));
        crate::fbd_compile::with_declarations(restored, "TimeLimit", decl).unwrap();
        d.networks[0].graph.wires[0].inverted = true;
        assert!(crate::plcopen_fbd::body(&d, "TimeLimit", decl).is_err());
        d.networks[0].graph.wires[0].inverted = false;
        d.networks[0].graph.blocks[0].signal_type = SignalType::Int;
        assert!(crate::fbd_compile::with_declarations(&d, "TimeLimit", decl).is_err());
    }
    #[test]
    fn time_extrema_keep_all_inputs_and_time_output() {
        use crate::fbd_types::SignalType;
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-time-comparison-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for kind in [BlockKind::Min, BlockKind::Max] {
            assert!(kind.numeric_types().contains(&SignalType::Time));
            for count in [2, 16] {
                let mut d = fixture(kind, false);
                let g = &mut d.networks[0].graph;
                for b in &mut g.blocks {
                    b.signal_type = SignalType::Time;
                    if b.id == 1 { b.binding = "V0".into(); }
                    if b.id == 4 { b.binding = "V1".into(); }
                    if b.id == 2 { b.input_count = count; }
                }
                for pin in 2..count {
                    let mut input = g.blocks[0].clone();
                    input.id = 4 + pin as u64; input.name = format!("Value{pin}");
                    input.binding = format!("V{pin}"); input.y += pin as f32 * 60.;
                    g.wires.push(Wire { from:input.id, from_pin:0, to:2, pin, feedback:false, inverted:false });
                    g.blocks.push(input);
                }
                let vars = (0..count).map(|i| format!("V{i}")).collect::<Vec<_>>().join(",");
                let decl = format!("VAR {vars},Lamp:TIME; END_VAR");
                crate::fbd_compile::with_declarations(&d, "TimeExtrema", &decl).unwrap();
                let body = crate::plcopen_fbd::body(&d, "TimeExtrema", &decl).unwrap();
                let xml = crate::plcopen::export_graphical(&format!("PROGRAM TimeExtrema {decl} END_PROGRAM"), "2026-11-10T12:00:00Z", "TimeExtrema", &body).unwrap();
                std::fs::write(folder.join(format!("{}-{count}.xml", kind.label().to_ascii_lowercase())), &xml).unwrap();
                let imported = crate::plcopen_import::parse(&xml).unwrap();
                let restored = imported[0].fbd.as_ref().unwrap();
                let block = restored.networks[0].graph.blocks.iter().find(|b| b.kind == kind).unwrap();
                assert_eq!(block.inputs(), count);
                assert_eq!(block.output_type(), Some(SignalType::Time));
                crate::fbd_compile::with_declarations(restored, "TimeExtrema", &decl).unwrap();
                assert_eq!(toml::from_str::<Document>(&toml::to_string(&d).unwrap()).unwrap(), d);
                d.networks[0].graph.wires[0].inverted = true;
                assert!(crate::fbd_compile::with_declarations(&d, "TimeExtrema", &decl).is_err());
                d.networks[0].graph.wires[0].inverted = false;
                d.networks[0].graph.blocks[0].signal_type = SignalType::Int;
                assert!(crate::fbd_compile::with_declarations(&d, "TimeExtrema", &decl).is_err());
            }
        }
    }
    #[test]
    #[ignore = "requires independent Beremiz resaves"]
    fn time_comparison_consumer_resaves_preserve_graphs() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        for kind in ["eq", "ne", "lt", "le", "gt", "ge"] {
            for prefix in ["", "et-"] {
                let name = format!("{prefix}{kind}.xml");
                let before = crate::plcopen_import::parse(&std::fs::read_to_string(root.join("fbd-time-comparison-tests").join(&name)).unwrap()).unwrap();
                let after = crate::plcopen_import::parse(&std::fs::read_to_string(root.join("fbd-time-comparison-beremiz").join(&name)).unwrap()).unwrap();
                assert_eq!(before[0].fbd, after[0].fbd, "{name}");
                assert_eq!(before[0].declarations, after[0].declarations, "{name}");
            }
        }
        {
            let name = "limit.xml";
            let before = crate::plcopen_import::parse(&std::fs::read_to_string(root.join("fbd-time-comparison-tests").join(name)).unwrap()).unwrap();
            let after = crate::plcopen_import::parse(&std::fs::read_to_string(root.join("fbd-time-comparison-beremiz").join(name)).unwrap()).unwrap();
            assert_eq!(before[0].fbd, after[0].fbd);
            assert_eq!(before[0].declarations, after[0].declarations);
        }
        for kind in ["min", "max"] {
            for count in [2, 16] {
                let name = format!("{kind}-{count}.xml");
                let before = crate::plcopen_import::parse(&std::fs::read_to_string(root.join("fbd-time-comparison-tests").join(&name)).unwrap()).unwrap();
                let after = crate::plcopen_import::parse(&std::fs::read_to_string(root.join("fbd-time-comparison-beremiz").join(&name)).unwrap()).unwrap();
                assert_eq!(before[0].fbd, after[0].fbd, "{name}");
                assert_eq!(before[0].declarations, after[0].declarations, "{name}");
            }
        }
    }
    #[test]
    fn int_comparisons_round_trip_with_exact_types_and_numeric_limits() {
        use crate::fbd_types::SignalType;
        const NUMERIC: &str = "VAR Enable,Right:INT; Lamp:BOOL; END_VAR";
        fn numeric_xml(d: &Document, declarations: &str) -> String {
            let body = crate::plcopen_fbd::body(d, "Numeric", declarations).unwrap();
            crate::plcopen::export_graphical(
                &format!("PROGRAM Numeric {declarations} END_PROGRAM"),
                "2026-11-09T12:00:00Z",
                "Numeric",
                &body,
            )
            .unwrap()
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for kind in [
            BlockKind::Eq,
            BlockKind::Ne,
            BlockKind::Lt,
            BlockKind::Le,
            BlockKind::Gt,
            BlockKind::Ge,
        ] {
            for inverted in [false, true] {
                let mut d = fixture(kind, false);
                for b in &mut d.networks[0].graph.blocks {
                    if b.kind != BlockKind::Output {
                        b.signal_type = SignalType::Int;
                    }
                }
                d.networks[0]
                    .graph
                    .wires
                    .iter_mut()
                    .find(|w| w.to == 3)
                    .unwrap()
                    .inverted = inverted;
                let xml = numeric_xml(&d, NUMERIC);
                let imported = crate::plcopen_import::parse(&xml).unwrap();
                let graph = &imported[0].fbd.as_ref().unwrap().networks[0].graph;
                assert_eq!(
                    graph
                        .blocks
                        .iter()
                        .find(|b| b.kind == kind)
                        .unwrap()
                        .signal_type,
                    SignalType::Int
                );
                assert!(graph
                    .blocks
                    .iter()
                    .filter(|b| b.kind == BlockKind::Input)
                    .all(|b| b.signal_type == SignalType::Int));
                assert_eq!(
                    graph
                        .blocks
                        .iter()
                        .find(|b| b.kind == BlockKind::Output)
                        .unwrap()
                        .signal_type,
                    SignalType::Bool
                );
                let again = numeric_xml(imported[0].fbd.as_ref().unwrap(), NUMERIC);
                assert!(crate::plcopen_import::parse(&again).is_ok());
                let prefix = format!("int-{}-{inverted}", kind.id());
                std::fs::write(folder.join(format!("{prefix}-native.xml")), &xml).unwrap();
                std::fs::write(folder.join(format!("{prefix}-roundtrip.xml")), again).unwrap();
                for bad in [
                    xml.replacen("<INT/>", "<REAL/>", 1),
                    xml.replace("<INT/>", "<BOOL/>"),
                    xml.replace(
                        "formalParameter=\"IN1\" negated=\"false\"",
                        "formalParameter=\"IN1\" negated=\"true\"",
                    ),
                    xml.replace("formalParameter=\"IN2\"", "formalParameter=\"IN3\""),
                ] {
                    assert!(crate::plcopen_import::parse(&bad).is_err());
                }
            }
        }
        let mut d = fixture(BlockKind::Gt, false);
        for b in &mut d.networks[0].graph.blocks {
            if b.kind != BlockKind::Output {
                b.signal_type = SignalType::Int;
            }
        }
        let right = d.networks[0]
            .graph
            .blocks
            .iter_mut()
            .find(|b| b.binding == "Right")
            .unwrap();
        right.binding.clear();
        right.int_value = -15;
        let xml = numeric_xml(&d, NUMERIC);
        let imported = crate::plcopen_import::parse(&xml).unwrap();
        assert!(imported[0].fbd.as_ref().unwrap().networks[0]
            .graph
            .blocks
            .iter()
            .any(|b| b.kind == BlockKind::Input && b.binding.is_empty() && b.int_value == -15));
        for invalid in ["32768", "-32769", "1.5", "INT#32768", "Enable + 1"] {
            assert!(crate::plcopen_import::parse(&xml.replace(
                "<expression>-15</expression>",
                &format!("<expression>{invalid}</expression>")
            ))
            .is_err());
        }
        std::fs::write(folder.join("int-gt-false-constant.xml"), &xml).unwrap();
        std::fs::write(
            folder.join("int-gt-false-constant-roundtrip.xml"),
            numeric_xml(imported[0].fbd.as_ref().unwrap(), NUMERIC),
        )
        .unwrap();
        // A numeric comparator's BOOL output may feed normal BOOL gates.
        let g = &mut d.networks[0].graph;
        let mut not = g
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Output)
            .unwrap()
            .clone();
        not.id = 5;
        not.kind = BlockKind::Not;
        not.binding.clear();
        not.x += 100.;
        g.blocks.push(not);
        g.wires.iter_mut().find(|w| w.to == 3).unwrap().from = 5;
        g.wires.push(Wire {
            from: 2,
            from_pin: 0,
            to: 5,
            pin: 0,
            inverted: false,
            feedback: false,
        });
        assert!(crate::plcopen_import::parse(&numeric_xml(&d, NUMERIC)).is_ok());
    }
    #[test]
    fn dint_comparisons_preserve_wide_bindings_and_typed_constants() {
        use crate::fbd_types::SignalType;
        const DECL: &str = "VAR Enable,Right,Wide:DINT; Lamp:BOOL; END_VAR";
        fn xml(d: &Document) -> String {
            let body = crate::plcopen_fbd::body(d, "Wide", DECL).unwrap();
            crate::plcopen::export_graphical(
                &format!("PROGRAM Wide {DECL} END_PROGRAM"),
                "2026-11-09T12:00:00Z",
                "Wide",
                &body,
            )
            .unwrap()
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for kind in [
            BlockKind::Eq,
            BlockKind::Ne,
            BlockKind::Lt,
            BlockKind::Le,
            BlockKind::Gt,
            BlockKind::Ge,
        ] {
            let mut d = fixture(kind, false);
            for b in &mut d.networks[0].graph.blocks {
                if b.kind != BlockKind::Output {
                    b.signal_type = SignalType::Dint;
                }
            }
            let mut wide = d.networks[0]
                .graph
                .blocks
                .iter()
                .find(|b| b.kind == BlockKind::Output)
                .unwrap()
                .clone();
            wide.id = 6;
            wide.binding = "Wide".into();
            wide.signal_type = SignalType::Dint;
            wide.y += 200.;
            d.networks[0].graph.blocks.push(wide);
            d.networks[0].graph.wires.push(Wire {
                from: 1,
                from_pin: 0,
                to: 6,
                pin: 0,
                inverted: false,
                feedback: false,
            });
            let native = xml(&d);
            let parsed = crate::plcopen_import::parse(&native).unwrap();
            let imported = parsed[0].fbd.as_ref().unwrap();
            assert_eq!(
                imported.networks[0]
                    .graph
                    .blocks
                    .iter()
                    .find(|b| b.kind == kind)
                    .unwrap()
                    .signal_type,
                SignalType::Dint
            );
            assert_eq!(
                imported.networks[0]
                    .graph
                    .blocks
                    .iter()
                    .find(|b| b.binding == "Wide")
                    .unwrap()
                    .signal_type,
                SignalType::Dint
            );
            let again = xml(imported);
            assert!(crate::plcopen_import::parse(&again).is_ok());
            std::fs::write(
                folder.join(format!("dint-{}-false-native.xml", kind.id())),
                &native,
            )
            .unwrap();
            std::fs::write(
                folder.join(format!("dint-{}-false-roundtrip.xml", kind.id())),
                again,
            )
            .unwrap();
            assert!(crate::plcopen_import::parse(&native.replace(
                "<expression>Right</expression>",
                "<expression>1</expression>"
            ))
            .is_err());
            if kind == BlockKind::Gt {
                let right = d.networks[0]
                    .graph
                    .blocks
                    .iter_mut()
                    .find(|b| b.binding == "Right")
                    .unwrap();
                right.binding.clear();
                right.numeric_value = "-2147483648".into();
                let native = xml(&d);
                assert!(native.contains("DINT#-2147483648"));
                let imported = crate::plcopen_import::parse(&native).unwrap();
                assert!(imported[0].fbd.as_ref().unwrap().networks[0]
                    .graph
                    .blocks
                    .iter()
                    .any(|b| b.binding.is_empty() && b.numeric_value == "-2147483648"));
                for invalid in [
                    "DINT#2147483648",
                    "DINT#-2147483649",
                    "DINT#1.5",
                    "DINT#16#FF",
                    "2147483647",
                ] {
                    assert!(crate::plcopen_import::parse(
                        &native.replace("DINT#-2147483648", invalid)
                    )
                    .is_err());
                }
                std::fs::write(folder.join("dint-gt-false-constant.xml"), &native).unwrap();
                std::fs::write(
                    folder.join("dint-gt-false-constant-roundtrip.xml"),
                    xml(imported[0].fbd.as_ref().unwrap()),
                )
                .unwrap();
                // A narrow-valued DINT must stay DINT rather than become INT.
                let narrow = native.replace("DINT#-2147483648", "dint#1");
                assert!(crate::plcopen_import::parse(&narrow).is_ok());
            }
        }
    }
    #[test]
    fn real_comparisons_keep_float32_type_and_reject_nonfinite_constants() {
        use crate::fbd_types::SignalType;
        const DECL: &str = "VAR Enable,Right,Wide:REAL; Lamp:BOOL; END_VAR";
        fn xml(d: &Document) -> String {
            let body = crate::plcopen_fbd::body(d, "Analog", DECL).unwrap();
            crate::plcopen::export_graphical(
                &format!("PROGRAM Analog {DECL} END_PROGRAM"),
                "2026-11-09T12:00:00Z",
                "Analog",
                &body,
            )
            .unwrap()
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for kind in [
            BlockKind::Eq,
            BlockKind::Ne,
            BlockKind::Lt,
            BlockKind::Le,
            BlockKind::Gt,
            BlockKind::Ge,
        ] {
            let mut d = fixture(kind, false);
            for b in &mut d.networks[0].graph.blocks {
                if b.kind != BlockKind::Output {
                    b.signal_type = SignalType::Real;
                }
            }
            let mut wide = d.networks[0]
                .graph
                .blocks
                .iter()
                .find(|b| b.kind == BlockKind::Output)
                .unwrap()
                .clone();
            wide.id = 6;
            wide.binding = "Wide".into();
            wide.signal_type = SignalType::Real;
            wide.y += 200.;
            d.networks[0].graph.blocks.push(wide);
            d.networks[0].graph.wires.push(Wire {
                from: 1,
                from_pin: 0,
                to: 6,
                pin: 0,
                inverted: false,
                feedback: false,
            });
            let native = xml(&d);
            let parsed = crate::plcopen_import::parse(&native).unwrap();
            let imported = parsed[0].fbd.as_ref().unwrap();
            assert_eq!(
                imported.networks[0]
                    .graph
                    .blocks
                    .iter()
                    .find(|b| b.kind == kind)
                    .unwrap()
                    .signal_type,
                SignalType::Real
            );
            assert_eq!(
                imported.networks[0]
                    .graph
                    .blocks
                    .iter()
                    .find(|b| b.binding == "Wide")
                    .unwrap()
                    .signal_type,
                SignalType::Real
            );
            let again = xml(imported);
            assert!(crate::plcopen_import::parse(&again).is_ok());
            std::fs::write(
                folder.join(format!("real-{}-false-native.xml", kind.id())),
                &native,
            )
            .unwrap();
            std::fs::write(
                folder.join(format!("real-{}-false-roundtrip.xml", kind.id())),
                again,
            )
            .unwrap();
            for literal in ["1", "DINT#1"] {
                assert!(crate::plcopen_import::parse(&native.replace(
                    "<expression>Right</expression>",
                    &format!("<expression>{literal}</expression>")
                ))
                .is_err());
            }
            if kind == BlockKind::Gt {
                let right = d.networks[0]
                    .graph
                    .blocks
                    .iter_mut()
                    .find(|b| b.binding == "Right")
                    .unwrap();
                right.binding.clear();
                right.numeric_value = "1.25".into();
                let native = xml(&d);
                assert!(native.contains("REAL#1.25"));
                let parsed = crate::plcopen_import::parse(&native).unwrap();
                for invalid in [
                    "REAL#NaN",
                    "REAL#inf",
                    "REAL#-inf",
                    "REAL#1e39",
                    "REAL#1e-999",
                    "REAL#16#FF",
                    "REAL#(1+2)",
                    "1.25",
                ] {
                    assert!(
                        crate::plcopen_import::parse(&native.replace("REAL#1.25", invalid))
                            .is_err()
                    );
                }
                for valid in ["3.4028235e38", "-3.4028235e38", "1e-45", "-0.0", "0.1"] {
                    let variant = native.replace("REAL#1.25", &format!("real#{valid}"));
                    let parsed = crate::plcopen_import::parse(&variant).unwrap();
                    let again = xml(parsed[0].fbd.as_ref().unwrap());
                    let second = crate::plcopen_import::parse(&again).unwrap();
                    let constant = second[0].fbd.as_ref().unwrap().networks[0]
                        .graph
                        .blocks
                        .iter()
                        .find(|b| b.kind == BlockKind::Input && b.binding.is_empty())
                        .unwrap();
                    assert_eq!(
                        constant
                            .constant_literal()
                            .unwrap()
                            .parse::<f32>()
                            .unwrap()
                            .to_bits(),
                        valid.parse::<f32>().unwrap().to_bits()
                    );
                }
                std::fs::write(folder.join("real-gt-false-constant.xml"), &native).unwrap();
                std::fs::write(
                    folder.join("real-gt-false-constant-roundtrip.xml"),
                    xml(parsed[0].fbd.as_ref().unwrap()),
                )
                .unwrap();
            }
        }
    }
    #[test]
    fn time_selectors_preserve_types_connections_and_zero_fallback() {
        use crate::fbd_types::SignalType;
        let folder =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-time-selector-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for kind in [BlockKind::Sel, BlockKind::Mux] {
            let control = if kind == BlockKind::Sel {
                "Gate:BOOL"
            } else {
                "Index:INT"
            };
            let decl = format!("VAR {control}; Left,Right,Lamp:TIME; END_VAR");
            let mut d = fixture(BlockKind::And, false);
            let g = &mut d.networks[0].graph;
            for block in &mut g.blocks {
                block.signal_type = SignalType::Time;
                if block.id == 1 {
                    block.binding = "Left".into();
                }
                if block.id == 2 {
                    block.kind = kind;
                }
            }
            for wire in &mut g.wires {
                if wire.to == 2 {
                    wire.pin += 1;
                }
            }
            let mut gate = g.blocks[0].clone();
            gate.id = 5;
            gate.name = "Control".into();
            gate.binding = if kind == BlockKind::Sel {
                "Gate".into()
            } else {
                "Index".into()
            };
            gate.signal_type = if kind == BlockKind::Sel {
                SignalType::Bool
            } else {
                SignalType::Int
            };
            gate.y += 350.;
            g.blocks.push(gate);
            g.wires.push(Wire {
                from: 5,
                from_pin: 0,
                to: 2,
                pin: 0,
                inverted: false,
                feedback: false,
            });
            let source = crate::fbd_compile::with_declarations(&d, "TimeSelect", &decl).unwrap();
            if kind == BlockKind::Mux {
                assert!(source.contains(" := T#0ms;\nEND_CASE;"));
            }
            std::fs::write(folder.join(format!("{}.st", kind.id())), &source).unwrap();
            let st_folder = folder.parent().unwrap().join("fbd-time-selector-st-tests");
            std::fs::create_dir_all(&st_folder).unwrap();
            std::fs::write(
                st_folder.join(format!("{}.xml", kind.id())),
                crate::plcopen::export(&source, "2026-11-09T12:00:00Z").unwrap(),
            )
            .unwrap();
            let before = d.clone();
            let body = crate::plcopen_fbd::body(&d, "TimeSelect", &decl).unwrap();
            assert_eq!(d, before);
            let xml = crate::plcopen::export_graphical(
                &format!("PROGRAM TimeSelect {decl} END_PROGRAM"),
                "2026-11-09T12:00:00Z",
                "TimeSelect",
                &body,
            )
            .unwrap()
            .replace("<DINT/>", "<TIME/>");
            std::fs::write(folder.join(format!("{}.xml", kind.id())), &xml).unwrap();
            let imported = crate::plcopen_import::parse(&xml).unwrap();
            let graph = &imported[0].fbd.as_ref().unwrap().networks[0].graph;
            assert!(graph
                .blocks
                .iter()
                .filter(|b| b.kind == BlockKind::Sel)
                .all(|b| b.signal_type == SignalType::Time));
            if kind == BlockKind::Mux {
                assert!(!graph.blocks.iter().any(|b| b.kind == BlockKind::Mux));
                assert_eq!(graph.blocks.len(), d.networks[0].graph.blocks.len() + 6);
                assert_eq!(graph.wires.len(), d.networks[0].graph.wires.len() + 7);
                let again = crate::plcopen_fbd::body(
                    imported[0].fbd.as_ref().unwrap(),
                    "TimeSelect",
                    &imported[0].declarations,
                )
                .unwrap();
                assert_eq!(again.matches("typeName=\"SEL\"").count(), 2);
            } else {
                assert_eq!(graph.wires.len(), d.networks[0].graph.wires.len());
            }
            crate::fbd_compile::with_declarations(
                imported[0].fbd.as_ref().unwrap(),
                "TimeSelect",
                &imported[0].declarations,
            )
            .unwrap();
            if kind == BlockKind::Mux {
                let mut wide = d.clone();
                wide.networks[0]
                    .graph
                    .blocks
                    .iter_mut()
                    .find(|b| b.kind == BlockKind::Mux)
                    .unwrap()
                    .input_count = 16;
                for index in 2..16 {
                    wide.networks[0].graph.wires.push(Wire {
                        from: if index % 2 == 0 { 1 } else { 4 },
                        from_pin: 0,
                        to: 2,
                        pin: index + 1,
                        inverted: false,
                        feedback: false,
                    });
                }
                let body = crate::plcopen_fbd::body(&wide, "TimeSelect", &decl).unwrap();
                assert_eq!(body.matches("typeName=\"SEL\"").count(), 16);
                assert!(!body.contains("typeName=\"MUX\""));
                let xml = crate::plcopen::export_graphical(
                    &format!("PROGRAM TimeSelect {decl} END_PROGRAM"),
                    "2026-11-09T12:00:00Z",
                    "TimeSelect",
                    &body,
                )
                .unwrap();
                std::fs::write(folder.join("mux16.xml"), &xml).unwrap();
                let imported = crate::plcopen_import::parse(&xml).unwrap();
                let again = crate::plcopen_fbd::body(
                    imported[0].fbd.as_ref().unwrap(),
                    "TimeSelect",
                    &imported[0].declarations,
                )
                .unwrap();
                assert_eq!(again.matches("typeName=\"SEL\"").count(), 16);
                let source =
                    crate::fbd_compile::with_declarations(&wide, "TimeSelect", &decl).unwrap();
                std::fs::write(
                    st_folder.join("mux16.xml"),
                    crate::plcopen::export(&source, "2026-11-09T12:00:00Z").unwrap(),
                )
                .unwrap();
            }
            let wrong = xml.replace(
                "<variable name=\"Right\"><type><TIME/>",
                "<variable name=\"Right\"><type><INT/>",
            );
            assert!(crate::plcopen_import::parse(&wrong).is_err());
            let mut timer_chain = d.clone();
            let graph = &mut timer_chain.networks[0].graph;
            let mut enable = graph.blocks.iter().find(|b| b.id == 5).unwrap().clone();
            enable.id = 6;
            enable.binding = "Enable".into();
            enable.name = "EnableTimer".into();
            enable.signal_type = SignalType::Bool;
            graph.blocks.push(enable);
            let timer = graph.blocks.iter_mut().find(|b| b.id == 1).unwrap();
            timer.kind = BlockKind::Ton;
            timer.name = "ElapsedTimer".into();
            timer.binding.clear();
            timer.signal_type = SignalType::Bool;
            timer.delay_ms = 1500;
            graph
                .wires
                .iter_mut()
                .find(|w| w.from == 1)
                .unwrap()
                .from_pin = 1;
            graph.wires.push(Wire {
                from: 6,
                from_pin: 0,
                to: 1,
                pin: 0,
                inverted: false,
                feedback: false,
            });
            let timer_decl = format!("{decl} VAR Enable:BOOL; END_VAR");
            let timer_st =
                crate::fbd_compile::with_declarations(&timer_chain, "TimeSelect", &timer_decl)
                    .unwrap();
            assert!(timer_st.contains("_Instance.ET;"));
            if kind == BlockKind::Sel {
                let body =
                    crate::plcopen_fbd::body(&timer_chain, "TimeSelect", &timer_decl).unwrap();
                let xml = crate::plcopen::export_graphical(
                    &format!("PROGRAM TimeSelect {timer_decl} END_PROGRAM"),
                    "2026-11-09T12:00:00Z",
                    "TimeSelect",
                    &body,
                )
                .unwrap();
                let imported = crate::plcopen_import::parse(&xml).unwrap();
                assert!(imported[0].fbd.as_ref().unwrap().networks[0]
                    .graph
                    .wires
                    .iter()
                    .any(|w| w.from_pin == 1));
            }
            let mut invalid = d.clone();
            invalid.networks[0].graph.wires[0].inverted = true;
            assert!(invalid.validate().is_err());
        }
    }
    #[test]
    #[ignore = "Run validate_plcopen_beremiz.py --time-selectors first"]
    fn time_selector_consumer_resaves_preserve_graphs() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        for name in ["sel.xml", "mux.xml", "mux16.xml"] {
            let before = crate::plcopen_import::parse(
                &std::fs::read_to_string(root.join("fbd-time-selector-tests").join(name)).unwrap(),
            )
            .unwrap();
            let after = crate::plcopen_import::parse(
                &std::fs::read_to_string(root.join("fbd-time-selector-beremiz").join(name))
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(before[0].fbd, after[0].fbd);
            assert_eq!(before[0].declarations, after[0].declarations);
        }
    }
    #[test]
    fn sel_round_trips_all_types_control_polarities_and_chained_overloads() {
        use crate::fbd_types::SignalType;
        fn xml(d: &Document, declarations: &str) -> String {
            let body = crate::plcopen_fbd::body(d, "Selector", declarations).unwrap();
            crate::plcopen::export_graphical(
                &format!("PROGRAM Selector {declarations} END_PROGRAM"),
                "2026-11-09T12:00:00Z",
                "Selector",
                &body,
            )
            .unwrap()
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for kind in [
            SignalType::Bool,
            SignalType::Int,
            SignalType::Dint,
            SignalType::Real,
        ] {
            let declarations = format!("VAR Gate:BOOL; Left,Right,Lamp:{}; END_VAR", kind.name());
            for inverted in [false, true] {
                let mut d = fixture(BlockKind::And, false);
                let g = &mut d.networks[0].graph;
                for b in &mut g.blocks {
                    b.signal_type = kind;
                    if b.id == 1 {
                        b.binding = "Left".into();
                    }
                    if b.id == 2 {
                        b.kind = BlockKind::Sel;
                    }
                }
                for w in &mut g.wires {
                    if w.to == 2 {
                        w.pin += 1;
                    }
                }
                let mut gate = g.blocks[0].clone();
                gate.id = 5;
                gate.binding = "Gate".into();
                gate.signal_type = SignalType::Bool;
                gate.y += 350.;
                g.blocks.push(gate);
                g.wires.push(Wire {
                    from: 5,
                    from_pin: 0,
                    to: 2,
                    pin: 0,
                    inverted,
                    feedback: false,
                });
                let native = xml(&d, &declarations);
                let parsed = crate::plcopen_import::parse(&native).unwrap();
                let imported = parsed[0].fbd.as_ref().unwrap();
                assert_eq!(
                    imported.networks[0]
                        .graph
                        .blocks
                        .iter()
                        .find(|b| b.kind == BlockKind::Sel)
                        .unwrap()
                        .signal_type,
                    kind
                );
                let again = xml(imported, &declarations);
                assert!(crate::plcopen_import::parse(&again).is_ok());
                let prefix = format!("sel-{}-{inverted}", kind.name().to_ascii_lowercase());
                std::fs::write(folder.join(format!("{prefix}-native.xml")), &native).unwrap();
                std::fs::write(folder.join(format!("{prefix}-roundtrip.xml")), again).unwrap();
                for broken in [
                    native.replace("formalParameter=\"IN0\"", "formalParameter=\"IN1\""),
                    native.replace("formalParameter=\"G\"", "formalParameter=\"K\""),
                    native.replace(
                        "<variable name=\"Gate\"><type><BOOL/>",
                        "<variable name=\"Gate\"><type><INT/>",
                    ),
                ] {
                    assert!(crate::plcopen_import::parse(&broken).is_err());
                }
                let other = if kind == SignalType::Dint {
                    "INT"
                } else {
                    "DINT"
                };
                assert!(crate::plcopen_import::parse(&native.replace(
                    &format!("<variable name=\"Right\"><type><{}/>", kind.name()),
                    &format!("<variable name=\"Right\"><type><{other}/>")
                ))
                .is_err());
                // The second selector's type must be inferred from the first.
                let g = &mut d.networks[0].graph;
                let mut second = g
                    .blocks
                    .iter()
                    .find(|b| b.kind == BlockKind::Sel)
                    .unwrap()
                    .clone();
                second.id = 6;
                second.x += 250.;
                g.blocks.push(second);
                g.wires.iter_mut().find(|w| w.to == 3).unwrap().from = 6;
                for (from, pin) in [(5, 0), (2, 1), (4, 2)] {
                    g.wires.push(Wire {
                        from,
                        from_pin: 0,
                        to: 6,
                        pin,
                        inverted: false,
                        feedback: false,
                    });
                }
                let chained = crate::plcopen_import::parse(&xml(&d, &declarations)).unwrap();
                assert!(chained[0].fbd.as_ref().unwrap().networks[0]
                    .graph
                    .blocks
                    .iter()
                    .filter(|b| b.kind == BlockKind::Sel)
                    .all(|b| b.signal_type == kind));
                if kind != SignalType::Bool {
                    // Numeric selector output can also drive a comparison.
                    let g = &mut d.networks[0].graph;
                    g.blocks.iter_mut().find(|b| b.id == 6).unwrap().kind = BlockKind::Gt;
                    g.wires.retain(|w| !(w.to == 6 && w.pin == 0));
                    for w in &mut g.wires {
                        if w.to == 6 {
                            w.pin -= 1;
                        }
                    }
                    g.blocks.iter_mut().find(|b| b.id == 3).unwrap().signal_type = SignalType::Bool;
                    let declarations =
                        format!("VAR Gate,Lamp:BOOL; Left,Right:{}; END_VAR", kind.name());
                    let chained = crate::plcopen_import::parse(&xml(&d, &declarations)).unwrap();
                    assert_eq!(
                        chained[0].fbd.as_ref().unwrap().networks[0]
                            .graph
                            .blocks
                            .iter()
                            .find(|b| b.kind == BlockKind::Gt)
                            .unwrap()
                            .signal_type,
                        kind
                    );
                }
            }
        }
    }
    #[test]
    fn scalar_mux_export_has_portable_defaults_and_stable_expansion() {
        use crate::fbd_types::SignalType;
        let folder =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-scalar-mux-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for ty in [
            SignalType::Bool,
            SignalType::Int,
            SignalType::Dint,
            SignalType::Real,
        ] {
            for count in [2, 16] {
                let decl = format!("VAR Index:INT; Left,Right,Lamp:{}; END_VAR", ty.name());
                let mut d = fixture(BlockKind::And, false);
                let g = &mut d.networks[0].graph;
                for b in &mut g.blocks {
                    b.signal_type = ty;
                    if b.id == 1 {
                        b.binding = "Left".into();
                    }
                    if b.id == 2 {
                        b.kind = BlockKind::Mux;
                        b.input_count = count;
                    }
                }
                for w in &mut g.wires {
                    if w.to == 2 {
                        w.pin += 1;
                    }
                }
                let mut index = g.blocks[0].clone();
                index.id = 5;
                index.name = "Index".into();
                index.binding = "Index".into();
                index.signal_type = SignalType::Int;
                index.y += 350.;
                g.blocks.push(index);
                g.wires.push(Wire {
                    from: 5,
                    from_pin: 0,
                    to: 2,
                    pin: 0,
                    inverted: false,
                    feedback: false,
                });
                for data in 2..count {
                    g.wires.push(Wire {
                        from: if data % 2 == 0 { 1 } else { 4 },
                        from_pin: 0,
                        to: 2,
                        pin: data + 1,
                        inverted: false,
                        feedback: false,
                    });
                }
                let before = d.clone();
                let body = crate::plcopen_fbd::body(&d, "ScalarMux", &decl).unwrap();
                assert_eq!(d, before);
                assert!(!body.contains("typeName=\"MUX\""));
                assert_eq!(body.matches("typeName=\"SEL\"").count(), count);
                let xml = crate::plcopen::export_graphical(
                    &format!("PROGRAM ScalarMux {decl} END_PROGRAM"),
                    "2026-11-09T12:00:00Z",
                    "ScalarMux",
                    &body,
                )
                .unwrap();
                std::fs::write(
                    folder.join(format!("{}-{count}.xml", ty.name().to_ascii_lowercase())),
                    &xml,
                )
                .unwrap();
                let imported = crate::plcopen_import::parse(&xml).unwrap();
                let selectors: Vec<_> = imported[0].fbd.as_ref().unwrap().networks[0]
                    .graph
                    .blocks
                    .iter()
                    .filter(|b| b.kind == BlockKind::Sel)
                    .collect();
                assert_eq!(selectors.len(), count);
                assert!(selectors.iter().all(|b| b.signal_type == ty));
                let again = crate::plcopen_fbd::body(
                    imported[0].fbd.as_ref().unwrap(),
                    "ScalarMux",
                    &imported[0].declarations,
                )
                .unwrap();
                assert_eq!(again.matches("typeName=\"SEL\"").count(), count);
            }
        }
    }
    #[test]
    #[ignore = "Run validate_plcopen_beremiz.py --scalar-mux first"]
    fn scalar_mux_consumer_resaves_preserve_expanded_graphs() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        for ty in ["bool", "int", "dint", "real"] {
            for count in [2, 16] {
                let name = format!("{ty}-{count}.xml");
                let before = crate::plcopen_import::parse(
                    &std::fs::read_to_string(root.join("fbd-scalar-mux-tests").join(&name))
                        .unwrap(),
                )
                .unwrap();
                let after = crate::plcopen_import::parse(
                    &std::fs::read_to_string(root.join("fbd-scalar-mux-beremiz").join(&name))
                        .unwrap(),
                )
                .unwrap();
                assert_eq!(before[0].fbd, after[0].fbd);
                assert_eq!(before[0].declarations, after[0].declarations);
            }
        }
    }
    #[test]
    fn mux_round_trips_typed_values_and_preserves_index_and_input_count() {
        use crate::fbd_types::SignalType;
        // Raw standard MUX fixtures exercise importer validation independently of export lowering.
        fn xml(d: &Document, declarations: &str) -> String {
            let body = crate::plcopen_fbd::raw_mux_fixture(d, "Multiplexer", declarations).unwrap();
            crate::plcopen::export_graphical(
                &format!("PROGRAM Multiplexer {declarations} END_PROGRAM"),
                "2026-11-09T12:00:00Z",
                "Multiplexer",
                &body,
            )
            .unwrap()
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for kind in [
            SignalType::Bool,
            SignalType::Int,
            SignalType::Dint,
            SignalType::Real,
        ] {
            let declarations = format!(
                "VAR Index:INT; Left,Right,Third,Lamp:{}; END_VAR",
                kind.name()
            );
            let mut d = fixture(BlockKind::And, false);
            let g = &mut d.networks[0].graph;
            for b in &mut g.blocks {
                b.signal_type = kind;
                if b.id == 1 {
                    b.binding = "Left".into();
                }
                if b.id == 2 {
                    b.kind = BlockKind::Mux;
                    b.input_count = 3;
                }
            }
            for w in &mut g.wires {
                if w.to == 2 {
                    w.pin += 1;
                }
            }
            let mut index = g.blocks[0].clone();
            index.id = 5;
            index.binding = "Index".into();
            index.signal_type = SignalType::Int;
            index.y += 350.;
            let mut third = g.blocks[0].clone();
            third.id = 6;
            third.binding = "Third".into();
            third.y += 550.;
            g.blocks.extend([index, third]);
            g.wires.push(Wire {
                from: 5,
                from_pin: 0,
                to: 2,
                pin: 0,
                inverted: false,
                feedback: false,
            });
            g.wires.push(Wire {
                from: 6,
                from_pin: 0,
                to: 2,
                pin: 3,
                inverted: false,
                feedback: false,
            });
            let native = xml(&d, &declarations);
            let parsed = crate::plcopen_import::parse(&native).unwrap();
            let imported = parsed[0].fbd.as_ref().unwrap();
            let mux = imported.networks[0]
                .graph
                .blocks
                .iter()
                .find(|b| b.kind == BlockKind::Mux)
                .unwrap();
            assert_eq!(mux.signal_type, kind);
            assert_eq!(mux.input_count, 3);
            let again = xml(imported, &declarations);
            assert!(crate::plcopen_import::parse(&again).is_ok());
            std::fs::write(
                folder.join(format!(
                    "mux-{}-native.xml",
                    kind.name().to_ascii_lowercase()
                )),
                &native,
            )
            .unwrap();
            std::fs::write(
                folder.join(format!(
                    "mux-{}-roundtrip.xml",
                    kind.name().to_ascii_lowercase()
                )),
                again,
            )
            .unwrap();
            for broken in [
                native.replace("formalParameter=\"IN0\"", "formalParameter=\"IN00\""),
                native.replace("formalParameter=\"IN0\"", "formalParameter=\"IN1\""),
                native.replace("formalParameter=\"K\"", "formalParameter=\"G\""),
                native.replace("formalParameter=\"IN2\"", "formalParameter=\"IN3\""),
                native.replace(
                    "<variable name=\"Index\"><type><INT/>",
                    "<variable name=\"Index\"><type><DINT/>",
                ),
                native.replace(
                    "formalParameter=\"K\" negated=\"false\"",
                    "formalParameter=\"K\" negated=\"true\"",
                ),
            ] {
                assert!(crate::plcopen_import::parse(&broken).is_err());
            }
            let other = if kind == SignalType::Dint {
                "INT"
            } else {
                "DINT"
            };
            assert!(crate::plcopen_import::parse(&native.replace(
                &format!("<variable name=\"Third\"><type><{}/>", kind.name()),
                &format!("<variable name=\"Third\"><type><{other}/>")
            ))
            .is_err());
            // Boundary counts: one index plus 2 or 16 value inputs.
            for count in [2, 16] {
                let mut boundary = d.clone();
                let g = &mut boundary.networks[0].graph;
                g.blocks.iter_mut().find(|b| b.id == 2).unwrap().input_count = count;
                if count == 2 {
                    g.blocks.retain(|b| b.id != 6);
                    g.wires.retain(|w| w.from != 6);
                } else {
                    for pin in 4..=count {
                        g.wires.push(Wire {
                            from: 1,
                            from_pin: 0,
                            to: 2,
                            pin,
                            inverted: false,
                            feedback: false,
                        });
                    }
                }
                let parsed = crate::plcopen_import::parse(&xml(&boundary, &declarations)).unwrap();
                assert_eq!(
                    parsed[0].fbd.as_ref().unwrap().networks[0]
                        .graph
                        .blocks
                        .iter()
                        .find(|b| b.kind == BlockKind::Mux)
                        .unwrap()
                        .input_count,
                    count
                );
            }
        }
    }
    #[test]
    fn min_max_keep_type_input_order_bounds_and_downstream_overloads() {
        use crate::fbd_types::SignalType;
        fn xml(d: &Document, declarations: &str) -> String {
            let body = crate::plcopen_fbd::body(d, "Extrema", declarations).unwrap();
            crate::plcopen::export_graphical(
                &format!("PROGRAM Extrema {declarations} END_PROGRAM"),
                "2026-11-09T12:00:00Z",
                "Extrema",
                &body,
            )
            .unwrap()
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        let inputs = regex::Regex::new(r"(?s)<inputVariables>(.*?)</inputVariables>").unwrap();
        let vars = regex::Regex::new(r"(?s)<variable .*?</variable>").unwrap();
        for kind in [SignalType::Int, SignalType::Dint, SignalType::Real] {
            let declarations = format!("VAR Left,Right,Third,Lamp:{}; END_VAR", kind.name());
            for operation in [BlockKind::Min, BlockKind::Max] {
                let mut d = fixture(BlockKind::And, false);
                let g = &mut d.networks[0].graph;
                for b in &mut g.blocks {
                    b.signal_type = kind;
                    if b.id == 1 {
                        b.binding = "Left".into();
                    }
                    if b.id == 2 {
                        b.kind = operation;
                        b.input_count = 3;
                    }
                }
                let mut third = g.blocks[0].clone();
                third.id = 6;
                third.binding = "Third".into();
                third.y += 350.;
                g.blocks.push(third);
                g.wires.push(Wire {
                    from: 6,
                    from_pin: 0,
                    to: 2,
                    pin: 2,
                    inverted: false,
                    feedback: false,
                });
                let native = xml(&d, &declarations);
                let parsed = crate::plcopen_import::parse(&native).unwrap();
                let imported = parsed[0].fbd.as_ref().unwrap();
                let block = imported.networks[0]
                    .graph
                    .blocks
                    .iter()
                    .find(|b| b.kind == operation)
                    .unwrap();
                assert_eq!(block.signal_type, kind);
                assert_eq!(block.input_count, 3);
                let again = xml(imported, &declarations);
                assert!(crate::plcopen_import::parse(&again).is_ok());
                let prefix = format!(
                    "extrema-{}-{}",
                    kind.name().to_ascii_lowercase(),
                    operation.id()
                );
                std::fs::write(folder.join(format!("{prefix}-native.xml")), &native).unwrap();
                std::fs::write(folder.join(format!("{prefix}-roundtrip.xml")), again).unwrap();
                // Formal pin order matters for equal REAL values and NaN;
                // XML element order must not change the compiler's operand order.
                let content = inputs.captures(&native).unwrap();
                let reversed = vars
                    .find_iter(&content[1])
                    .map(|m| m.as_str())
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<String>();
                let shuffled = inputs
                    .replace(
                        &native,
                        format!("<inputVariables>{reversed}</inputVariables>"),
                    )
                    .into_owned();
                std::fs::write(folder.join(format!("{prefix}-shuffled.xml")), &shuffled).unwrap();
                let reordered = crate::plcopen_import::parse(&shuffled).unwrap();
                assert_eq!(
                    crate::fbd_compile::with_declarations(imported, "P", &declarations).unwrap(),
                    crate::fbd_compile::with_declarations(
                        reordered[0].fbd.as_ref().unwrap(),
                        "P",
                        &declarations
                    )
                    .unwrap()
                );
                for broken in [
                    native.replace("formalParameter=\"IN1\"", "formalParameter=\"IN01\""),
                    native.replace("formalParameter=\"IN1\"", "formalParameter=\"IN2\""),
                    native.replace(
                        "formalParameter=\"IN1\" negated=\"false\"",
                        "formalParameter=\"IN1\" negated=\"true\"",
                    ),
                    native.replace(&format!("<{}/>", kind.name()), "<BOOL/>"),
                ] {
                    assert!(crate::plcopen_import::parse(&broken).is_err());
                }
                for count in [2, 16] {
                    let mut boundary = d.clone();
                    let g = &mut boundary.networks[0].graph;
                    g.blocks.iter_mut().find(|b| b.id == 2).unwrap().input_count = count;
                    if count == 2 {
                        g.blocks.retain(|b| b.id != 6);
                        g.wires.retain(|w| w.from != 6);
                    } else {
                        for pin in 3..count {
                            g.wires.push(Wire {
                                from: 1,
                                from_pin: 0,
                                to: 2,
                                pin,
                                inverted: false,
                                feedback: false,
                            });
                        }
                    }
                    let parsed =
                        crate::plcopen_import::parse(&xml(&boundary, &declarations)).unwrap();
                    assert_eq!(
                        parsed[0].fbd.as_ref().unwrap().networks[0]
                            .graph
                            .blocks
                            .iter()
                            .find(|b| b.kind == operation)
                            .unwrap()
                            .input_count,
                        count
                    );
                }
                let g = &mut d.networks[0].graph;
                let mut compare = g.blocks.iter().find(|b| b.id == 2).unwrap().clone();
                compare.id = 7;
                compare.kind = BlockKind::Gt;
                compare.x += 250.;
                g.blocks.push(compare);
                g.blocks.iter_mut().find(|b| b.id == 3).unwrap().signal_type = SignalType::Bool;
                g.wires.iter_mut().find(|w| w.to == 3).unwrap().from = 7;
                for (from, pin) in [(2, 0), (4, 1)] {
                    g.wires.push(Wire {
                        from,
                        from_pin: 0,
                        to: 7,
                        pin,
                        inverted: false,
                        feedback: false,
                    });
                }
                let declarations =
                    format!("VAR Lamp:BOOL; Left,Right,Third:{}; END_VAR", kind.name());
                let parsed = crate::plcopen_import::parse(&xml(&d, &declarations)).unwrap();
                assert_eq!(
                    parsed[0].fbd.as_ref().unwrap().networks[0]
                        .graph
                        .blocks
                        .iter()
                        .find(|b| b.kind == BlockKind::Gt)
                        .unwrap()
                        .signal_type,
                    kind
                );
            }
        }
    }
    #[test]
    fn explicit_widening_conversions_keep_source_and_destination_types() {
        use crate::fbd_types::SignalType;
        fn xml(d: &Document, declarations: &str) -> String {
            let body = crate::plcopen_fbd::body(d, "Conversion", declarations).unwrap();
            crate::plcopen::export_graphical(
                &format!("PROGRAM Conversion {declarations} END_PROGRAM"),
                "2026-11-09T12:00:00Z",
                "Conversion",
                &body,
            )
            .unwrap()
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for operation in [
            BlockKind::BoolToInt,
            BlockKind::IntToDint,
            BlockKind::IntToReal,
            BlockKind::DintToReal,
        ] {
            let (source, target) = operation.conversion_types().unwrap();
            let declarations = format!(
                "VAR Enable:{}; Lamp:{}; END_VAR",
                source.name(),
                target.name()
            );
            let mut d = fixture(BlockKind::Not, false);
            for b in &mut d.networks[0].graph.blocks {
                b.signal_type = if b.kind == BlockKind::Output {
                    target
                } else {
                    source
                };
                if b.id == 2 {
                    b.kind = operation;
                }
            }
            let native = xml(&d, &declarations);
            let parsed = crate::plcopen_import::parse(&native).unwrap();
            let imported = parsed[0].fbd.as_ref().unwrap();
            let block = imported.networks[0]
                .graph
                .blocks
                .iter()
                .find(|b| b.kind == operation)
                .unwrap();
            assert_eq!(block.signal_type, source);
            assert_eq!(block.output_type(), Some(target));
            let again = xml(imported, &declarations);
            assert!(crate::plcopen_import::parse(&again).is_ok());
            let prefix = format!("convert-{}", operation.id());
            std::fs::write(folder.join(format!("{prefix}-native.xml")), &native).unwrap();
            std::fs::write(folder.join(format!("{prefix}-roundtrip.xml")), again).unwrap();
            let bad_source = if source == SignalType::Real {
                "INT"
            } else {
                "REAL"
            };
            for broken in [
                native.replace(
                    &format!("<variable name=\"Enable\"><type><{}/>", source.name()),
                    &format!("<variable name=\"Enable\"><type><{bad_source}/>"),
                ),
                native.replace(
                    &format!("<variable name=\"Lamp\"><type><{}/>", target.name()),
                    "<variable name=\"Lamp\"><type><BOOL/>",
                ),
                native.replace("formalParameter=\"IN\"", "formalParameter=\"IN1\""),
            ] {
                assert!(crate::plcopen_import::parse(&broken).is_err());
            }
            if source != SignalType::Bool {
                assert!(crate::plcopen_import::parse(&native.replace(
                    "formalParameter=\"IN\" negated=\"false\"",
                    "formalParameter=\"IN\" negated=\"true\""
                ))
                .is_err());
            }
            let mut constant = d.clone();
            let input = constant.networks[0]
                .graph
                .blocks
                .iter_mut()
                .find(|b| b.id == 1)
                .unwrap();
            input.binding.clear();
            input.value = true;
            input.int_value = 32767;
            input.numeric_value = "2147483647".into();
            assert!(crate::plcopen_import::parse(&xml(&constant, &declarations)).is_ok());
            if operation == BlockKind::IntToDint {
                let g = &mut d.networks[0].graph;
                let mut second = g.blocks.iter().find(|b| b.id == 2).unwrap().clone();
                second.id = 4;
                second.kind = BlockKind::DintToReal;
                second.signal_type = SignalType::Dint;
                second.x += 200.;
                g.blocks.push(second);
                g.blocks.iter_mut().find(|b| b.id == 3).unwrap().signal_type = SignalType::Real;
                g.wires.iter_mut().find(|w| w.to == 3).unwrap().from = 4;
                g.wires.push(Wire {
                    from: 2,
                    from_pin: 0,
                    to: 4,
                    pin: 0,
                    inverted: false,
                    feedback: false,
                });
                let declarations = "VAR Enable:INT; Lamp:REAL; END_VAR";
                let native = xml(&d, declarations);
                let parsed = crate::plcopen_import::parse(&native).unwrap();
                std::fs::write(folder.join("convert-chain-native.xml"), &native).unwrap();
                std::fs::write(
                    folder.join("convert-chain-roundtrip.xml"),
                    xml(parsed[0].fbd.as_ref().unwrap(), declarations),
                )
                .unwrap();
                // Converted values participate in the normal overload propagation.
                let g = &mut d.networks[0].graph;
                let mut comparison = g.blocks.iter().find(|b| b.id == 4).unwrap().clone();
                comparison.id = 5;
                comparison.kind = BlockKind::Gt;
                comparison.signal_type = SignalType::Real;
                g.blocks.push(comparison);
                g.blocks.iter_mut().find(|b| b.id == 3).unwrap().signal_type = SignalType::Bool;
                g.wires.iter_mut().find(|w| w.to == 3).unwrap().from = 5;
                for pin in [0, 1] {
                    g.wires.push(Wire {
                        from: 4,
                        from_pin: 0,
                        to: 5,
                        pin,
                        inverted: false,
                        feedback: false,
                    });
                }
                let parsed =
                    crate::plcopen_import::parse(&xml(&d, "VAR Enable:INT; Lamp:BOOL; END_VAR"))
                        .unwrap();
                assert_eq!(
                    parsed[0].fbd.as_ref().unwrap().networks[0]
                        .graph
                        .blocks
                        .iter()
                        .find(|b| b.kind == BlockKind::Gt)
                        .unwrap()
                        .signal_type,
                    SignalType::Real
                );
            }
        }
        for operation in [
            BlockKind::IntToBool,
            BlockKind::DintToInt,
            BlockKind::RealToInt,
            BlockKind::RealToDint,
        ] {
            let (source, target) = operation.conversion_types().unwrap();
            let mut d = fixture(BlockKind::Not, false);
            for b in &mut d.networks[0].graph.blocks {
                b.signal_type = if b.kind == BlockKind::Output {
                    target
                } else {
                    source
                };
                if b.id == 2 {
                    b.kind = operation;
                }
            }
            assert!(crate::plcopen_fbd::body(
                &d,
                "P",
                &format!(
                    "VAR Enable:{}; Lamp:{}; END_VAR",
                    source.name(),
                    target.name()
                )
            )
            .is_err());
        }
    }
    #[test]
    fn real_arithmetic_preserves_operand_order_types_and_guarded_integer_rejection() {
        use crate::fbd_types::SignalType;
        const DECL: &str = "VAR Left,Right,Third,Lamp:REAL; END_VAR";
        fn xml(d: &Document) -> String {
            let body = crate::plcopen_fbd::body(d, "Arithmetic", DECL).unwrap();
            crate::plcopen::export_graphical(
                &format!("PROGRAM Arithmetic {DECL} END_PROGRAM"),
                "2026-11-09T12:00:00Z",
                "Arithmetic",
                &body,
            )
            .unwrap()
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        let inputs = regex::Regex::new(r"(?s)<inputVariables>(.*?)</inputVariables>").unwrap();
        let vars = regex::Regex::new(r"(?s)<variable .*?</variable>").unwrap();
        for operation in [BlockKind::Add, BlockKind::Sub, BlockKind::Mul] {
            let mut d = fixture(BlockKind::And, false);
            let g = &mut d.networks[0].graph;
            for b in &mut g.blocks {
                b.signal_type = SignalType::Real;
                if b.id == 1 {
                    b.binding = "Left".into();
                }
                if b.id == 2 {
                    b.kind = operation;
                    b.input_count = 3;
                }
            }
            if operation != BlockKind::Sub {
                let mut third = g.blocks[0].clone();
                third.id = 6;
                third.binding = "Third".into();
                third.y += 350.;
                g.blocks.push(third);
                g.wires.push(Wire {
                    from: 6,
                    from_pin: 0,
                    to: 2,
                    pin: 2,
                    inverted: false,
                    feedback: false,
                });
            }
            let native = xml(&d);
            let parsed = crate::plcopen_import::parse(&native).unwrap();
            let imported = parsed[0].fbd.as_ref().unwrap();
            let block = imported.networks[0]
                .graph
                .blocks
                .iter()
                .find(|b| b.kind == operation)
                .unwrap();
            assert_eq!(block.signal_type, SignalType::Real);
            assert_eq!(
                block.inputs(),
                if operation == BlockKind::Sub { 2 } else { 3 }
            );
            let again = xml(imported);
            assert!(crate::plcopen_import::parse(&again).is_ok());
            let prefix = format!("arithmetic-{}", operation.id());
            std::fs::write(folder.join(format!("{prefix}-native.xml")), &native).unwrap();
            std::fs::write(folder.join(format!("{prefix}-roundtrip.xml")), again).unwrap();
            let content = inputs.captures(&native).unwrap();
            let reversed = vars
                .find_iter(&content[1])
                .map(|m| m.as_str())
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<String>();
            let shuffled = inputs
                .replace(
                    &native,
                    format!("<inputVariables>{reversed}</inputVariables>"),
                )
                .into_owned();
            let reordered = crate::plcopen_import::parse(&shuffled).unwrap();
            assert_eq!(
                crate::fbd_compile::with_declarations(imported, "P", DECL).unwrap(),
                crate::fbd_compile::with_declarations(
                    reordered[0].fbd.as_ref().unwrap(),
                    "P",
                    DECL
                )
                .unwrap()
            );
            std::fs::write(folder.join(format!("{prefix}-shuffled.xml")), &shuffled).unwrap();
            for broken in [
                native.replace("<REAL/>", "<INT/>"),
                native.replace("<REAL/>", "<DINT/>"),
                native.replace(
                    "formalParameter=\"IN1\" negated=\"false\"",
                    "formalParameter=\"IN1\" negated=\"true\"",
                ),
                native.replace("formalParameter=\"IN1\"", "formalParameter=\"IN01\""),
                native.replace("formalParameter=\"IN1\"", "formalParameter=\"IN2\""),
            ] {
                assert!(crate::plcopen_import::parse(&broken).is_err());
            }
            for kind in [SignalType::Int, SignalType::Dint] {
                let mut integer = d.clone();
                for b in &mut integer.networks[0].graph.blocks {
                    b.signal_type = kind;
                }
                assert!(crate::plcopen_fbd::body(
                    &integer,
                    "P",
                    &format!("VAR Left,Right,Third,Lamp:{}; END_VAR", kind.name())
                )
                .is_err());
            }
            if operation != BlockKind::Sub {
                for count in [2, 16] {
                    let mut boundary = d.clone();
                    let g = &mut boundary.networks[0].graph;
                    g.blocks.iter_mut().find(|b| b.id == 2).unwrap().input_count = count;
                    if count == 2 {
                        g.blocks.retain(|b| b.id != 6);
                        g.wires.retain(|w| w.from != 6);
                    } else {
                        for pin in 3..count {
                            g.wires.push(Wire {
                                from: 1,
                                from_pin: 0,
                                to: 2,
                                pin,
                                inverted: false,
                                feedback: false,
                            });
                        }
                    }
                    let parsed = crate::plcopen_import::parse(&xml(&boundary)).unwrap();
                    assert_eq!(
                        parsed[0].fbd.as_ref().unwrap().networks[0]
                            .graph
                            .blocks
                            .iter()
                            .find(|b| b.kind == operation)
                            .unwrap()
                            .inputs(),
                        count
                    );
                }
            }
        }
    }
    fn exported(d: &Document) -> String {
        let body = crate::plcopen_fbd::body(d, "ImportedLogic", DECL).unwrap();
        crate::plcopen::export_graphical(
            &format!("PROGRAM ImportedLogic {DECL} END_PROGRAM"),
            "2026-11-09T12:00:00Z",
            "ImportedLogic",
            &body,
        )
        .unwrap()
    }
    fn output(g: &Graph, a: bool, b: bool) -> bool {
        let mut g = g.clone();
        for block in &mut g.blocks {
            if block.kind == BlockKind::Input {
                block.value = if block.binding == "Enable" { a } else { b };
            }
        }
        let values = g.evaluate().unwrap();
        values[&g
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Output)
            .unwrap()
            .id]
    }
    #[test]
    fn native_bool_round_trip_preserves_truth_tables_connections_and_positions() {
        for kind in [
            BlockKind::Not,
            BlockKind::And,
            BlockKind::Or,
            BlockKind::Xor,
            BlockKind::Nand,
            BlockKind::Nor,
        ] {
            for inverted in [false, true] {
                let original = fixture(kind, inverted);
                let xml = exported(&original);
                let imported = crate::plcopen_import::parse(&xml).unwrap();
                let imported = &imported[0];
                assert_eq!(imported.language, crate::objects::Language::Fbd);
                let document = imported.fbd.as_ref().unwrap();
                let graph = &document.networks[0].graph;
                assert_eq!(graph.blocks.len(), original.networks[0].graph.blocks.len());
                assert_eq!(graph.wires.len(), original.networks[0].graph.wires.len());
                let gate = graph.blocks.iter().find(|b| b.kind == kind).unwrap();
                assert_eq!(gate.comment, "Logic & <note>");
                assert_eq!(gate.x, 280.);
                assert_eq!(gate.y, 60.);
                for a in [false, true] {
                    for b in [false, true] {
                        assert_eq!(
                            output(graph, a, b),
                            output(&original.networks[0].graph, a, b),
                            "{kind:?} {inverted} {a} {b}"
                        );
                    }
                }
                let second = crate::plcopen_import::parse(&exported(document)).unwrap();
                assert_eq!(second[0].language, crate::objects::Language::Fbd);
                let second_graph = &second[0].fbd.as_ref().unwrap().networks[0].graph;
                assert_eq!(
                    graph.blocks.iter().map(|b| (b.x, b.y)).collect::<Vec<_>>(),
                    second_graph
                        .blocks
                        .iter()
                        .map(|b| (b.x, b.y))
                        .collect::<Vec<_>>()
                );
            }
        }
    }
    #[test]
    fn native_import_rejects_unsupported_or_ambiguous_semantics() {
        let xml = exported(&fixture(BlockKind::Not, false));
        for broken in [
            xml.replace("refLocalId=\"2\"", "refLocalId=\"999\""),
            xml.replace("executionOrderId=\"2\"", "executionOrderId=\"1\""),
            xml.replace("executionOrderId=\"1\"", "executionOrderId=\"99\""),
            xml.replace("typeName=\"NOT\"", "typeName=\"TON\""),
            xml.replace(
                "<expression>Enable</expression>",
                "<expression>Enable OR Right</expression>",
            ),
            xml.replace(
                "<expression>Enable</expression>",
                "<expression></expression>",
            ),
            xml.replace("x=\"280\"", "x=\"9000\""),
            xml.replace("formalParameter=\"OUT\"", "formalParameter=\"Q\""),
            xml.replacen("<scaling x=\"1\"", "<scaling x=\"2\"", 1),
            xml.replace(
                "formalParameter=\"IN\" negated=\"false\"",
                "formalParameter=\"IN\" edge=\"rising\" negated=\"false\"",
            ),
        ] {
            assert!(crate::plcopen_import::parse(&broken).is_err());
        }
    }
    #[test]
    fn network_notes_and_cross_network_execution_are_retained() {
        let mut d = fixture(BlockKind::Not, false);
        d.networks[0].name = "First".into();
        let mut second = d.networks[0].clone();
        second.id = 2;
        second.name = "Second".into();
        second.graph.blocks[0].binding = "Lamp".into();
        second.graph.blocks[2].binding = "Right".into();
        d.networks.push(second);
        let imported = crate::plcopen_import::parse(&exported(&d)).unwrap();
        let p = &imported[0];
        let document = p.fbd.as_ref().unwrap();
        assert_eq!(document.networks.len(), 1);
        assert!(document.networks[0].comment.contains("First"));
        assert!(document.networks[0].comment.contains("Second"));
        let source =
            crate::fbd_compile::with_declarations(document, "ImportedLogic", DECL).unwrap();
        assert!(source.find("Lamp :=").unwrap() < source.rfind("Right :=").unwrap());
    }
    #[test]
    fn plcopen_zero_local_id_preserves_graph_and_validation() {
        let xml = exported(&fixture(BlockKind::Not, false));
        let referenced = regex::Regex::new(r#"refLocalId="([0-9]+)""#).unwrap();
        let producer = &referenced.captures(&xml).unwrap()[1];
        let zero = xml
            .replace(&format!("localId=\"{producer}\""), "localId=\"0\"")
            .replace(&format!("refLocalId=\"{producer}\""), "refLocalId=\"0\"");
        let locals = regex::Regex::new(r#" localId="([0-9]+)""#).unwrap();
        let other = locals.captures_iter(&zero).find(|c| &c[1] != "0").unwrap();
        assert_ne!(xml, zero);
        let expected = crate::plcopen_import::parse(&xml).unwrap();
        let imported = crate::plcopen_import::parse(&zero).unwrap();
        assert_eq!(imported[0].fbd, expected[0].fbd);
        for broken in [
            zero.replace("executionOrderId=\"1\"", "executionOrderId=\"0\""),
            zero.replace(&format!("localId=\"{}\"", &other[1]), "localId=\"0\""),
            zero.replace("refLocalId=\"0\"", "refLocalId=\"999\""),
        ] {
            assert!(crate::plcopen_import::parse(&broken).is_err());
        }
    }
    #[test]
    fn typed_bool_constants_preserve_truth_and_round_trip() {
        let xml = exported(&fixture(BlockKind::Not, false));
        for (literal, value) in [
            ("BOOL#TRUE", true),
            ("bool#false", false),
            ("BOOL#1", true),
            ("BOOL#0", false),
        ] {
            let typed = xml.replace(
                "<expression>Enable</expression>",
                &format!("<expression>{literal}</expression>"),
            );
            let imported = crate::plcopen_import::parse(&typed).unwrap();
            let document = imported[0].fbd.as_ref().unwrap();
            let block = document.networks[0]
                .graph
                .blocks
                .iter()
                .find(|b| b.kind == BlockKind::Input)
                .unwrap();
            assert!(block.binding.is_empty());
            assert_eq!(block.value, value);
            assert_eq!(block.signal_type, crate::fbd_types::SignalType::Bool);
            let again = crate::plcopen_import::parse(&exported(document)).unwrap();
            assert_eq!(
                again[0].fbd.as_ref().unwrap().networks[0].graph,
                document.networks[0].graph
            );
        }
        for literal in [
            "BOOL#2",
            "BOOL#-1",
            "BOOL#",
            "BOOL#TRUE OR Enable",
            "BOOL#16#1",
        ] {
            assert!(crate::plcopen_import::parse(&xml.replace(
                "<expression>Enable</expression>",
                &format!("<expression>{literal}</expression>")
            ))
            .is_err());
        }
    }

    #[test]
    fn typed_int_constants_preserve_bounds_and_reject_type_mismatch() {
        use crate::fbd_types::SignalType;
        let mut document = fixture(BlockKind::Gt, false);
        for b in &mut document.networks[0].graph.blocks {
            if b.kind != BlockKind::Output {
                b.signal_type = SignalType::Int;
            }
        }
        let declarations = "VAR Enable,Right:INT; Lamp:BOOL; END_VAR";
        let body = crate::plcopen_fbd::body(&document, "ImportedLogic", declarations).unwrap();
        let xml = crate::plcopen::export_graphical(
            &format!("PROGRAM ImportedLogic {declarations} END_PROGRAM"),
            "2026-11-09T12:00:00Z",
            "ImportedLogic",
            &body,
        )
        .unwrap();
        for literal in ["INT#-32768", "INT#32767", "int#+15", "INT#0"] {
            let typed = xml.replace(
                "<expression>Enable</expression>",
                &format!("<expression>{literal}</expression>"),
            );
            let imported = crate::plcopen_import::parse(&typed).unwrap();
            let d = imported[0].fbd.as_ref().unwrap();
            let block = d.networks[0]
                .graph
                .blocks
                .iter()
                .find(|b| b.kind == BlockKind::Input && b.binding.is_empty())
                .unwrap();
            assert_eq!(block.int_value, literal[4..].parse::<i16>().unwrap());
            assert_eq!(block.signal_type, SignalType::Int);
            let again_body = crate::plcopen_fbd::body(d, "ImportedLogic", declarations).unwrap();
            let again_xml = crate::plcopen::export_graphical(
                &format!("PROGRAM ImportedLogic {declarations} END_PROGRAM"),
                "2026-11-09T12:00:00Z",
                "ImportedLogic",
                &again_body,
            )
            .unwrap();
            assert_eq!(
                crate::plcopen_import::parse(&again_xml).unwrap()[0]
                    .fbd
                    .as_ref()
                    .unwrap()
                    .networks[0]
                    .graph,
                d.networks[0].graph
            );
        }
        for literal in [
            "INT#32768",
            "INT#-32769",
            "INT#1.5",
            "INT#",
            "INT#2+3",
            "BOOL#TRUE",
        ] {
            assert!(crate::plcopen_import::parse(&xml.replace(
                "<expression>Enable</expression>",
                &format!("<expression>{literal}</expression>")
            ))
            .is_err());
        }
    }
    #[test]
    fn standard_fbd_pin_names_are_case_insensitive_without_relaxing_identity() {
        for kind in [
            BlockKind::Not,
            BlockKind::And,
            BlockKind::Or,
            BlockKind::Xor,
            BlockKind::Nand,
            BlockKind::Nor,
        ] {
            let xml = exported(&fixture(kind, false));
            let attributes =
                regex::Regex::new(r#"(formalParameter|typeName)="([A-Z0-9_]+)""#).unwrap();
            let lower = attributes
                .replace_all(&xml, |caps: &regex::Captures| {
                    format!("{}=\"{}\"", &caps[1], caps[2].to_ascii_lowercase())
                })
                .into_owned();
            let expected = crate::plcopen_import::parse(&xml).unwrap();
            let imported = crate::plcopen_import::parse(&lower).unwrap();
            assert_eq!(imported[0].fbd, expected[0].fbd);
            assert!(crate::plcopen_import::parse(
                &lower.replace("formalParameter=\"out\"", "formalParameter=\"q\"")
            )
            .is_err());
            if kind != BlockKind::Not {
                assert!(crate::plcopen_import::parse(
                    &lower.replace("formalParameter=\"in2\"", "formalParameter=\"IN1\"")
                )
                .is_err());
            }
        }
    }
    #[test]
    fn negated_bool_input_preserves_fanout_and_composes_with_consumer_polarity() {
        for consumer_inverted in [false, true] {
            let mut d = fixture(BlockKind::And, consumer_inverted);
            // Both pins share the same source, with different consumer polarities.
            d.networks[0]
                .graph
                .wires
                .iter_mut()
                .find(|w| w.to == 2 && w.pin == 1)
                .unwrap()
                .from = 1;
            let xml = exported(&d);
            let element = regex::Regex::new(r#"(<inVariable [^>]*)(><position[^<]*/><connectionPointOut>.*?<expression>Enable</expression>)"#).unwrap();
            let negated = element.replace(&xml, "$1 negated=\"true\"$2").into_owned();
            assert_ne!(xml, negated);
            let imported = crate::plcopen_import::parse(&negated).unwrap();
            let graph = &imported[0].fbd.as_ref().unwrap().networks[0].graph;
            for a in [false, true] {
                for b in [false, true] {
                    assert_eq!(output(graph, a, b), output(&d.networks[0].graph, !a, b));
                }
            }
            let again =
                crate::plcopen_import::parse(&exported(imported[0].fbd.as_ref().unwrap())).unwrap();
            assert_eq!(again[0].fbd.as_ref().unwrap().networks[0].graph, *graph);
        }
    }
    #[test]
    fn standard_sr_rs_import_preserves_dominance_and_multiscan_state() {
        for (kind, set_pin, reset_pin) in [(BlockKind::Sr, "S1", "R"), (BlockKind::Rs, "S", "R1")] {
            let xml = exported(&fixture(BlockKind::And, false))
                .replace("typeName=\"AND\"", &format!("typeName=\"{}\" instanceName=\"Latch\"", kind.label()))
                .replace("formalParameter=\"IN1\"", &format!("formalParameter=\"{set_pin}\""))
                .replace("formalParameter=\"IN2\"", &format!("formalParameter=\"{reset_pin}\""))
                .replace("formalParameter=\"OUT\"", "formalParameter=\"Q1\"")
                .replace("<localVars>", &format!("<localVars><variable name=\"Latch\"><type><derived name=\"{}\"/></type></variable>",kind.label()));
            let imported = crate::plcopen_import::parse(&xml).unwrap();
            let document = imported[0].fbd.as_ref().unwrap();
            let original = &document.networks[0].graph;
            let native =
                crate::plcopen_fbd::body(document, "ImportedLogic", &imported[0].declarations)
                    .unwrap();
            let again_xml = crate::plcopen::export_graphical(
                &format!(
                    "PROGRAM ImportedLogic {} END_PROGRAM",
                    imported[0].declarations
                ),
                "2026-11-09T12:00:00Z",
                "ImportedLogic",
                &native,
            )
            .unwrap();
            let again = crate::plcopen_import::parse(&again_xml).unwrap();
            assert_eq!(again[0].fbd.as_ref().unwrap().networks[0].graph, *original);
            let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("target/plcopen-stateful-tests");
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(format!("{}.xml", kind.id())), &again_xml).unwrap();
            let repeat_native = crate::plcopen_fbd::body(
                again[0].fbd.as_ref().unwrap(),
                "ImportedLogic",
                &again[0].declarations,
            )
            .unwrap();
            let repeat = crate::plcopen::export_graphical(
                &format!(
                    "PROGRAM ImportedLogic {} END_PROGRAM",
                    again[0].declarations
                ),
                "2026-11-09T12:00:00Z",
                "ImportedLogic",
                &repeat_native,
            )
            .unwrap();
            assert_eq!(
                repeat.matches("<derived name=").count(),
                again_xml.matches("<derived name=").count()
            );
            let latch = original.blocks.iter().find(|b| b.kind == kind).unwrap().id;
            let output_id = original
                .blocks
                .iter()
                .find(|b| b.kind == BlockKind::Output)
                .unwrap()
                .id;
            for sequence in 0..256 {
                let mut graph = original.clone();
                let mut state = false;
                for scan in 0..4 {
                    let set = sequence & (1 << (scan * 2)) != 0;
                    let reset = sequence & (1 << (scan * 2 + 1)) != 0;
                    for block in &mut graph.blocks {
                        if block.id == latch {
                            block.value = state;
                        }
                        if block.kind == BlockKind::Input {
                            block.value = if block.binding == "Enable" {
                                set
                            } else {
                                reset
                            };
                        }
                    }
                    state = if kind == BlockKind::Sr {
                        set || (state && !reset)
                    } else {
                        (state || set) && !reset
                    };
                    assert_eq!(graph.evaluate().unwrap()[&output_id], state);
                }
            }
            for broken in [
                xml.replace("instanceName=\"Latch\"", "instanceName=\"Missing\""),
                xml.replace("<dataTypes></dataTypes>", "<dataTypes><dataType name=\"SR\"><baseType><BOOL/></baseType></dataType></dataTypes>"),
                xml.replace("<localVars>", "<externalVars>").replace("</localVars>", "</externalVars>"),
                xml.replace("</type></variable><variable name=\"Enable\"", "</type><initialValue><structValue><value member=\"Q1\"><simpleValue value=\"TRUE\"/></value></structValue></initialValue></variable><variable name=\"Enable\""),
                xml.replace("formalParameter=\"Q1\"", "formalParameter=\"OUT\""),
                xml.replace(
                    &format!("formalParameter=\"{reset_pin}\""),
                    &format!("formalParameter=\"{set_pin}\""),
                ),
                xml.replace(&format!("<derived name=\"{}\"/>", kind.label()), "<BOOL/>"),
            ] {
                assert!(crate::plcopen_import::parse(&broken).is_err());
            }
        }
    }
    #[test]
    fn native_latches_across_networks_preserve_current_scan_dependencies() {
        let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-stateful-tests");std::fs::create_dir_all(&folder).unwrap();
        for (first,second,label) in [(BlockKind::Sr,BlockKind::Rs,"sr-rs-cascade"),(BlockKind::Rs,BlockKind::Sr,"rs-sr-cascade")] {
            let mut d=fixture(first,false);
            let mut other=d.networks[0].clone();other.id=2;
            other.graph.blocks[0].binding="Lamp".into();
            other.graph.blocks[1].kind=second;
            other.graph.blocks[2].binding="Right".into();
            d.networks.push(other);
            let xml=exported(&d);let imported=crate::plcopen_import::parse(&xml).unwrap();
            let model=imported[0].fbd.as_ref().unwrap();
            assert_eq!(model.networks[0].graph.blocks.iter().filter(|b|matches!(b.kind,BlockKind::Sr|BlockKind::Rs)).count(),2);
            std::fs::write(folder.join(format!("{label}.xml")),&xml).unwrap();
            std::fs::write(folder.join(format!("{label}-import-st.xml")),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
            let again=crate::plcopen_fbd::body(model,"ImportedLogic",&imported[0].declarations).unwrap();
            let again=crate::plcopen::export_graphical(&format!("PROGRAM ImportedLogic {} END_PROGRAM",imported[0].declarations),"2026-11-10T12:00:00Z","ImportedLogic",&again).unwrap();
            assert_eq!(crate::plcopen_import::parse(&again).unwrap()[0].fbd.as_ref().unwrap().networks[0].graph,model.networks[0].graph);
        }
    }
    #[test]
    fn native_latch_export_allocates_independent_instances_and_rejects_conflicts() {
        let mut d = fixture(BlockKind::Sr, false);
        let mut other = d.networks[0].clone();
        other.id = 2;
        other.graph.blocks[1].kind = BlockKind::Rs;
        other.graph.blocks[2].binding = "Right".into();
        d.networks.push(other);
        let xml = exported(&d);
        let parsed = crate::plcopen_import::parse(&xml).unwrap();
        let names = regex::Regex::new(r#"instanceName="([^"]+)""#).unwrap();
        let instances: Vec<_> = names.captures_iter(&xml).map(|c| c[1].to_owned()).collect();
        assert_eq!(instances.len(), 2);
        assert_ne!(instances[0], instances[1]);
        assert_eq!(
            parsed[0].fbd.as_ref().unwrap().networks[0]
                .graph
                .blocks
                .iter()
                .filter(|b| matches!(
                    b.kind,
                    BlockKind::Sr
                        | BlockKind::Rs
                        | BlockKind::Rising
                        | BlockKind::Ton
                        | BlockKind::Tof
                        | BlockKind::Tp
                ))
                .count(),
            2
        );
        let collision = format!("VAR {}:BOOL; Enable,Right,Lamp:BOOL; END_VAR", instances[0]);
        let native = crate::plcopen_fbd::body(&d, "ImportedLogic", DECL).unwrap();
        assert!(crate::plcopen::export_graphical(
            &format!("PROGRAM ImportedLogic {collision} END_PROGRAM"),
            "2026-11-09T12:00:00Z",
            "ImportedLogic",
            &native
        )
        .is_err());
        let custom_source =
            format!("TYPE SR : BOOL; END_TYPE PROGRAM ImportedLogic {DECL} END_PROGRAM");
        assert!(crate::plcopen::export_graphical(
            &custom_source,
            "2026-11-09T12:00:00Z",
            "ImportedLogic",
            &native
        )
        .is_err());
        d.networks[0].graph.blocks[1].value = true;
        assert!(crate::plcopen_fbd::body(&d, "ImportedLogic", DECL).is_err());
    }
    #[test]
    fn rising_edge_fbd_round_trip_preserves_instance_and_clock_mapping() {
        let mut document = fixture(BlockKind::Not, false);
        document.networks[0].graph.blocks[1].kind = BlockKind::Rising;
        let xml = exported(&document);
        assert!(xml.contains("typeName=\"R_TRIG\""));
        assert!(xml.contains("formalParameter=\"CLK\""));
        let imported = crate::plcopen_import::parse(&xml).unwrap();
        let doc = imported[0].fbd.as_ref().unwrap();
        assert_eq!(
            doc.networks[0]
                .graph
                .blocks
                .iter()
                .filter(|b| b.kind == BlockKind::Rising)
                .count(),
            1
        );
        let native =
            crate::plcopen_fbd::body(doc, "ImportedLogic", &imported[0].declarations).unwrap();
        let again = crate::plcopen::export_graphical(
            &format!(
                "PROGRAM ImportedLogic {} END_PROGRAM",
                imported[0].declarations
            ),
            "2026-11-09T12:00:00Z",
            "ImportedLogic",
            &native,
        )
        .unwrap();
        assert_eq!(
            crate::plcopen_import::parse(&again).unwrap()[0]
                .fbd
                .as_ref()
                .unwrap()
                .networks[0]
                .graph,
            doc.networks[0].graph
        );
        for bad in [
            xml.replace("formalParameter=\"CLK\"", "formalParameter=\"IN\""),
            xml.replace("formalParameter=\"Q\"", "formalParameter=\"Q1\""),
            // A renamed type with the old R_TRIG declaration is still rejected.
            xml.replace("typeName=\"R_TRIG\"", "typeName=\"F_TRIG\""),
            xml.replace("<derived name=\"R_TRIG\"/>", "<derived name=\"SR\"/>"),
        ] {
            assert!(crate::plcopen_import::parse(&bad).is_err());
        }
        let folder =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-stateful-tests");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("rising.xml"), xml).unwrap();
    }
    #[test]
    fn timer_export_preserves_standard_pins_time_constants_and_instance_types() {
        let folder =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-timer-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for kind in [BlockKind::Ton, BlockKind::Tof, BlockKind::Tp] {
            for milliseconds in [0, 1, 1500, 86_400_000] {
                let mut d = fixture(BlockKind::Not, false);
                d.networks[0].graph.blocks[1].kind = kind;
                d.networks[0].graph.blocks[1].delay_ms = milliseconds;
                if milliseconds == 0 {
                    let body = crate::plcopen_fbd::body(&d, "ImportedLogic", DECL).unwrap();
                    assert!(body.contains("typeName=\"SEL\""));
                    assert!(!body.contains(&format!("typeName=\"{}\"", kind.label())));
                    continue;
                }
                let xml = exported(&d);
                assert!(xml.contains(&format!("<expression>T#{milliseconds}ms</expression>")));
                assert!(xml.contains(&format!("<derived name=\"{}\"/>", kind.label())));
                assert!(xml.contains("formalParameter=\"PT\""));
                assert!(xml.contains("formalParameter=\"Q\""));
                let tree = crate::plcopen_import::tree(&xml).unwrap();
                let fbd = tree
                    .one("types")
                    .unwrap()
                    .one("pous")
                    .unwrap()
                    .one("pou")
                    .unwrap()
                    .one("body")
                    .unwrap()
                    .one("FBD")
                    .unwrap();
                let mut ids = BTreeSet::new();
                for n in &fbd.children {
                    assert!(ids.insert(n.attr("localId").unwrap()));
                }
                let imported = crate::plcopen_import::parse(&xml).unwrap();
                let doc = imported[0].fbd.as_ref().unwrap();
                let block = doc.networks[0]
                    .graph
                    .blocks
                    .iter()
                    .find(|b| b.kind == kind)
                    .unwrap();
                assert_eq!(block.delay_ms, milliseconds);
                assert_eq!(doc.networks[0].graph.blocks.len(), 3);
                let native =
                    crate::plcopen_fbd::body(doc, "ImportedLogic", &imported[0].declarations)
                        .unwrap();
                let again = crate::plcopen::export_graphical(
                    &format!(
                        "PROGRAM ImportedLogic {} END_PROGRAM",
                        imported[0].declarations
                    ),
                    "2026-11-09T12:00:00Z",
                    "ImportedLogic",
                    &native,
                )
                .unwrap();
                assert_eq!(
                    crate::plcopen_import::parse(&again).unwrap()[0]
                        .fbd
                        .as_ref()
                        .unwrap()
                        .networks[0]
                        .graph,
                    doc.networks[0].graph
                );
                if milliseconds == 1500 {
                    std::fs::write(folder.join(format!("{}.xml", kind.id())), xml).unwrap();
                }
            }
        }
    }
    #[test]
    fn dynamic_pt_can_preserve_another_timers_time_output() {
        let mut d=crate::fbd_compile::dynamic_timer_fixture(BlockKind::Ton);let g=&mut d.networks[0].graph;let producer=g.blocks.iter_mut().find(|b|b.id==4).unwrap();producer.kind=BlockKind::Tof;producer.signal_type=crate::fbd_types::SignalType::Bool;producer.binding.clear();producer.delay_ms=1500;g.wires.iter_mut().find(|w|w.to==2&&w.pin==1).unwrap().from_pin=1;g.wires.push(Wire {from:1,from_pin:0,to:4,pin:0,feedback:false,inverted:false});
        let decl="VAR Enable,Lamp:BOOL; Delay,Elapsed:TIME; END_VAR";let body=crate::plcopen_fbd::body(&d,"DynamicTimer",decl).unwrap();let xml=crate::plcopen::export_graphical(&format!("PROGRAM DynamicTimer {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","DynamicTimer",&body).unwrap();assert_eq!(crate::plcopen_import::parse(&xml).err().unwrap(),crate::plcopen_import::TIMER_SOURCE_REQUIRED);
        let imported=crate::plcopen_import::parse_with_profiles(&xml,None,Some(crate::plcopen_import::TimerSource::Strucpp070)).unwrap();let graph=&imported[0].fbd.as_ref().unwrap().networks[0].graph;let producer=graph.blocks.iter().find(|b|b.kind==BlockKind::Tof).unwrap();let timer=graph.blocks.iter().find(|b|b.kind==BlockKind::Ton).unwrap();assert!(graph.wires.iter().any(|w|w.from==producer.id&&w.from_pin==1&&w.to==timer.id&&w.pin==1));
    }
    #[test]
    fn native_dynamic_pt_requires_profile_and_preserves_zero_and_named_time_inputs() {
        use crate::plcopen_import::{parse_with_profiles,TimerSource,TIMER_SOURCE_REQUIRED};
        let decl="VAR Enable,Lamp:BOOL; Delay,Elapsed:TIME; END_VAR";let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-dynamic-pt-tests");std::fs::create_dir_all(&folder).unwrap();
        for kind in [BlockKind::Ton,BlockKind::Tof,BlockKind::Tp] {for zero in [false,true] {
            let mut d=crate::fbd_compile::dynamic_timer_fixture(kind);if zero {d.networks[0].graph.wires.retain(|w|!(w.to==2&&w.pin==1));}
            let body=crate::plcopen_fbd::body(&d,"DynamicTimer",decl).unwrap();let xml=crate::plcopen::export_graphical(&format!("PROGRAM DynamicTimer {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","DynamicTimer",&body).unwrap();let xml=if zero {xml.replace("T#1500ms","T#0ms")}else{xml};
            assert_eq!(crate::plcopen_import::parse(&xml).err().unwrap(),TIMER_SOURCE_REQUIRED);
            let imported=parse_with_profiles(&xml,None,Some(TimerSource::Strucpp070)).unwrap();let model=imported[0].fbd.as_ref().unwrap();let graph=&model.networks[0].graph;let timer=graph.blocks.iter().find(|b|b.kind==kind).unwrap();assert!(graph.wires.iter().any(|w|w.to==timer.id&&w.pin==1));assert!(model.networks[0].comment.contains("Timer source profile:"));assert_eq!(imported[0].source.matches("_Instance(IN :=").count(),1);
            let again=crate::plcopen_fbd::body(model,"DynamicTimer",&imported[0].declarations).unwrap();let again=crate::plcopen::export_graphical(&format!("PROGRAM DynamicTimer {} END_PROGRAM",imported[0].declarations),"2026-11-10T12:00:00Z","DynamicTimer",&again).unwrap();let restored=parse_with_profiles(&again,None,Some(TimerSource::Strucpp070)).unwrap();assert_eq!(restored[0].fbd.as_ref().unwrap().networks[0].graph,*graph);assert!(crate::plcopen_import::parse(&again).is_err(),"Notes must not auto-approve a profile");
            for bad in [xml.replace("formalParameter=\"PT\"","formalParameter=\"PX\""),xml.replace("formalParameter=\"PT\" negated=\"false\"","formalParameter=\"PT\" negated=\"true\""),xml.replace("<localVars>","<localVars retain=\"true\">")] {assert_ne!(bad,xml);assert!(parse_with_profiles(&bad,None,Some(TimerSource::Strucpp070)).is_err());}
            if !zero {assert!(parse_with_profiles(&xml.replace("<expression>Delay</expression>","<expression>Enable</expression>"),None,Some(TimerSource::Strucpp070)).is_err());}
            let label=if zero {format!("{}-zero",kind.id())}else{kind.id().into()};std::fs::write(folder.join(format!("{label}-native.xml")),&xml).unwrap();std::fs::write(folder.join(format!("{label}-import-st.xml")),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
        }}
    }
    #[test]
    #[ignore = "requires pinned dynamic PT and raw-zero consumer resaves"]
    fn native_dynamic_pt_resaves_preserve_graph_and_declarations() {
        use crate::plcopen_import::{parse_with_profiles,TimerSource};let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        for kind in ["ton","tof","tp"] {for zero in ["","-zero"] {
            let name=format!("{kind}{zero}-native.xml");let before=parse_with_profiles(&std::fs::read_to_string(root.join("fbd-dynamic-pt-tests").join(&name)).unwrap(),None,Some(TimerSource::Strucpp070)).unwrap();let after=parse_with_profiles(&std::fs::read_to_string(root.join("fbd-dynamic-pt-beremiz").join(&name)).unwrap(),None,Some(TimerSource::Strucpp070)).unwrap();assert_eq!(before[0].fbd.as_ref().unwrap().networks[0].graph,after[0].fbd.as_ref().unwrap().networks[0].graph);assert_eq!(before[0].declarations,after[0].declarations);
        }}
    }
    #[test]
    fn raw_zero_time_timer_import_never_silently_selects_procerion_semantics() {
        for kind in [BlockKind::Ton,BlockKind::Tof,BlockKind::Tp] {
            let mut d=fixture(BlockKind::Not,false);d.networks[0].graph.blocks[1].kind=kind;d.networks[0].graph.blocks[1].delay_ms=1500;
            let xml=exported(&d);
            for literal in ["T#0ms","TIME#0s","t#0h"] {
                let raw=xml.replace("T#1500ms",literal);assert_ne!(raw,xml);
                let error=crate::plcopen_import::parse(&raw).err().expect("Raw zero-time timer must require an explicit source semantics contract");assert!(error.contains("zero-time"),"{error}");
            }
            d.networks[0].graph.blocks[1].delay_ms=0;let portable=exported(&d);assert!(!portable.contains(&format!("typeName=\"{}\"",kind.label())));assert!(crate::plcopen_import::parse(&portable).is_ok());
        }
    }
    #[test]
    fn timer_import_rejects_dynamic_invalid_or_repurposed_time_inputs() {
        let mut document = fixture(BlockKind::Not, false);
        document.networks[0].graph.blocks[1].kind = BlockKind::Ton;
        document.networks[0].graph.blocks[1].delay_ms = 1500;
        let xml = exported(&document);
        for literal in [
            "T#-1ms",
            "T#86400001ms",
            "T#1.5ms",
            "Delay",
            "REAL#1500",
            "T#ms",
            "T#4294967296ms",
            "T#1500ms OR TRUE",
        ] {
            let broken = xml.replace("T#1500ms", literal);
            assert!(crate::plcopen_import::parse(&broken).is_err(), "{literal}");
        }
        for literal in ["TIME#1500ms", "time#1500MS", "t#1500ms"] {
            let imported = crate::plcopen_import::parse(&xml.replace("T#1500ms", literal)).unwrap();
            assert_eq!(
                imported[0].fbd.as_ref().unwrap().networks[0]
                    .graph
                    .blocks
                    .iter()
                    .find(|b| b.kind == BlockKind::Ton)
                    .unwrap()
                    .delay_ms,
                1500
            );
        }
        let pt = regex::Regex::new(r#"formalParameter="PT".*?<connection refLocalId="([0-9]+)""#)
            .unwrap();
        let source = pt.captures(&xml).unwrap()[1].to_owned();
        let in_pin =
            regex::Regex::new(r#"(formalParameter="IN".*?<connection refLocalId=")[0-9]+""#)
                .unwrap();
        let shared = in_pin
            .replace(&xml, |c: &regex::Captures| format!("{}{}\"", &c[1], source))
            .into_owned();
        assert_ne!(shared, xml);
        for broken in [
            shared,
            xml.replace("formalParameter=\"PT\" negated=\"false\"","formalParameter=\"PT\" negated=\"true\""),
            xml.replace("formalParameter=\"PT\"","formalParameter=\"PX\""),
            xml.replace(&format!("refLocalId=\"{source}\""),"refLocalId=\"99999\""),
            xml.replace("<dataTypes></dataTypes>","<dataTypes><dataType name=\"TON\"><baseType><BOOL/></baseType></dataType></dataTypes>"),
        ] { assert!(crate::plcopen_import::parse(&broken).is_err()); }
    }

    #[test]
    #[ignore = "Run validate_plcopen_beremiz.py --timers first"]
    fn timer_consumer_resave_preserves_imported_graphs() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        let report: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(root.join("plcopen-timer-beremiz/report.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(report["commit"], "09bc6831d0d42fafc4c10c04c3678d57f12cb95b");
        let records = report["files"].as_array().unwrap();
        assert_eq!(records.len(), 3);
        for name in ["ton.xml", "tof.xml", "tp.xml"] {
            let input =
                std::fs::read_to_string(root.join("plcopen-timer-tests").join(name)).unwrap();
            let saved =
                std::fs::read_to_string(root.join("plcopen-timer-beremiz").join(name)).unwrap();
            let record = records.iter().find(|r| r["name"] == name).unwrap();
            use sha2::{Digest, Sha256};
            assert_eq!(
                record["input_sha256"],
                format!("{:x}", Sha256::digest(input.as_bytes()))
            );
            assert_eq!(
                record["output_sha256"],
                format!("{:x}", Sha256::digest(saved.as_bytes()))
            );
            let before = crate::plcopen_import::parse(&input).unwrap();
            let after = crate::plcopen_import::parse(&saved).unwrap();
            assert_eq!(before[0].fbd, after[0].fbd);
            assert_eq!(before[0].declarations, after[0].declarations);
        }
    }
    #[test]
    fn time_duration_components_are_exact_and_bounded() {
        for (literal, expected) in [
            ("T#1s", 1000),
            ("TIME#1.5s", 1500),
            ("t#1h30m", 5_400_000),
            ("T#1h_2m_3s_4ms", 3_723_004),
            ("T#0.001s", 1),
            ("T#0.5h", 1_800_000),
            ("T#1d", 86_400_000),
            ("T#24h0ms", 86_400_000),
            ("T#0ms", 0),
        ] {
            assert_eq!(
                duration_milliseconds(literal).unwrap(),
                expected,
                "{literal}"
            );
        }
        for literal in [
            "T#1.5ms",
            "T#0.000000001d",
            "T#0.0001s",
            "T#1m1h",
            "T#1s1s",
            "T#1d1ms",
            "T#25h",
            "T#1.5h1m",
            "T#1h_",
            "T#1h__1m",
            "T#-1s",
            "T#1e3ms",
            "T#18446744073709551616d",
            "T#",
            "T#1ms OR TRUE",
            "T#1s;",
            "T#1 s",
            "T#1_000ms",
        ] {
            assert!(duration_milliseconds(literal).is_err(), "{literal}");
        }
    }

    #[test]
    fn compound_time_import_preserves_timer_preset_on_reexport() {
        for kind in [BlockKind::Ton, BlockKind::Tof, BlockKind::Tp] {
            let mut d = fixture(BlockKind::Not, false);
            d.networks[0].graph.blocks[1].kind = kind;
            d.networks[0].graph.blocks[1].delay_ms = 1500;
            let xml = exported(&d);
            for (literal, expected) in [
                ("T#1.5s", 1500),
                ("TIME#1h30m", 5_400_000),
                ("T#0.001s", 1),
                ("T#1d", 86_400_000),
            ] {
                let imported =
                    crate::plcopen_import::parse(&xml.replace("T#1500ms", literal)).unwrap();
                let document = imported[0].fbd.as_ref().unwrap();
                assert_eq!(
                    document.networks[0]
                        .graph
                        .blocks
                        .iter()
                        .find(|b| b.kind == kind)
                        .unwrap()
                        .delay_ms,
                    expected
                );
                let native =
                    crate::plcopen_fbd::body(document, "ImportedLogic", &imported[0].declarations)
                        .unwrap();
                assert!(native.contains(&format!("T#{expected}ms")));
            }
        }
    }
    #[test]
    fn ctud_native_timer_and_numeric_consumers_preserve_wires_and_order() {
        use crate::fbd_types::SignalType;
        let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-ctud-chain-tests");std::fs::create_dir_all(&folder).unwrap();
        let decl="VAR Up,Down,Reset,Load,Upper,Lower,Lamp:BOOL; Count,Limit:INT; Adjusted:REAL; Elapsed:TIME; END_VAR";
        for selected in [0,1] {for kind in [BlockKind::Ton,BlockKind::Tof,BlockKind::Tp] {
            let mut d=crate::fbd_compile::ctud_fixture(false);let g=&mut d.networks[0].graph;
            let mut timer=g.blocks[1].clone();timer.id=10;timer.kind=kind;timer.name="Timer".into();timer.delay_ms=1500;timer.x=760.;timer.y=70.;
            let mut lamp=g.blocks[2].clone();lamp.id=11;lamp.name="Lamp".into();lamp.binding="Lamp".into();lamp.x=1000.;
            let mut elapsed=lamp.clone();elapsed.id=12;elapsed.name="Elapsed".into();elapsed.binding="Elapsed".into();elapsed.signal_type=SignalType::Time;elapsed.y=200.;
            let mut one=g.blocks[0].clone();one.id=13;one.name="One".into();one.binding.clear();one.signal_type=SignalType::Real;one.int_value=1;one.numeric_value="1.0".into();one.x=520.;one.y=400.;
            let mut add=timer.clone();add.id=14;add.kind=BlockKind::Add;add.name="Adjust".into();add.signal_type=SignalType::Real;add.y=400.;
            let mut adjusted=lamp.clone();adjusted.id=15;adjusted.name="Adjusted".into();adjusted.binding="Adjusted".into();adjusted.signal_type=SignalType::Real;adjusted.y=400.;
            let mut convert=add.clone();convert.id=16;convert.kind=BlockKind::IntToReal;convert.name="CountAsReal".into();convert.signal_type=SignalType::Int;convert.x=520.;convert.y=300.;
            g.blocks.extend([timer,lamp,elapsed,one,add,adjusted,convert]);
            for (from,from_pin,to,pin) in [(2,selected,10,0),(10,0,11,0),(10,1,12,0),(2,2,16,0),(16,0,14,0),(13,0,14,1),(14,0,15,0)] {g.wires.push(Wire {from,from_pin,to,pin,feedback:false,inverted:false});}
            let original=d.clone();let body=crate::plcopen_fbd::body(&d,"FbdChain",decl).unwrap();assert_eq!(d,original);
            let xml=crate::plcopen::export_graphical(&format!("PROGRAM FbdChain {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FbdChain",&body).unwrap();
            let imported=crate::plcopen_import::parse(&xml).unwrap();let model=imported[0].fbd.as_ref().unwrap();let graph=&model.networks[0].graph;
            let counter=graph.blocks.iter().find(|b|b.kind==BlockKind::Ctud).unwrap();let timer=graph.blocks.iter().find(|b|b.kind==kind).unwrap();let add=graph.blocks.iter().find(|b|b.kind==BlockKind::Add).unwrap();let convert=graph.blocks.iter().find(|b|b.kind==BlockKind::IntToReal).unwrap();
            assert!(graph.wires.iter().any(|w|w.from==counter.id&&w.from_pin==selected&&w.to==timer.id&&w.pin==0));
            assert!(graph.wires.iter().any(|w|w.from==counter.id&&w.from_pin==2&&w.to==convert.id&&w.pin==0));
            assert!(graph.wires.iter().any(|w|w.from==convert.id&&w.to==add.id&&w.pin==0));
            let again=crate::plcopen_fbd::body(model,"FbdChain",&imported[0].declarations).unwrap();let again=crate::plcopen::export_graphical(&format!("PROGRAM FbdChain {} END_PROGRAM",imported[0].declarations),"2026-11-10T12:00:00Z","FbdChain",&again).unwrap();assert_eq!(crate::plcopen_import::parse(&again).unwrap()[0].fbd.as_ref().unwrap().networks[0].graph,*graph);
            for (to,pin,wrong_output) in [(10,0,2),(16,0,1)] {let mut bad=d.clone();bad.networks[0].graph.wires.iter_mut().find(|w|w.to==to&&w.pin==pin).unwrap().from_pin=wrong_output;assert!(crate::plcopen_fbd::body(&bad,"FbdChain",decl).is_err());}
            let label=format!("{}-{}",if selected==0 {"qu"}else{"qd"},kind.id());
            std::fs::write(folder.join(format!("{label}.xml")),&xml).unwrap();
            std::fs::write(folder.join(format!("{label}-st.xml")),crate::plcopen::export(&crate::fbd_compile::with_declarations(&d,"FbdChain",decl).unwrap(),"2026-11-10T12:00:00Z").unwrap()).unwrap();
            std::fs::write(folder.join(format!("{label}-import-st.xml")),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
        }}
    }
    #[test]
    #[ignore = "requires pinned native FBD CTUD chain consumer resaves"]
    fn ctud_chain_consumer_resaves_preserve_graph_and_declarations() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        for output in ["qu","qd"] {for timer in ["ton","tof","tp"] {
            let name=format!("{output}-{timer}.xml");let before=crate::plcopen_import::parse(&std::fs::read_to_string(root.join("fbd-ctud-chain-tests").join(&name)).unwrap()).unwrap();let after=crate::plcopen_import::parse(&std::fs::read_to_string(root.join("fbd-ctud-chain-beremiz").join(&name)).unwrap()).unwrap();
            assert_eq!(before[0].fbd.as_ref().unwrap().networks[0].graph,after[0].fbd.as_ref().unwrap().networks[0].graph);assert_eq!(before[0].declarations,after[0].declarations);
        }}
    }
    #[test]
    fn ctud_native_preserves_all_pins_and_rejects_unmapped_semantics() {
        let decl="VAR Up,Down,Reset,Load,Upper,Lower:BOOL; Count,Limit:INT; END_VAR";
        let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-ctud-core-tests");std::fs::create_dir_all(&folder).unwrap();
        for dynamic in [false,true] {
            let d=crate::fbd_compile::ctud_fixture(dynamic);let body=crate::plcopen_fbd::body(&d,"FbdCounter",decl).unwrap();
            let xml=crate::plcopen::export_graphical(&format!("PROGRAM FbdCounter {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FbdCounter",&body).unwrap();
            for pin in ["CU","CD","R","LD","PV","QU","QD","CV"] {assert!(xml.contains(&format!("formalParameter=\"{pin}\"")));}
            let imported=crate::plcopen_import::parse(&xml).unwrap();let model=imported[0].fbd.as_ref().unwrap();let graph=&model.networks[0].graph;
            let counter=graph.blocks.iter().find(|b|b.kind==BlockKind::Ctud).unwrap();
            for (binding,pin) in [("Upper",0),("Lower",1),("Count",2)] {let output=graph.blocks.iter().find(|b|b.binding==binding).unwrap();assert!(graph.wires.iter().any(|w|w.from==counter.id&&w.from_pin==pin&&w.to==output.id));}
            assert_eq!(graph.wires.iter().any(|w|w.to==counter.id&&w.pin==4),dynamic);if !dynamic {assert_eq!(counter.preset,2);}
            let again=crate::plcopen_fbd::body(model,"FbdCounter",&imported[0].declarations).unwrap();
            let again=crate::plcopen::export_graphical(&format!("PROGRAM FbdCounter {} END_PROGRAM",imported[0].declarations),"2026-11-10T12:00:00Z","FbdCounter",&again).unwrap();
            assert_eq!(crate::plcopen_import::parse(&again).unwrap()[0].fbd.as_ref().unwrap().networks[0].graph,*graph);
            for bad in [xml.replace("formalParameter=\"CD\"","formalParameter=\"R\""),xml.replace("formalParameter=\"QD\"","formalParameter=\"Q\""),xml.replace("formalParameter=\"QU\" negated=\"false\"","formalParameter=\"QU\" negated=\"true\""),xml.replace("formalParameter=\"CV\" negated=\"false\"","formalParameter=\"CV\" hidden=\"true\""),xml.replace("formalParameter=\"LD\" negated=\"false\"","formalParameter=\"LD\" edge=\"rising\""),xml.replace("<expression>Count</expression>","<expression>Upper</expression>"),xml.replace("<localVars>","<localVars retain=\"true\">"),xml.replace("<derived name=\"CTUD\"/></type>","<derived name=\"CTUD\"/></type><initialValue><structValue><value member=\"CV\"><simpleValue value=\"1\"/></value></structValue></initialValue>"),xml.replace("<dataTypes></dataTypes>","<dataTypes><dataType name=\"CTUD\"><baseType><BOOL/></baseType></dataType></dataTypes>")] {
                assert_ne!(bad,xml,"Mutation must change fixture");assert!(crate::plcopen_import::parse(&bad).is_err(),"Unexpected accepted CTUD mutation: {bad}");
            }
            let label=if dynamic {"dynamic"}else{"fixed"};std::fs::write(folder.join(format!("{label}-native.xml")),&xml).unwrap();
            std::fs::write(folder.join(format!("{label}-import-st.xml")),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
        }
    }
    #[test]
    fn ctud_native_rejects_shared_instances_and_missing_output_identity() {
        let mut d=crate::fbd_compile::ctud_fixture(false);let mut next=d.networks[0].clone();next.id=2;next.name="Second".into();
        for b in &mut next.graph.blocks {if b.kind==BlockKind::Output {b.binding.push('2');}}
        d.networks.push(next);let decl="VAR Up,Down,Reset,Load,Upper,Lower,Upper2,Lower2:BOOL; Count,Count2,Limit:INT; END_VAR";
        let body=crate::plcopen_fbd::body(&d,"FbdCounter",decl).unwrap();let xml=crate::plcopen::export_graphical(&format!("PROGRAM FbdCounter {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FbdCounter",&body).unwrap();
        let imported=crate::plcopen_import::parse(&xml).unwrap();assert_eq!(imported[0].fbd.as_ref().unwrap().networks[0].graph.blocks.iter().filter(|b|b.kind==BlockKind::Ctud).count(),2);
        let instances:Vec<_>=xml.split("typeName=\"CTUD\" instanceName=\"").skip(1).map(|tail|tail.split('"').next().unwrap()).collect();assert_eq!(instances.len(),2);assert_ne!(instances[0],instances[1]);
        let bad=xml.replace(&format!("instanceName=\"{}\"",instances[1]),&format!("instanceName=\"{}\"",instances[0]));assert!(crate::plcopen_import::parse(&bad).err().unwrap().contains("Shared stateful instances"));
        let bad=xml.replace(" formalParameter=\"QU\"><position","><position");assert_ne!(bad,xml);assert!(crate::plcopen_import::parse(&bad).err().unwrap().contains("explicitly name"));
    }
    #[test]
    #[ignore = "requires pinned native FBD CTUD consumer resaves"]
    fn ctud_native_consumer_resaves_preserve_graph_and_declarations() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        for label in ["fixed","dynamic"] {
            let name=format!("{label}-native.xml");let before=crate::plcopen_import::parse(&std::fs::read_to_string(root.join("fbd-ctud-core-tests").join(&name)).unwrap()).unwrap();
            let after=crate::plcopen_import::parse(&std::fs::read_to_string(root.join("fbd-ctud-core-beremiz").join(&name)).unwrap()).unwrap();
            assert_eq!(before[0].fbd.as_ref().unwrap().networks[0].graph,after[0].fbd.as_ref().unwrap().networks[0].graph);assert_eq!(before[0].declarations,after[0].declarations);
        }
    }
    #[test]
    fn counter_export_preserves_presets_standard_pins_and_instances() {
        let folder =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-counter-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for kind in [BlockKind::Ctu, BlockKind::Ctd] {
            for preset in [0, 1, 10, 32767] {
                let mut d = fixture(BlockKind::And, false);
                d.networks[0].graph.blocks[1].kind = kind;
                d.networks[0].graph.blocks[1].preset = preset;
                let xml = exported(&d);
                assert!(xml.contains(&format!("INT#{preset}")));
                assert!(xml.contains(&format!("<derived name=\"{}\"/>", kind.label())));
                assert!(xml.contains(&format!("formalParameter=\"{}\"", kind.input_name(0))));
                assert!(xml.contains(&format!("formalParameter=\"{}\"", kind.input_name(1))));
                assert!(xml.contains("formalParameter=\"PV\""));
                assert!(xml.contains("formalParameter=\"Q\""));
                let imported = crate::plcopen_import::parse(&xml).unwrap();
                let document = imported[0].fbd.as_ref().unwrap();
                assert_eq!(document.networks[0].graph.blocks.len(), 4);
                assert_eq!(
                    document.networks[0]
                        .graph
                        .blocks
                        .iter()
                        .find(|b| b.kind == kind)
                        .unwrap()
                        .preset,
                    preset
                );
                let native =
                    crate::plcopen_fbd::body(document, "ImportedLogic", &imported[0].declarations)
                        .unwrap();
                let again = crate::plcopen::export_graphical(
                    &format!(
                        "PROGRAM ImportedLogic {} END_PROGRAM",
                        imported[0].declarations
                    ),
                    "2026-11-09T12:00:00Z",
                    "ImportedLogic",
                    &native,
                )
                .unwrap();
                assert_eq!(
                    crate::plcopen_import::parse(&again).unwrap()[0]
                        .fbd
                        .as_ref()
                        .unwrap()
                        .networks[0]
                        .graph,
                    document.networks[0].graph
                );
                if preset == 10 {
                    std::fs::write(folder.join(format!("{}.xml", kind.id())), xml).unwrap();
                }
            }
        }
    }
    #[test]
    fn counter_import_rejects_invalid_presets_and_unmapped_outputs() {
        for kind in [BlockKind::Ctu, BlockKind::Ctd] {
            let mut d = fixture(BlockKind::And, false);
            d.networks[0].graph.blocks[1].kind = kind;
            d.networks[0].graph.blocks[1].preset = 10;
            let xml = exported(&d);
            for literal in [
                "INT#32768",
                "DINT#10",
                "T#10ms",
                "CountLimit",
                "INT#1.5",
                "10+1",
            ] {
                assert!(
                    crate::plcopen_import::parse(&xml.replace("INT#10", literal)).is_err(),
                    "{literal}"
                );
            }
            for literal in ["10", "int#10", "INT#+10"] {
                let imported =
                    crate::plcopen_import::parse(&xml.replace("INT#10", literal)).unwrap();
                assert_eq!(
                    imported[0].fbd.as_ref().unwrap().networks[0]
                        .graph
                        .blocks
                        .iter()
                        .find(|b| b.kind == kind)
                        .unwrap()
                        .preset,
                    10
                );
            }
            for bad in [
                xml.replace("formalParameter=\"PV\" negated=\"false\"","formalParameter=\"PV\" negated=\"true\""),
                xml.replace("formalParameter=\"PV\"","formalParameter=\"PT\""),
                xml.replace("formalParameter=\"Q\"","formalParameter=\"CV\""),
                xml.replace("</outputVariables>","<variable formalParameter=\"CV\"><connectionPointOut/></variable></outputVariables>"),
                xml.replace(&format!("<derived name=\"{}\"/>",kind.label()),"<BOOL/>"),
                xml.replace("<dataTypes></dataTypes>",&format!("<dataTypes><dataType name=\"{}\"><baseType><BOOL/></baseType></dataType></dataTypes>",kind.label())),
            ] { assert!(crate::plcopen_import::parse(&bad).is_err()); }
        }
    }

    #[test]
    #[ignore = "Run validate_plcopen_beremiz.py --counters first"]
    fn counter_consumer_resave_preserves_imported_graphs() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        let report: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(root.join("plcopen-counter-beremiz/report.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(report["commit"], "09bc6831d0d42fafc4c10c04c3678d57f12cb95b");
        let records = report["files"].as_array().unwrap();
        assert_eq!(records.len(), 2);
        for name in ["ctu.xml", "ctd.xml"] {
            let input =
                std::fs::read_to_string(root.join("plcopen-counter-tests").join(name)).unwrap();
            let saved =
                std::fs::read_to_string(root.join("plcopen-counter-beremiz").join(name)).unwrap();
            let record = records.iter().find(|r| r["name"] == name).unwrap();
            use sha2::{Digest, Sha256};
            assert_eq!(
                record["input_sha256"],
                format!("{:x}", Sha256::digest(input.as_bytes()))
            );
            assert_eq!(
                record["output_sha256"],
                format!("{:x}", Sha256::digest(saved.as_bytes()))
            );
            let before = crate::plcopen_import::parse(&input).unwrap();
            let after = crate::plcopen_import::parse(&saved).unwrap();
            assert_eq!(before[0].fbd, after[0].fbd);
            assert_eq!(before[0].declarations, after[0].declarations);
        }
    }
}
