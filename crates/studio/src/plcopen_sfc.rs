//! PLCopen TC6 2.01 SFC bodies (Studio 0.999.128): export of a chart and import into one.
//!
//! Export writes steps, transitions with inline ST conditions, selection and simultaneous
//! divergences and convergences, jumps for transitions back to an earlier row, and action
//! blocks. Transitions carry `priority` in the chart's order, so a selective divergence keeps
//! which branch wins.
//!
//! Import follows the connections, as Beremiz and other editors write them: a transition's
//! source steps are found back through selection divergences and simultaneous convergences,
//! its target steps forward through simultaneous divergences, selection convergences and
//! jumps. Priority is the `priority` attribute, then left before right, then document order.
//! Conditions and actions must be ST (inline, a named transition or action of the POU, or a
//! BOOL variable). Macro steps (Studio 0.999.130) are `macroStep` with their own `<SFC>` in
//! `<body>`: its initial step is where the macro step is entered. Graphical conditions,
//! indicators and other content are rejected, never skipped.
use crate::plcopen::escape;
use crate::plcopen_import::Node;
use crate::sfc::{Action, Chart, Qualifier, Step, Target, Transition};
use std::collections::BTreeMap;

const XHTML: &str = "http://www.w3.org/1999/xhtml";

fn paragraph(text: &str) -> String {
    format!("<xhtml:p>{}</xhtml:p>", escape(text))
}

fn connection(from: u64) -> String {
    format!("<connectionPointIn><connection refLocalId=\"{from}\"/></connectionPointIn>")
}

fn connections(from: &[u64]) -> String {
    from.iter().map(|&id| connection(id)).collect()
}

fn position(x: i64, y: i64) -> String {
    format!("<position x=\"{x}\" y=\"{y}\"/>")
}

/// The native `<SFC>` body for the chart; the chart must build.
pub(super) fn body(chart: &Chart, name: &str, declarations: &str) -> Result<String, String> {
    if let Some(problem) = chart.problems(declarations).into_iter().next() {
        return Err(problem);
    }
    if !chart.reset.trim().is_empty() {
        return Err("PLCopen SFC has no chart reset; clear the reset, or export the program as ST.".into());
    }
    chart.compile(name, declarations)?;
    Ok(chart_xml(chart))
}

/// One chart as `<SFC>`; a macro step holds its own chart in its `<body>`.
fn chart_xml(chart: &Chart) -> String {
    let rows = crate::sfc_ui::rows(chart);
    let mut place = BTreeMap::new();
    for (row, ids) in rows.iter().enumerate() {
        for (column, &id) in ids.iter().enumerate() {
            let [dx, dy] = chart.step(id).and_then(|s| s.offset).unwrap_or([0, 0]);
            place.insert(id, (40 + column as i64 * 240 + i64::from(dx), 40 + row as i64 * 200 + i64::from(dy)));
        }
    }
    let rank = |id: u32| place.get(&id).map(|p| p.1).unwrap_or(0);
    let mut next = 0u64;
    let mut new_id = || {
        next += 1;
        next
    };
    let step_ids: BTreeMap<u32, u64> = chart.steps.iter().map(|s| (s.id, new_id())).collect();
    let transition_ids: BTreeMap<u32, u64> = chart.transitions.iter().map(|t| (t.id, new_id())).collect();
    // A step that several transitions leave goes through a selection divergence.
    let mut divergences = BTreeMap::new();
    for step in &chart.steps {
        if chart.outgoing(step.id).count() > 1 {
            divergences.insert(step.id, new_id());
        }
    }
    let leaving = |step: u32| divergences.get(&step).copied().unwrap_or(step_ids[&step]);
    // A transition back to the same or an earlier row is a jump.
    let jumps = |transition: &Transition, target: u32| {
        let top = transition.from.iter().map(|&id| rank(id)).max().unwrap_or(0);
        rank(target) <= top
    };
    let mut xml = String::from("<SFC>");
    let mut arrivals: BTreeMap<u32, Vec<u64>> = BTreeMap::new();
    let mut tail = String::new();
    for (priority, transition) in chart.transitions.iter().enumerate() {
        let id = transition_ids[&transition.id];
        let (x, y) = transition.from.iter().filter_map(|s| place.get(s)).max_by_key(|p| p.1).copied().unwrap_or((40, 40));
        let shift = chart.transitions[..priority]
            .iter()
            .filter(|t| t.from.iter().any(|s| transition.from.contains(s)))
            .count() as i64;
        let (x, y) = (x + shift * 120, y + 90);
        let input = if transition.from.len() > 1 {
            let convergence = new_id();
            let sources: Vec<u64> = transition.from.iter().map(|&s| leaving(s)).collect();
            tail.push_str(&format!(
                "<simultaneousConvergence localId=\"{convergence}\">{}{}<connectionPointOut/></simultaneousConvergence>",
                position(x, y - 20),
                connections(&sources)
            ));
            convergence
        } else {
            leaving(transition.from[0])
        };
        let mut documentation = String::new();
        if !transition.comment.is_empty() {
            documentation = format!("<documentation>{}</documentation>", paragraph(&transition.comment));
        }
        xml.push_str(&format!(
            "<transition localId=\"{id}\" priority=\"{}\">{}{}<connectionPointOut/><condition><inline name=\"T{}\"><ST>{}</ST></inline></condition>{documentation}</transition>",
            priority + 1,
            position(x, y),
            connection(input),
            transition.id,
            paragraph(&transition.condition)
        ));
        let output = if transition.to.len() > 1 {
            let divergence = new_id();
            let formal: String = transition.to.iter().map(|_| "<connectionPointOut formalParameter=\"\"/>").collect();
            tail.push_str(&format!(
                "<simultaneousDivergence localId=\"{divergence}\">{}{}{formal}</simultaneousDivergence>",
                position(x, y + 20),
                connection(id)
            ));
            divergence
        } else {
            id
        };
        for (branch, &target) in transition.to.iter().enumerate() {
            if jumps(transition, target) {
                tail.push_str(&format!(
                    "<jumpStep localId=\"{}\" targetName=\"{}\">{}{}</jumpStep>",
                    new_id(),
                    escape(chart.step_name(target)),
                    position(x + branch as i64 * 240, y + 60),
                    connection(output)
                ));
            } else {
                arrivals.entry(target).or_default().push(output);
            }
        }
    }
    for step in &chart.steps {
        let id = step_ids[&step.id];
        let (x, y) = place.get(&step.id).copied().unwrap_or((40, 40));
        let input = match arrivals.get(&step.id).map(Vec::as_slice) {
            None | Some([]) => String::new(),
            Some([one]) => connection(*one),
            Some(several) => {
                let convergence = new_id();
                tail.push_str(&format!(
                    "<selectionConvergence localId=\"{convergence}\">{}{}<connectionPointOut/></selectionConvergence>",
                    position(x, y - 20),
                    connections(several)
                ));
                connection(convergence)
            }
        };
        let action_out = if step.actions.is_empty() { "" } else { "<connectionPointOutAction formalParameter=\"\"/>" };
        let mut documentation = String::new();
        if !step.comment.is_empty() {
            documentation = format!("<documentation>{}</documentation>", paragraph(&step.comment));
        }
        if let Some(body) = &step.body {
            xml.push_str(&format!(
                "<macroStep localId=\"{id}\" name=\"{}\">{}{input}<connectionPointOut/><body>{}</body>{documentation}</macroStep>",
                escape(&step.name),
                position(x, y),
                chart_xml(body)
            ));
        } else {
            xml.push_str(&format!(
                "<step localId=\"{id}\" name=\"{}\" initialStep=\"{}\">{}{input}<connectionPointOut formalParameter=\"\"/>{action_out}{documentation}</step>",
                escape(&step.name),
                step.initial,
                position(x, y)
            ));
        }
        if let Some(&divergence) = divergences.get(&step.id) {
            let formal: String = chart.outgoing(step.id).map(|_| "<connectionPointOut formalParameter=\"\"/>").collect();
            tail.push_str(&format!(
                "<selectionDivergence localId=\"{divergence}\">{}{}{formal}</selectionDivergence>",
                position(x, y + 50),
                connection(id)
            ));
        }
        if !step.actions.is_empty() {
            let mut actions = String::new();
            for action in &step.actions {
                let duration = if action.qualifier.timed() {
                    format!(" duration=\"T#{}ms\"", action.time_ms)
                } else {
                    String::new()
                };
                let target = match &action.target {
                    Target::Variable(variable) => format!("<reference name=\"{}\"/>", escape(variable.trim())),
                    Target::Code(code) => format!("<inline><ST>{}</ST></inline>", paragraph(code)),
                };
                actions.push_str(&format!(
                    "<action localId=\"{}\" qualifier=\"{}\"{duration}><relPosition x=\"0\" y=\"0\"/>{target}</action>",
                    new_id(),
                    action.qualifier.label()
                ));
            }
            tail.push_str(&format!(
                "<actionBlock localId=\"{}\">{}{}{actions}</actionBlock>",
                new_id(),
                position(x + 120, y),
                connection(id)
            ));
        }
    }
    xml.push_str(&tail);
    xml.push_str("</SFC>");
    xml
}

/// The text of a formatted-text element: one plain XHTML paragraph.
fn plain_text(node: &Node) -> Result<String, String> {
    if !node.text.trim().is_empty() || node.children.len() != 1 {
        return Err(format!("PLCopen SFC: '{}' must hold one XHTML paragraph.", node.name));
    }
    let paragraph = &node.children[0];
    if paragraph.ns != XHTML || paragraph.name != "p" || !paragraph.children.is_empty() {
        return Err(format!("PLCopen SFC: '{}' must hold plain XHTML text.", node.name));
    }
    paragraph.attrs(&[])?;
    Ok(paragraph.text.trim().to_owned())
}

/// The ST text of a `body`-typed element (an inline condition or action, a named one).
fn st_body(node: &Node) -> Result<String, String> {
    node.children(&["ST"])
        .map_err(|_| "PLCopen SFC: only ST transitions and actions can be imported; graphical or IL bodies are not translated.".to_string())?;
    let st = node.one("ST")?;
    st.attrs(&[])?;
    plain_text(st)
}

fn number(node: &Node, name: &str) -> Result<Option<u64>, String> {
    node.attrs
        .get(name)
        .map(|v| v.trim().parse::<u64>().map_err(|_| format!("PLCopen SFC: {name} must be a whole number.")))
        .transpose()
}

fn coordinate(node: &Node, axis: &str) -> f64 {
    node.children
        .iter()
        .find(|n| n.name == "position")
        .and_then(|p| p.attrs.get(axis))
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.)
}

fn flag(node: &Node, name: &str) -> Result<bool, String> {
    match node.attrs.get(name).map(|v| v.trim()) {
        None | Some("false") | Some("0") => Ok(false),
        Some("true") | Some("1") => Ok(true),
        Some(_) => Err(format!("PLCopen SFC: {name} must be true or false.")),
    }
}

/// `T#1m30s`, `TIME#250ms`, `t#2.5s` as milliseconds.
fn duration_ms(text: &str) -> Result<u32, String> {
    let error = || format!("PLCopen SFC: unsupported action duration «{text}».");
    let upper = text.trim().to_ascii_uppercase().replace('_', "");
    let rest = upper
        .strip_prefix("TIME#")
        .or_else(|| upper.strip_prefix("T#"))
        .ok_or_else(error)?;
    let mut rest = rest;
    let mut total = 0f64;
    if rest.is_empty() {
        return Err(error());
    }
    while !rest.is_empty() {
        let digits = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').count();
        let amount: f64 = rest[..digits].parse().map_err(|_| error())?;
        rest = &rest[digits..];
        let (factor, length) = if rest.starts_with("MS") {
            (1., 2)
        } else if rest.starts_with('D') {
            (86_400_000., 1)
        } else if rest.starts_with('H') {
            (3_600_000., 1)
        } else if rest.starts_with('M') {
            (60_000., 1)
        } else if rest.starts_with('S') {
            (1_000., 1)
        } else {
            return Err(error());
        };
        rest = &rest[length..];
        total += amount * factor;
    }
    if !(1. ..=u32::MAX as f64).contains(&total) || total.fract() != 0. {
        return Err(error());
    }
    Ok(total as u32)
}

/// Named actions or transitions of the POU (`<actions>`, `<transitions>`), ST only.
fn named(pou: &Node, container: &str, element: &str) -> Result<BTreeMap<String, String>, String> {
    let mut result = BTreeMap::new();
    for group in pou.children.iter().filter(|n| n.name == container) {
        group.attrs(&[])?;
        group.children(&[element])?;
        for item in &group.children {
            item.attrs(&["name", "globalId"])?;
            item.children(&["body"])?;
            let name = item.attr("name")?.to_owned();
            let body = item.one("body")?;
            body.attrs(&["WorksheetName", "globalId"])?;
            if result.insert(name.to_ascii_uppercase(), st_body(body)?).is_some() {
                return Err(format!("PLCopen SFC: two {element}s are called {name}."));
            }
        }
    }
    Ok(result)
}

/// A named ST transition is `:= expression;`, `Name := expression;` or the expression.
fn transition_expression(name: &str, body: &str) -> String {
    let text = body.trim();
    let text = text.strip_suffix(';').unwrap_or(text).trim();
    if let Some(rest) = text.strip_prefix(":=") {
        return rest.trim().to_owned();
    }
    if let Some((left, right)) = text.split_once(":=") {
        if left.trim().eq_ignore_ascii_case(name) {
            return right.trim().to_owned();
        }
    }
    text.to_owned()
}

struct Graph<'a> {
    nodes: BTreeMap<u64, &'a Node>,
    /// The elements an element's `connectionPointIn`s refer to, in order.
    inputs: BTreeMap<u64, Vec<u64>>,
    /// The elements that refer to an element.
    consumers: BTreeMap<u64, Vec<u64>>,
    steps: BTreeMap<String, u64>,
}

impl Graph<'_> {
    fn kind(&self, id: u64) -> &str {
        self.nodes[&id].name.as_str()
    }

    /// The source steps of a transition, back through selection divergences and
    /// simultaneous convergences.
    fn sources(&self, id: u64, depth: usize, out: &mut Vec<u64>) -> Result<(), String> {
        if depth > 64 {
            return Err("PLCopen SFC: the connections loop.".into());
        }
        match self.kind(id) {
            "step" | "macroStep" => out.push(id),
            "selectionDivergence" | "simultaneousConvergence" => {
                for &input in &self.inputs[&id] {
                    self.sources(input, depth + 1, out)?;
                }
            }
            other => return Err(format!("PLCopen SFC: a transition cannot follow a {other}.")),
        }
        Ok(())
    }

    /// The target steps of a transition, forward through simultaneous divergences, selection
    /// convergences and jumps.
    fn targets(&self, id: u64, depth: usize, out: &mut Vec<u64>) -> Result<(), String> {
        if depth > 64 {
            return Err("PLCopen SFC: the connections loop.".into());
        }
        let consumers = self.consumers.get(&id).map(Vec::as_slice).unwrap_or(&[]);
        if consumers.is_empty() {
            return Err("PLCopen SFC: a transition or branch leads nowhere.".into());
        }
        for &next in consumers {
            match self.kind(next) {
                "step" | "macroStep" => out.push(next),
                "jumpStep" => {
                    let target = self.nodes[&next].attr("targetName")?;
                    let step = self
                        .steps
                        .get(&target.to_ascii_uppercase())
                        .ok_or_else(|| format!("PLCopen SFC: jump to unknown step {target}."))?;
                    out.push(*step);
                }
                "simultaneousDivergence" | "selectionConvergence" => self.targets(next, depth + 1, out)?,
                other => return Err(format!("PLCopen SFC: a transition cannot lead to a {other}.")),
            }
        }
        Ok(())
    }
}

/// Which elements may feed which: anything else is not a well-formed chart.
fn allowed_inputs(kind: &str) -> &'static [&'static str] {
    match kind {
        "step" | "macroStep" | "jumpStep" => &["transition", "simultaneousDivergence", "selectionConvergence"],
        "transition" => &["step", "macroStep", "selectionDivergence", "simultaneousConvergence"],
        "selectionDivergence" => &["step", "macroStep", "simultaneousConvergence"],
        "simultaneousConvergence" => &["step", "macroStep", "selectionDivergence"],
        "selectionConvergence" => &["transition", "simultaneousDivergence"],
        "simultaneousDivergence" => &["transition", "selectionConvergence"],
        "actionBlock" => &["step"],
        _ => &[],
    }
}

fn connection_points(node: &Node) -> Result<Vec<u64>, String> {
    let mut result = Vec::new();
    for point in node.children.iter().filter(|n| n.name == "connectionPointIn") {
        point.attrs(&[])?;
        point.children(&["relPosition", "connection"])?;
        for connection in point.children.iter().filter(|n| n.name == "connection") {
            connection.attrs(&["refLocalId", "formalParameter"])?;
            connection.children(&["position"])?;
            result.push(number(connection, "refLocalId")?.ok_or("PLCopen SFC: connection without refLocalId.")?);
        }
    }
    Ok(result)
}

/// A chart from a PLCopen `<SFC>` body; `pou` holds named actions and transitions.
pub(super) fn parse(sfc: &Node, pou: &Node, name: &str, declarations: &str) -> Result<Chart, String> {
    let chart = parse_chart(sfc, pou, 0)?;
    if let Some(problem) = chart.problems(declarations).into_iter().next() {
        return Err(format!("PLCopen SFC: {problem}"));
    }
    chart.compile(name, declarations)?;
    Ok(chart)
}

/// One `<SFC>`: the POU's body, or a macro step's at `depth`.
fn parse_chart(sfc: &Node, pou: &Node, depth: usize) -> Result<Chart, String> {
    if depth > 16 {
        return Err("PLCopen SFC: macro steps are nested too deep.".into());
    }
    sfc.attrs(&[])?;
    sfc.children(&[
        "step",
        "transition",
        "selectionDivergence",
        "selectionConvergence",
        "simultaneousDivergence",
        "simultaneousConvergence",
        "jumpStep",
        "actionBlock",
        "macroStep",
    ])
    .map_err(|_| "PLCopen SFC: only steps, macro steps, transitions, divergences, convergences, jumps and action blocks can be imported (no comments, connectors or FBD/LD elements).".to_string())?;
    let actions = named(pou, "actions", "action")?;
    let transitions = named(pou, "transitions", "transition")?;
    let mut graph = Graph { nodes: BTreeMap::new(), inputs: BTreeMap::new(), consumers: BTreeMap::new(), steps: BTreeMap::new() };
    for node in &sfc.children {
        let (attrs, children): (&[&str], &[&str]) = match node.name.as_str() {
            "macroStep" => (
                &["localId", "height", "width", "name", "executionOrderId", "globalId"],
                &["position", "connectionPointIn", "connectionPointOut", "body", "documentation"],
            ),
            "step" => (
                &["localId", "height", "width", "name", "initialStep", "negated", "executionOrderId", "globalId"],
                &["position", "connectionPointIn", "connectionPointOut", "connectionPointOutAction", "documentation"],
            ),
            "transition" => (
                &["localId", "height", "width", "priority", "executionOrderId", "globalId"],
                &["position", "connectionPointIn", "connectionPointOut", "condition", "documentation"],
            ),
            "jumpStep" => (&["localId", "height", "width", "targetName", "executionOrderId", "globalId"], &["position", "connectionPointIn"]),
            "actionBlock" => (
                &["localId", "height", "width", "negated", "executionOrderId", "globalId"],
                &["position", "connectionPointIn", "action"],
            ),
            _ => (&["localId", "height", "width", "name", "globalId"], &["position", "connectionPointIn", "connectionPointOut"]),
        };
        node.attrs(attrs)?;
        node.children(children)?;
        if flag(node, "negated")? {
            return Err("PLCopen SFC: negated steps and action blocks are not supported.".into());
        }
        for out in node.children.iter().filter(|n| n.name.starts_with("connectionPointOut")) {
            out.attrs(&["formalParameter"])?;
            out.children(&["relPosition"])?;
        }
        let id = number(node, "localId")?.ok_or("PLCopen SFC: element without localId.")?;
        if graph.nodes.insert(id, node).is_some() {
            return Err(format!("PLCopen SFC: localId {id} is used twice."));
        }
        let inputs = connection_points(node)?;
        graph.inputs.insert(id, inputs);
        if node.name == "step" || node.name == "macroStep" {
            let step = node.attr("name").map_err(|_| "PLCopen SFC: a macro step needs a name.".to_string())?;
            if graph.steps.insert(step.to_ascii_uppercase(), id).is_some() {
                return Err(format!("PLCopen SFC: two steps are called {step}."));
            }
        }
    }
    let mut consumers: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for (&id, inputs) in &graph.inputs {
        let kind = graph.kind(id);
        for input in inputs {
            let Some(source) = graph.nodes.get(input) else {
                return Err(format!("PLCopen SFC: connection to unknown localId {input}."));
            };
            if !allowed_inputs(kind).contains(&source.name.as_str()) {
                return Err(format!("PLCopen SFC: a {} cannot be connected to a {kind}.", source.name));
            }
            consumers.entry(*input).or_default().push(id);
        }
        let single = matches!(kind, "transition" | "jumpStep" | "selectionDivergence" | "simultaneousDivergence" | "actionBlock");
        if single && inputs.len() != 1 {
            return Err(format!("PLCopen SFC: a {kind} needs exactly one connection before it."));
        }
    }
    graph.consumers = consumers;
    let mut chart = Chart { uid: String::new(), schema_version: 1, reset: String::new(), steps: Vec::new(), transitions: Vec::new() };
    let mut step_ids = BTreeMap::new();
    for node in sfc.children.iter().filter(|n| n.name == "step" || n.name == "macroStep") {
        let id = chart.steps.len() as u32 + 1;
        if node.name == "macroStep" {
            let body = node.children.iter().find(|n| n.name == "body").ok_or("PLCopen SFC: a macro step without a body cannot be imported.")?;
            body.attrs(&["WorksheetName", "globalId"])?;
            body.children(&["SFC"]).map_err(|_| "PLCopen SFC: a macro step's body must be SFC.".to_string())?;
            let inner = parse_chart(body.one("SFC")?, pou, depth + 1)?;
            step_ids.insert(number(node, "localId")?.unwrap_or_default(), id);
            let comment = match node.children.iter().find(|n| n.name == "documentation") {
                Some(documentation) => plain_text(documentation)?,
                None => String::new(),
            };
            chart.steps.push(Step { id, name: node.attr("name")?.to_owned(), initial: false, actions: Vec::new(), comment, body: Some(inner), offset: None });
            continue;
        }
        step_ids.insert(number(node, "localId")?.unwrap_or_default(), id);
        let comment = match node.children.iter().find(|n| n.name == "documentation") {
            Some(documentation) => plain_text(documentation)?,
            None => String::new(),
        };
        chart.steps.push(Step { id, name: node.attr("name")?.to_owned(), initial: flag(node, "initialStep")?, actions: Vec::new(), comment, body: None, offset: None });
    }
    for node in sfc.children.iter().filter(|n| n.name == "actionBlock") {
        let block = number(node, "localId")?.unwrap_or_default();
        let step = step_ids[&graph.inputs[&block][0]];
        for action in node.children.iter().filter(|n| n.name == "action") {
            action.attrs(&["localId", "qualifier", "width", "height", "duration", "indicator", "executionOrderId", "globalId"])?;
            action.children(&["relPosition", "reference", "inline", "connectionPointOut"])?;
            if action.attrs.get("indicator").is_some_and(|i| !i.trim().is_empty()) {
                return Err("PLCopen SFC: action indicator variables are not supported.".into());
            }
            let qualifier = match action.attrs.get("qualifier").map(|q| q.trim()).unwrap_or("N") {
                "P" => Qualifier::P1,
                text => Qualifier::ALL
                    .into_iter()
                    .find(|q| q.label() == text)
                    .ok_or_else(|| format!("PLCopen SFC: the action qualifier {text} is not supported."))?,
            };
            let time_ms = match action.attrs.get("duration").filter(|d| !d.trim().is_empty()) {
                Some(duration) if qualifier.timed() => duration_ms(duration)?,
                Some(_) => return Err(format!("PLCopen SFC: a {} action has no time.", qualifier.label())),
                None if qualifier.timed() => return Err(format!("PLCopen SFC: a {} action needs a duration.", qualifier.label())),
                None => 0,
            };
            let references: Vec<_> = action.children.iter().filter(|n| n.name == "reference" || n.name == "inline").collect();
            let target = match references.as_slice() {
                [reference] if reference.name == "reference" => {
                    reference.attrs(&["name"])?;
                    reference.empty()?;
                    let target = reference.attr("name")?.trim();
                    match actions.get(&target.to_ascii_uppercase()) {
                        Some(code) => Target::Code(code.clone()),
                        None => Target::Variable(target.to_owned()),
                    }
                }
                [inline] => {
                    inline.attrs(&["WorksheetName", "globalId"])?;
                    Target::Code(st_body(inline)?)
                }
                _ => return Err("PLCopen SFC: an action needs one reference or one inline body.".into()),
            };
            chart.steps[step as usize - 1].actions.push(Action { qualifier, target, time_ms });
        }
    }
    let mut found = Vec::new();
    for (index, node) in sfc.children.iter().enumerate().filter(|(_, n)| n.name == "transition") {
        let id = number(node, "localId")?.unwrap_or_default();
        let mut from = Vec::new();
        graph.sources(graph.inputs[&id][0], 0, &mut from)?;
        let mut to = Vec::new();
        graph.targets(id, 0, &mut to)?;
        let ids = |list: Vec<u64>| {
            let mut result: Vec<u32> = Vec::new();
            for step in list {
                let step = step_ids[&step];
                if !result.contains(&step) {
                    result.push(step);
                }
            }
            result
        };
        let condition_node = node.children.iter().find(|n| n.name == "condition").ok_or("PLCopen SFC: a transition has no condition.")?;
        condition_node.attrs(&["negated"])?;
        condition_node.children(&["reference", "inline", "connectionPointIn"])?;
        if condition_node.children.len() != 1 {
            return Err("PLCopen SFC: a transition condition needs one reference or one inline body.".into());
        }
        let source = &condition_node.children[0];
        let mut condition = match source.name.as_str() {
            "inline" => {
                source.attrs(&["name", "WorksheetName", "globalId"])?;
                st_body(source)?
            }
            "reference" => {
                source.attrs(&["name"])?;
                source.empty()?;
                let reference = source.attr("name")?.trim();
                match transitions.get(&reference.to_ascii_uppercase()) {
                    Some(body) => transition_expression(reference, body),
                    None => reference.to_owned(),
                }
            }
            _ => return Err("PLCopen SFC: graphical (FBD/LD) transition conditions are not supported; use ST.".into()),
        };
        if flag(condition_node, "negated")? {
            condition = format!("NOT ({condition})");
        }
        let comment = match node.children.iter().find(|n| n.name == "documentation") {
            Some(documentation) => plain_text(documentation)?,
            None => String::new(),
        };
        // Branches of the same divergence share its height; among them left goes first.
        let priority = number(node, "priority")?.unwrap_or(u64::MAX);
        let group = coordinate(graph.nodes[&graph.inputs[&id][0]], "y");
        found.push((priority, group, coordinate(node, "x"), index, Transition { id: 0, from: ids(from), to: ids(to), condition, comment }));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.total_cmp(&b.2)).then(a.3.cmp(&b.3)));
    for (number, (.., mut transition)) in found.into_iter().enumerate() {
        transition.id = number as u32 + 1;
        chart.transitions.push(transition);
    }
    Ok(chart)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DECLARATIONS: &str = "VAR\n    Start : BOOL;\n    Lamp : BOOL;\n    Alarm : BOOL;\n    Count : DINT;\n    Late : BOOL;\nEND_VAR";

    fn wrap(body: &str) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<project xmlns=\"http://www.plcopen.org/xml/tc6_0201\" xmlns:xhtml=\"http://www.w3.org/1999/xhtml\"><fileHeader companyName=\"T\" productName=\"T\" productVersion=\"1\" creationDateTime=\"2026-12-02T00:00:00Z\"/><contentHeader name=\"T\"><coordinateInfo><fbd><scaling x=\"1\" y=\"1\"/></fbd><ld><scaling x=\"1\" y=\"1\"/></ld><sfc><scaling x=\"1\" y=\"1\"/></sfc></coordinateInfo></contentHeader><types><dataTypes/><pous><pou name=\"Plant\" pouType=\"program\"><interface><localVars><variable name=\"Start\"><type><BOOL/></type></variable><variable name=\"Lamp\"><type><BOOL/></type></variable><variable name=\"Alarm\"><type><BOOL/></type></variable><variable name=\"Count\"><type><DINT/></type></variable><variable name=\"Late\"><type><BOOL/></type></variable></localVars></interface>{body}</pou></pous></types><instances><configurations/></instances></project>"
        )
    }

    fn plant() -> Chart {
        let mut chart = crate::sfc::tests::plant();
        chart.steps[1].actions.push(Action { qualifier: Qualifier::SD, target: Target::Variable("Late".into()), time_ms: 1500 });
        chart.steps[1].comment = "Fill the tank".into();
        chart.transitions[0].comment = "Operator start".into();
        chart
    }

    fn import(xml: &str) -> Result<Vec<crate::plcopen_import::Pou>, String> {
        crate::plcopen_import::parse(xml)
    }

    #[test]
    fn a_chart_round_trips_through_plcopen_xml() {
        let chart = plant();
        let native = body(&chart, "Plant", DECLARATIONS).unwrap();
        let xml = wrap(&format!("<body>{native}</body>"));
        let pous = import(&xml).unwrap();
        let imported = pous[0].sfc.as_ref().unwrap();
        assert_eq!(imported, &chart);
        assert_eq!(pous[0].language, crate::objects::Language::Sfc);
        // The back transitions are jumps, the parallel branch a simultaneous divergence.
        assert!(native.contains("<jumpStep") && native.contains("targetName=\"Init\""), "{native}");
        assert!(native.contains("<simultaneousDivergence") && native.contains("<simultaneousConvergence"));
        assert!(native.contains("<selectionDivergence"));
        assert!(native.contains("qualifier=\"SD\" duration=\"T#1500ms\""));
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("sfc-plant.xml"), &xml).unwrap();
    }

    #[test]
    fn a_function_block_chart_exports_and_reimports_as_a_function_block() {
        let chart = plant();
        let declarations = "VAR_INPUT\n    Start : BOOL;\nEND_VAR\nVAR_OUTPUT\n    Lamp : BOOL;\n    Alarm : BOOL;\n    Late : BOOL;\nEND_VAR\nVAR\n    Count : DINT;\nEND_VAR";
        let native = body(&chart, "PlantFb", declarations).unwrap();
        let source = format!("FUNCTION_BLOCK PlantFb\n{declarations}\nEND_FUNCTION_BLOCK\nPROGRAM Main\nVAR\n    Unit : PlantFb;\nEND_VAR\nUnit(Start := TRUE);\nEND_PROGRAM\n");
        let xml = crate::plcopen::export_graphical(&source, "2026-12-02T00:00:00Z", "PlantFb", &native).unwrap();
        assert!(xml.contains("pouType=\"functionBlock\""), "{xml}");
        let pous = import(&xml).unwrap();
        let block = pous.iter().find(|p| p.name == "PlantFb").unwrap();
        assert_eq!(block.kind, crate::objects::Kind::FunctionBlock);
        assert_eq!(block.sfc.as_ref().unwrap(), &chart);
        assert!(block.source.starts_with("FUNCTION_BLOCK PlantFb"), "{}", block.source);
        assert!(pous.iter().any(|p| p.name == "Main" && p.sfc.is_none()));
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("sfc-function-block.xml"), &xml).unwrap();
    }

    #[test]
    fn macro_steps_round_trip_as_macro_steps_with_their_own_chart() {
        let mut chart = crate::sfc::tests::with_macro();
        // And one inside the macro step.
        let taken = chart.all_names();
        let work = chart.steps[1].body.as_mut().unwrap();
        work.steps[1].name = "Outer".into();
        work.steps[1].body = Some(Chart::macro_body("Outer", &taken));
        work.steps[1].comment = "Nested".into();
        let native = body_xml(&chart);
        assert_eq!(native.matches("<macroStep ").count(), 2, "{native}");
        assert!(native.contains("<macroStep localId=\"2\" name=\"Work\">"), "{native}");
        let xml = wrap(&format!("<body>{native}</body>"));
        let pous = import(&xml).unwrap();
        assert_eq!(pous[0].sfc.as_ref().unwrap(), &chart);
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("sfc-macro.xml"), &xml).unwrap();
        // A macro step cannot be the initial step, nor have actions.
        let mut wrong = crate::sfc::tests::with_macro();
        wrong.steps[0].initial = false;
        wrong.steps[1].initial = true;
        assert!(body(&wrong, "Plant", DECLARATIONS).unwrap_err().contains("initial step"));
        // A macro step from another tool without a body is refused.
        let single = body_xml(&crate::sfc::tests::with_macro());
        let bare = format!("{}{}", &single[..single.find("<body>").unwrap()], &single[single.rfind("</body>").unwrap() + 7..]);
        let error = import(&wrap(&format!("<body>{bare}</body>"))).err().unwrap_or_default();
        assert!(error.contains("without a body"), "{error}");
    }

    fn body_xml(chart: &Chart) -> String {
        body(chart, "Plant", DECLARATIONS).unwrap()
    }

    #[test]
    fn the_exported_project_reimports_from_the_studio_exporter() {
        let chart = Chart::default();
        let declarations = "VAR\nEND_VAR";
        let native = body(&chart, "Blink", declarations).unwrap();
        let source = format!("PROGRAM Blink\n{declarations}\nEND_PROGRAM");
        let xml = crate::plcopen::export_graphical(&source, "2026-12-02T00:00:00Z", "Blink", &native).unwrap();
        let pous = import(&xml).unwrap();
        assert_eq!(pous[0].sfc.as_ref().unwrap(), &chart);
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("sfc-blink.xml"), &xml).unwrap();
    }

    /// As other editors write it: empty formal parameters, branch order by position, named
    /// actions and transitions, a selection convergence before a jump, `P` and no qualifier.
    #[test]
    fn an_editor_style_chart_with_named_actions_and_a_convergence_imports() {
        let st = |text: &str| format!("<ST><xhtml:p><![CDATA[{text}]]></xhtml:p></ST>");
        let body = format!(
            "<actions><action name=\"Counting\"><body>{}</body></action></actions><transitions><transition name=\"Stop\"><body>{}</body></transition></transitions><body><SFC>\
<step localId=\"1\" name=\"Idle\" initialStep=\"true\"><position x=\"240\" y=\"10\"/><connectionPointOut formalParameter=\"\"><relPosition x=\"45\" y=\"34\"/></connectionPointOut></step>\
<selectionDivergence localId=\"2\"><position x=\"70\" y=\"80\"/><connectionPointIn><relPosition x=\"216\" y=\"0\"/><connection refLocalId=\"1\"><position x=\"286\" y=\"80\"/></connection></connectionPointIn><connectionPointOut formalParameter=\"\"/><connectionPointOut formalParameter=\"\"/></selectionDivergence>\
<transition localId=\"3\"><position x=\"490\" y=\"130\"/><connectionPointIn><connection refLocalId=\"2\"/></connectionPointIn><connectionPointOut/><condition><inline name=\"\">{}</inline></condition></transition>\
<transition localId=\"4\"><position x=\"60\" y=\"130\"/><connectionPointIn><connection refLocalId=\"2\"/></connectionPointIn><connectionPointOut/><condition negated=\"true\"><reference name=\"Start\"/></condition></transition>\
<step localId=\"5\" name=\"Warn\"><position x=\"430\" y=\"190\"/><connectionPointIn><connection refLocalId=\"3\"/></connectionPointIn><connectionPointOut formalParameter=\"\"/><connectionPointOutAction formalParameter=\"\"/></step>\
<actionBlock localId=\"6\"><position x=\"640\" y=\"190\"/><connectionPointIn><connection refLocalId=\"5\"/></connectionPointIn><action localId=\"0\" qualifier=\"P\"><relPosition x=\"0\" y=\"0\"/><reference name=\"Counting\"/></action><action localId=\"0\"><relPosition x=\"0\" y=\"0\"/><reference name=\"Alarm\"/></action></actionBlock>\
<step localId=\"7\" name=\"Tally\"><position x=\"30\" y=\"190\"/><connectionPointIn><connection refLocalId=\"4\"/></connectionPointIn><connectionPointOut formalParameter=\"\"/></step>\
<transition localId=\"8\"><position x=\"60\" y=\"240\"/><connectionPointIn><connection refLocalId=\"7\"/></connectionPointIn><connectionPointOut/><condition><reference name=\"Stop\"/></condition></transition>\
<transition localId=\"9\"><position x=\"490\" y=\"240\"/><connectionPointIn><connection refLocalId=\"5\"/></connectionPointIn><connectionPointOut/><condition><inline name=\"\">{}</inline></condition></transition>\
<selectionConvergence localId=\"10\"><position x=\"70\" y=\"270\"/><connectionPointIn><connection refLocalId=\"8\"/></connectionPointIn><connectionPointIn><connection refLocalId=\"9\"/></connectionPointIn><connectionPointOut/></selectionConvergence>\
<jumpStep localId=\"11\" targetName=\"Idle\"><position x=\"280\" y=\"310\"/><connectionPointIn><connection refLocalId=\"10\"/></connectionPointIn></jumpStep>\
</SFC></body>",
            st("Count := Count + 1;"),
            st(":= Count > 10;"),
            st("Start AND Count < 5"),
            st("Warn.T >= T#2s"),
        );
        let pous = import(&wrap(&body)).unwrap();
        let chart = pous[0].sfc.as_ref().unwrap();
        let names: Vec<_> = chart.steps.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Idle", "Warn", "Tally"]);
        // Left (x 60) before right (x 490) from Idle.
        assert_eq!(chart.transitions[0].condition, "NOT (Start)");
        assert_eq!(chart.transition_name(&chart.transitions[0]), "Idle → Tally");
        assert_eq!(chart.transitions[1].condition, "Start AND Count < 5");
        assert_eq!(chart.transitions[2].condition, "Count > 10");
        assert_eq!(chart.transition_name(&chart.transitions[2]), "Tally → Idle");
        assert_eq!(chart.transition_name(&chart.transitions[3]), "Warn → Idle");
        let warn = &chart.steps[1];
        assert_eq!(warn.actions[0], Action { qualifier: Qualifier::P1, target: Target::Code("Count := Count + 1;".into()), time_ms: 0 });
        assert_eq!(warn.actions[1], Action { qualifier: Qualifier::N, target: Target::Variable("Alarm".into()), time_ms: 0 });
    }

    #[test]
    fn unsupported_sfc_content_is_rejected_not_skipped() {
        let ok = body(&plant(), "Plant", DECLARATIONS).unwrap();
        for (from, to, expected) in [
            ("<SFC>", "<SFC><macroStep localId=\"900\"><position x=\"0\" y=\"0\"/></macroStep>", "macro step"),
            ("<SFC>", "<SFC><comment localId=\"900\" height=\"1\" width=\"1\"><position x=\"0\" y=\"0\"/><content><xhtml:p>x</xhtml:p></content></comment>", "only steps"),
            ("qualifier=\"SD\"", "qualifier=\"DL\"", "qualifier DL"),
            ("qualifier=\"SD\" duration=\"T#1500ms\"", "qualifier=\"SD\"", "needs a duration"),
            ("<ST><xhtml:p>Start</xhtml:p></ST>", "<IL><xhtml:p>LD Start</xhtml:p></IL>", "only ST"),
            ("initialStep=\"true\"", "initialStep=\"true\" negated=\"true\"", "negated"),
        ] {
            assert!(ok.contains(from), "{from}");
            let xml = wrap(&format!("<body>{}</body>", ok.replacen(from, to, 1)));
            let error = import(&xml).err().unwrap_or_default();
            assert!(error.contains(expected), "{expected}: {error}");
        }
        // A function has no memory for a chart.
        let xml = wrap(&format!("<body>{ok}</body>")).replace("pouType=\"program\"", "pouType=\"function\"").replace("<interface>", "<interface><returnType><BOOL/></returnType>");
        assert!(import(&xml).err().unwrap_or_default().contains("FUNCTION_BLOCK"));
    }

    /// Imports the file in `PROCERION_PLCOPEN_SFC` and prints each SFC, to try files from
    /// other tools: `cargo test plcopen_sfc::tests::import_a_file -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn import_a_file() {
        let path = std::env::var("PROCERION_PLCOPEN_SFC").expect("PROCERION_PLCOPEN_SFC");
        let xml = std::fs::read_to_string(path).unwrap();
        match import(&xml) {
            Ok(pous) => {
                for pou in pous {
                    if let Some(chart) = pou.sfc {
                        println!("{}: {:#?}", pou.name, chart);
                        println!("{}", pou.source);
                    }
                }
            }
            Err(error) => panic!("{error}"),
        }
    }

    #[test]
    fn durations_follow_iec_time_literals() {
        assert_eq!(duration_ms("T#1m30s").unwrap(), 90_000);
        assert_eq!(duration_ms("time#250MS").unwrap(), 250);
        assert_eq!(duration_ms("t#2.5s").unwrap(), 2_500);
        assert_eq!(duration_ms("T#1_000ms").unwrap(), 1_000);
        for bad in ["2s", "T#", "T#0s", "T#1.5ms", "T#-1s", "T#1x"] {
            assert!(duration_ms(bad).is_err(), "{bad}");
        }
    }
}
