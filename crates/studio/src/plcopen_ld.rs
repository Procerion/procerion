//! Native BOOL ladder exchange: independent series branches merge at one coil.
use crate::{
    ladder::{Branch, Coil, Contact, Document, Edge, Rung, Comparison, CompareOp},
    plcopen::escape,
    plcopen_import::Node,
};
use std::collections::{BTreeMap, BTreeSet};

/// Collect all unsupported networks before producing any exchange body.
fn check_native_networks(document: &Document, name: &str, raw_edges: bool) -> Result<(), String> {
    let mut issues = Vec::new();
    for (index, rung) in document.rungs.iter().enumerate() {
        let mut reasons = Vec::new();
        if !rung.enabled { reasons.push("disabled network".to_string()); }
        if rung.branches.iter().flat_map(|branch| branch.iter()).any(Contact::is_box) { reasons.push("a timer, counter or function block in a branch requires portable state expansion".to_string()); }
        if raw_edges && rung.contacts().into_iter().any(|c| matches!(c.edge,Edge::Falling|Edge::FallingInitialPulse)) {
            reasons.push("falling-edge contacts require portable state expansion".to_string());
        }
        if !reasons.is_empty() { issues.push(format!("Network {} {:?}: {}",index+1,rung.name,reasons.join(", "))); }
    }
    if issues.is_empty() { Ok(()) } else {
        Err(format!("Program {name:?}: native LD XML export cannot represent:\n{}\nUse ST export to preserve this program's logic.",issues.join("\n")))
    }
}

/// Where a series of contacts is drawn: its first contact, and the top of the nested rows.
#[derive(Clone, Copy)]
struct Place {
    x: usize,
    y: usize,
    rows_y: usize,
}

/// The rows the nested parallel branches of a series take.
fn nested_rows(contacts: &[Contact]) -> usize {
    contacts.iter().map(|contact| contact.parallel.len() + contact.parallel.iter().map(|branch| nested_rows(branch)).sum::<usize>()).sum()
}

/// The columns a series of contacts takes, its nested parallel branches included.
fn columns(contacts: &[Contact]) -> usize {
    contacts.iter().enumerate().flat_map(|(index, contact)| contact.parallel.iter().map(move |branch| index + columns(branch))).fold(contacts.len(), usize::max)
}

/// Writes a series of contacts fed by `inputs` (element, is the left rail) and returns what
/// feeds the element after it. A nested parallel connection is its branches fed by the same
/// inputs as the contact it goes round, joined in the input of the next element.
fn series_xml(xml: &mut String, next: &mut u64, contacts: &[Contact], inputs: Vec<(u64, bool)>, place: Place, rows: &mut usize) -> Vec<(u64, bool)> {
    let mut inputs = inputs;
    let mut index = 0;
    while index < contacts.len() {
        let contact = &contacts[index];
        let before = inputs.clone();
        let id = *next;
        *next += 1;
        let edge = if contact.edge == Edge::Rising { " edge=\"rising\"" } else { "" };
        let connections: String = inputs.iter().map(|(from, rail)| format!("<connection refLocalId=\"{from}\"{}/>", if *rail { " formalParameter=\"OUT\"" } else { "" })).collect();
        xml.push_str(&format!("<contact localId=\"{id}\" executionOrderId=\"{id}\" negated=\"{}\"{edge} height=\"40\" width=\"60\"><position x=\"{}\" y=\"{}\"/><connectionPointIn>{connections}</connectionPointIn><connectionPointOut/><variable>{}</variable></contact>", contact.normally_closed, place.x + index * 100, place.y, escape(&contact.variable)));
        inputs = vec![(id, false)];
        if contact.parallel.is_empty() {
            index += 1;
            continue;
        }
        let last = (index + contact.bridges).min(contacts.len() - 1);
        inputs = series_xml(xml, next, &contacts[index + 1..=last], inputs, Place { x: place.x + (index + 1) * 100, ..place }, rows);
        for branch in &contact.parallel {
            let row = Place { x: place.x + index * 100, y: place.rows_y + *rows * 60, rows_y: place.rows_y };
            *rows += 1;
            inputs.extend(series_xml(xml, next, branch, before.clone(), row, rows));
        }
        index = last + 1;
    }
    inputs
}

/// A writing coil as TC6 attributes: (negated, storage, edge attribute).
fn coil_attributes(coil: Coil) -> (bool, &'static str, &'static str) {
    match coil {
        Coil::Negated => (true, "none", ""),
        Coil::Set => (false, "set", ""),
        Coil::Reset => (false, "reset", ""),
        Coil::Rising => (false, "none", " edge=\"rising\""),
        Coil::Falling => (false, "none", " edge=\"falling\""),
        _ => (false, "none", ""),
    }
}

/// A TC6 coil's kind from its negation, storage and edge.
fn coil_kind(coil: &Node) -> Result<Coil, String> {
    let negated = flag(coil, "negated")?;
    let edge = coil.attrs.get("edge").map(String::as_str).unwrap_or("none");
    let storage = coil.attrs.get("storage").map(String::as_str).unwrap_or("none");
    if edge != "none" && (negated || storage != "none") {
        return Err("An LD edge coil cannot also be negated or store its value.".into());
    }
    match (edge, storage, negated) {
        ("rising", _, _) => Ok(Coil::Rising),
        ("falling", _, _) => Ok(Coil::Falling),
        ("none", "none", false) => Ok(Coil::Normal),
        ("none", "none", true) => Ok(Coil::Negated),
        ("none", "set", false) => Ok(Coil::Set),
        ("none", "reset", false) => Ok(Coil::Reset),
        ("none", _, _) => Err("Unsupported LD coil storage/negation combination.".into()),
        _ => Err("Unsupported LD coil edge.".into()),
    }
}

/// The connections into an element, to find coils in parallel (fed by the same power).
fn incoming_key(n: &Node) -> Result<Vec<(String, String)>, String> {
    Ok(n.one("connectionPointIn")?
        .children
        .iter()
        .filter(|c| c.name == "connection")
        .map(|c| (c.attrs.get("refLocalId").cloned().unwrap_or_default(), c.attrs.get("formalParameter").map(|f| f.to_ascii_uppercase()).unwrap_or_default()))
        .collect())
}

/// Native XML plus export-only declarations. Edges become level-contact
/// sample/pulse/history rungs, so the consumer does not choose a trigger library.
pub fn portable_body(document: &Document, name: &str, declarations: &str) -> Result<(String, String), String> {
    document.compile(name, declarations)?;
    let (document, declarations) = without_branch_boxes(document, name, declarations)?;
    let (document, declarations) = &with_block_instances(&document, name, &declarations)?;
    let (document, declarations) = (document, declarations.as_str());
    check_native_networks(document,name,false)?;
    let edges = document.rungs.iter().flat_map(|r| r.contacts()).filter(|c| matches!(c.edge, Edge::Rising | Edge::Falling | Edge::FallingInitialPulse)).count();
    if edges == 0 { return Ok((body(document,name,declarations)?, declarations.into())); }
    if document.rungs.len() + 3 * edges > 128 {
        return Err(format!("Program {name:?}: native LD edge expansion requires {} rungs ({} source networks + {} edge-state rungs), exceeding the 128-rung limit. Use ST export.",document.rungs.len()+3*edges,document.rungs.len(),3*edges));
    }
    let mut used: BTreeSet<_> = st_language::lex(declarations,st_language::Dialect::Portable).iter().map(|t| declarations[t.bytes.clone()].to_ascii_uppercase()).collect();
    used.insert(name.to_ascii_uppercase());
    let mut next = 0u32;
    let mut fresh = || -> Result<String,String> {
        loop {
            next = next.checked_add(1).ok_or("Native LD exhausted generated names")?;
            let value = format!("PLCopenLdEdge_{next}");
            if used.insert(value.to_ascii_uppercase()) { return Ok(value); }
        }
    };
    let level = |variable: String, closed| Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(), variable, normally_closed:closed, edge:Edge::Level };
    let state_rung = |name: &str, output: String, contacts: Vec<Contact>, comment: String| Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
        name:name.into(),comment,enabled:true,output,coil:Coil::Normal,comparison:None,timer:None,counter:None,block:None,more_blocks:Vec::new(),branches:vec![Branch { contacts }]
    };
    let mut rungs = Vec::new();
    let mut generated = String::new();
    for (network, original) in document.rungs.iter().enumerate() {
        let mut rung = original.clone();
        // A jump to this network must also reach its edge-state rungs.
        let label = std::mem::take(&mut rung.label);
        let start = rungs.len();
        for (branch, series) in rung.branches.iter_mut().enumerate() {
            edge_contacts(series, "", &mut |contact, item| {
                let sample = fresh()?; let previous = fresh()?; let pulse = fresh()?;
                let initial = if item.edge == Edge::FallingInitialPulse { "TRUE" } else { "FALSE" };
                generated.push_str(&format!("    {sample}:BOOL:=FALSE;\n    {previous}:BOOL:={initial};\n    {pulse}:BOOL:=FALSE;\n"));
                let note = format!("Export-only edge state for network {}, branch {}, contact {contact}; PreviousCLK initially {initial}. Source project unchanged.",network+1,branch+1);
                // Read the source exactly once, independently of incoming power.
                rungs.push(state_rung("Edge sample",sample.clone(),vec![level(item.variable.clone(),false)],note.clone()));
                let contacts = if item.edge == Edge::Rising { vec![level(sample.clone(),false),level(previous.clone(),true)] } else { vec![level(previous.clone(),false),level(sample.clone(),true)] };
                rungs.push(state_rung("Edge pulse",pulse.clone(),contacts,note.clone()));
                rungs.push(state_rung("Edge history",previous,vec![level(sample,false)],note));
                // A contact with parallel branches keeps them.
                item.variable = pulse;
                item.normally_closed = false;
                item.edge = Edge::Level;
                Ok(())
            })?;
        }
        if rungs.len() > start { rungs[start].label = label; } else { rung.label = label; }
        rungs.push(rung);
    }
    let declarations = format!("{declarations}\nVAR\n{generated}END_VAR\n");
    let expanded = Document { schema_version:document.schema_version,rungs };
    expanded.compile(name,&declarations)?;
    Ok((body(&expanded,name,&declarations)?,declarations))
}

/// A timer, counter or function block in a branch becomes a network of its own before its
/// network, as native LD has boxes after the branches only: what stands to the left of it drives
/// the box, and its output goes through a BOOL of the export (`PLCopenLdPower_<n>`) to what
/// stands to the right. The networks run in the order the branches did.
fn without_branch_boxes(document: &Document, name: &str, declarations: &str) -> Result<(Document, String), String> {
    let has_box = |rung: &Rung| rung.branches.iter().flat_map(|branch| branch.iter()).any(Contact::is_box);
    if !document.rungs.iter().any(has_box) {
        return Ok((document.clone(), declarations.to_owned()));
    }
    let mut used: BTreeSet<_> = st_language::lex(declarations, st_language::Dialect::Portable).iter().map(|t| declarations[t.bytes.clone()].to_ascii_uppercase()).collect();
    used.insert(name.to_ascii_uppercase());
    let mut number = 0u32;
    let mut generated = String::new();
    let mut fresh = || loop {
        number += 1;
        let power = format!("PLCopenLdPower_{number}");
        if used.insert(power.to_ascii_uppercase()) {
            generated.push_str(&format!("    {power} : BOOL;\n"));
            return power;
        }
    };
    let mut rungs = Vec::new();
    for original in &document.rungs {
        let mut rung = original.clone();
        if !has_box(&rung) {
            rungs.push(rung);
            continue;
        }
        // A jump to this network must also reach the networks before it.
        let label = std::mem::take(&mut rung.label);
        let start = rungs.len();
        // A block may write what another branch reads, so each branch is then read in its turn.
        let in_turn = rung.branches.len() > 1 && rung.branch_boxes().next().is_some();
        for series in &mut rung.branches {
            let mut left: Vec<Contact> = Vec::new();
            let mut power = String::new();
            let mut stage = |left: Vec<Contact>, mut of: Rung| {
                let power = fresh();
                of.name = format!("{} (branch)", original.name);
                of.comment = "Export-only network for a box in a branch of the next network. Source project unchanged.".into();
                of.enabled = original.enabled;
                of.output = power.clone();
                of.branches = vec![Branch { contacts: left }];
                rungs.push(of);
                power
            };
            for contact in std::mem::take(&mut series.contacts) {
                if !contact.is_box() {
                    left.push(contact);
                    continue;
                }
                let of = Rung { timer: contact.timer, counter: contact.counter, block: contact.block.map(|block| *block), ..Rung::default() };
                power = stage(std::mem::take(&mut left), of);
                left.push(Contact::on(&power, false));
            }
            let only_power = left.len() == 1 && !power.is_empty() && left[0].variable == power;
            if in_turn && !only_power {
                let power = stage(std::mem::take(&mut left), Rung::default());
                left.push(Contact::on(&power, false));
            }
            series.contacts = left;
        }
        rungs[start].label = label;
        rungs.push(rung);
    }
    if rungs.len() > 128 {
        return Err(format!("Program {name:?}: native LD requires {} networks with the boxes in branches as networks of their own, exceeding the limit of 128. Use ST export.", rungs.len()));
    }
    Ok((Document { schema_version: document.schema_version, rungs }, format!("{declarations}\nVAR\n{generated}END_VAR\n")))
}

/// A box without a declared instance gets one in the export's declarations
/// (`PLCopenLdBlock_<n> : Type;`), so native LD can name it.
fn with_block_instances(document: &Document, name: &str, declarations: &str) -> Result<(Document, String), String> {
    let mut document = document.clone();
    if let Some(block) = document.rungs.iter().flat_map(|rung| rung.boxes()).find(|block| block.function().is_some()) {
        return Err(format!("Native LD cannot carry the function {} in a box yet; export the program as ST.", block.type_name.trim()));
    }
    if !document.rungs.iter().flat_map(|rung| rung.boxes()).any(|block| block.instance.trim().is_empty()) {
        return Ok((document, declarations.to_owned()));
    }
    let mut used: BTreeSet<_> = st_language::lex(declarations, st_language::Dialect::Portable).iter().map(|t| declarations[t.bytes.clone()].to_ascii_uppercase()).collect();
    used.insert(name.to_ascii_uppercase());
    let mut number = 0u32;
    let mut generated = String::new();
    for block in document.rungs.iter_mut().flat_map(|rung| rung.block.iter_mut().chain(rung.more_blocks.iter_mut())).filter(|block| block.instance.trim().is_empty()) {
        let instance = loop {
            number = number.checked_add(1).ok_or("Native LD exhausted block instance names")?;
            let candidate = format!("PLCopenLdBlock_{number}");
            if used.insert(candidate.to_ascii_uppercase()) { break candidate; }
        };
        generated.push_str(&format!("    {instance} : {};\n", block.type_name.trim()));
        block.instance = instance;
    }
    Ok((document, format!("{declarations}\nVAR\n{generated}END_VAR\n")))
}

/// Visits the edge contacts of a series, nested ones included, with their place ("2" or
/// "2, parallel 1, contact 1"); a contact comes before the branches that go round it.
fn edge_contacts(contacts: &mut [Contact], prefix: &str, visit: &mut dyn FnMut(String, &mut Contact) -> Result<(), String>) -> Result<(), String> {
    for (index, contact) in contacts.iter_mut().enumerate() {
        let place = format!("{prefix}{}", index + 1);
        if matches!(contact.edge, Edge::Rising | Edge::Falling | Edge::FallingInitialPulse) { visit(place.clone(), contact)?; }
        for (number, branch) in contact.parallel.iter_mut().enumerate() {
            edge_contacts(branch, &format!("{place}, parallel {}, contact ", number + 1), visit)?;
        }
    }
    Ok(())
}

/// The room the box of a function block of the project takes before the coils.
const BLOCK_SLOT: usize = 420;
/// The distance between two pins of that box.
const BLOCK_ROW: usize = 40;

/// Writes the box of a function block of the project as a TC6 block with its instance: the
/// rung's power on EN or one of its BOOL inputs, the other values as inVariables, the outputs
/// copied to variables as outVariables (kept out of the execution order, like a timer's ET).
/// VAR_IN_OUT pins come first, in both columns; then inputs on the left, outputs on the right.
/// Returns the block's id and its rows of pins.
fn block_xml(xml: &mut String, next: &mut u64, block: &crate::ladder_blocks::LdBlock, ends: &[(u64, bool)], comparison_end: Option<u64>, from_box: Option<&str>, (x, y): (usize, usize)) -> Result<(u64, usize), String> {
    let instance = block.instance.trim();
    if block.function().is_some() {
        return Err(format!("Native LD cannot carry the function {} in a box yet; export the program as ST.", block.type_name.trim()));
    }
    if instance.is_empty() {
        return Err(format!("Native LD needs a declared instance for the {} box (the LD export declares one).", block.type_name.trim()));
    }
    let interface = crate::ladder_blocks::find(block.type_name.trim());
    let place = |pin: &str| interface.as_ref().and_then(|i| i.pins.iter().position(|p| p.name.eq_ignore_ascii_case(pin))).unwrap_or(usize::MAX);
    let in_out = |pin: &str| interface.as_ref().and_then(|i| i.pin(pin)).is_some_and(|p| p.direction == crate::user_fb::Direction::InOut);
    let mut values: Vec<(&String, &str)> = block.inputs.iter().map(|(pin, value)| (pin, value.trim())).filter(|(_, value)| !value.is_empty()).collect();
    values.sort_by_key(|(pin, _)| (!in_out(pin), place(pin)));
    let mut outputs: Vec<(&String, &str)> = block.outputs.iter().map(|(pin, target)| (pin, target.trim())).filter(|(_, target)| !target.is_empty()).collect();
    outputs.sort_by_key(|(pin, _)| place(pin));
    let id = *next;
    *next += 1;
    let left = x + 120;
    let at = |row: usize| 20 + row * BLOCK_ROW;
    let formal = |from: u64, rail: bool| match from_box {
        Some(pin) => format!(" formalParameter=\"{}\"", escape(pin)),
        None if rail || comparison_end == Some(from) => " formalParameter=\"OUT\"".to_owned(),
        None => String::new(),
    };
    let power: String = ends.iter().map(|(from, rail)| format!("<connection refLocalId=\"{from}\"{}><position x=\"{left}\" y=\"{}\"/></connection>", formal(*from, *rail), y + 20)).collect();
    let mut inputs = format!("<variable formalParameter=\"{}\"><connectionPointIn><relPosition x=\"0\" y=\"20\"/>{power}</connectionPointIn></variable>", escape(block.power_in_label()));
    let mut in_outs = String::new();
    let shared = values.iter().filter(|(pin, _)| in_out(pin)).count();
    let mut row = 1;
    for (pin, value) in &values {
        let source = *next;
        *next += 1;
        xml.push_str(&format!("<inVariable localId=\"{source}\" executionOrderId=\"{source}\" width=\"100\" height=\"40\"><position x=\"{x}\" y=\"{}\"/><connectionPointOut><relPosition x=\"100\" y=\"20\"/></connectionPointOut><expression>{}</expression></inVariable>", y + at(row) - 20, escape(value)));
        let point = format!("<connectionPointIn><relPosition x=\"0\" y=\"{}\"/><connection refLocalId=\"{source}\"/></connectionPointIn>", at(row));
        if in_out(pin) {
            in_outs.push_str(&format!("<variable formalParameter=\"{}\">{point}<connectionPointOut><relPosition x=\"140\" y=\"{}\"/></connectionPointOut></variable>", escape(pin), at(row)));
        } else {
            inputs.push_str(&format!("<variable formalParameter=\"{}\">{point}</variable>", escape(pin)));
        }
        row += 1;
    }
    let power_out = block.power_out_label();
    let pin_out = |pin: &str, row: usize| format!("<variable formalParameter=\"{}\"><connectionPointOut><relPosition x=\"140\" y=\"{}\"/></connectionPointOut></variable>", escape(pin), at(row));
    let mut pins = pin_out(power_out, 0);
    let mut copies = String::new();
    let mut right = 1 + shared;
    for (pin, target) in &outputs {
        let row = if pin.eq_ignore_ascii_case(power_out) { 0 } else {
            pins.push_str(&pin_out(pin, right));
            right += 1;
            right - 1
        };
        let copy = *next;
        *next += 1;
        copies.push_str(&format!("<outVariable localId=\"{copy}\" width=\"100\" height=\"40\"><position x=\"{}\" y=\"{}\"/><connectionPointIn><relPosition x=\"0\" y=\"20\"/><connection refLocalId=\"{id}\" formalParameter=\"{}\"><position x=\"{}\" y=\"{}\"/></connection></connectionPointIn><expression>{}</expression></outVariable>", left + 160, y + at(row) - 20, escape(pin), left + 140, y + at(row), escape(target)));
    }
    let rows = row.max(right);
    xml.push_str(&format!("<block localId=\"{id}\" typeName=\"{}\" instanceName=\"{}\" width=\"140\" height=\"{}\"><position x=\"{left}\" y=\"{y}\"/><inputVariables>{inputs}</inputVariables><inOutVariables>{in_outs}</inOutVariables><outputVariables>{pins}</outputVariables></block>", escape(block.type_name.trim()), escape(instance), rows * BLOCK_ROW));
    xml.push_str(&copies);
    Ok((id, rows))
}

pub fn body(document: &Document, name: &str, declarations: &str) -> Result<String, String> {
    document.compile(name, declarations)?;
    if document.rungs.is_empty() {
        return Err("Native LD export requires at least one rung.".into());
    }
    let comparison_variables=if document.rungs.iter().any(|r|r.comparison.is_some()) {Some(crate::bindings::with_members(crate::bindings::variables(declarations)?))} else {None};
    let mut used_names:BTreeSet<_>=st_language::lex(declarations,st_language::Dialect::Portable).iter().map(|t|declarations[t.bytes.clone()].to_ascii_uppercase()).collect();
    used_names.insert(name.to_ascii_uppercase());
    let mut timer_number=0u32;
    let mut counter_number=0u32;
    let mut xml = String::from("<LD>");
    let mut next = 1u64;
    let mut y = if document.rungs.iter().any(|r|r.timer.as_ref().is_some_and(|t|!t.elapsed.trim().is_empty()) || r.counter.as_ref().is_some_and(|c|!c.value.trim().is_empty())) {60usize} else {20usize};
    check_native_networks(document,name,true)?;
    for rung in &document.rungs {
        let ctud=rung.counter.as_ref().is_some_and(|c|c.kind==crate::ladder::CounterKind::Ctud);
        let counter_output=if ctud {if rung.counter.as_ref().unwrap().lower_output {"QD"}else{"QU"}}else{"Q"};
        let counter_q_offset=if counter_output=="QD" {60}else{20};
        // A jump label stands above its network, before it in execution order.
        if !rung.label.trim().is_empty() {
            let id = next;
            next += 1;
            xml.push_str(&format!("<label localId=\"{id}\" executionOrderId=\"{id}\" label=\"{}\" height=\"20\" width=\"80\"><position x=\"20\" y=\"{y}\"/></label>", escape(rung.label.trim())));
            y += 30;
        }
        let left = next;
        next += 1;
        let nested: usize = rung.branches.iter().map(|branch| nested_rows(branch)).sum();
        xml.push_str(&format!("<leftPowerRail localId=\"{left}\" executionOrderId=\"{left}\" height=\"{}\" width=\"10\"><position x=\"20\" y=\"{y}\"/><connectionPointOut formalParameter=\"OUT\"><relPosition x=\"10\" y=\"20\"/></connectionPointOut></leftPowerRail>",(rung.branches.len()+nested)*60));
        let mut ends = Vec::new();
        // Nested parallel branches go in rows under all the network's branches.
        let mut rows = 0;
        for (branch_index, branch) in rung.branches.iter().enumerate() {
            let place = Place { x: 100, y: y + branch_index * 60, rows_y: y + rung.branches.len() * 60 };
            ends.extend(series_xml(&mut xml, &mut next, branch, vec![(left, true)], place, &mut rows));
        }
        // A comparison is evaluated unconditionally, then ANDed with rung power.
        // Avoid EN/ENO semantics: a disabled function call could retain an old OUT.
        let comparison_end = if let Some(comparison) = &rung.comparison {
            use crate::ladder::CompareOp;
            let kind = match comparison.operator { CompareOp::Eq=>"EQ",CompareOp::Ne=>"NE",CompareOp::Lt=>"LT",CompareOp::Le=>"LE",CompareOp::Gt=>"GT",CompareOp::Ge=>"GE" };
            let x=200+rung.branches.iter().map(|b| columns(b)).max().unwrap_or(0)*100;
            let left=next; let right=next+1; let compare=next+2; let and=next+3; next+=4;
            for (id,expression,offset) in [(left,&comparison.left,0),(right,&comparison.right,60)] {
                let normalized=crate::ladder::int_operand(comparison_variables.as_ref().unwrap(),expression)?;
                // Signed INT# tokens are not accepted by every consumer compiler.
                let expression=if expression.trim().get(..4).is_some_and(|prefix|prefix.eq_ignore_ascii_case("INT#")) {normalized.as_str()} else {expression.trim()};
                xml.push_str(&format!("<inVariable localId=\"{id}\" executionOrderId=\"{id}\" width=\"100\" height=\"40\"><position x=\"{x}\" y=\"{}\"/><connectionPointOut><relPosition x=\"100\" y=\"20\"/></connectionPointOut><expression>{}</expression></inVariable>",y+offset,escape(expression.trim())));
            }
            let block = |id:u64,kind:&str,inputs:String| format!("<block localId=\"{id}\" typeName=\"{kind}\" width=\"80\" height=\"80\"><position x=\"{}\" y=\"{y}\"/><inputVariables>{inputs}</inputVariables><inOutVariables/><outputVariables><variable formalParameter=\"OUT\"><connectionPointOut><relPosition x=\"80\" y=\"20\"/></connectionPointOut></variable></outputVariables></block>",x+120+if kind=="AND" {100} else {0});
            let pin = |formal:&str,connections:String| format!("<variable formalParameter=\"{formal}\"><connectionPointIn><relPosition x=\"0\" y=\"{}\"/>{connections}</connectionPointIn></variable>",if formal=="IN2" {60} else {20});
            xml.push_str(&block(compare,kind,format!("{}{}",pin("IN1",format!("<connection refLocalId=\"{left}\"/>")),pin("IN2",format!("<connection refLocalId=\"{right}\"/>")))));
            let power=ends.iter().map(|(from,rail)|format!("<connection refLocalId=\"{from}\"{}/>",if *rail {" formalParameter=\"OUT\""} else {""})).collect::<String>();
            xml.push_str(&block(and,"AND",format!("{}{}",pin("IN1",power),pin("IN2",format!("<connection refLocalId=\"{compare}\" formalParameter=\"OUT\"><position x=\"{}\" y=\"{}\"/></connection>",x+200,y+20)))));
            ends=vec![(and,false)]; Some(and)
        } else { None };
        let counter_end=if let Some(counter)=&rung.counter {
            let (kind,clock,control)=match counter.kind {crate::ladder::CounterKind::Ctu=>("CTU","CU","R"),crate::ladder::CounterKind::Ctd=>("CTD","CD","LD"),crate::ladder::CounterKind::Ctud=>("CTUD","CU","R")};
            let instance=loop {
                counter_number=counter_number.checked_add(1).ok_or("Native LD exhausted counter names")?;
                let candidate=format!("PLCopenLdCounter_{counter_number}");
                if default_timer_instance(declarations,&candidate,kind) || used_names.insert(candidate.to_ascii_uppercase()) {break candidate;}
            };
            let reset=next;let preset=next+1;let block=next+2;next+=3;
            let x=200+rung.branches.iter().map(|b| columns(b)).max().unwrap_or(0)*100+if comparison_end.is_some(){320}else{0};
            let bool_value=|value:&str|if value.trim().is_empty(){"FALSE".to_string()}else{value.trim().to_string()};
            let reset_value=bool_value(&counter.control);
            for (id,expression,offset) in [(reset,reset_value,if ctud{80}else{60}),(preset,counter.preset.to_string(),if ctud{160}else{100})] {
                xml.push_str(&format!(r#"<inVariable localId="{id}" executionOrderId="{id}" width="100" height="40"><position x="{x}" y="{}"/><connectionPointOut><relPosition x="100" y="20"/></connectionPointOut><expression>{}</expression></inVariable>"#,y+offset,escape(&expression)));
            }
            let power=ends.iter().map(|(from,rail)|format!(r#"<connection refLocalId="{from}"{}><position x="{}" y="{}"/></connection>"#,if *rail || comparison_end==Some(*from){r#" formalParameter="OUT""#}else{""},if comparison_end==Some(*from){x-20}else{x},y+20)).collect::<String>();
            let pin=|formal:&str,offset,connections:String|format!(r#"<variable formalParameter="{formal}"><connectionPointIn><relPosition x="0" y="{offset}"/>{connections}</connectionPointIn></variable>"#);
            let mut inputs=pin(clock,20,power);
            if ctud {
                for (formal,value,offset) in [("CD",&counter.down,60),("LD",&counter.load,140)] {
                    let id=next;next+=1;
                    xml.push_str(&format!(r#"<inVariable localId="{id}" executionOrderId="{id}" width="100" height="40"><position x="{x}" y="{}"/><connectionPointOut><relPosition x="100" y="20"/></connectionPointOut><expression>{}</expression></inVariable>"#,y+offset-20,escape(&bool_value(value))));
                    inputs.push_str(&pin(formal,offset,format!(r#"<connection refLocalId="{id}"/>"#)));
                }
            }
            inputs.push_str(&pin(control,if ctud{100}else{80},format!(r#"<connection refLocalId="{reset}"/>"#)));
            inputs.push_str(&pin("PV",if ctud{180}else{120},format!(r#"<connection refLocalId="{preset}"/>"#)));
            let output=|formal:&str,offset|format!(r#"<variable formalParameter="{formal}"><connectionPointOut><relPosition x="100" y="{offset}"/></connectionPointOut></variable>"#);
            let outputs=if ctud {format!("{}{}{}",output("QU",20),output("QD",60),output("CV",160))}else{format!("{}{}",output("Q",20),output("CV",100))};
            // Keep this call demand-evaluated; CV and the selected BOOL output belong to this rung.
            xml.push_str(&format!(r#"<block localId="{block}" typeName="{kind}" instanceName="{instance}" width="100" height="{}"><position x="{}" y="{y}"/><inputVariables>{inputs}</inputVariables><inOutVariables/><outputVariables>{outputs}</outputVariables></block>"#,if ctud{180}else{120},x+120));
            if !counter.value.trim().is_empty() {
                let value=next;next+=1;
                // Like ET, an explicitly ordered CV sink could hoist the call above prior coils.
                xml.push_str(&format!(r#"<outVariable localId="{value}" width="100" height="40"><position x="{}" y="{}"/><connectionPointIn><relPosition x="0" y="20"/><connection refLocalId="{block}" formalParameter="CV"><position x="{}" y="{}"/></connection></connectionPointIn><expression>{}</expression></outVariable>"#,x+240,y-40,x+220,y+if ctud{160}else{100},escape(counter.value.trim())));
            }
            ends=vec![(block,false)];Some(block)
        }else{None};
        let timer_end=if let Some(timer)=&rung.timer {
            let kind=match timer.kind {crate::ladder::TimerKind::Ton=>"TON",crate::ladder::TimerKind::Tof=>"TOF",crate::ladder::TimerKind::Tp=>"TP"};
            let instance=loop {
                timer_number=timer_number.checked_add(1).ok_or("Native LD exhausted timer names")?;
                let candidate=format!("PLCopenLdTimer_{timer_number}");
                if default_timer_instance(declarations,&candidate,kind) || used_names.insert(candidate.to_ascii_uppercase()) {break candidate;}
            };
            let preset=next;let block=next+1;next+=2;
            let x=200+rung.branches.iter().map(|b| columns(b)).max().unwrap_or(0)*100+if comparison_end.is_some(){320}else{0}+if counter_end.is_some(){240}else{0};
            xml.push_str(&format!(r#"<inVariable localId="{preset}" executionOrderId="{preset}" width="100" height="40"><position x="{x}" y="{}"/><connectionPointOut><relPosition x="100" y="20"/></connectionPointOut><expression>T#{}ms</expression></inVariable>"#,y+60,timer.preset_ms));
            let power=ends.iter().map(|(from,rail)|{
                let formal=if counter_end==Some(*from){format!(r#" formalParameter="{counter_output}""#)}else if *rail || comparison_end==Some(*from){r#" formalParameter="OUT""#.into()}else{String::new()};
                format!(r#"<connection refLocalId="{from}"{formal}><position x="{}" y="{}"/></connection>"#,if comparison_end==Some(*from) || counter_end==Some(*from){x-20}else{x},y+if counter_end==Some(*from){counter_q_offset}else{20})
            }).collect::<String>();
            // Demand-evaluated within this rung; never hoist calls ahead of prior rung writes.
            xml.push_str(&format!(r#"<block localId="{block}" typeName="{kind}" instanceName="{instance}" width="100" height="100"><position x="{}" y="{y}"/><inputVariables><variable formalParameter="IN"><connectionPointIn><relPosition x="0" y="20"/>{power}</connectionPointIn></variable><variable formalParameter="PT"><connectionPointIn><relPosition x="0" y="80"/><connection refLocalId="{preset}"><position x="{}" y="{}"/></connection></connectionPointIn></variable></inputVariables><inOutVariables/><outputVariables><variable formalParameter="Q"><connectionPointOut><relPosition x="100" y="20"/></connectionPointOut></variable><variable formalParameter="ET"><connectionPointOut><relPosition x="100" y="80"/></connectionPointOut></variable></outputVariables></block>"#,x+120,x+100,y+80));
            // Explicit ET execution IDs are hoisted ahead of LD coils by some consumers.
            // Keep ET in spatial sink order: above its coil, below the previous rung.
            if !timer.elapsed.trim().is_empty() {
                let elapsed=next;next+=1;
                xml.push_str(&format!(r#"<outVariable localId="{elapsed}" width="100" height="40"><position x="{}" y="{}"/><connectionPointIn><relPosition x="0" y="20"/><connection refLocalId="{block}" formalParameter="ET"><position x="{}" y="{}"/></connection></connectionPointIn><expression>{}</expression></outVariable>"#,x+240,y-if rung.counter.as_ref().is_some_and(|c|!c.value.trim().is_empty()){20}else{40},x+220,y+80,escape(timer.elapsed.trim())));
            }
            ends=vec![(block,false)];Some(block)
        } else {None};
        let block_out = rung.boxes().last().map(|block| block.power_out_label().to_owned()).unwrap_or_default();
        // Boxes in series: each takes the power the box before it gives.
        let mut block_end = None;
        let mut block_rows = 0;
        let mut previous_out: Option<&str> = None;
        for (position, block) in rung.boxes().enumerate() {
            let x = 200 + rung.branches.iter().map(|b| columns(b)).max().unwrap_or(0) * 100 + if comparison_end.is_some() {320} else {0} + position * BLOCK_SLOT;
            let (id, rows) = block_xml(&mut xml, &mut next, block, &ends, comparison_end, previous_out, (x, y))?;
            ends = vec![(id, false)];
            block_end = Some(id);
            block_rows = block_rows.max(rows);
            previous_out = Some(block.power_out_label());
        }
        let x = 200 + rung.branches.iter().map(|b| columns(b)).max().unwrap_or(0) * 100 + if comparison_end.is_some() {320} else {0} + if timer_end.is_some() {240} else {0} + if counter_end.is_some() {240} else {0} + rung.boxes().count() * BLOCK_SLOT;
        // The rung's power, shared by its first coil (or jump/return) and its parallel coils.
        let mut power = String::new();
        for (from, rail) in ends {
            let formal = if block_end==Some(from) {format!(" formalParameter=\"{}\"", escape(&block_out))} else if timer_end==Some(from) {" formalParameter=\"Q\"".to_string()} else if counter_end==Some(from) {format!(" formalParameter=\"{counter_output}\"")} else if rail || comparison_end == Some(from) { " formalParameter=\"OUT\"".into() } else { String::new() };
            if comparison_end == Some(from) || timer_end==Some(from) || counter_end==Some(from) || block_end==Some(from) {
                power.push_str(&format!("<connection refLocalId=\"{from}\"{formal}><position x=\"{}\" y=\"{}\"/></connection>",x-20,y+if counter_end==Some(from){counter_q_offset}else{20}));
            } else { power.push_str(&format!("<connection refLocalId=\"{from}\"{formal}/>")); }
        }
        let note = format!("<documentation><xhtml:p>{}</xhtml:p></documentation>", escape(&format!("{}\n{}", rung.name, rung.comment)));
        let first = next;
        next += 1;
        match rung.coil {
            Coil::Jump => xml.push_str(&format!("<jump localId=\"{first}\" executionOrderId=\"{first}\" label=\"{}\" height=\"40\" width=\"60\"><position x=\"{x}\" y=\"{y}\"/><connectionPointIn>{power}</connectionPointIn>{note}</jump>", escape(rung.output.trim()))),
            Coil::Return => xml.push_str(&format!("<return localId=\"{first}\" executionOrderId=\"{first}\" height=\"40\" width=\"60\"><position x=\"{x}\" y=\"{y}\"/><connectionPointIn>{power}</connectionPointIn>{note}</return>")),
            _ => {
                let mut coils = vec![first];
                let all: Vec<(&str, Coil)> = rung.all_coils().collect();
                for (number, (output, kind)) in all.iter().enumerate() {
                    let id = if number == 0 { first } else { let id = next; next += 1; coils.push(id); id };
                    let (negated, storage, edge) = coil_attributes(*kind);
                    let note = if number == 0 { note.as_str() } else { "" };
                    xml.push_str(&format!("<coil localId=\"{id}\" executionOrderId=\"{id}\" negated=\"{negated}\" storage=\"{storage}\"{edge} height=\"40\" width=\"60\"><position x=\"{x}\" y=\"{}\"/><connectionPointIn>{power}</connectionPointIn><connectionPointOut/><variable>{}</variable>{note}</coil>", y + number * 60, escape(output)));
                }
                let right = next;
                next += 1;
                let fed: String = coils.iter().map(|id| format!("<connection refLocalId=\"{id}\"/>")).collect();
                xml.push_str(&format!("<rightPowerRail localId=\"{right}\" executionOrderId=\"{right}\" height=\"{}\" width=\"10\"><position x=\"{}\" y=\"{y}\"/><connectionPointIn>{fed}</connectionPointIn></rightPowerRail>", 40 + 60 * rung.coils.len(), x+100));
            }
        }
        y += ((rung.branches.len() + nested) * 60 + 60).max(if ctud{240}else{0}).max(rung.coils.len() * 60 + 80).max(block_rows * BLOCK_ROW + 60);
    }
    xml.push_str("</LD>");
    if xml.chars().any(|c| {
        (c < ' ' && !matches!(c, '\n' | '\r' | '\t')) || c == '\u{fffe}' || c == '\u{ffff}'
    }) {
        return Err("Invalid XML character in LD metadata.".into());
    }
    Ok(xml)
}
fn integer(n: &Node, key: &str) -> Result<u64, String> {
    let n = n
        .attr(key)?
        .parse::<u64>()
        .map_err(|_| format!("Invalid {key}"))?;
    if n == 0 && key == "executionOrderId" {
        return Err(format!("Invalid {key}"));
    }
    Ok(n)
}
fn flag(n: &Node, key: &str) -> Result<bool, String> {
    match n.attrs.get(key).map(String::as_str).unwrap_or("false") {
        "false" | "0" => Ok(false),
        "true" | "1" => Ok(true),
        _ => Err(format!("Invalid {key}")),
    }
}
fn position(n: &Node) -> Result<(), String> {
    n.attrs(&["x", "y"])?;
    n.empty()?;
    for key in ["x", "y"] {
        let value = n
            .attr(key)?
            .parse::<f32>()
            .map_err(|_| "Invalid LD coordinates")?;
        if !value.is_finite() || value.abs() > 1_000_000. {
            return Err("Invalid LD coordinates.".into());
        }
    }
    Ok(())
}
fn port(n: &Node, incoming: bool, rail: bool) -> Result<(), String> {
    n.attrs(if rail { &["formalParameter"] } else { &[] })?;
    n.children(if incoming {
        &["relPosition", "connection"]
    } else {
        &["relPosition"]
    })?;
    if n.children.iter().any(|n| n.name == "relPosition") {
        position(n.one("relPosition")?)?;
    }
    Ok(())
}
fn variable(n: &Node) -> Result<String, String> {
    let v = n.one("variable")?;
    v.attrs(&[])?;
    if !v.children.is_empty() {
        return Err("Complex LD variable expressions are not supported.".into());
    }
    let text = v.text.trim();
    crate::add_device::valid_name(text, &[]).map_err(str::to_owned)?;
    Ok(text.into())
}
fn refs(n: &Node, nodes: &BTreeMap<u64, &Node>) -> Result<Vec<u64>, String> {
    refs_at(n,n.one("connectionPointIn")?,nodes)
}
fn refs_at(n: &Node, input: &Node, nodes: &BTreeMap<u64, &Node>) -> Result<Vec<u64>,String> {
    port(input, true, false)?;
    let mut result = Vec::new();
    for c in input.children.iter().filter(|c| c.name == "connection") {
        c.attrs(&["refLocalId", "formalParameter"])?;
        c.children(&["position"])?;
        for p in &c.children {
            position(p)?;
        }
        let id = integer(c, "refLocalId")?;
        let producer = nodes.get(&id).ok_or("Missing LD producer")?;
        let formal = c.attrs.get("formalParameter").map(String::as_str);
        if counter_kind(producer).is_some() {
            let outputs=if counter_kind(producer)==Some(crate::ladder::CounterKind::Ctud){&["QU","QD","CV"][..]}else{&["Q","CV"][..]};
            if !formal.is_some_and(|name|outputs.iter().any(|pin|name.eq_ignore_ascii_case(pin))) {return Err("LD counter references must name a declared counter output.".into());}
        } else if project_block(producer) {
            if !formal.is_some_and(|name|crate::add_device::valid_name(name,&[]).is_ok()) {return Err("LD function block references must name an output.".into());}
        } else if timer_kind(producer).is_some() {
            if !formal.is_some_and(|name|["Q","ET"].iter().any(|pin|name.eq_ignore_ascii_case(pin))) {return Err("LD timer references must name Q or ET.".into());}
        } else if producer.name == "leftPowerRail" || producer.name == "block" {
            if formal.is_some_and(|name| !name.eq_ignore_ascii_case("OUT")) {
                return Err("Unsupported left rail output reference.".into());
            }
        } else if formal.is_some() {
            return Err("Unsupported LD formal output reference.".into());
        }
        if let (Some(before), Some(after)) = (execution(producer)?, execution(n)?) {
            if before >= after {
                return Err(
                    "LD connection contradicts execution order or requires feedback.".into(),
                );
            }
        }
        result.push(id);
    }
    if result.is_empty() {
        return Err("Unconnected LD element.".into());
    }
    Ok(result)
}
fn execution(n: &Node) -> Result<Option<u64>, String> {
    if matches!(n.name.as_str(), "leftPowerRail" | "rightPowerRail" | "block" | "outVariable" | "label")
        && !n.attrs.contains_key("executionOrderId")
    {
        return Ok(None);
    }
    integer(n, "executionOrderId").map(Some)
}
fn default_timer_instance(declarations:&str,instance:&str,kind:&str)->bool {
    let tokens:Vec<_>=st_language::lex(declarations,st_language::Dialect::Portable).into_iter().filter(|t|!matches!(t.kind,st_language::Kind::Comment|st_language::Kind::Whitespace)).map(|t|&declarations[t.bytes]).collect();
    !tokens.iter().any(|word|word.eq_ignore_ascii_case("RETAIN")||word.eq_ignore_ascii_case("PERSISTENT")) && tokens.windows(4).enumerate().any(|(index,w)|w[0].eq_ignore_ascii_case(instance)&&w[1]==":"&&w[2].eq_ignore_ascii_case(kind)&&w[3]==";"&&tokens[..index].iter().rev().find(|word|word.eq_ignore_ascii_case("VAR")||word.to_ascii_uppercase().starts_with("VAR_")||word.eq_ignore_ascii_case("END_VAR")).is_some_and(|word|word.eq_ignore_ascii_case("VAR")))
}
fn timer_kind(n:&Node)->Option<crate::ladder::TimerKind> {
    if n.name!="block" {return None;}
    match n.attrs.get("typeName")?.to_ascii_uppercase().as_str() {"TON"=>Some(crate::ladder::TimerKind::Ton),"TOF"=>Some(crate::ladder::TimerKind::Tof),"TP"=>Some(crate::ladder::TimerKind::Tp),_=>None}
}
fn timer_inputs<'a>(n:&'a Node)->Result<BTreeMap<String,&'a Node>,String> {
    let input=n.one("inputVariables")?;input.attrs(&[])?;input.children(&["variable"])?;
    let mut pins=BTreeMap::new();
    for pin in &input.children {
        ordinary_stateful_pin(pin)?;pin.children(&["connectionPointIn"])?;
        let name=pin.attr("formalParameter")?.to_ascii_uppercase();
        if !["IN","PT"].contains(&name.as_str()) || pins.insert(name,pin.one("connectionPointIn")?).is_some() {return Err("LD timer requires exactly IN and PT.".into());}
    }
    if pins.len()!=2 {return Err("LD timer requires exactly IN and PT.".into());}
    let inout=n.one("inOutVariables")?;inout.attrs(&[])?;inout.empty()?;
    let output=n.one("outputVariables")?;output.attrs(&[])?;output.children(&["variable"])?;
    let mut names=BTreeSet::new();
    for pin in &output.children {
        ordinary_stateful_pin(pin)?;pin.children(&["connectionPointOut"])?;port(pin.one("connectionPointOut")?,false,false)?;
        let name=pin.attr("formalParameter")?.to_ascii_uppercase();
        if !["Q","ET"].contains(&name.as_str()) || !names.insert(name) {return Err("Unsupported LD timer output pins.".into());}
    }
    if !names.contains("Q") {return Err("LD timer requires Q output.".into());}
    Ok(pins)
}
/// A function block of the project: a block with an instance that is no timer or counter.
fn project_block(n: &Node) -> bool {
    n.name == "block" && n.attrs.contains_key("instanceName") && timer_kind(n).is_none() && counter_kind(n).is_none()
}

/// A network's box from a function block of the project: the pin fed by the network's power
/// (EN or a BOOL input), the other inputs and VAR_IN_OUT pins from one inVariable each, the
/// outputs copied by outVariables, and the output the coil reads (ENO or a BOOL output).
/// Returns the box, what feeds its power pin, and the elements it used.
/// `read` is the output the coil (or the next box) reads. Returns the box, what feeds its
/// power pin with the output it reads there, and the elements it used.
type BoxRead = (crate::ladder_blocks::LdBlock, Vec<u64>, String, BTreeSet<u64>);
fn block_rung(n: &Node, read: &str, nodes: &BTreeMap<u64, &Node>, earlier: &BTreeSet<u64>) -> Result<BoxRead, String> {
    if n.attrs.contains_key("executionOrderId") {
        return Err("Native LD import of a function block of the project requires a demand-evaluated call without block executionOrderId. Use ST exchange for ordered calls.".into());
    }
    let id = integer(n, "localId")?;
    let name = |pin: &Node| -> Result<String, String> {
        ordinary_stateful_pin(pin)?;
        let name = pin.attr("formalParameter")?.trim();
        crate::add_device::valid_name(name, &[]).map_err(str::to_owned)?;
        Ok(name.to_owned())
    };
    let mut block = crate::ladder_blocks::LdBlock { type_name: n.attr("typeName")?.trim().to_owned(), instance: n.attr("instanceName")?.trim().to_owned(), ..Default::default() };
    let mut members = BTreeSet::from([id]);
    let mut power = None;
    let mut power_read = String::new();
    let mut pins = BTreeSet::new();
    for (group, in_out) in [("inputVariables", false), ("inOutVariables", true)] {
        let list = n.one(group)?;
        list.attrs(&[])?;
        list.children(&["variable"])?;
        for pin in &list.children {
            pin.children(if in_out { &["connectionPointIn", "connectionPointOut"] } else { &["connectionPointIn"] })?;
            let pin_name = name(pin)?;
            if !pins.insert(pin_name.to_ascii_uppercase()) {
                return Err(format!("The LD function block pin {pin_name} is listed twice."));
            }
            if in_out {
                port(pin.one("connectionPointOut")?, false, false)?;
            }
            let from = refs_at(n, pin.one("connectionPointIn")?, nodes)?;
            let value = match from.as_slice() {
                [source] if nodes[source].name == "inVariable" => Some(*source),
                _ => None,
            };
            if let Some(source) = value {
                let input = nodes[&source];
                let expression = input.one("expression")?;
                expression.attrs(&[])?;
                if !expression.children.is_empty() || expression.text.trim().is_empty() || earlier.contains(&source) || !members.insert(source) {
                    return Err(format!("The LD function block pin {pin_name} needs one value of its own."));
                }
                block.inputs.insert(pin_name, expression.text.trim().to_owned());
            } else if in_out || power.is_some() {
                return Err("The network's power goes to one pin of an LD function block; the other pins take values.".into());
            } else {
                block.power_in = if pin_name.eq_ignore_ascii_case("EN") { String::new() } else { pin_name };
                if let [_] = from.as_slice() {
                    power_read = pin.one("connectionPointIn")?.one("connection")?.attrs.get("formalParameter").cloned().unwrap_or_default();
                }
                power = Some(from);
            }
        }
    }
    let power = power.ok_or("An LD function block needs the network's power on EN or a BOOL input.")?;
    let list = n.one("outputVariables")?;
    list.attrs(&[])?;
    list.children(&["variable"])?;
    let mut outputs = BTreeMap::new();
    for pin in &list.children {
        pin.children(&["connectionPointOut"])?;
        port(pin.one("connectionPointOut")?, false, false)?;
        let pin_name = name(pin)?;
        if outputs.insert(pin_name.to_ascii_uppercase(), pin_name.clone()).is_some() {
            return Err(format!("The LD function block pin {pin_name} is listed twice."));
        }
    }
    let read = outputs.get(&read.trim().to_ascii_uppercase()).ok_or("The LD coil must read a listed output of its function block.")?;
    block.power_out = if read.eq_ignore_ascii_case("ENO") { String::new() } else { read.clone() };
    for (copy, output) in nodes.iter().filter(|(_, node)| node.name == "outVariable") {
        let input = output.one("connectionPointIn")?;
        if !input.children.iter().any(|c| c.name == "connection" && c.attrs.get("refLocalId").is_some_and(|r| r.parse::<u64>().ok() == Some(id))) {
            continue;
        }
        if output.attrs.contains_key("executionOrderId") {
            return Err("Ordered LD outVariables of a function block can run before its call; re-export without their executionOrderId or use ST.".into());
        }
        if earlier.contains(copy) || refs(output, nodes)? != vec![id] {
            return Err("An LD function block output is copied by one outVariable of its own.".into());
        }
        let pin = input.one("connection")?.attr("formalParameter")?.trim().to_ascii_uppercase();
        let pin = outputs.get(&pin).ok_or("An LD outVariable reads an output its function block does not list.")?;
        let expression = output.one("expression")?;
        expression.attrs(&[])?;
        if !expression.children.is_empty() || block.outputs.insert(pin.clone(), expression.text.trim().to_owned()).is_some() {
            return Err(format!("The LD function block output {pin} is copied once, to a variable."));
        }
        members.insert(*copy);
    }
    Ok((block, power, power_read, members))
}

fn ordinary_stateful_pin(n:&Node)->Result<(),String> {
    n.attrs(&["formalParameter","negated","edge","storage","hidden"])?;
    if flag(n,"negated")? || flag(n,"hidden")? || n.attrs.get("edge").is_some_and(|s|s!="none") || n.attrs.get("storage").is_some_and(|s|s!="none") {return Err("LD stateful block pins must be ordinary, visible and non-negated.".into());}
    Ok(())
}
fn timer_rung(n:&Node,coil:&Node,nodes:&BTreeMap<u64,&Node>,earlier:&BTreeSet<u64>,previous:u64)->Result<(crate::ladder::Timer,Vec<u64>,BTreeSet<u64>),String> {
    if n.attrs.contains_key("executionOrderId") {return Err("Native LD timer import currently requires demand-evaluated calls without block executionOrderId. Use ST exchange for ordered calls.".into());}
    let connection=coil.one("connectionPointIn")?.one("connection")?;
    if !connection.attrs.get("formalParameter").is_some_and(|s|s.eq_ignore_ascii_case("Q")) {return Err("LD timer coil must read Q.".into());}
    let pins=timer_inputs(n)?;let preset=refs_at(n,pins["PT"],nodes)?;
    if preset.len()!=1 || nodes[&preset[0]].name!="inVariable" {return Err("LD timer requires one fixed TIME preset input.".into());}
    let expression=nodes[&preset[0]].one("expression")?;expression.attrs(&[])?;
    if !expression.children.is_empty() {return Err("Unsupported timer preset expression.".into());}
    let preset_ms=crate::plcopen_fbd_import::duration_milliseconds(expression.text.trim())?;
    if !(1..=3_600_000).contains(&preset_ms) {return Err("LD timer preset must be 1..3600000 whole milliseconds.".into());}
    let id=integer(n,"localId")?;let mut members=BTreeSet::from([id,preset[0]]);let mut elapsed=String::new();
    for (output_id,output) in nodes.iter().filter(|(_,n)|n.name=="outVariable") {
        let connections=output.one("connectionPointIn")?;
        if !connections.children.iter().any(|c|c.name=="connection" && c.attrs.get("refLocalId").and_then(|s|s.parse::<u64>().ok())==Some(id)) {continue;}
        if output.attrs.contains_key("executionOrderId") {return Err("Ordered LD ET outputs can hoist timer calls before earlier coils; re-export with geometric LD sink order or use ST.".into());}
        let output_y=output.one("position")?.attr("y")?.parse::<f32>().map_err(|_|"Invalid ET position")?;
        let coil_y=coil.one("position")?.attr("y")?.parse::<f32>().map_err(|_|"Invalid coil position")?;
        let prior_y=earlier.iter().filter(|id|nodes[id].name=="coil" && **id!=integer(coil,"localId").unwrap()).map(|id|nodes[id].one("position").unwrap().attr("y").unwrap().parse::<f32>().unwrap()).reduce(f32::max);
        if output_y+10.>coil_y || prior_y.is_some_and(|y|output_y<y+10.) {return Err("LD timer ET must be placed after earlier coils and above its own coil.".into());}
        if !elapsed.is_empty() || refs(output,nodes)?!=vec![id] || !connections.one("connection")?.attrs.get("formalParameter").is_some_and(|s|s.eq_ignore_ascii_case("ET")) {return Err("LD timer accepts one ET binding only.".into());}
        if !n.one("outputVariables")?.children.iter().any(|pin|pin.attrs.get("formalParameter").is_some_and(|s|s.eq_ignore_ascii_case("ET"))) {return Err("Undeclared timer ET output.".into());}
        let expr=output.one("expression")?;expr.attrs(&[])?;if !expr.children.is_empty() {return Err("Unsupported timer ET expression.".into());}
        crate::add_device::valid_name(expr.text.trim(),&[]).map_err(str::to_owned)?;elapsed=expr.text.trim().into();members.insert(*output_id);
    }
    let coil_order=integer(coil,"executionOrderId")?;
    for member in &members {
        if earlier.contains(member) || execution(nodes[member])?.is_some_and(|order|order<=previous || order>=coil_order) {return Err("Shared timer elements or interleaved LD timer execution are unsupported.".into());}
    }
    Ok((crate::ladder::Timer {kind:timer_kind(n).ok_or("Unsupported timer kind")?,preset_ms,elapsed},refs_at(n,pins["IN"],nodes)?,members))
}
fn counter_kind(n:&Node)->Option<crate::ladder::CounterKind> {
    if n.name!="block" {return None;}
    match n.attrs.get("typeName")?.to_ascii_uppercase().as_str() {"CTU"=>Some(crate::ladder::CounterKind::Ctu),"CTD"=>Some(crate::ladder::CounterKind::Ctd),"CTUD"=>Some(crate::ladder::CounterKind::Ctud),_=>None}
}
fn counter_inputs<'a>(n:&'a Node)->Result<BTreeMap<String,&'a Node>,String> {
    let kind=counter_kind(n).ok_or("Unsupported LD counter kind")?;
    let (clock,control)=if kind==crate::ladder::CounterKind::Ctd {("CD","LD")}else{("CU","R")};
    let expected=if kind==crate::ladder::CounterKind::Ctud {vec!["CU","CD","R","LD","PV"]}else{vec![clock,control,"PV"]};
    let input=n.one("inputVariables")?;input.attrs(&[])?;input.children(&["variable"])?;
    let mut pins=BTreeMap::new();
    for pin in &input.children {
        ordinary_stateful_pin(pin)?;pin.children(&["connectionPointIn"])?;
        let name=pin.attr("formalParameter")?.to_ascii_uppercase();
        if !expected.contains(&name.as_str()) || pins.insert(name,pin.one("connectionPointIn")?).is_some() {return Err("LD counter requires exactly clock, reset/load and PV inputs.".into());}
    }
    if pins.len()!=expected.len() {return Err("LD counter requires exactly its declared clock/control and PV inputs.".into());}
    let inout=n.one("inOutVariables")?;inout.attrs(&[])?;inout.empty()?;
    let output=n.one("outputVariables")?;output.attrs(&[])?;output.children(&["variable"])?;
    let mut names=BTreeSet::new();
    for pin in &output.children {
        ordinary_stateful_pin(pin)?;pin.children(&["connectionPointOut"])?;port(pin.one("connectionPointOut")?,false,false)?;
        let name=pin.attr("formalParameter")?.to_ascii_uppercase();
        if !(if kind==crate::ladder::CounterKind::Ctud {&["QU","QD","CV"][..]}else{&["Q","CV"][..]}).contains(&name.as_str()) || !names.insert(name) {return Err("Unsupported LD counter output pins.".into());}
    }
    if !(if kind==crate::ladder::CounterKind::Ctud {names.contains("QU")||names.contains("QD")}else{names.contains("Q")}) {return Err("LD counter requires a BOOL counter output.".into());}
    Ok(pins)
}
fn counter_rung(n:&Node,coil:&Node,nodes:&BTreeMap<u64,&Node>,earlier:&BTreeSet<u64>,previous:u64,selected:&str)->Result<(crate::ladder::Counter,Vec<u64>,BTreeSet<u64>),String> {
    if n.attrs.contains_key("executionOrderId") {return Err("Native LD counter import requires demand-evaluated calls without block executionOrderId. Use ST exchange for ordered calls.".into());}
    let kind=counter_kind(n).ok_or("Unsupported LD counter kind")?;
    let output=selected.to_ascii_uppercase();
    if !(if kind==crate::ladder::CounterKind::Ctud {["QU","QD"].contains(&output.as_str())}else{output=="Q"}) {return Err("LD counter must feed the selected BOOL counter output.".into());}
    if !n.one("outputVariables")?.children.iter().any(|pin|pin.attrs.get("formalParameter").is_some_and(|name|name.eq_ignore_ascii_case(&output))) {return Err("Undeclared selected counter output.".into());}
    let (clock,control)=if kind==crate::ladder::CounterKind::Ctd {("CD","LD")}else{("CU","R")};
    let pins=counter_inputs(n)?;let id=integer(n,"localId")?;let mut members=BTreeSet::from([id]);
    let mut expression=|pin:&str|->Result<String,String> {
        let ids=refs_at(n,pins[pin],nodes)?;
        if ids.len()!=1 || nodes[&ids[0]].name!="inVariable" {return Err("LD counter preset/control requires one simple input variable.".into());}
        members.insert(ids[0]);let expr=nodes[&ids[0]].one("expression")?;expr.attrs(&[])?;
        if !expr.children.is_empty() || expr.text.trim().is_empty() {return Err("Unsupported LD counter input expression.".into());}
        Ok(expr.text.trim().into())
    };
    let preset=crate::ladder::int_operand(&BTreeMap::new(),&expression("PV")?)?.parse::<u16>().map_err(|_|"LD counter preset must be a fixed INT in 1..32767")?;
    if !(1..=32767).contains(&preset) {return Err("LD counter preset must be a fixed INT in 1..32767.".into());}
    let control=expression(control)?;
    let (down,load)=if kind==crate::ladder::CounterKind::Ctud {(expression("CD")?,expression("LD")?)}else{(String::new(),String::new())};
    for binding in [&control,&down,&load].iter().filter(|value|!value.is_empty()) {
        if !binding.eq_ignore_ascii_case("TRUE") && !binding.eq_ignore_ascii_case("FALSE") {crate::add_device::valid_name(binding,&[]).map_err(str::to_owned)?;}
    }
    let mut value=String::new();
    for (output_id,output) in nodes.iter().filter(|(_,n)|n.name=="outVariable") {
        let connections=output.one("connectionPointIn")?;
        if !connections.children.iter().any(|c|c.name=="connection" && c.attrs.get("refLocalId").and_then(|s|s.parse::<u64>().ok())==Some(id)) {continue;}
        if output.attrs.contains_key("executionOrderId") {return Err("Ordered LD CV outputs can hoist counter calls before earlier coils; re-export with geometric LD sink order or use ST.".into());}
        let output_y=output.one("position")?.attr("y")?.parse::<f32>().map_err(|_|"Invalid CV position")?;
        let coil_y=coil.one("position")?.attr("y")?.parse::<f32>().map_err(|_|"Invalid coil position")?;
        let prior_y=earlier.iter().filter(|id|nodes[id].name=="coil" && **id!=integer(coil,"localId").unwrap()).map(|id|nodes[id].one("position").unwrap().attr("y").unwrap().parse::<f32>().unwrap()).reduce(f32::max);
        if output_y+10.>coil_y || prior_y.is_some_and(|y|output_y<y+10.) {return Err("LD counter CV must be placed after earlier coils and above its own coil.".into());}
        if !value.is_empty() || refs(output,nodes)?!=vec![id] || !connections.one("connection")?.attrs.get("formalParameter").is_some_and(|s|s.eq_ignore_ascii_case("CV")) {return Err("LD counter accepts one CV binding only.".into());}
        if !n.one("outputVariables")?.children.iter().any(|pin|pin.attrs.get("formalParameter").is_some_and(|s|s.eq_ignore_ascii_case("CV"))) {return Err("Undeclared counter CV output.".into());}
        let expr=output.one("expression")?;expr.attrs(&[])?;if !expr.children.is_empty() {return Err("Unsupported counter CV expression.".into());}
        crate::add_device::valid_name(expr.text.trim(),&[]).map_err(str::to_owned)?;value=expr.text.trim().into();members.insert(*output_id);
    }
    let coil_order=integer(coil,"executionOrderId")?;
    for member in &members {
        if earlier.contains(member) || execution(nodes[member])?.is_some_and(|order|order<=previous || order>=coil_order) {return Err("Shared counter elements or interleaved LD counter execution are unsupported.".into());}
    }
    Ok((crate::ladder::Counter {kind,preset,control,value,down,load,lower_output:output=="QD"},refs_at(n,pins[clock],nodes)?,members))
}
// Stateless standard comparisons may invert OUT; AND and all input pins remain ordinary.
fn comparison_inputs<'a>(n: &'a Node) -> Result<BTreeMap<String,&'a Node>,String> {
    let input=n.one("inputVariables")?; input.attrs(&[])?; input.children(&["variable"])?;
    let mut pins=BTreeMap::new();
    for pin in &input.children {
        pin.attrs(&["formalParameter","negated","edge","storage","hidden"])?;
        if flag(pin,"negated")? || flag(pin,"hidden")? || pin.attrs.get("edge").is_some_and(|v|v!="none") || pin.attrs.get("storage").is_some_and(|v|v!="none") { return Err("Unsupported LD comparison pin polarity or state.".into()); }
        pin.children(&["connectionPointIn"])?;
        let name=pin.attr("formalParameter")?.to_ascii_uppercase();
        if !["IN1","IN2"].contains(&name.as_str()) || pins.insert(name,pin.one("connectionPointIn")?).is_some() { return Err("LD comparison requires exactly IN1 and IN2.".into()); }
    }
    if pins.len()!=2 { return Err("LD comparison requires exactly IN1 and IN2.".into()); }
    let inout=n.one("inOutVariables")?;inout.attrs(&[])?;inout.empty()?;
    let output=n.one("outputVariables")?;output.attrs(&[])?;output.children(&["variable"])?;
    let pin=output.one("variable")?;
    pin.attrs(&["formalParameter","negated","edge","storage","hidden"])?;
    if !pin.attr("formalParameter")?.eq_ignore_ascii_case("OUT") || (flag(pin,"negated")? && !matches!(n.attr("typeName")?.to_ascii_uppercase().as_str(),"EQ"|"NE"|"LT"|"LE"|"GT"|"GE")) || flag(pin,"hidden")? || pin.attrs.get("edge").is_some_and(|v|v!="none") || pin.attrs.get("storage").is_some_and(|v|v!="none") { return Err("LD comparison requires one ordinary OUT pin.".into()); }
    pin.children(&["connectionPointOut"])?;port(pin.one("connectionPointOut")?,false,false)?;
    Ok(pins)
}
fn comparison_rung(and: &Node,nodes: &BTreeMap<u64,&Node>,earlier: &BTreeSet<u64>,previous_coil:u64,coil_order:u64) -> Result<(Comparison,Vec<u64>,BTreeSet<u64>),String> {
    let (cmp,power)=if and.attr("typeName")?.eq_ignore_ascii_case("AND") {
        let pins=comparison_inputs(and)?;
        let first=refs_at(and,pins["IN1"],nodes)?;
        let second=refs_at(and,pins["IN2"],nodes)?;
        let is_comparison=|ids:&[u64]| ids.len()==1 && nodes[&ids[0]].name=="block" && nodes[&ids[0]].attrs.get("typeName").is_some_and(|name|["EQ","NE","LT","LE","GT","GE"].iter().any(|kind|name.eq_ignore_ascii_case(kind)));
        // AND is commutative for its two BOOL inputs; comparison operands are not.
        let (result,power)=match (is_comparison(&first),is_comparison(&second)) {
            (true,false)=>(first,second),(false,true)=>(second,first),
            _=>return Err("LD rung-power AND requires exactly one standard comparison result.".into())
        };
        if power.iter().collect::<BTreeSet<_>>().len()!=power.len() {return Err("Duplicate LD rung-power connection.".into());}
        (nodes[&result[0]],power)
    } else { (and,Vec::new()) };
    if cmp.name!="block" {return Err("Missing LD comparison block.".into());}
    let operator=match cmp.attr("typeName")?.to_ascii_uppercase().as_str() {"EQ"=>CompareOp::Eq,"NE"=>CompareOp::Ne,"LT"=>CompareOp::Lt,"LE"=>CompareOp::Le,"GT"=>CompareOp::Gt,"GE"=>CompareOp::Ge,_=>return Err("Unsupported LD comparison operator.".into())};
    let operator=if flag(cmp.one("outputVariables")?.one("variable")?,"negated")? {
        match operator {CompareOp::Eq=>CompareOp::Ne,CompareOp::Ne=>CompareOp::Eq,CompareOp::Lt=>CompareOp::Ge,CompareOp::Le=>CompareOp::Gt,CompareOp::Gt=>CompareOp::Le,CompareOp::Ge=>CompareOp::Lt}
    } else {operator};
    let inputs=comparison_inputs(cmp)?;
    let mut members=BTreeSet::from([integer(and,"localId")?,integer(cmp,"localId")?]);
    let mut values=Vec::new();
    let mut immutable_inputs=BTreeSet::new();
    for name in ["IN1","IN2"] {
        let ids=refs_at(cmp,inputs[name],nodes)?;
        if ids.len()!=1 {return Err("LD comparison operands require one simple input each.".into());}
        let node=nodes[&ids[0]];
        if node.name!="inVariable" {return Err("LD comparison operands require simple INT inputs.".into());}
        members.insert(ids[0]);
        port(node.one("connectionPointOut")?,false,false)?;
        let expr=node.one("expression")?;expr.attrs(&[])?;
        if !expr.children.is_empty() || expr.text.trim().is_empty() || expr.text.len()>128 {return Err("Unsupported LD comparison expression.".into());}
        if crate::ladder::int_operand(&BTreeMap::new(),expr.text.trim()).is_ok() {immutable_inputs.insert(ids[0]);}
        values.push(expr.text.trim().to_string());
    }
    for id in &members {
        let order=execution(nodes[id])?;
        if order.is_some_and(|order|order>=coil_order) || (!immutable_inputs.contains(id) && (earlier.contains(id) || order.is_some_and(|order|order<=previous_coil))) {
            return Err("Shared mutable inputs/blocks or interleaved LD comparison elements are not supported.".into());
        }
    }
    Ok((Comparison {operator,left:values.remove(0),right:values.remove(0)},power,members))
}
// Enumerate paths within a coil's evaluation interval. Level contacts are pure;
// duplicated rising contacts start with equal history and sample every call,
// independently of incoming power, so their pulse histories remain equal.
struct Paths<'a> {
    nodes: &'a BTreeMap<u64, &'a Node>,
    startup: Option<crate::plcopen_import::FTrigStartup>,
    previous_coil: u64,
    coil_order:u64,
    earlier: &'a BTreeSet<u64>,
    members: BTreeSet<u64>,
    left: Option<u64>,
    branches: Vec<Branch>,
}
impl Paths<'_> {
    fn visit(&mut self, current: u64, chain: &mut Vec<Contact>) -> Result<(), String> {
        let n = self.nodes[&current];
        if n.name == "leftPowerRail" {
            if self.left.is_some_and(|id| id != current) {
                return Err("LD rung spans multiple left rails.".into());
            }
            self.left = Some(current);
            if self.branches.len() >= 16 {
                return Err("LD branch expansion exceeds 16 paths.".into());
            }
            self.branches.push(Branch {
                contacts: chain.iter().rev().cloned().collect(),
            });
            return Ok(());
        }
        if n.name != "contact" || self.earlier.contains(&current) || chain.len() >= 32 {
            return Err(
                "LD requires level contact paths of at most 32 contacts, owned by one coil.".into(),
            );
        }
        if integer(n, "executionOrderId")? <= self.previous_coil || integer(n,"executionOrderId")? >= self.coil_order {
            return Err("LD contact execution interleaves ordered rungs.".into());
        }
        self.members.insert(current);
        chain.push(Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
            variable: variable(n)?,
            normally_closed: flag(n, "negated")?,
            edge: contact_edge(n, self.startup)?,
        });
        let incoming = refs(n, self.nodes)?;
        if incoming.iter().collect::<BTreeSet<_>>().len() != incoming.len() {
            return Err("Duplicate LD contact connection.".into());
        }
        for from in incoming {
            self.visit(from, chain)?;
        }
        chain.pop();
        Ok(())
    }
}
/// A series-parallel term of contacts (by local ID) while a network is rebuilt.
enum Term {
    Contact(u64),
    Series(Vec<Term>),
    Parallel(Vec<Term>),
}

impl Term {
    fn top(&self, y: &BTreeMap<u64, f32>) -> f32 {
        match self {
            Term::Contact(id) => y[id],
            Term::Series(items) | Term::Parallel(items) => items.iter().map(|item| item.top(y)).fold(f32::MAX, f32::min),
        }
    }

    /// The contacts in series, a parallel term as an anchor contact with its branches.
    fn series(self, contacts: &BTreeMap<u64, Contact>, y: &BTreeMap<u64, f32>) -> Option<Vec<Contact>> {
        match self {
            Term::Contact(id) => Some(vec![contacts[&id].clone()]),
            Term::Series(items) => {
                let mut result = Vec::new();
                for item in items {
                    result.extend(item.series(contacts, y)?);
                }
                Some(result)
            }
            Term::Parallel(mut items) => {
                items.sort_by(|a, b| a.top(y).total_cmp(&b.top(y)));
                let mut alternatives = Vec::new();
                for item in items {
                    alternatives.push(item.series(contacts, y)?);
                }
                // The upper alternative whose first contact has no branches of its own carries the rest.
                let main = alternatives.iter().position(|series| series.first().is_some_and(|first| first.parallel.is_empty()))?;
                let mut series = alternatives.remove(main);
                series[0].bridges = series.len() - 1;
                series[0].parallel = alternatives.into_iter().map(|contacts| Branch { contacts }).collect();
                Some(series)
            }
        }
    }
}

/// Rebuilds a network whose paths share contacts as branches with nested parallel
/// connections. Each contact is an edge between two junctions: the set of elements feeding
/// it, and the set feeding the elements it feeds. None when the graph is not series-parallel.
fn nested_branches(incoming: &[u64], members: &BTreeSet<u64>, left: u64, nodes: &BTreeMap<u64, &Node>, startup: Option<crate::plcopen_import::FTrigStartup>) -> Result<Option<Vec<Branch>>, String> {
    let key = |mut refs: Vec<u64>| { refs.sort_unstable(); refs };
    let sink = key(incoming.to_vec());
    let source = vec![left];
    if sink.contains(&left) {
        return Ok(None);
    }
    let mut contacts = BTreeMap::new();
    let mut y = BTreeMap::new();
    let mut tails = BTreeMap::new();
    for id in members {
        let n = nodes[id];
        contacts.insert(*id, Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(), variable: variable(n)?, normally_closed: flag(n, "negated")?, edge: contact_edge(n, startup)? });
        y.insert(*id, n.one("position")?.attr("y")?.parse::<f32>().map_err(|_| "Invalid contact position")?);
        let tail = key(refs(n, nodes)?);
        if tail.contains(&left) && tail.len() > 1 {
            return Ok(None);
        }
        tails.insert(*id, tail);
    }
    let mut edges: Vec<(Vec<u64>, Vec<u64>, Term)> = Vec::new();
    for id in members {
        let mut heads: BTreeSet<&Vec<u64>> = tails.values().filter(|tail| tail.contains(id)).collect();
        if sink.contains(id) {
            heads.insert(&sink);
        }
        if heads.len() != 1 {
            return Ok(None);
        }
        let head = heads.into_iter().next().unwrap().clone();
        edges.push((tails[id].clone(), head, Term::Contact(*id)));
    }
    loop {
        if edges.len() == 1 && edges[0].0 == source && edges[0].1 == sink {
            break;
        }
        let mut changed = false;
        // Edges between the same junctions are in parallel.
        'parallel: for a in 0..edges.len() {
            for b in a + 1..edges.len() {
                if edges[a].0 == edges[b].0 && edges[a].1 == edges[b].1 {
                    let (_, _, second) = edges.remove(b);
                    let first = std::mem::replace(&mut edges[a].2, Term::Series(Vec::new()));
                    let mut items = match first { Term::Parallel(items) => items, other => vec![other] };
                    match second { Term::Parallel(more) => items.extend(more), other => items.push(other) }
                    edges[a].2 = Term::Parallel(items);
                    changed = true;
                    break 'parallel;
                }
            }
        }
        if !changed {
            // A junction with one edge in and one out joins them in series.
            for index in 0..edges.len() {
                let junction = edges[index].1.clone();
                if junction == sink { continue; }
                let into: Vec<usize> = (0..edges.len()).filter(|i| edges[*i].1 == junction).collect();
                let out: Vec<usize> = (0..edges.len()).filter(|i| edges[*i].0 == junction).collect();
                if into.len() == 1 && out.len() == 1 && into[0] != out[0] {
                    let (_, head, second) = edges.remove(out[0]);
                    let at = if out[0] < into[0] { into[0] - 1 } else { into[0] };
                    let first = std::mem::replace(&mut edges[at].2, Term::Series(Vec::new()));
                    let mut items = match first { Term::Series(items) => items, other => vec![other] };
                    match second { Term::Series(more) => items.extend(more), other => items.push(other) }
                    edges[at] = (edges[at].0.clone(), head, Term::Series(items));
                    changed = true;
                    break;
                }
            }
        }
        if !changed {
            return Ok(None);
        }
    }
    let term = edges.remove(0).2;
    let alternatives = match term { Term::Parallel(mut items) => { items.sort_by(|a, b| a.top(&y).total_cmp(&b.top(&y))); items } other => vec![other] };
    let mut branches = Vec::new();
    for alternative in alternatives {
        let Some(contacts) = alternative.series(&contacts, &y) else { return Ok(None) };
        if crate::ladder::check_nesting(&contacts, 0).is_err() || contacts.len() > 32 {
            return Ok(None);
        }
        branches.push(Branch { contacts });
    }
    Ok((branches.len() <= 16).then_some(branches))
}

fn contact_edge(n: &Node, startup: Option<crate::plcopen_import::FTrigStartup>) -> Result<Edge, String> {
    match n.attrs.get("edge").map(String::as_str).unwrap_or("none") {
        "none" => Ok(Edge::Level),
        "rising" if !flag(n, "negated")? => Ok(Edge::Rising),
        "falling" if !flag(n, "negated")? => match startup {
            Some(crate::plcopen_import::FTrigStartup::InitialPulse) => Ok(Edge::FallingInitialPulse),
            Some(crate::plcopen_import::FTrigStartup::WaitForTransition) => Ok(Edge::Falling),
            None => Err(crate::plcopen_import::F_TRIG_STARTUP_REQUIRED.into()),
        },
        _ => Err("Unsupported LD contact edge/negation combination.".into()),
    }
}
pub(super) fn parse(ld: &Node, name: &str, declarations: &str, startup: Option<crate::plcopen_import::FTrigStartup>) -> Result<Document, String> {
    ld.attrs(&[])?;
    ld.children(&["leftPowerRail", "rightPowerRail", "contact", "coil", "block", "inVariable", "outVariable", "label", "jump", "return"])?;
    let mut nodes = BTreeMap::new();
    let mut orders = BTreeSet::new();
    let mut instances=BTreeSet::new();
    let variables=crate::bindings::with_members(crate::bindings::variables(declarations)?);
    for n in &ld.children {
        n.attrs(if n.name == "contact" || n.name == "coil" {
            &[
                "localId",
                "executionOrderId",
                "height",
                "width",
                "negated",
                "storage",
                "edge",
            ]
        } else if timer_kind(n).is_some() || counter_kind(n).is_some() || project_block(n) {
            &["localId", "executionOrderId", "height", "width", "typeName", "instanceName"]
        } else if n.name=="block" {
            &["localId", "executionOrderId", "height", "width", "typeName"]
        } else if n.name == "label" || n.name == "jump" {
            &["localId", "executionOrderId", "height", "width", "label"]
        } else {
            &["localId", "executionOrderId", "height", "width"]
        })?;
        n.children(match n.name.as_str() {
            "block" => &["position","inputVariables","inOutVariables","outputVariables"],
            "inVariable" => &["position","connectionPointOut","expression"],
            "outVariable" => &["position","connectionPointIn","expression"],
            "leftPowerRail" => &["position", "connectionPointOut"],
            "rightPowerRail" => &["position", "connectionPointIn"],
            "label" => &["position"],
            "jump" | "return" => &["position", "connectionPointIn", "documentation"],
            _ => &[
                "position",
                "connectionPointIn",
                "connectionPointOut",
                "variable",
                "documentation",
            ],
        })?;
        position(n.one("position")?)?;
        if timer_kind(n).is_some() {
            timer_inputs(n)?;
            let instance=n.attr("instanceName")?;crate::add_device::valid_name(instance,&[]).map_err(str::to_owned)?;
            if !instances.insert(instance.to_ascii_uppercase()) {return Err("Shared LD timer instances are unsupported.".into());}
            let kind=n.attr("typeName")?;
            if !default_timer_instance(declarations,instance,kind) || !variables.iter().any(|(name,ty)|name.eq_ignore_ascii_case(instance)&&ty.eq_ignore_ascii_case(kind)) {return Err("LD timers require separate local instances with default non-retained state.".into());}
        } else if counter_kind(n).is_some() {
            counter_inputs(n)?;
            let instance=n.attr("instanceName")?;crate::add_device::valid_name(instance,&[]).map_err(str::to_owned)?;
            if !instances.insert(instance.to_ascii_uppercase()) {return Err("Shared LD counter instances are unsupported.".into());}
            let kind=n.attr("typeName")?;
            if !default_timer_instance(declarations,instance,kind) || !variables.iter().any(|(name,ty)|name.eq_ignore_ascii_case(instance)&&ty.eq_ignore_ascii_case(kind)) {return Err("LD counters require separate local instances with default non-retained state.".into());}
        } else if project_block(n) {
            let instance=n.attr("instanceName")?;crate::add_device::valid_name(instance,&[]).map_err(str::to_owned)?;
            if !instances.insert(instance.to_ascii_uppercase()) {return Err("Shared LD function block instances are unsupported.".into());}
            let kind=n.attr("typeName")?;
            if !variables.iter().any(|(name,ty)|name.eq_ignore_ascii_case(instance)&&ty.trim().eq_ignore_ascii_case(kind)) {return Err(format!("The LD function block instance {instance} must be declared as {kind}."));}
        } else if n.name=="block" { comparison_inputs(n)?; }
        if n.name == "contact" {
            contact_edge(n, startup)?;
        } else if n.name != "coil" && n.attrs.get("edge").is_some_and(|s| s != "none") {
            return Err("Edges are only supported on LD contacts and coils.".into());
        }
        if n.name == "contact" && n.attrs.get("storage").is_some_and(|s| s != "none") {
            return Err("Storage on LD contacts is not supported.".into());
        }
        if n.name == "leftPowerRail" && !n.children.iter().any(|c| c.name == "connectionPointOut") {
            return Err("Missing declared left rail output.".into());
        }
        if n.children.iter().any(|n| n.name == "connectionPointOut") {
            let out = n.one("connectionPointOut")?;
            port(out, false, n.name == "leftPowerRail")?;
            if n.name == "leftPowerRail"
                && out
                    .attrs
                    .get("formalParameter")
                    .is_some_and(|name| !name.eq_ignore_ascii_case("OUT"))
            {
                return Err("Unsupported left rail pin.".into());
            }
        }
        if n.name == "contact" && n.children.iter().any(|c| c.name == "documentation") {
            return Err(
                "Contact annotations require an explicit mapping and are not yet supported.".into(),
            );
        }
        let id = integer(n, "localId")?;
        if nodes.insert(id, n).is_some() || execution(n)?.is_some_and(|order| !orders.insert(order))
        {
            return Err("Duplicate LD local/execution ID.".into());
        }
    }
    // A network ends at a coil, a jump or a return.
    let mut coils: Vec<_> = nodes
        .values()
        .filter(|n| matches!(n.name.as_str(), "coil" | "jump" | "return"))
        .copied()
        .collect();
    for coil in &coils {
        integer(coil, "executionOrderId")?;
    }
    coils.sort_by_key(|n| integer(n, "executionOrderId").unwrap());
    if coils.is_empty() || coils.len() > 128 {
        return Err("Native LD import requires 1–128 coils/rungs.".into());
    }
    if nodes.values().any(|n|timer_kind(n).is_some() || counter_kind(n).is_some() || project_block(n)) {
        for pair in coils.windows(2) {
            let y0=pair[0].one("position")?.attr("y")?.parse::<f32>().map_err(|_|"Invalid coil position")?;
            let y1=pair[1].one("position")?.attr("y")?.parse::<f32>().map_err(|_|"Invalid coil position")?;
            if y1<y0+10. {return Err("LD stateful coil geometry must follow network execution order.".into());}
        }
    }
    // Coils fed by exactly the same power are parallel coils of one rung.
    let mut groups: Vec<(&Node, Vec<&Node>)> = Vec::new();
    for coil in coils {
        if coil.name == "coil" {
            if let Some((first, more)) = groups.last_mut() {
                if first.name == "coil" && incoming_key(first)? == incoming_key(coil)? {
                    more.push(coil);
                    continue;
                }
            }
        }
        groups.push((coil, Vec::new()));
    }
    let mut used = BTreeSet::new();
    let mut rungs = Vec::new();
    // Each rung's first terminal: (execution order, y), to place the jump labels.
    let mut places: Vec<(u64, f32)> = Vec::new();
    let mut previous_coil = 0;
    for (coil, parallel) in groups {
        let coil_id = integer(coil, "localId")?;
        places.push((integer(coil, "executionOrderId")?, coil.one("position")?.attr("y")?.parse::<f32>().map_err(|_| "Invalid coil position")?));
        used.insert(coil_id);
        let mut paths = Paths {
            nodes: &nodes,
            startup,
            previous_coil,
            coil_order:integer(coil,"executionOrderId")?,
            earlier: &used,
            members: BTreeSet::new(),
            left: None,
            branches: Vec::new(),
        };
        let incoming = refs(coil, &nodes)?;
        if incoming.iter().collect::<BTreeSet<_>>().len() != incoming.len() {
            return Err("Duplicate LD coil connection.".into());
        }
// Boxes in series, read from the coil back to the first.
        let mut boxes = Vec::new();
        let mut block_members = BTreeSet::new();
        let mut incoming = incoming;
        let mut read = if incoming.len()==1 { coil.one("connectionPointIn")?.one("connection")?.attrs.get("formalParameter").cloned().unwrap_or_default() } else { String::new() };
        while incoming.len()==1 && project_block(nodes[&incoming[0]]) {
            if boxes.len()==crate::ladder_blocks::MAX_BOXES {return Err(format!("An LD network has at most {} function blocks.",crate::ladder_blocks::MAX_BOXES));}
            let (block,power,power_read,members)=block_rung(nodes[&incoming[0]],&read,&nodes,&used)?;
            boxes.push(block);block_members.extend(members);incoming=power;read=power_read;
        }
        boxes.reverse();
        let mut boxes = boxes.into_iter();
        let block = boxes.next();
        let more_blocks: Vec<_> = boxes.collect();
        let (timer,incoming,timer_members)=if incoming.len()==1 && timer_kind(nodes[&incoming[0]]).is_some() {
            let (timer,power,members)=timer_rung(nodes[&incoming[0]],coil,&nodes,&used,previous_coil)?;(Some(timer),power,members)
        } else {(None,incoming,BTreeSet::new())};
        let (counter,incoming,counter_members)=if incoming.len()==1 && counter_kind(nodes[&incoming[0]]).is_some() {
            let selected=if timer.is_some() {
                let timer_node=nodes[timer_members.iter().find(|id|timer_kind(nodes[id]).is_some()).ok_or("Missing LD timer node")?];
                let pins=timer_inputs(timer_node)?;
                let selected=pins["IN"].one("connection")?.attr("formalParameter")?;
                if counter_kind(nodes[&incoming[0]])!=Some(crate::ladder::CounterKind::Ctud) && !selected.eq_ignore_ascii_case("Q") {return Err("LD timer after counter must read its Q output.".into());}
                selected
            }else{coil.one("connectionPointIn")?.one("connection")?.attr("formalParameter")?};
            let (counter,power,members)=counter_rung(nodes[&incoming[0]],coil,&nodes,&used,previous_coil,selected)?;(Some(counter),power,members)
        } else {(None,incoming,BTreeSet::new())};
        if timer.is_some() && counter.is_some() {
            let cv=counter_members.iter().find(|id|nodes[id].name=="outVariable");
            let et=timer_members.iter().find(|id|nodes[id].name=="outVariable");
            if let (Some(cv),Some(et))=(cv,et) {
                let cv_y=nodes[cv].one("position")?.attr("y")?.parse::<f32>().map_err(|_|"Invalid CV position")?;
                let et_y=nodes[et].one("position")?.attr("y")?.parse::<f32>().map_err(|_|"Invalid ET position")?;
                if cv_y+10.>et_y {return Err("LD counter CV must precede timer ET in the same network.".into());}
            }
        }
        let evaluation_order=integer(coil,"executionOrderId")?;
        paths.coil_order=evaluation_order;
        if timer_members.iter().filter(|id|nodes[id].name!="outVariable").any(|id|execution(nodes[id]).ok().flatten().is_some_and(|order|order>=evaluation_order)) {return Err("Timer inputs must precede the ET read and Q coil.".into());}
        let (comparison,incoming,extra) = if incoming.len()==1 && nodes[&incoming[0]].name=="block" {
            let (comparison,power,members)=comparison_rung(nodes[&incoming[0]],&nodes,&used,previous_coil,evaluation_order)?;
            (Some(comparison),power,members)
        } else { (None,incoming,BTreeSet::new()) };
        let direct_comparison=comparison.is_some() && incoming.is_empty();
        for from in &incoming {
            paths.visit(*from, &mut Vec::new())?;
        }
        // Paths that share contacts are a nested parallel connection when the graph is
        // series-parallel; otherwise the flattened paths stand (they mean the same).
        if paths.branches.iter().map(|b| b.len()).sum::<usize>() > paths.members.len() {
            if let Some(left) = paths.left {
                if let Some(branches) = nested_branches(&incoming, &paths.members, left, &nodes, startup)? {
                    paths.branches = branches;
                }
            }
        }
        if direct_comparison { paths.branches.push(Branch { contacts:Vec::new() }); }
        if comparison.is_some() && extra.iter().any(|id|nodes[id].name=="block" && nodes[id].attrs.contains_key("executionOrderId")) {
            let mut written=BTreeSet::new();
            for id in &used {
                if nodes[id].name=="coil" { written.insert(variable(nodes[id])?.to_ascii_uppercase()); }
                if nodes[id].name=="outVariable" { written.insert(nodes[id].one("expression")?.text.trim().to_ascii_uppercase()); }
            }
            if comparison.as_ref().is_some_and(|c|[&c.left,&c.right].iter().any(|operand|written.contains(&operand.trim().to_ascii_uppercase()))) {
                return Err("Ordered LD comparison reads a variable written by an earlier network. Re-export with demand-evaluated comparison blocks or use ST exchange.".into());
            }
            for id in &paths.members {
                if nodes[id].name=="contact" && written.contains(&variable(nodes[id])?.to_ascii_uppercase()) {
                    return Err("Ordered LD comparison reads a variable written by an earlier network. Re-export with demand-evaluated comparison blocks or use ST exchange.".into());
                }
            }
        }
        let left=if direct_comparison { None } else { Some(paths.left.ok_or("Missing LD left rail")?) };
        let branches = paths.branches;
        used.extend(paths.members);
        used.extend(extra);
        used.extend(timer_members);
        used.extend(block_members);
        used.extend(counter_members);
        if let Some(left)=left {used.insert(left);}
        let right_rail = |coil_id: u64| -> Result<u64, String> {
            let right: Vec<_> = nodes
                .iter()
                .filter(|(_, n)| n.name == "rightPowerRail")
                .filter_map(|(id, n)| {
                    refs(n, &nodes)
                        .ok()
                        .filter(|r| {
                            r.contains(&coil_id)
                                && r.iter().all(|id| nodes[id].name == "coil")
                                && r.iter().collect::<BTreeSet<_>>().len() == r.len()
                        })
                        .map(|_| *id)
                })
                .collect();
            if right.len() != 1 {
                return Err("Each LD coil must terminate at exactly one right rail, fed only by distinct coils.".into());
            }
            Ok(right[0])
        };
        let (kind, output) = match coil.name.as_str() {
            // A jump or a return ends its network without a right rail.
            "jump" => (Coil::Jump, coil.attr("label")?.trim().to_owned()),
            "return" => (Coil::Return, String::new()),
            _ => {
                used.insert(right_rail(coil_id)?);
                (coil_kind(coil)?, variable(coil)?)
            }
        };
        let mut more = Vec::new();
        for extra in &parallel {
            let id = integer(extra, "localId")?;
            if extra.children.iter().any(|c| c.name == "documentation") {
                return Err("Documentation on a parallel LD coil is not supported.".into());
            }
            refs(extra, &nodes)?;
            used.insert(id);
            used.insert(right_rail(id)?);
            more.push(crate::ladder::ParallelCoil { output: variable(extra)?, coil: coil_kind(extra)? });
        }
        previous_coil = integer(parallel.last().copied().unwrap_or(coil), "executionOrderId")?;
        let (mut label, mut comment) = (format!("Rung {}", rungs.len() + 1), String::new());
        if coil.children.iter().any(|c| c.name == "documentation") {
            let doc = coil.one("documentation")?;
            doc.attrs(&[])?;
            if !doc.text.trim().is_empty() || doc.children.len() != 1 {
                return Err("Unsupported LD documentation.".into());
            }
            let p = &doc.children[0];
            p.attrs(&[])?;
            if p.ns != "http://www.w3.org/1999/xhtml" || p.name != "p" || !p.children.is_empty() {
                return Err("Unsupported LD documentation.".into());
            }
            if let Some((name, note)) = p.text.split_once('\n') {
                label = name.into();
                comment = note.into();
            } else {
                comment = p.text.clone();
            }
        }
        if branches.iter().flat_map(|b| b.iter()).any(|c| matches!(c.edge, Edge::Falling | Edge::FallingInitialPulse)) {
            let profile = startup.ok_or(crate::plcopen_import::F_TRIG_STARTUP_REQUIRED)?;
            comment.push_str(match profile {
                crate::plcopen_import::FTrigStartup::InitialPulse => "\nLD falling-edge source profile selected at import: first FALSE produces one pulse (N*).",
                crate::plcopen_import::FTrigStartup::WaitForTransition => "\nLD falling-edge source profile selected at import: wait for a TRUE-to-FALSE transition (N).",
            });
        }
        rungs.push(Rung { uid: String::new(), label: String::new(), coils: more, block, more_blocks,
            name: label,
            comment,
            enabled: true,
            output,
            coil: kind,
            comparison,
            timer,
            counter,
            branches,
        });
    }
    // A label belongs to the first network that ends after it.
    for label in nodes.values().filter(|n| n.name == "label") {
        let rung = match execution(label)? {
            Some(order) => places.iter().position(|(end, _)| *end > order),
            None => {
                let y = label.one("position")?.attr("y")?.parse::<f32>().map_err(|_| "Invalid label position")?;
                places.iter().position(|(_, end)| *end >= y)
            }
        }
        .ok_or("An LD jump label stands after the last network.")?;
        if !rungs[rung].label.is_empty() {
            return Err("An LD network has more than one jump label.".into());
        }
        rungs[rung].label = label.attr("label")?.trim().to_owned();
        used.insert(integer(label, "localId")?);
    }
    if used.len() != nodes.len() {
        return Err("LD contains unused, shared or unrecognized elements.".into());
    }
    let mut document = Document {
        schema_version: if rungs.iter().any(|r| matches!(r.coil, Coil::Rising | Coil::Falling)) { 10 } else if rungs.iter().flat_map(|r| r.contacts()).any(|c| c.edge == Edge::FallingInitialPulse) { 9 } else if rungs.iter().any(|r|r.comparison.is_some()) {8} else { 7 },
        rungs,
    };
    document.raise_schema();
    document.compile(name, declarations)?;
    Ok(document)
}

#[cfg(test)]
pub(super) fn falling_fixture_xml() -> String {
    let decl = "VAR A,Gate,Lamp,Other:BOOL; END_VAR";
    let mut d = Document::default();
    let rung = &mut d.rungs[0]; rung.name = "Gated edge".into(); rung.output = "Lamp".into();
    rung.branches = vec![Branch { contacts: vec![Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(), variable:"Gate".into(),normally_closed:false,edge:Edge::Level }, Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(), variable:"A".into(),normally_closed:false,edge:Edge::Rising }] }];
    let mut second = rung.clone(); second.name = "Independent edge".into(); second.output = "Other".into(); second.branches[0].contacts.remove(0);
    d.rungs.push(second);
    let native = body(&d,"FallingLd",decl).unwrap().replace("edge=\"rising\"","edge=\"falling\"");
    crate::plcopen::export_graphical(&format!("PROGRAM FallingLd {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingLd",&native).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    const DECL: &str = "VAR A,B,C,Ack,Output,Latched,NegOut:BOOL; END_VAR";
    fn contact(name: &str, closed: bool) -> Contact {
        Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
            variable: name.into(),
            normally_closed: closed,
            edge: Edge::Level,
        }
    }
    fn fixture() -> Document {
        let rung = Rung { uid: String::new(), label: String::new(), coils: Vec::new(), block: None, more_blocks: Vec::new(),
            name: "Permissive".into(),
            comment: "A & not B, or C <safe>".into(),
            enabled: true,
            output: "Output".into(),
            coil: Coil::Normal,
            comparison: None,
            timer: None,
            counter: None,
            branches: vec![
                Branch {
                    contacts: vec![contact("A", false), contact("B", true)],
                },
                Branch {
                    contacts: vec![contact("C", false)],
                },
            ],
        };
        let mut set = rung.clone();
        set.name = "Hold".into();
        set.comment.clear();
        set.output = "Latched".into();
        set.coil = Coil::Set;
        set.branches = vec![Branch {
            contacts: vec![contact("Output", false)],
        }];
        let mut reset = set.clone();
        reset.name = "Reset".into();
        reset.coil = Coil::Reset;
        reset.branches[0].contacts[0].variable = "Ack".into();
        let mut inverted = reset.clone();
        inverted.name = "Inverted bypass".into();
        inverted.output = "NegOut".into();
        inverted.coil = Coil::Negated;
        inverted.branches[0].contacts.clear();
        Document {
            schema_version: 7,
            rungs: vec![rung, set, reset, inverted],
        }
    }
    fn export(d: &Document) -> String {
        let native = body(d, "NativeLadder", DECL).unwrap();
        crate::plcopen::export_graphical(
            &format!("PROGRAM NativeLadder {DECL} END_PROGRAM"),
            "2026-11-09T12:00:00Z",
            "NativeLadder",
            &native,
        )
        .unwrap()
    }
    #[test]
    fn native_ladder_round_trip_preserves_rungs_modes_and_order() {
        let original = fixture();
        let xml = export(&original);
        let imported = crate::plcopen_import::parse(&xml).unwrap();
        assert_eq!(imported[0].language, crate::objects::Language::Ld);
        assert_eq!(imported[0].ladder.as_ref().unwrap(), &original);
        let again = export(imported[0].ladder.as_ref().unwrap());
        let second = crate::plcopen_import::parse(&again).unwrap();
        assert_eq!(second[0].ladder.as_ref().unwrap(), &original);
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("ld-native.xml"), xml).unwrap();
        std::fs::write(folder.join("ld-roundtrip.xml"), again).unwrap();
    }
    fn shared_rails() -> String {
        let mut xml = export(&fixture());
        for id in [7, 11, 15] {
            let element = regex::Regex::new(&format!(
                r#"<leftPowerRail localId="{id}".*?</leftPowerRail>"#
            ))
            .unwrap();
            xml = element.replace(&xml, "").into_owned();
            xml = xml.replace(&format!("refLocalId=\"{id}\""), "refLocalId=\"1\"");
        }
        for id in [6, 10, 14] {
            let element = regex::Regex::new(&format!(
                r#"<rightPowerRail localId="{id}".*?</rightPowerRail>"#
            ))
            .unwrap();
            xml = element.replace(&xml, "").into_owned();
        }
        xml.replace("<connection refLocalId=\"16\"/>",
            "<connection refLocalId=\"5\"/><connection refLocalId=\"9\"/><connection refLocalId=\"13\"/><connection refLocalId=\"16\"/>")
    }
    #[test]
    fn shared_power_rails_preserve_sequential_coil_state() {
        let xml = shared_rails();
        let imported = crate::plcopen_import::parse(&xml).unwrap();
        assert_eq!(imported[0].ladder.as_ref().unwrap(), &fixture());
        let again = export(imported[0].ladder.as_ref().unwrap());
        let imported_again = crate::plcopen_import::parse(&again).unwrap();
        assert_eq!(imported_again[0].ladder.as_ref().unwrap(), &fixture());
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("ld-shared.xml"), xml).unwrap();
        std::fs::write(folder.join("ld-shared-roundtrip.xml"), again).unwrap();
    }
    #[test]
    fn shared_rails_do_not_allow_shared_contacts_or_interleaved_rungs() {
        let xml = shared_rails();
        for broken in [
            xml.replace("executionOrderId=\"8\"", "executionOrderId=\"6\"")
                .replace("executionOrderId=\"5\"", "executionOrderId=\"7\""),
            xml.replace("refLocalId=\"8\"", "refLocalId=\"3\""),
            xml.replace(
                "<connection refLocalId=\"5\"/>",
                "<connection refLocalId=\"5\"/><connection refLocalId=\"5\"/>",
            ),
            xml.replace(
                "<connection refLocalId=\"5\"/>",
                "<connection refLocalId=\"2\"/>",
            ),
            xml.replace("executionOrderId=\"17\"", "executionOrderId=\"10\""),
        ] {
            assert!(crate::plcopen_import::parse(&broken).is_err());
        }
    }
    #[test]
    fn rails_without_execution_ids_keep_explicit_contact_and_coil_order() {
        let rail = regex::Regex::new(
            r#"(<(?:left|right)PowerRail localId="[0-9]+") executionOrderId="[0-9]+""#,
        )
        .unwrap();
        let xml = rail.replace_all(&shared_rails(), "$1").into_owned();
        let imported = crate::plcopen_import::parse(&xml).unwrap();
        assert_eq!(imported[0].ladder.as_ref().unwrap(), &fixture());
        let again = export(imported[0].ladder.as_ref().unwrap());
        assert_eq!(
            crate::plcopen_import::parse(&again).unwrap()[0]
                .ladder
                .as_ref()
                .unwrap(),
            &fixture()
        );
        for broken in [
            xml.replace(" executionOrderId=\"2\"", ""),
            xml.replace(" executionOrderId=\"5\"", ""),
            xml.replace("localId=\"1\"", "localId=\"1\" executionOrderId=\"0\""),
            xml.replace("localId=\"17\"", "localId=\"17\" executionOrderId=\"3\""),
            xml.replace("localId=\"17\"", "localId=\"17\" executionOrderId=\"7\""),
        ] {
            assert!(crate::plcopen_import::parse(&broken).is_err());
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("ld-unordered-rails.xml"), xml).unwrap();
        std::fs::write(folder.join("ld-unordered-rails-roundtrip.xml"), again).unwrap();
    }
    #[test]
    fn shared_contacts_and_joins_expand_without_changing_logic() {
        let xml = shared_rails();
        // (A OR C) AND NOT B: B consumes two upstream paths.
        let joined = xml
            .replace("executionOrderId=\"3\"", "executionOrderId=\"40\"")
            .replace("executionOrderId=\"4\"", "executionOrderId=\"3\"")
            .replace("executionOrderId=\"40\"", "executionOrderId=\"4\"")
            .replace(
                "<connection refLocalId=\"2\"/>",
                "<connection refLocalId=\"2\"/><connection refLocalId=\"4\"/>",
            )
            .replace(
                "<connection refLocalId=\"3\"/><connection refLocalId=\"4\"/>",
                "<connection refLocalId=\"3\"/>",
            );
        // Rebuilt as a nested parallel connection: A || C, then NOT B.
        let mut expected = fixture();
        let mut a = contact("A", false);
        a.parallel = vec![vec![contact("C", false)].into()];
        expected.rungs[0].branches = vec![vec![a, contact("B", true)].into()];
        expected.schema_version = 12;
        let imported = crate::plcopen_import::parse(&joined).unwrap();
        assert_eq!(imported[0].ladder.as_ref().unwrap(), &expected);
        let again = export(imported[0].ladder.as_ref().unwrap());
        assert_eq!(
            crate::plcopen_import::parse(&again).unwrap()[0]
                .ladder
                .as_ref()
                .unwrap(),
            &expected
        );
        // A AND (NOT B OR C): A fans out to two downstream branches.
        let split = xml.replace("<connection refLocalId=\"1\" formalParameter=\"OUT\"/></connectionPointIn><connectionPointOut/><variable>C", "<connection refLocalId=\"2\"/></connectionPointIn><connectionPointOut/><variable>C");
        let mut split_expected = fixture();
        let mut b = contact("B", true);
        b.parallel = vec![vec![contact("C", false)].into()];
        split_expected.rungs[0].branches = vec![vec![contact("A", false), b].into()];
        split_expected.schema_version = 12;
        assert_eq!(
            crate::plcopen_import::parse(&split).unwrap()[0]
                .ladder
                .as_ref()
                .unwrap(),
            &split_expected
        );
        let duplicate = joined.replace(
            "<connection refLocalId=\"2\"/>",
            "<connection refLocalId=\"2\"/><connection refLocalId=\"2\"/>",
        );
        assert!(crate::plcopen_import::parse(&duplicate).is_err());
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("ld-joined.xml"), joined).unwrap();
        std::fs::write(folder.join("ld-joined-roundtrip.xml"), again).unwrap();
    }
    #[test]
    fn branch_expansion_is_bounded_before_project_import() {
        fn layered(layers: usize, width: usize) -> String {
            let mut graph = String::from("<LD><leftPowerRail localId=\"1\"><position x=\"0\" y=\"0\"/><connectionPointOut formalParameter=\"OUT\"/></leftPowerRail>");
            let mut previous = vec![1usize];
            let mut next = 2;
            for _ in 0..layers {
                let mut row = Vec::new();
                for _ in 0..width {
                    let mut connections = String::new();
                    for from in &previous {
                        let formal = if *from == 1 {
                            " formalParameter=\"OUT\""
                        } else {
                            ""
                        };
                        connections
                            .push_str(&format!("<connection refLocalId=\"{from}\"{formal}/>"));
                    }
                    graph.push_str(&format!("<contact localId=\"{next}\" executionOrderId=\"{next}\"><position x=\"10\" y=\"10\"/><connectionPointIn>{connections}</connectionPointIn><connectionPointOut/><variable>A</variable></contact>"));
                    row.push(next);
                    next += 1;
                }
                previous = row;
            }
            let connections = previous
                .iter()
                .map(|id| format!("<connection refLocalId=\"{id}\"/>"))
                .collect::<String>();
            graph.push_str(&format!("<coil localId=\"{next}\" executionOrderId=\"{next}\"><position x=\"20\" y=\"10\"/><connectionPointIn>{connections}</connectionPointIn><connectionPointOut/><variable>Output</variable></coil><rightPowerRail localId=\"{}\"><position x=\"30\" y=\"10\"/><connectionPointIn><connection refLocalId=\"{next}\"/></connectionPointIn></rightPowerRail></LD>",next+1));
            let mut xml = export(&fixture());
            let start = xml.find("<LD>").unwrap();
            let end = xml.find("</LD>").unwrap() + 5;
            xml.replace_range(start..end, &graph);
            xml
        }
        // Layers are series-parallel: one branch with a nested connection per layer.
        let at_limit = crate::plcopen_import::parse(&layered(4, 2)).unwrap();
        let rung = &at_limit[0].ladder.as_ref().unwrap().rungs[0];
        assert_eq!(rung.branches.len(), 1);
        assert_eq!(rung.contacts().len(), 8);
        assert!(crate::plcopen_import::parse(&layered(5, 2))
            .err()
            .unwrap()
            .contains("16 paths"));
        assert!(crate::plcopen_import::parse(&layered(33, 1))
            .err()
            .unwrap()
            .contains("32 contacts"));
    }
    #[test]
    fn portable_rising_and_mixed_edges_preserve_sampling_and_polarity() {
        let imported = crate::plcopen_import::parse_with_startup(&falling_fixture_xml(),Some(crate::plcopen_import::FTrigStartup::WaitForTransition)).unwrap();
        for falling in [None,Some(Edge::Falling),Some(Edge::FallingInitialPulse)] {
            let mut d = imported[0].ladder.clone().unwrap();
            for rung in &mut d.rungs {
                for item in &mut rung.branches[0].contacts { if item.edge != Edge::Level { item.edge = Edge::Rising; } }
                if let Some(edge) = falling { rung.branches[0].contacts.push(Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(), variable:"B".into(),normally_closed:false,edge }); }
            }
            if falling == Some(Edge::FallingInitialPulse) { d.schema_version=9; }
            let original=d.clone();
            let declarations=format!("{}\nVAR B:BOOL; END_VAR",imported[0].declarations);
            let (native,decl)=portable_body(&d,"FallingLd",&declarations).unwrap();
            assert_eq!(d,original);
            assert!(!native.contains("edge="));
            assert_eq!(native.matches("<variable>A</variable>").count(),2);
            assert_eq!(native.matches("<coil ").count(),if falling.is_some() {14} else {8});
            let xml=crate::plcopen::export_graphical(&format!("PROGRAM FallingLd {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingLd",&native).unwrap();
            let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-falling-tests");
            std::fs::create_dir_all(&folder).unwrap();
            let file=match falling { None=>"ld-rise-native.xml",Some(Edge::Falling)=>"ld-mixed-wait-native.xml",_=>"ld-mixed-pulse-native.xml" };
            std::fs::write(folder.join(file),&xml).unwrap();
            let restored=crate::plcopen_import::parse(&xml).unwrap();
            let expanded=restored[0].ladder.as_ref().unwrap();
            // Each pulse is evaluated before its history write; rising polarity is sample AND NOT previous.
            let pulse=&expanded.rungs[1].branches[0].contacts;
            assert_eq!(pulse[0].variable,"PLCopenLdEdge_1"); assert!(!pulse[0].normally_closed);
            assert_eq!(pulse[1].variable,"PLCopenLdEdge_2"); assert!(pulse[1].normally_closed);
            assert_eq!(expanded.rungs[2].output,"PLCopenLdEdge_2");
            assert!(decl.contains("PLCopenLdEdge_2:BOOL:=FALSE;"));
            if let Some(edge)=falling {
                let pulse=&expanded.rungs[4].branches[0].contacts;
                assert_eq!(pulse[0].variable,"PLCopenLdEdge_5"); assert!(!pulse[0].normally_closed);
                assert_eq!(pulse[1].variable,"PLCopenLdEdge_4"); assert!(pulse[1].normally_closed);
                assert!(decl.contains(if edge==Edge::FallingInitialPulse {"PLCopenLdEdge_5:BOOL:=TRUE;"} else {"PLCopenLdEdge_5:BOOL:=FALSE;"}));
            }
            assert_eq!(portable_body(expanded,"FallingLd",&restored[0].declarations).unwrap().0,native);
        }
        let mut d=imported[0].ladder.clone().unwrap();
        d.rungs[0].branches[0].contacts[1].edge=Edge::Rising;
        d.rungs=vec![d.rungs[0].clone();32];
        assert!(portable_body(&d,"FallingLd",&imported[0].declarations).is_ok());
        d.rungs.push(d.rungs[0].clone());
        assert!(portable_body(&d,"FallingLd",&imported[0].declarations).unwrap_err().contains("Use ST export"));
    }
    #[test]
    fn portable_edges_preserve_writes_between_contact_instances() {
        let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-falling-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for (profile,suffix) in [(crate::plcopen_import::FTrigStartup::WaitForTransition,"wait"),(crate::plcopen_import::FTrigStartup::InitialPulse,"pulse")] {
            let imported=crate::plcopen_import::parse_with_startup(&falling_fixture_xml(),Some(profile)).unwrap();
            let mut d=imported[0].ladder.clone().unwrap();
            for rung in &mut d.rungs {
                let edge=rung.branches[0].contacts.last().unwrap().edge;
                rung.branches[0].contacts.last_mut().unwrap().edge=Edge::Rising;
                rung.branches[0].contacts.push(Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),variable:"B".into(),normally_closed:false,edge});
            }
            // The first rung overwrites A; the next edge instance must sample the new A.
            d.rungs[0].output="A".into();
            let mut observation=d.rungs[1].clone(); observation.output="Lamp".into();
            observation.branches[0].contacts=vec![Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),variable:"A".into(),normally_closed:false,edge:Edge::Level}];
            d.rungs.push(observation);
            let original=d.clone();
            let declarations=format!("{}\nVAR B:BOOL; END_VAR",imported[0].declarations);
            let (native,decl)=portable_body(&d,"FallingLd",&declarations).unwrap();
            assert_eq!(d,original); assert_eq!(native.matches("<coil ").count(),15);
            let xml=crate::plcopen::export_graphical(&format!("PROGRAM FallingLd {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingLd",&native).unwrap();
            let restored=crate::plcopen_import::parse(&xml).unwrap();
            let expanded=restored[0].ladder.as_ref().unwrap();
            assert_eq!(expanded.rungs[6].output,"A");
            assert_eq!(expanded.rungs[7].branches[0].contacts[0].variable,"A");
            assert_eq!(expanded.rungs[7].output,"PLCopenLdEdge_7");
            assert_eq!(expanded.rungs[13].output,"Other");
            assert_eq!(expanded.rungs[14].output,"Lamp");
            assert_eq!(portable_body(expanded,"FallingLd",&restored[0].declarations).unwrap().0,native);
            std::fs::write(folder.join(format!("ld-write-{suffix}-native.xml")),xml).unwrap();
        }
    }
    #[test]
    fn native_ld_timer_export_preserves_instances_presets_and_coils() {
        use crate::ladder::{Timer,TimerKind};
        let decl="VAR Enable,Lamp,Other,PLCopenLdTimer_1:BOOL; END_VAR";
        let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-timer-tests");std::fs::create_dir_all(&folder).unwrap();
        for (kind,label) in [(TimerKind::Ton,"ton"),(TimerKind::Tof,"tof"),(TimerKind::Tp,"tp")] {
            for coil in [Coil::Normal,Coil::Negated,Coil::Set,Coil::Reset] {
                let mut d=Document::default();d.schema_version=3;
                d.rungs[0].branches[0].contacts[0].variable="Enable".into();d.rungs[0].output="Lamp".into();d.rungs[0].coil=coil;
                d.rungs[0].timer=Some(Timer {kind,preset_ms:1500,elapsed:String::new()});
                let original=d.clone();let (native,extra)=portable_body(&d,"ImportedLogic",decl).unwrap();assert_eq!(d,original);assert_eq!(extra,decl);
                assert!(native.contains("T#1500ms"));assert!(native.contains("instanceName=\"PLCopenLdTimer_2\""));assert!(native.contains("formalParameter=\"Q\""));
                let xml=crate::plcopen::export_graphical(&format!("PROGRAM ImportedLogic {extra} END_PROGRAM"),"2026-11-10T12:00:00Z","ImportedLogic",&native).unwrap();
                assert!(xml.contains(&format!("<derived name=\"{}\"/>",label.to_ascii_uppercase())));
                let restored=crate::plcopen_import::parse(&xml).unwrap();let mut expected=d.clone();expected.schema_version=7;assert_eq!(restored[0].ladder.as_ref().unwrap(),&expected);
                if coil==Coil::Normal {
                    std::fs::write(folder.join(format!("ld-{label}.xml")),xml).unwrap();
                    std::fs::write(folder.join(format!("ld-{label}-st.xml")),crate::plcopen::export(&d.compile("ImportedLogic",decl).unwrap(),"2026-11-10T12:00:00Z").unwrap()).unwrap();
                }
                let mut second=d.rungs[0].clone();second.output="Other".into();d.rungs.push(second);
                let body=portable_body(&d,"ImportedLogic",decl).unwrap().0;
                assert!(body.contains("instanceName=\"PLCopenLdTimer_2\""));assert!(body.contains("instanceName=\"PLCopenLdTimer_3\""));
                for preset_ms in [1,3_600_000] {d.rungs[0].timer.as_mut().unwrap().preset_ms=preset_ms;assert!(portable_body(&d,"ImportedLogic",decl).unwrap().0.contains(&format!("T#{preset_ms}ms")));}
                d.schema_version=6;d.rungs[0].timer.as_mut().unwrap().elapsed="Elapsed".into();
                assert!(portable_body(&d,"ImportedLogic",&format!("{decl} VAR Elapsed:TIME; END_VAR")).unwrap().0.contains("formalParameter=\"ET\""));
            }
        }
    }
    #[test]
    fn native_ld_timer_et_export_preserves_binding_and_source_call_order() {
        use crate::ladder::{Timer,TimerKind};
        let decl="VAR Enable,Lamp:BOOL; Elapsed:TIME; END_VAR";
        let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ld-timer-et-tests");std::fs::create_dir_all(&folder).unwrap();
        for (kind,label) in [(TimerKind::Ton,"ton"),(TimerKind::Tof,"tof"),(TimerKind::Tp,"tp")] {
            for preset_ms in [1,1500,3_600_000] {
                let mut d=Document::default();d.schema_version=6;d.rungs[0].branches[0].contacts[0].variable="Enable".into();d.rungs[0].output="Lamp".into();
                d.rungs[0].timer=Some(Timer {kind,preset_ms,elapsed:"Elapsed".into()});
                let original=d.clone();let native=portable_body(&d,"TimerEt",decl).unwrap().0;assert_eq!(d,original);
                assert_eq!(native.matches("<outVariable ").count(),1);assert!(native.contains("formalParameter=\"ET\""));
                assert!(native.find("</outVariable>").unwrap()<native.find("<coil ").unwrap());
                let xml=crate::plcopen::export_graphical(&format!("PROGRAM TimerEt {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","TimerEt",&native).unwrap();
                let imported=crate::plcopen_import::parse(&xml).unwrap();
                let mut expected=d.clone();expected.schema_version=7;assert_eq!(imported[0].ladder.as_ref().unwrap(),&expected);
                let again=portable_body(imported[0].ladder.as_ref().unwrap(),"TimerEt",&imported[0].declarations).unwrap().0;
                let again=crate::plcopen::export_graphical(&format!("PROGRAM TimerEt {} END_PROGRAM",imported[0].declarations),"2026-11-10T12:00:00Z","TimerEt",&again).unwrap();
                assert_eq!(again.matches("<derived name=").count(),xml.matches("<derived name=").count());
                assert_eq!(crate::plcopen_import::parse(&again).unwrap()[0].ladder.as_ref().unwrap(),&expected);
                std::fs::write(folder.join(format!("{label}-pt{preset_ms}-import-st.xml")),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
                std::fs::write(folder.join(format!("{label}-pt{preset_ms}.xml")),xml).unwrap();
                let source=d.compile("TimerEt",decl).unwrap();assert_eq!(source.matches("Elapsed := ").count(),1);
                std::fs::write(folder.join(format!("{label}-pt{preset_ms}-st.xml")),crate::plcopen::export(&source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
                assert!(portable_body(&d,"TimerEt","VAR Enable,Lamp,Elapsed:BOOL; END_VAR").is_err());
            }
        }
    }
    #[test]
    #[ignore = "requires pinned consumer resave evidence from --ld-timer-et"]
    fn native_ld_timer_consumer_resaves_preserve_model_and_declarations() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        for kind in ["ton","tof","tp"] {for preset in [1,1500,3_600_000] {
            let name=format!("{kind}-pt{preset}.xml");
            let before=crate::plcopen_import::parse(&std::fs::read_to_string(root.join("ld-timer-et-tests").join(&name)).unwrap()).unwrap();
            let after=crate::plcopen_import::parse(&std::fs::read_to_string(root.join("ld-timer-et-beremiz").join(&name)).unwrap()).unwrap();
            assert_eq!(before[0].ladder,after[0].ladder,"{name}");assert_eq!(before[0].declarations,after[0].declarations,"{name}");
        }}
    }
    #[test]
    fn native_ld_timer_cascades_preserve_instances_and_same_scan_dependencies() {
        use crate::ladder::{Timer,TimerKind};
        let decl="VAR Enable,Gate,Stage,Lamp:BOOL; Elapsed1,Elapsed2:TIME; END_VAR";
        let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-stateful-tests");std::fs::create_dir_all(&folder).unwrap();
        for (first,second,label) in [(TimerKind::Ton,TimerKind::Ton,"ton-ton"),(TimerKind::Tof,TimerKind::Tof,"tof-tof"),(TimerKind::Tp,TimerKind::Tp,"tp-tp"),(TimerKind::Ton,TimerKind::Tof,"ton-tof"),(TimerKind::Tof,TimerKind::Ton,"tof-ton")] {
            let mut d=Document::default();d.schema_version=7;
            d.rungs[0].branches[0].contacts[0].variable="Enable".into();d.rungs[0].output="Stage".into();d.rungs[0].timer=Some(Timer {kind:first,preset_ms:1500,elapsed:"Elapsed1".into()});
            let mut next=d.rungs[0].clone();next.output="Lamp".into();next.name="Gated downstream timer".into();
            next.branches[0].contacts=vec![Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),variable:"Stage".into(),normally_closed:false,edge:Edge::Level},Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),variable:"Gate".into(),normally_closed:false,edge:Edge::Level}];
            next.timer=Some(Timer {kind:second,preset_ms:1000,elapsed:"Elapsed2".into()});d.rungs.push(next);
            let native=portable_body(&d,"TimerCascade",decl).unwrap().0;
            let xml=crate::plcopen::export_graphical(&format!("PROGRAM TimerCascade {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","TimerCascade",&native).unwrap();
            assert_eq!(native.matches("instanceName=").count(),2);
            let imported=crate::plcopen_import::parse(&xml).unwrap();assert_eq!(imported[0].ladder.as_ref().unwrap(),&d);
            std::fs::write(folder.join(format!("ld-{label}-cascade.xml")),&xml).unwrap();
            std::fs::write(folder.join(format!("ld-{label}-cascade-st.xml")),crate::plcopen::export(&d.compile("TimerCascade",decl).unwrap(),"2026-11-10T12:00:00Z").unwrap()).unwrap();
            std::fs::write(folder.join(format!("ld-{label}-cascade-import-st.xml")),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
            let again=portable_body(imported[0].ladder.as_ref().unwrap(),"TimerCascade",&imported[0].declarations).unwrap().0;
            let again=crate::plcopen::export_graphical(&format!("PROGRAM TimerCascade {} END_PROGRAM",imported[0].declarations),"2026-11-10T12:00:00Z","TimerCascade",&again).unwrap();
            assert_eq!(again.matches("<derived name=").count(),2);assert_eq!(crate::plcopen_import::parse(&again).unwrap()[0].ladder.as_ref().unwrap(),&d);
        }
    }
    #[test]
    #[ignore = "requires pinned stateful consumer resaves"]
    fn native_ld_timer_cascade_resaves_preserve_both_instances() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        for pair in ["ton-ton","tof-tof","tp-tp","ton-tof","tof-ton"] {
            let name=format!("ld-{pair}-cascade.xml");
            let before=crate::plcopen_import::parse(&std::fs::read_to_string(root.join("plcopen-stateful-tests").join(&name)).unwrap()).unwrap();
            let after=crate::plcopen_import::parse(&std::fs::read_to_string(root.join("plcopen-stateful-beremiz").join(&name)).unwrap()).unwrap();
            assert_eq!(before[0].ladder,after[0].ladder,"{name}");assert_eq!(before[0].declarations,after[0].declarations,"{name}");
        }
    }
    #[test]
    fn native_ld_ctu_ctd_export_preserves_bindings_and_collision_free_instances() {
        use crate::ladder::{Counter,CounterKind};
        let decl="VAR Enable,Right,Lamp:BOOL; Count:INT; END_VAR";
        let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-counter-tests");std::fs::create_dir_all(&folder).unwrap();
        for (kind,label,clock,control) in [(CounterKind::Ctu,"ctu","CU","R"),(CounterKind::Ctd,"ctd","CD","LD")] {
            for preset in [1,10,32767] {
                let mut d=Document::default();d.schema_version=4;d.rungs[0].branches[0].contacts[0].variable="Enable".into();d.rungs[0].output="Lamp".into();
                d.rungs[0].counter=Some(Counter {kind,preset,control:"Right".into(),value:"Count".into(),down:String::new(),load:String::new(),lower_output:false});
                let original=d.clone();let (native,declarations)=portable_body(&d,"ImportedLogic",decl).unwrap();assert_eq!(original,d);
                assert!(native.contains(&format!("typeName=\"{}\"",label.to_ascii_uppercase())));
                for binding in [clock,control,"PV","CV","Q"] {assert!(native.contains(&format!("formalParameter=\"{binding}\"")));}
                assert!(native.contains(&format!("<expression>{preset}</expression>")));assert!(native.contains("<expression>Right</expression>"));assert!(native.contains("<expression>Count</expression>"));
                let xml=crate::plcopen::export_graphical(&format!("PROGRAM ImportedLogic {declarations} END_PROGRAM"),"2026-11-10T12:00:00Z","ImportedLogic",&native).unwrap();
                assert_eq!(xml.matches("<variable name=\"PLCopenLdCounter_1\"").count(),1);
                let imported=crate::plcopen_import::parse(&xml).unwrap();assert_eq!(imported[0].ladder.as_ref().unwrap().rungs,d.rungs);
                let again=portable_body(imported[0].ladder.as_ref().unwrap(),"ImportedLogic",&imported[0].declarations).unwrap().0;
                let again=crate::plcopen::export_graphical(&format!("PROGRAM ImportedLogic {} END_PROGRAM",imported[0].declarations),"2026-11-10T12:00:00Z","ImportedLogic",&again).unwrap();
                assert_eq!(crate::plcopen_import::parse(&again).unwrap()[0].ladder.as_ref().unwrap(),imported[0].ladder.as_ref().unwrap());
                let reuse=format!("{decl} VAR PLCopenLdCounter_1:{}; END_VAR",label.to_ascii_uppercase());
                assert!(portable_body(&d,"ImportedLogic",&reuse).unwrap().0.contains("instanceName=\"PLCopenLdCounter_1\""));
                let mut two=d.clone();let mut second=two.rungs[0].clone();second.output="Other".into();second.counter.as_mut().unwrap().value="Count2".into();two.rungs.push(second);
                let two_decl=format!("{decl} VAR Other:BOOL; Count2:INT; END_VAR");
                let two_xml=portable_body(&two,"ImportedLogic",&two_decl).unwrap().0;
                assert!(two_xml.contains("instanceName=\"PLCopenLdCounter_1\"")&&two_xml.contains("instanceName=\"PLCopenLdCounter_2\""));
                let collision=format!("{decl} VAR PLCopenLdCounter_1:BOOL; END_VAR");
                assert!(portable_body(&d,"ImportedLogic",&collision).unwrap().0.contains("instanceName=\"PLCopenLdCounter_2\""));
                for coil in [Coil::Normal,Coil::Negated,Coil::Set,Coil::Reset] {let mut variant=d.clone();variant.rungs[0].coil=coil;assert!(portable_body(&variant,"ImportedLogic",decl).is_ok());}
                let mut no_binding=d.clone();no_binding.rungs[0].counter.as_mut().unwrap().value.clear();no_binding.rungs[0].counter.as_mut().unwrap().control.clear();
                let unbound=portable_body(&no_binding,"ImportedLogic",decl).unwrap().0;assert!(unbound.contains("<expression>FALSE</expression>"));assert!(!unbound.contains("<outVariable"));
                let mut invalid=d.clone();invalid.rungs[0].counter.as_mut().unwrap().value="Lamp".into();assert!(portable_body(&invalid,"ImportedLogic",decl).is_err());
                let mut mixed=d.clone();mixed.rungs[0].timer=Some(crate::ladder::Timer {kind:crate::ladder::TimerKind::Ton,preset_ms:10,elapsed:String::new()});
                assert!(portable_body(&mixed,"ImportedLogic",decl).is_ok());
                if preset==10 {
                    std::fs::write(folder.join(format!("ld-{label}.xml")),xml).unwrap();
                    std::fs::write(folder.join(format!("ld-{label}-import-st.xml")),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
                    std::fs::write(folder.join(format!("ld-{label}-st.xml")),crate::plcopen::export(&d.compile("ImportedLogic",decl).unwrap(),"2026-11-10T12:00:00Z").unwrap()).unwrap();
                }
            }
        }
    }
    #[test]
    fn native_ld_counter_then_timer_preserves_both_bindings_and_order() {
        use crate::ladder::{Counter,CounterKind,Timer,TimerKind};
        let decl="VAR Enable,Right,Lamp:BOOL; Count:INT; Elapsed:TIME; END_VAR";
        let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-counter-tests");std::fs::create_dir_all(&folder).unwrap();
        for (counter,clabel) in [(CounterKind::Ctu,"ctu"),(CounterKind::Ctd,"ctd")] {
            for (timer,tlabel) in [(TimerKind::Ton,"ton"),(TimerKind::Tof,"tof"),(TimerKind::Tp,"tp")] {
                let mut d=Document::default();d.schema_version=7;d.rungs[0].counter=Some(Counter {kind:counter,preset:2,control:"Right".into(),value:"Count".into(),down:String::new(),load:String::new(),lower_output:false});
                d.rungs[0].timer=Some(Timer {kind:timer,preset_ms:1500,elapsed:"Elapsed".into()});
                let original=d.clone();let native=portable_body(&d,"CounterTimer",decl).unwrap().0;assert_eq!(d,original);
                let xml=crate::plcopen::export_graphical(&format!("PROGRAM CounterTimer {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","CounterTimer",&native).unwrap();
                let imported=crate::plcopen_import::parse(&xml).unwrap();assert_eq!(imported[0].ladder.as_ref().unwrap(),&d);
                let second=portable_body(imported[0].ladder.as_ref().unwrap(),"CounterTimer",&imported[0].declarations).unwrap().0;
                let second=crate::plcopen::export_graphical(&format!("PROGRAM CounterTimer {} END_PROGRAM",imported[0].declarations),"2026-11-10T12:00:00Z","CounterTimer",&second).unwrap();
                assert_eq!(crate::plcopen_import::parse(&second).unwrap()[0].ladder.as_ref().unwrap(),&d);
                for cv in [false,true] {for et in [false,true] {
                    let mut variant=d.clone();if !cv {variant.rungs[0].counter.as_mut().unwrap().value.clear();}if !et {variant.rungs[0].timer.as_mut().unwrap().elapsed.clear();}
                    let native=portable_body(&variant,"CounterTimer",decl).unwrap().0;
                    let xml=crate::plcopen::export_graphical(&format!("PROGRAM CounterTimer {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","CounterTimer",&native).unwrap();
                    assert_eq!(crate::plcopen_import::parse(&xml).unwrap()[0].ladder.as_ref().unwrap(),&variant);
                }}
                let wrong_pin=xml.replace("refLocalId=\"5\" formalParameter=\"Q\"","refLocalId=\"5\" formalParameter=\"CV\"");assert_ne!(wrong_pin,xml);
                assert!(crate::plcopen_import::parse(&wrong_pin).err().unwrap().contains("must read its Q"));
                let wrong_order=xml.replace("y=\"40\"","y=\"20\"");assert_ne!(wrong_order,xml);
                assert!(crate::plcopen_import::parse(&wrong_order).err().unwrap().contains("CV must precede timer ET"));
                let label=format!("ld-{clabel}-{tlabel}");
                std::fs::write(folder.join(format!("{label}.xml")),xml).unwrap();
                std::fs::write(folder.join(format!("{label}-st.xml")),crate::plcopen::export(&d.compile("CounterTimer",decl).unwrap(),"2026-11-10T12:00:00Z").unwrap()).unwrap();
                std::fs::write(folder.join(format!("{label}-import-st.xml")),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
            }
        }
    }
    #[test]
    fn native_ld_comparison_reads_current_prior_counter_cv_and_rejects_hoisting() {
        use crate::ladder::{Counter,CounterKind,Timer,TimerKind};
        let decl="VAR Enable,Right,Gate,Stage,Lamp:BOOL; Count:INT; Elapsed:TIME; END_VAR";
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        let folder=root.join("plcopen-counter-tests");std::fs::create_dir_all(&folder).unwrap();
        let baseline=root.join("plcopen-cv-order-baseline");std::fs::create_dir_all(&baseline).unwrap();
        for (kind,label) in [(CounterKind::Ctu,"ctu"),(CounterKind::Ctd,"ctd")] {
            let mut d=Document::default();d.schema_version=8;d.rungs[0].output="Stage".into();d.rungs[0].counter=Some(Counter {kind,preset:2,control:"Right".into(),value:"Count".into(),down:String::new(),load:String::new(),lower_output:false});
            let mut second=Rung::default();second.output="Lamp".into();second.branches[0].contacts[0].variable="Gate".into();second.comparison=Some(Comparison {operator:CompareOp::Ge,left:"Count".into(),right:"1".into()});second.timer=Some(Timer {kind:TimerKind::Ton,preset_ms:1500,elapsed:"Elapsed".into()});d.rungs.push(second);
            let native=portable_body(&d,"CounterCompare",decl).unwrap().0;
            let xml=crate::plcopen::export_graphical(&format!("PROGRAM CounterCompare {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","CounterCompare",&native).unwrap();
            let imported=crate::plcopen_import::parse(&xml).unwrap();assert_eq!(imported[0].ladder.as_ref().unwrap(),&d);
            std::fs::write(folder.join(format!("ld-{label}-cv-compare.xml")),&xml).unwrap();
            std::fs::write(folder.join(format!("ld-{label}-cv-compare-st.xml")),crate::plcopen::export(&d.compile("CounterCompare",decl).unwrap(),"2026-11-10T12:00:00Z").unwrap()).unwrap();
            std::fs::write(folder.join(format!("ld-{label}-cv-compare-import-st.xml")),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
            for (operator,order) in [("GE",13),("AND",14)] {
                let ordered=xml.replace(&format!("typeName=\"{operator}\""),&format!("typeName=\"{operator}\" executionOrderId=\"{order}\""));assert_ne!(ordered,xml);
                std::fs::write(baseline.join(format!("ld-{label}-{operator}-ordered.xml")),&ordered).unwrap();
                assert!(crate::plcopen_import::parse(&ordered).is_err(),"Ordered {operator} reading earlier CV must not be normalized to source-order LD");
            }
        }
    }
    #[test]
    fn native_ld_ctud_export_preserves_controls_selected_output_and_cv() {
        let decl="VAR Enable,Down,Right,Load,Lamp:BOOL; Count:INT; END_VAR";
        let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-counter-tests");std::fs::create_dir_all(&folder).unwrap();
        for lower_output in [false,true] {
            for preset in [1,2,32767] {
                let mut d=Document::default();d.schema_version=5;d.rungs[0].counter=Some(crate::ladder::Counter {kind:crate::ladder::CounterKind::Ctud,preset,control:"Right".into(),value:"Count".into(),down:"Down".into(),load:"Load".into(),lower_output});
                let original=d.clone();let native=portable_body(&d,"UpDownCounter",decl).unwrap().0;assert_eq!(original,d);
                let output=if lower_output{"QD"}else{"QU"};
                for pin in ["CU","CD","R","LD","PV","QU","QD","CV"] {assert!(native.contains(&format!("formalParameter=\"{pin}\"")));}
                assert!(native.contains(&format!("refLocalId=\"5\" formalParameter=\"{output}\"")));
                let xml=crate::plcopen::export_graphical(&format!("PROGRAM UpDownCounter {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","UpDownCounter",&native).unwrap();
                assert_eq!(xml.matches("<variable name=\"PLCopenLdCounter_1\"").count(),1);assert!(xml.contains("<derived name=\"CTUD\"/>"));
                let imported=crate::plcopen_import::parse(&xml).unwrap();assert_eq!(imported[0].ladder.as_ref().unwrap().rungs,d.rungs);
                let again=portable_body(imported[0].ladder.as_ref().unwrap(),"UpDownCounter",&imported[0].declarations).unwrap().0;
                let again=crate::plcopen::export_graphical(&format!("PROGRAM UpDownCounter {} END_PROGRAM",imported[0].declarations),"2026-11-10T12:00:00Z","UpDownCounter",&again).unwrap();
                assert_eq!(crate::plcopen_import::parse(&again).unwrap()[0].ladder.as_ref().unwrap(),imported[0].ladder.as_ref().unwrap());
                let collision=format!("{decl} VAR PLCopenLdCounter_1:BOOL; END_VAR");assert!(portable_body(&d,"UpDownCounter",&collision).unwrap().0.contains("instanceName=\"PLCopenLdCounter_2\""));
                let mut empty=d.clone();let c=empty.rungs[0].counter.as_mut().unwrap();c.control.clear();c.down.clear();c.load.clear();c.value.clear();
                let no_bindings=portable_body(&empty,"UpDownCounter",decl).unwrap().0;assert_eq!(no_bindings.matches("<expression>FALSE</expression>").count(),3);assert!(!no_bindings.contains("<outVariable"));
                for field in ["control","down","load"] {let mut bad=d.clone();let c=bad.rungs[0].counter.as_mut().unwrap();match field {"control"=>c.control="Count".into(),"down"=>c.down="Count".into(),_=>c.load="Count".into()};assert!(portable_body(&bad,"UpDownCounter",decl).is_err());}
                let mut mixed=d.clone();mixed.rungs[0].timer=Some(crate::ladder::Timer {kind:crate::ladder::TimerKind::Ton,preset_ms:1500,elapsed:String::new()});
                let mixed=portable_body(&mixed,"UpDownCounter",decl).unwrap().0;assert!(mixed.contains(&format!("refLocalId=\"5\" formalParameter=\"{output}\"")));
                if preset==2 {
                    let label=if lower_output{"qd"}else{"qu"};
                    std::fs::write(folder.join(format!("ld-ctud-{label}.xml")),xml).unwrap();
                    std::fs::write(folder.join(format!("ld-ctud-{label}-import-st.xml")),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
                    std::fs::write(folder.join(format!("ld-ctud-{label}-st.xml")),crate::plcopen::export(&d.compile("UpDownCounter",decl).unwrap(),"2026-11-10T12:00:00Z").unwrap()).unwrap();
                }
            }
        }
    }
    #[test]
    fn native_ld_ctud_timer_cascade_preserves_instances_and_network_order() {
        use crate::ladder::{Counter,CounterKind,Timer,TimerKind};
        let decl="VAR Enable,Down,Right,Load,Stage,Lamp:BOOL; Count,Count2:INT; Elapsed,Elapsed2:TIME; END_VAR";
        let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ld-ctud-cascade-tests");std::fs::create_dir_all(&folder).unwrap();
        for lower_output in [false,true] {for (first,second,label) in [(TimerKind::Ton,TimerKind::Tof,"ton-tof"),(TimerKind::Tof,TimerKind::Tp,"tof-tp"),(TimerKind::Tp,TimerKind::Ton,"tp-ton")] {
            let mut d=Document::default();d.schema_version=7;d.rungs[0].output="Stage".into();
            d.rungs[0].counter=Some(Counter {kind:CounterKind::Ctud,preset:1,control:"Right".into(),value:"Count".into(),down:"Down".into(),load:"Load".into(),lower_output});
            d.rungs[0].timer=Some(Timer {kind:first,preset_ms:1500,elapsed:"Elapsed".into()});
            let mut next=d.rungs[0].clone();next.output="Lamp".into();next.branches[0].contacts[0].variable="Stage".into();
            next.counter.as_mut().unwrap().value="Count2".into();next.counter.as_mut().unwrap().lower_output=!lower_output;
            next.timer=Some(Timer {kind:second,preset_ms:500,elapsed:"Elapsed2".into()});d.rungs.push(next);
            let native=portable_body(&d,"CounterCascade",decl).unwrap().0;
            let xml=crate::plcopen::export_graphical(&format!("PROGRAM CounterCascade {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","CounterCascade",&native).unwrap();
            let imported=crate::plcopen_import::parse(&xml).unwrap();assert_eq!(imported[0].ladder.as_ref().unwrap(),&d);
            let again=portable_body(&d,"CounterCascade",&imported[0].declarations).unwrap().0;assert_eq!(native,again);
            for instance in ["PLCopenLdCounter_1","PLCopenLdCounter_2","PLCopenLdTimer_1","PLCopenLdTimer_2"] {assert_eq!(native.matches(&format!("instanceName=\"{instance}\"")).count(),1);}
            for (original,shared) in [("PLCopenLdCounter_2","PLCopenLdCounter_1"),("PLCopenLdTimer_2","PLCopenLdTimer_1")] {assert!(crate::plcopen_import::parse(&xml.replace(original,shared)).is_err());}
            let name=format!("{}-{label}",if lower_output {"qd"}else{"qu"});
            std::fs::write(folder.join(format!("{name}.xml")),&xml).unwrap();
            std::fs::write(folder.join(format!("{name}-st.xml")),crate::plcopen::export(&d.compile("CounterCascade",decl).unwrap(),"2026-11-10T12:00:00Z").unwrap()).unwrap();
            std::fs::write(folder.join(format!("{name}-import-st.xml")),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
        }}
    }
    #[test]
    #[ignore = "requires pinned CTUD cascade consumer resaves"]
    fn native_ld_ctud_cascade_resaves_preserve_model_and_declarations() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        for output in ["qu","qd"] {for pair in ["ton-tof","tof-tp","tp-ton"] {
            let file=format!("{output}-{pair}.xml");
            let before=crate::plcopen_import::parse(&std::fs::read_to_string(root.join("ld-ctud-cascade-tests").join(&file)).unwrap()).unwrap();
            let after=crate::plcopen_import::parse(&std::fs::read_to_string(root.join("ld-ctud-cascade-beremiz").join(&file)).unwrap()).unwrap();
            assert_eq!(before[0].ladder,after[0].ladder);assert_eq!(before[0].declarations,after[0].declarations);
        }}
    }
    #[test]
    fn native_ld_ctud_timer_matrix_preserves_selected_output_and_bindings() {
        use crate::ladder::{Counter,CounterKind,Timer,TimerKind};
        let decl="VAR Enable,Down,Right,Load,Lamp:BOOL; Count:INT; Elapsed:TIME; END_VAR";
        for lower_output in [false,true] {
            for kind in [TimerKind::Ton,TimerKind::Tof,TimerKind::Tp] {
                for bind_cv in [false,true] {
                    for bind_et in [false,true] {
                        let mut d=Document::default();d.schema_version=7;
                        d.rungs[0].counter=Some(Counter {kind:CounterKind::Ctud,preset:2,control:"Right".into(),value:if bind_cv {"Count".into()}else{String::new()},down:"Down".into(),load:"Load".into(),lower_output});
                        d.rungs[0].timer=Some(Timer {kind,preset_ms:1500,elapsed:if bind_et {"Elapsed".into()}else{String::new()}});
                        let native=portable_body(&d,"UpDownTimer",decl).unwrap().0;
                        let selected=if lower_output {"QD"}else{"QU"};
                        assert!(native.contains(&format!("refLocalId=\"5\" formalParameter=\"{selected}\"")));
                        let xml=crate::plcopen::export_graphical(&format!("PROGRAM UpDownTimer {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","UpDownTimer",&native).unwrap();
                        let imported=crate::plcopen_import::parse(&xml).unwrap();
                        assert_eq!(imported[0].ladder.as_ref().unwrap(),&d);
                        let again=portable_body(&d,"UpDownTimer",&imported[0].declarations).unwrap().0;
                        assert_eq!(native,again);
                        if bind_cv && bind_et {
                            let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ld-ctud-timer-tests");std::fs::create_dir_all(&folder).unwrap();
                            let timer_name=match kind {TimerKind::Ton=>"ton",TimerKind::Tof=>"tof",TimerKind::Tp=>"tp"};let label=format!("{}-{timer_name}",selected.to_lowercase());
                            std::fs::write(folder.join(format!("{label}.xml")),&xml).unwrap();
                            std::fs::write(folder.join(format!("{label}-st.xml")),crate::plcopen::export(&d.compile("UpDownTimer",decl).unwrap(),"2026-11-10T12:00:00Z").unwrap()).unwrap();
                            std::fs::write(folder.join(format!("{label}-import-st.xml")),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
                        }
                        let invalid=xml.replace(&format!("refLocalId=\"5\" formalParameter=\"{selected}\""),"refLocalId=\"5\" formalParameter=\"CV\"");
                        assert_ne!(invalid,xml);assert!(crate::plcopen_import::parse(&invalid).is_err());
                    }
                }
            }
        }
    }
    #[test]
    #[ignore = "requires pinned CTUD/timer consumer resaves"]
    fn native_ld_ctud_timer_resaves_preserve_model_and_declarations() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        for output in ["qu","qd"] {for timer in ["ton","tof","tp"] {
            let file=format!("{output}-{timer}.xml");
            let before=crate::plcopen_import::parse(&std::fs::read_to_string(root.join("ld-ctud-timer-tests").join(&file)).unwrap()).unwrap();
            let after=crate::plcopen_import::parse(&std::fs::read_to_string(root.join("ld-ctud-timer-beremiz").join(&file)).unwrap()).unwrap();
            assert_eq!(before[0].ladder,after[0].ladder);assert_eq!(before[0].declarations,after[0].declarations);
        }}
    }
    #[test]
    fn native_ld_ctud_import_rejects_unmapped_pins_state_and_selected_output() {
        let decl="VAR Enable,Down,Right,Load,Lamp:BOOL; Count:INT; END_VAR";
        let mut d=Document::default();d.schema_version=7;d.rungs[0].counter=Some(crate::ladder::Counter {kind:crate::ladder::CounterKind::Ctud,preset:2,control:"Right".into(),value:"Count".into(),down:"Down".into(),load:"Load".into(),lower_output:false});
        let native=portable_body(&d,"UpDownCounter",decl).unwrap().0;
        let xml=crate::plcopen::export_graphical(&format!("PROGRAM UpDownCounter {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","UpDownCounter",&native).unwrap();
        for bad in [xml.replace("formalParameter=\"CD\"","formalParameter=\"CD\" negated=\"true\""),xml.replace("formalParameter=\"LD\"","formalParameter=\"LD\" hidden=\"true\""),xml.replace("formalParameter=\"LD\"","formalParameter=\"R\""),xml.replace("<expression>Down</expression>","<expression>Count</expression>"),xml.replace("<expression>Load</expression>","<expression>Count</expression>"),xml.replace("<expression>2</expression>","<expression>Right</expression>"),xml.replace("<outVariable ","<outVariable executionOrderId=\"9998\" "),xml.replace("typeName=\"CTUD\"","typeName=\"CTUD\" executionOrderId=\"999\""),xml.replace("<localVars>","<localVars retain=\"true\">"),xml.replace("<derived name=\"CTUD\"/></type>","<derived name=\"CTUD\"/></type><initialValue><structValue><value member=\"CV\"><simpleValue value=\"1\"/></value></structValue></initialValue>"),xml.replace("refLocalId=\"5\" formalParameter=\"QU\"","refLocalId=\"5\" formalParameter=\"CV\""),xml.replace("<variable formalParameter=\"QU\"><connectionPointOut><relPosition x=\"100\" y=\"20\"/></connectionPointOut></variable>","")] {
            assert!(crate::plcopen_import::parse(&bad).is_err(),"Unexpected accepted CTUD mutation: {bad}");
        }
        let mut second=d.rungs[0].clone();second.output="Other".into();second.counter.as_mut().unwrap().value="Count2".into();d.rungs.push(second);
        let decl=format!("{decl} VAR Other:BOOL; Count2:INT; END_VAR");let native=portable_body(&d,"UpDownCounter",&decl).unwrap().0;
        let xml=crate::plcopen::export_graphical(&format!("PROGRAM UpDownCounter {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","UpDownCounter",&native).unwrap();
        assert_eq!(crate::plcopen_import::parse(&xml).unwrap()[0].ladder.as_ref().unwrap(),&d);
        assert!(crate::plcopen_import::parse(&xml.replace("PLCopenLdCounter_2","PLCopenLdCounter_1")).is_err());
    }
    #[test]
    fn native_ld_counter_import_rejects_unmapped_state_and_wiring() {
        let decl="VAR Enable,Right,Lamp:BOOL; Count:INT; END_VAR";
        let mut d=Document::default();d.schema_version=4;d.rungs[0].counter=Some(crate::ladder::Counter {kind:crate::ladder::CounterKind::Ctu,preset:10,control:"Right".into(),value:"Count".into(),down:String::new(),load:String::new(),lower_output:false});
        let native=portable_body(&d,"ImportedLogic",decl).unwrap().0;
        let xml=crate::plcopen::export_graphical(&format!("PROGRAM ImportedLogic {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","ImportedLogic",&native).unwrap();
        for bad in [xml.replace("typeName=\"CTU\"","typeName=\"CTUD\""),xml.replace("<outVariable ","<outVariable executionOrderId=\"9998\" "),xml.replace("typeName=\"CTU\"","typeName=\"CTU\" executionOrderId=\"999\""),xml.replace("instanceName=\"PLCopenLdCounter_1\"","instanceName=\"Missing\""),xml.replace("formalParameter=\"R\"","formalParameter=\"LD\""),xml.replace("formalParameter=\"CU\"","formalParameter=\"CU\" negated=\"true\""),xml.replace("formalParameter=\"CV\"","formalParameter=\"ET\""),xml.replace("<expression>10</expression>","<expression>0</expression>"),xml.replace("<expression>10</expression>","<expression>32768</expression>"),xml.replace("<expression>10</expression>","<expression>-1</expression>"),xml.replace("<expression>10</expression>","<expression>Right</expression>"),xml.replace("<expression>Right</expression>","<expression>Count</expression>"),xml.replace("<expression>Count</expression>","<expression>Lamp</expression>"),xml.replace("<derived name=\"CTU\"/>","<derived name=\"CTD\"/>"),xml.replace("<localVars>","<externalVars>").replace("</localVars>","</externalVars>"),xml.replace("<localVars>","<localVars retain=\"true\">"),xml.replace("<derived name=\"CTU\"/></type>","<derived name=\"CTU\"/></type><initialValue><structValue><value member=\"CV\"><simpleValue value=\"1\"/></value></structValue></initialValue>"),xml.replace("y=\"20\"","y=\"100\"")] {
            assert!(crate::plcopen_import::parse(&bad).is_err(),"Unexpected accepted counter mutation: {bad}");
        }
        let mut second=d.rungs[0].clone();second.output="Other".into();second.counter.as_mut().unwrap().value="Count2".into();d.rungs.push(second);
        let declarations=format!("{decl} VAR Other:BOOL; Count2:INT; END_VAR");
        let native=portable_body(&d,"ImportedLogic",&declarations).unwrap().0;
        let xml=crate::plcopen::export_graphical(&format!("PROGRAM ImportedLogic {declarations} END_PROGRAM"),"2026-11-10T12:00:00Z","ImportedLogic",&native).unwrap();
        assert_eq!(crate::plcopen_import::parse(&xml).unwrap()[0].ladder.as_ref().unwrap().rungs,d.rungs);
        assert!(crate::plcopen_import::parse(&xml.replace("PLCopenLdCounter_2","PLCopenLdCounter_1")).is_err());
    }
    #[test]
    #[ignore = "requires pinned native LD counter consumer resaves"]
    fn native_ld_counter_resaves_preserve_logic_and_declarations() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        for label in ["ctu","ctd","ctu-ton","ctu-tof","ctu-tp","ctd-ton","ctd-tof","ctd-tp","ctu-cv-compare","ctd-cv-compare","ctud-qu","ctud-qd"] {
            let name=format!("ld-{label}.xml");
            let before=crate::plcopen_import::parse(&std::fs::read_to_string(root.join("plcopen-counter-tests").join(&name)).unwrap()).unwrap();
            let after=crate::plcopen_import::parse(&std::fs::read_to_string(root.join("plcopen-counter-beremiz").join(&name)).unwrap()).unwrap();
            assert_eq!(before[0].ladder,after[0].ladder);assert_eq!(before[0].declarations,after[0].declarations);
        }
    }
    #[test]
    fn native_ld_combined_edges_comparison_timer_and_coils_roundtrip() {
        use crate::ladder::{Timer,TimerKind};
        let decl="VAR A,B,Gate,Lamp:BOOL; Left,Right:INT; Elapsed:TIME; END_VAR";
        let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-stateful-tests");std::fs::create_dir_all(&folder).unwrap();
        for (kind,coil,edge,label) in [(TimerKind::Ton,Coil::Normal,Edge::Falling,"ton-normal"),(TimerKind::Ton,Coil::Negated,Edge::Falling,"ton-negated"),(TimerKind::Ton,Coil::Set,Edge::Falling,"ton-set"),(TimerKind::Ton,Coil::Reset,Edge::Falling,"ton-reset"),(TimerKind::Tof,Coil::Normal,Edge::Falling,"tof-normal"),(TimerKind::Tof,Coil::Negated,Edge::Falling,"tof-negated"),(TimerKind::Tof,Coil::Set,Edge::Falling,"tof-set"),(TimerKind::Tof,Coil::Reset,Edge::Falling,"tof-reset"),(TimerKind::Tp,Coil::Normal,Edge::Falling,"tp-normal"),(TimerKind::Tp,Coil::Negated,Edge::Falling,"tp-negated"),(TimerKind::Tp,Coil::Set,Edge::Falling,"tp-set"),(TimerKind::Tp,Coil::Reset,Edge::Falling,"tp-reset"),(TimerKind::Tp,Coil::Normal,Edge::FallingInitialPulse,"tp-initial-pulse-normal")] {
            let mut d=Document::default();d.schema_version=if edge==Edge::FallingInitialPulse {9}else{8};
            d.rungs[0].output="Lamp".into();d.rungs[0].coil=coil;d.rungs[0].timer=Some(Timer {kind,preset_ms:1500,elapsed:"Elapsed".into()});
            d.rungs[0].comparison=Some(Comparison {operator:CompareOp::Ge,left:"Left".into(),right:"Right".into()});
            d.rungs[0].branches=vec![Branch {contacts:vec![Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),variable:"Gate".into(),normally_closed:false,edge:Edge::Level},Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),variable:"A".into(),normally_closed:false,edge:Edge::Rising}]},Branch {contacts:vec![Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),variable:"B".into(),normally_closed:false,edge}]}];
            let original=d.clone();let (native,declarations)=portable_body(&d,"TimerCombined",decl).unwrap();assert_eq!(d,original);
            let xml=crate::plcopen::export_graphical(&format!("PROGRAM TimerCombined {declarations} END_PROGRAM"),"2026-11-10T12:00:00Z","TimerCombined",&native).unwrap();
            let imported=crate::plcopen_import::parse(&xml).unwrap();let model=imported[0].ladder.as_ref().unwrap();assert_eq!(model.rungs.len(),7);
            let last=model.rungs.last().unwrap();assert_eq!(last.timer,d.rungs[0].timer);assert_eq!(last.comparison,d.rungs[0].comparison);assert_eq!(last.coil,coil);
            let again=portable_body(model,"TimerCombined",&imported[0].declarations).unwrap().0;
            let again=crate::plcopen::export_graphical(&format!("PROGRAM TimerCombined {} END_PROGRAM",imported[0].declarations),"2026-11-10T12:00:00Z","TimerCombined",&again).unwrap();
            assert_eq!(crate::plcopen_import::parse(&again).unwrap()[0].ladder.as_ref().unwrap(),model);
            std::fs::write(folder.join(format!("ld-combined-{label}.xml")),xml).unwrap();
            std::fs::write(folder.join(format!("ld-combined-{label}-st.xml")),crate::plcopen::export(&d.compile("TimerCombined",decl).unwrap(),"2026-11-10T12:00:00Z").unwrap()).unwrap();
            std::fs::write(folder.join(format!("ld-combined-{label}-import-st.xml")),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
        }
    }
    #[test]
    #[ignore = "requires pinned stateful consumer resaves"]
    fn native_ld_combined_timer_resaves_preserve_logic_and_state_declarations() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        for label in ["ton-normal","ton-negated","ton-set","ton-reset","tof-normal","tof-negated","tof-set","tof-reset","tp-normal","tp-negated","tp-set","tp-reset","tp-initial-pulse-normal"] {
            let name=format!("ld-combined-{label}.xml");
            let before=crate::plcopen_import::parse(&std::fs::read_to_string(root.join("plcopen-stateful-tests").join(&name)).unwrap()).unwrap();
            let after=crate::plcopen_import::parse(&std::fs::read_to_string(root.join("plcopen-stateful-beremiz").join(&name)).unwrap()).unwrap();
            assert_eq!(before[0].ladder,after[0].ladder,"{name}");assert_eq!(before[0].declarations,after[0].declarations,"{name}");
        }
    }
    #[test]
    fn native_ld_timer_import_rejects_shared_state_and_malformed_wiring() {
        use crate::ladder::{Timer,TimerKind};
        let decl="VAR Enable,Lamp,Other:BOOL; Elapsed:TIME; END_VAR";
        let mut d=Document::default();d.schema_version=6;d.rungs[0].branches[0].contacts[0].variable="Enable".into();d.rungs[0].output="Lamp".into();
        d.rungs[0].timer=Some(Timer {kind:TimerKind::Ton,preset_ms:1500,elapsed:"Elapsed".into()});
        let body=portable_body(&d,"TimerEt",decl).unwrap().0;
        let xml=crate::plcopen::export_graphical(&format!("PROGRAM TimerEt {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","TimerEt",&body).unwrap();
        for bad in [xml.replace("<outVariable ","<outVariable executionOrderId=\"9998\" "),xml.replace("executionOrderId=\"2\"","executionOrderId=\"9999\""),xml.replace("instanceName=\"PLCopenLdTimer_1\"","instanceName=\"Missing\""),xml.replace("typeName=\"TON\"","typeName=\"CTU\""),xml.replace("formalParameter=\"IN\"","formalParameter=\"IN\" negated=\"true\""),xml.replace("formalParameter=\"Q\"","formalParameter=\"ET\""),xml.replace("T#1500ms","T#0ms"),xml.replace("T#1500ms","T#3600001ms"),xml.replace("T#1500ms","T#1us"),xml.replace("T#1500ms","Enable"),xml.replace("<expression>Elapsed</expression>","<expression>Lamp</expression>"),xml.replace("<derived name=\"TON\"/>","<derived name=\"TOF\"/>"),xml.replace("<localVars>","<externalVars>").replace("</localVars>","</externalVars>"),xml.replace("<localVars>","<localVars retain=\"true\">"),xml.replace("typeName=\"TON\"","typeName=\"TON\" executionOrderId=\"999\""),xml.replace("<derived name=\"TON\"/></type>","<derived name=\"TON\"/></type><initialValue><structValue><value member=\"Q\"><simpleValue value=\"TRUE\"/></value></structValue></initialValue>")] {assert!(crate::plcopen_import::parse(&bad).is_err(),"Unexpected accepted timer mutation");}
        let mut second=d.rungs[0].clone();second.output="Other".into();second.timer.as_mut().unwrap().elapsed.clear();d.rungs.push(second);
        let body=portable_body(&d,"TimerEt",decl).unwrap().0;
        let xml=crate::plcopen::export_graphical(&format!("PROGRAM TimerEt {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","TimerEt",&body).unwrap();
        assert!(crate::plcopen_import::parse(&xml).is_ok());
        assert!(crate::plcopen_import::parse(&xml.replace("instanceName=\"PLCopenLdTimer_2\"","instanceName=\"PLCopenLdTimer_1\"")).is_err());
    }
    #[test]
    fn native_ld_timer_import_rejects_unsafe_et_geometry() {
        use crate::ladder::{Timer,TimerKind};
        let decl="VAR Enable,Lamp,Other:BOOL; Elapsed,Elapsed2:TIME; END_VAR";
        let mut d=Document::default();d.schema_version=7;d.rungs[0].timer=Some(Timer {kind:TimerKind::Ton,preset_ms:1500,elapsed:"Elapsed".into()});
        let mut second=d.rungs[0].clone();second.output="Other".into();second.timer.as_mut().unwrap().elapsed="Elapsed2".into();d.rungs.push(second);
        let native=portable_body(&d,"OrderedTimers",decl).unwrap().0;
        let xml=crate::plcopen::export_graphical(&format!("PROGRAM OrderedTimers {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","OrderedTimers",&native).unwrap();
        assert!(crate::plcopen_import::parse(&xml).is_ok());
        let positions=regex::Regex::new(r#"(<outVariable\b[^>]*><position x="[^"]+" y=")[^"]+("/>)"#).unwrap();
        let mut index=0;
        let early=positions.replace_all(&xml,|caps:&regex::Captures| {index+=1;if index==2 {format!("{}0{}",&caps[1],&caps[2])}else{caps[0].to_owned()}}).into_owned();
        assert_eq!(index,2);assert_ne!(early,xml);assert!(crate::plcopen_import::parse(&early).err().unwrap().contains("ET must be placed"));
        let late=positions.replace_all(&xml,|caps:&regex::Captures|format!("{}999999{}",&caps[1],&caps[2])).into_owned();
        assert_ne!(late,xml);assert!(crate::plcopen_import::parse(&late).err().unwrap().contains("ET must be placed"));
    }
    #[test]
    fn native_export_reports_all_blocking_networks_and_expansion_size() {
        use crate::ladder::{Timer,TimerKind,Counter,CounterKind,Comparison};
        let mut d=fixture(); d.schema_version=8;
        d.rungs[0].name="Pump delay".into();
        d.rungs[0].timer=Some(Timer {kind:TimerKind::Ton,preset_ms:1000,elapsed:"Elapsed".into()});
        d.rungs[1].name="Trip counter".into();d.rungs[1].enabled=false;
        d.rungs[1].counter=Some(Counter {kind:CounterKind::Ctud,preset:10,control:"Ack".into(),value:String::new(),down:String::new(),load:String::new(),lower_output:false});
        d.rungs[2].comparison=Some(Comparison {operator:crate::ladder::CompareOp::Ge,left:"1".into(),right:"0".into()});
        d.rungs[3].enabled=false;
        let original=d.clone();
        let timer_decl=format!("{DECL} VAR Elapsed:TIME; END_VAR");
        let error=portable_body(&d,"PumpControl",&timer_decl).unwrap_err();
        assert!(error.contains("PumpControl"));
        for text in ["Network 2 \"Trip counter\"","Network 4","disabled network","Use ST export"] { assert!(error.contains(text),"{text}: {error}"); }
        assert_eq!(d,original);
        assert_eq!(error,body(&d,"PumpControl",&timer_decl).unwrap_err());
        // The same useful diagnostics apply when portable edge expansion is requested.
        d.rungs[0].branches[0].contacts[0].edge=Edge::Rising;
        assert!(portable_body(&d,"PumpControl",&timer_decl).unwrap_err().contains("Trip counter"));
        let mut large=fixture(); large.rungs=vec![large.rungs[0].clone();33];
        for rung in &mut large.rungs { rung.branches[0].contacts[0].edge=Edge::Rising; }
        let error=portable_body(&large,"LargeProgram",DECL).unwrap_err();
        for text in ["LargeProgram","132 rungs","33 source networks","99 edge-state rungs","128-rung limit","Use ST export"] { assert!(error.contains(text),"{text}: {error}"); }
    }
    fn swapped_and_inputs(native: &str) -> String {
        let mut result=String::new();let mut rest=native;
        while let Some(start)=rest.find("<block ") {
            result.push_str(&rest[..start]);rest=&rest[start..];
            let end=rest.find("</block>").unwrap()+"</block>".len();
            let block=&rest[..end];
            if block.contains("typeName=\"AND\"") {
                result.push_str(&block.replace("formalParameter=\"IN1\"","formalParameter=\"SWAP\"").replace("formalParameter=\"IN2\"","formalParameter=\"IN1\"").replace("formalParameter=\"SWAP\"","formalParameter=\"IN2\""));
            } else { result.push_str(block); }
            rest=&rest[end..];
        }
        result.push_str(rest);result
    }
    fn shared_input(native:&str,redundant:u64,retained:u64)->String {
        let mut body=native.to_string();
        let start=body.find(&format!("<inVariable localId=\"{redundant}\"")).unwrap();let end=start+body[start..].find("</inVariable>").unwrap()+"</inVariable>".len();body.replace_range(start..end,"");
        body.replace(&format!("refLocalId=\"{redundant}\""),&format!("refLocalId=\"{retained}\""))
    }
    #[test]
    fn native_ld_shared_inputs_are_limited_to_pure_operand_uses() {
        let decl="VAR Gate,Lamp,Other,Equal:BOOL; Left:INT; END_VAR";
        let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-falling-tests");std::fs::create_dir_all(&folder).unwrap();
        let wrap=|body:&str|crate::plcopen::export_graphical(&format!("PROGRAM FallingLd {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingLd",body).unwrap();
        for constants in [false,true] {
            let mut d=Document::default();d.schema_version=8;
            d.rungs[0].branches[0].contacts[0].variable="Gate".into();
            d.rungs[0].comparison=Some(Comparison {operator:if constants {CompareOp::Gt} else {CompareOp::Eq},left:"Left".into(),right:if constants {"0".into()} else {"Left".into()}});
            let mut second=d.rungs[0].clone();second.output="Other".into();second.branches[0].contacts.clear();
            second.comparison.as_mut().unwrap().operator=if constants {CompareOp::Lt} else {CompareOp::Ne};d.rungs.push(second);
            if constants {
                let mut third=d.rungs[1].clone();third.output="Equal".into();third.comparison=Some(Comparison {operator:CompareOp::Eq,left:"0".into(),right:"0".into()});d.rungs.push(third);
            }
            let native=portable_body(&d,"FallingLd",decl).unwrap().0;
            let shared=if constants {shared_input(&shared_input(&shared_input(&native,11,4),17,4),18,4)} else {shared_input(&shared_input(&native,4,3),11,10)};
            let xml=wrap(&shared);let imported=crate::plcopen_import::parse(&xml).unwrap();assert_eq!(imported[0].ladder.as_ref().unwrap(),&d);
            assert_eq!(portable_body(imported[0].ladder.as_ref().unwrap(),"FallingLd",&imported[0].declarations).unwrap().0,native);
            let suffix=if constants {"constant"} else {"self"};
            std::fs::write(folder.join(format!("ld-shared-{suffix}.xml")),&xml).unwrap();
            std::fs::write(folder.join(format!("ld-shared-{suffix}-import-st.xml")),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
            if constants {
                assert_eq!(shared.matches("<expression>0</expression>").count(),1);
                for bad in [shared.replace("<expression>0</expression>","<expression>Left</expression>"),shared.replace("<expression>0</expression>","<expression>40000</expression>"),shared.replace("executionOrderId=\"4\"","executionOrderId=\"999\"")] {
                    assert!(crate::plcopen_import::parse(&wrap(&bad)).is_err());
                }
            } else {
                assert_eq!(shared.matches("<expression>Left</expression>").count(),2);
                // Plain variables may be shared by both pins of one comparison, but not across rungs.
                let cross=shared_input(&shared,10,3);
                assert!(crate::plcopen_import::parse(&wrap(&cross)).err().unwrap().contains("Shared mutable"));
            }
        }
        // Every comparison operator also accepts a single input feeding both operands.
        for operator in [CompareOp::Eq,CompareOp::Ne,CompareOp::Lt,CompareOp::Le,CompareOp::Gt,CompareOp::Ge] {
            let mut d=Document::default();d.schema_version=8;d.rungs[0].branches[0].contacts[0].variable="Gate".into();d.rungs[0].comparison=Some(Comparison {operator,left:"Left".into(),right:"Left".into()});
            let native=portable_body(&d,"FallingLd",decl).unwrap().0;
            assert_eq!(crate::plcopen_import::parse(&wrap(&shared_input(&native,4,3))).unwrap()[0].ladder.as_ref().unwrap(),&d);
        }
    }
    #[test]
    fn native_ld_typed_decimal_int_constants_roundtrip_and_check_range() {
        let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-falling-tests");std::fs::create_dir_all(&folder).unwrap();
        let decl="VAR Gate,Lamp,Other:BOOL; Left:INT; END_VAR";
        let mut d=Document::default();d.schema_version=8;
        d.rungs[0].name="Typed minimum".into();d.rungs[0].branches[0].contacts[0].variable="Gate".into();
        d.rungs[0].comparison=Some(Comparison {operator:CompareOp::Lt,left:"INT#-32768".into(),right:"Left".into()});
        let mut second=d.rungs[0].clone();second.name="Typed maximum".into();second.output="Other".into();second.branches[0].contacts.clear();
        second.comparison=Some(Comparison {operator:CompareOp::Lt,left:"Left".into(),right:"int#+32767".into()});d.rungs.push(second);
        let original=d.clone();let (native,exported_decl)=portable_body(&d,"FallingLd",decl).unwrap();assert_eq!(d,original);assert_eq!(exported_decl,decl);
        let wrap=|body:&str|crate::plcopen::export_graphical(&format!("PROGRAM FallingLd {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingLd",body).unwrap();
        assert!(!native.contains("INT#"));assert!(!native.contains("int#"));
        let typed_native=native.replace("<expression>-32768</expression>","<expression>INT#-32768</expression>").replace("<expression>32767</expression>","<expression>int#+32767</expression>");
        let typed_imported=crate::plcopen_import::parse(&wrap(&typed_native)).unwrap();assert_eq!(typed_imported[0].ladder.as_ref().unwrap(),&d);
        assert_eq!(portable_body(typed_imported[0].ladder.as_ref().unwrap(),"FallingLd",&typed_imported[0].declarations).unwrap().0,native);
        let mut normalized=d.clone();normalized.rungs[0].comparison.as_mut().unwrap().left="-32768".into();normalized.rungs[1].comparison.as_mut().unwrap().right="32767".into();
        let xml=wrap(&native);let imported=crate::plcopen_import::parse(&xml).unwrap();assert_eq!(imported[0].ladder.as_ref().unwrap(),&normalized);
        assert_eq!(portable_body(imported[0].ladder.as_ref().unwrap(),"FallingLd",&imported[0].declarations).unwrap().0,native);
        assert!(imported[0].source.contains("-32768 < Left"));assert!(imported[0].source.contains("Left < 32767"));
        std::fs::write(folder.join("ld-typed-int.xml"),&xml).unwrap();
        std::fs::write(folder.join("ld-typed-int-import-st.xml"),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
        for invalid in ["INT#32768","INT#-32769","INT#1.5","DINT#1","UINT#1","INT#16#7FFF","INT#1; Other := TRUE;","INT#"] {
            assert!(crate::plcopen_import::parse(&wrap(&typed_native.replace("INT#-32768",invalid))).is_err(),"{invalid}");
        }
    }
    #[test]
    fn native_direct_comparison_import_preserves_implicit_power_and_coils() {
        let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-falling-tests");std::fs::create_dir_all(&folder).unwrap();
        let decl="VAR Gate,Lamp:BOOL; Left,Right:INT; END_VAR";
        let wrap=|body:&str|crate::plcopen::export_graphical(&format!("PROGRAM FallingLd {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingLd",body).unwrap();
        for (operator,label) in [(CompareOp::Eq,"EQ"),(CompareOp::Ne,"NE"),(CompareOp::Lt,"LT"),(CompareOp::Le,"LE"),(CompareOp::Gt,"GT"),(CompareOp::Ge,"GE")] {
            for coil in [Coil::Normal,Coil::Negated,Coil::Set,Coil::Reset] {
                let storage=match coil {Coil::Set=>"set",Coil::Reset=>"reset",_=>"none"};
                let negated=coil==Coil::Negated;
                let native=format!(r#"<LD><inVariable localId="1" executionOrderId="1"><position x="20" y="20"/><connectionPointOut><relPosition x="100" y="20"/></connectionPointOut><expression>Left</expression></inVariable><inVariable localId="2" executionOrderId="2"><position x="20" y="80"/><connectionPointOut><relPosition x="100" y="20"/></connectionPointOut><expression>Right</expression></inVariable><block localId="3" typeName="{label}" width="80" height="80"><position x="160" y="20"/><inputVariables><variable formalParameter="IN1"><connectionPointIn><relPosition x="0" y="20"/><connection refLocalId="1"/></connectionPointIn></variable><variable formalParameter="IN2"><connectionPointIn><relPosition x="0" y="60"/><connection refLocalId="2"/></connectionPointIn></variable></inputVariables><inOutVariables/><outputVariables><variable formalParameter="OUT"><connectionPointOut><relPosition x="80" y="20"/></connectionPointOut></variable></outputVariables></block><coil localId="4" executionOrderId="4" negated="{negated}" storage="{storage}"><position x="280" y="20"/><connectionPointIn><connection refLocalId="3" formalParameter="OUT"><position x="240" y="40"/></connection></connectionPointIn><connectionPointOut/><variable>Lamp</variable><documentation><xhtml:p>Direct comparison
</xhtml:p></documentation></coil><rightPowerRail localId="5"><position x="380" y="20"/><connectionPointIn><connection refLocalId="4"/></connectionPointIn></rightPowerRail></LD>"#);
                let xml=wrap(&native);let imported=crate::plcopen_import::parse(&xml).unwrap();let model=imported[0].ladder.as_ref().unwrap();
                let mut expected=Document::default();expected.schema_version=8;let rung=&mut expected.rungs[0];rung.name="Direct comparison".into();rung.branches[0].contacts.clear();rung.coil=coil;rung.comparison=Some(Comparison {operator,left:"Left".into(),right:"Right".into()});
                assert_eq!(model,&expected);
                let inverted=native.replacen("formalParameter=\"OUT\"", "formalParameter=\"OUT\" negated=\"true\"",1);
                let inverted_model=crate::plcopen_import::parse(&wrap(&inverted)).unwrap();
                let mut inverted_expected=expected.clone();
                inverted_expected.rungs[0].comparison.as_mut().unwrap().operator=match operator {CompareOp::Eq=>CompareOp::Ne,CompareOp::Ne=>CompareOp::Eq,CompareOp::Lt=>CompareOp::Ge,CompareOp::Le=>CompareOp::Gt,CompareOp::Gt=>CompareOp::Le,CompareOp::Ge=>CompareOp::Lt};
                assert_eq!(inverted_model[0].ladder.as_ref().unwrap(),&inverted_expected);
                let canonical=portable_body(&inverted_expected,"FallingLd",decl).unwrap().0;
                assert_eq!(crate::plcopen_import::parse(&wrap(&canonical)).unwrap()[0].ladder.as_ref().unwrap(),&inverted_expected);

                let normalized=portable_body(model,"FallingLd",&imported[0].declarations).unwrap().0;
                assert!(normalized.contains("typeName=\"AND\""));
                assert_eq!(crate::plcopen_import::parse(&wrap(&normalized)).unwrap()[0].ladder.as_ref().unwrap(),&expected);
                if operator==CompareOp::Lt && coil==Coil::Normal {
                    std::fs::write(folder.join("ld-direct-lt.xml"),&xml).unwrap();
                    std::fs::write(folder.join("ld-direct-lt-normalized.xml"),wrap(&normalized)).unwrap();
                    std::fs::write(folder.join("ld-direct-lt-import-st.xml"),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
                    // A leftover rail, an unrelated function, or an extra coil input must not be silently ignored.
                    for bad in [native.replace("</LD>","<leftPowerRail localId=\"99\"><position x=\"0\" y=\"0\"/><connectionPointOut/></leftPowerRail></LD>"),native.replace("typeName=\"LT\"","typeName=\"ADD\""),native.replace("executionOrderId=\"2\"","executionOrderId=\"999\""),native.replace("<expression>Right</expression>","<expression>Gate</expression>")] {
                        assert!(crate::plcopen_import::parse(&wrap(&bad)).is_err());
                    }
                    let duplicate=native.replace("<connection refLocalId=\"3\" formalParameter=\"OUT\">","<connection refLocalId=\"1\"/><connection refLocalId=\"3\" formalParameter=\"OUT\">");
                    assert!(crate::plcopen_import::parse(&wrap(&duplicate)).is_err());
                }
            }
        }
    }
    #[test]
    fn native_negated_comparison_preserves_rung_power_and_rejects_negated_and() {
        let decl="VAR Gate,Lamp:BOOL; Left,Right:INT; END_VAR";
        let wrap=|body:&str|crate::plcopen::export_graphical(&format!("PROGRAM FallingLd {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingLd",body).unwrap();
        for (operator,inverse) in [(CompareOp::Eq,CompareOp::Ne),(CompareOp::Ne,CompareOp::Eq),(CompareOp::Lt,CompareOp::Ge),(CompareOp::Le,CompareOp::Gt),(CompareOp::Gt,CompareOp::Le),(CompareOp::Ge,CompareOp::Lt)] {
            for coil in [Coil::Normal,Coil::Negated,Coil::Set,Coil::Reset] {
                let mut d=Document::default();d.schema_version=8;
                d.rungs[0].branches[0].contacts[0].variable="Gate".into();d.rungs[0].output="Lamp".into();d.rungs[0].coil=coil;
                d.rungs[0].comparison=Some(Comparison {operator,left:"Left".into(),right:"Right".into()});
                let native=portable_body(&d,"FallingLd",decl).unwrap().0;
                let inverted=native.replacen("<variable formalParameter=\"OUT\"","<variable formalParameter=\"OUT\" negated=\"true\"",1);
                d.rungs[0].comparison.as_mut().unwrap().operator=inverse;
                if operator==CompareOp::Lt && coil!=Coil::Normal {
                    let suffix=match coil {Coil::Negated=>"negated",Coil::Set=>"set",Coil::Reset=>"reset",_=>unreachable!()};
                    let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-falling-tests");std::fs::create_dir_all(&folder).unwrap();
                    let xml=wrap(&inverted);let imported=crate::plcopen_import::parse(&xml).unwrap();
                    std::fs::write(folder.join(format!("ld-negated-lt-{suffix}.xml")),xml).unwrap();
                    std::fs::write(folder.join(format!("ld-negated-lt-{suffix}-import-st.xml")),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
                }
                if coil==Coil::Normal {
                    let label=match operator {CompareOp::Eq=>"eq",CompareOp::Ne=>"ne",CompareOp::Lt=>"lt",CompareOp::Le=>"le",CompareOp::Gt=>"gt",CompareOp::Ge=>"ge"};
                    let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-falling-tests");std::fs::create_dir_all(&folder).unwrap();
                    let xml=wrap(&inverted);let imported=crate::plcopen_import::parse(&xml).unwrap();
                    std::fs::write(folder.join(format!("ld-negated-{label}.xml")),xml).unwrap();
                    std::fs::write(folder.join(format!("ld-negated-{label}-import-st.xml")),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
                    std::fs::write(folder.join(format!("ld-negated-{label}-normalized.xml")),wrap(&portable_body(&d,"FallingLd",decl).unwrap().0)).unwrap();
                }

                assert_eq!(crate::plcopen_import::parse(&wrap(&inverted)).unwrap()[0].ladder.as_ref().unwrap(),&d);
                let and_start=native.find("typeName=\"AND\"").unwrap();
                let mut invalid=native[..and_start].to_string();
                invalid.push_str(&native[and_start..].replacen("<variable formalParameter=\"OUT\"","<variable formalParameter=\"OUT\" negated=\"true\"",1));
                assert!(crate::plcopen_import::parse(&wrap(&invalid)).is_err());
            }
        }
    }
    #[test]
    fn native_comparison_import_accepts_swapped_and_inputs_without_swapping_operands() {
        let decl="VAR Gate,Lamp:BOOL; Left,Right:INT; END_VAR";
        let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-falling-tests");std::fs::create_dir_all(&folder).unwrap();
        for operator in [CompareOp::Eq,CompareOp::Ne,CompareOp::Lt,CompareOp::Le,CompareOp::Gt,CompareOp::Ge] {
            let mut d=Document::default();d.schema_version=8;
            d.rungs[0].branches[0].contacts[0].variable="Gate".into();d.rungs[0].output="Lamp".into();
            d.rungs[0].comparison=Some(Comparison {operator,left:"Left".into(),right:"Right".into()});
            let native=portable_body(&d,"FallingLd",decl).unwrap().0;
            let swapped=swapped_and_inputs(&native);assert_ne!(swapped,native);
            let xml=crate::plcopen::export_graphical(&format!("PROGRAM FallingLd {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingLd",&swapped).unwrap();
            let imported=crate::plcopen_import::parse(&xml).unwrap();assert_eq!(imported[0].ladder.as_ref().unwrap(),&d);
            // Re-export normalizes the commutative AND to the canonical pin layout.
            assert_eq!(portable_body(imported[0].ladder.as_ref().unwrap(),"FallingLd",&imported[0].declarations).unwrap().0,native);
            if operator==CompareOp::Lt {
                std::fs::write(folder.join("ld-swapped-and-lt.xml"),xml).unwrap();
                std::fs::write(folder.join("ld-swapped-and-lt-import-st.xml"),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
            }
            let duplicate=swapped.replace("refLocalId=\"2\"/>","refLocalId=\"5\" formalParameter=\"OUT\"/>");
            let bad=crate::plcopen::export_graphical(&format!("PROGRAM FallingLd {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingLd",&duplicate).unwrap();
            assert!(crate::plcopen_import::parse(&bad).is_err());
        }
    }
    #[test]
    fn native_ld_combines_parallel_edges_comparisons_and_coil_modes() {
        let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-falling-tests");
        std::fs::create_dir_all(&folder).unwrap();
        let decl="VAR A,B,Gate,Reset,Latched,Lamp,Other:BOOL; Left,Right:INT; END_VAR";
        for (edge,suffix) in [(Edge::Falling,"wait"),(Edge::FallingInitialPulse,"pulse")] {
            let mut d=Document::default();d.schema_version=if edge==Edge::FallingInitialPulse {9} else {8};
            let first=&mut d.rungs[0];first.name="Parallel edge set".into();first.output="Latched".into();first.coil=Coil::Set;
            first.comparison=Some(Comparison {operator:CompareOp::Ge,left:"Left".into(),right:"Right".into()});
            first.branches=vec![Branch {contacts:vec![Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),variable:"Gate".into(),normally_closed:false,edge:Edge::Level},Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),variable:"A".into(),normally_closed:false,edge:Edge::Rising}]},Branch {contacts:vec![Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),variable:"B".into(),normally_closed:false,edge}]}];
            let mut reset=Rung::default();reset.name="Reset wins".into();reset.output="Latched".into();reset.coil=Coil::Reset;
            reset.branches=vec![Branch {contacts:vec![Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),variable:"Reset".into(),normally_closed:false,edge:Edge::Level}]}];
            let mut observe=reset.clone();observe.name="Observe latched value".into();observe.output="Lamp".into();observe.coil=Coil::Normal;observe.branches[0].contacts[0].variable="Latched".into();
            let mut inverted=d.rungs[0].clone();inverted.name="Independent inverted comparison".into();inverted.output="Other".into();inverted.coil=Coil::Negated;
            inverted.comparison.as_mut().unwrap().operator=CompareOp::Lt;
            inverted.branches[0].contacts.remove(0);
            d.rungs.extend([reset,observe,inverted]);
            let original=d.clone();
            let (native,expanded_decl)=portable_body(&d,"FallingLd",decl).unwrap();
            assert_eq!(d,original);assert_eq!(native.matches("<coil ").count(),16);
            let xml=crate::plcopen::export_graphical(&format!("PROGRAM FallingLd {expanded_decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingLd",&native).unwrap();
            let imported=crate::plcopen_import::parse(&xml).unwrap();let model=imported[0].ladder.as_ref().unwrap();
            assert_eq!(model.rungs[6].branches.len(),2);
            assert_eq!(model.rungs[6].coil,Coil::Set);assert_eq!(model.rungs[7].coil,Coil::Reset);
            assert_eq!(model.rungs[8].output,"Lamp");assert_eq!(model.rungs[15].coil,Coil::Negated);
            assert_eq!(model.rungs[15].comparison.as_ref().unwrap().operator,CompareOp::Lt);
            assert_eq!(portable_body(model,"FallingLd",&imported[0].declarations).unwrap().0,native);
            let swapped=swapped_and_inputs(&native);
            let swapped_xml=crate::plcopen::export_graphical(&format!("PROGRAM FallingLd {expanded_decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingLd",&swapped).unwrap();
            assert_eq!(crate::plcopen_import::parse(&swapped_xml).unwrap()[0].ladder,imported[0].ladder);
            assert!(!native.contains("<block localId=\"33\" executionOrderId="));
            let mut ordered=native.clone();
            // Local IDs and declared orders coincide in this exporter; simulate the unsafe older block form.
            for id in [33,34,76,77] { ordered=ordered.replace(&format!("<block localId=\"{id}\""),&format!("<block localId=\"{id}\" executionOrderId=\"{id}\"")); }
            assert_ne!(ordered,native);
            let unsafe_xml=crate::plcopen::export_graphical(&format!("PROGRAM FallingLd {expanded_decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingLd",&ordered).unwrap();
            assert!(crate::plcopen_import::parse(&unsafe_xml).err().unwrap().contains("earlier network"));
            let unsafe_swapped=crate::plcopen::export_graphical(&format!("PROGRAM FallingLd {expanded_decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingLd",&swapped_and_inputs(&ordered)).unwrap();
            assert!(crate::plcopen_import::parse(&unsafe_swapped).err().unwrap().contains("earlier network"));
            std::fs::write(folder.join(format!("ld-combined-{suffix}.xml")),xml).unwrap();
            std::fs::write(folder.join(format!("ld-combined-{suffix}-import-st.xml")),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
        }
    }
    #[test]
    fn native_int_comparison_import_rejects_ambiguous_graphs() {
        let mut d=Document::default();d.schema_version=8;
        d.rungs[0].branches[0].contacts[0].variable="Gate".into();d.rungs[0].output="Lamp".into();
        d.rungs[0].comparison=Some(Comparison {operator:CompareOp::Eq,left:"Left".into(),right:"Right".into()});
        let decl="VAR Gate,Lamp:BOOL; Left,Right:INT; END_VAR";
        let native=portable_body(&d,"FallingLd",decl).unwrap().0;
        let wrap=|body:&str|crate::plcopen::export_graphical(&format!("PROGRAM FallingLd {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingLd",body).unwrap();
        for (old,new) in [
            ("typeName=\"AND\"","typeName=\"OR\""),
            ("typeName=\"EQ\"","typeName=\"ADD\""),
            ("formalParameter=\"IN2\"","formalParameter=\"IN1\""),
            ("formalParameter=\"IN1\"","formalParameter=\"EN\""),
            ("formalParameter=\"IN1\"","formalParameter=\"IN1\" negated=\"true\""),
            ("formalParameter=\"OUT\"","formalParameter=\"OUT\" hidden=\"true\""),
            ("executionOrderId=\"3\"","executionOrderId=\"999\""),
            ("<expression>Left</expression>","<expression>Left + 1</expression>"),
            ("<expression>Right</expression>","<expression>40000</expression>"),
            ("<expression>Left</expression>","<expression>Gate</expression>"),
            ("<block localId=\"5\"","<block instanceName=\"Custom\" localId=\"5\""),
            ("<connection refLocalId=\"4\"/>","<connection refLocalId=\"3\"/>"),
        ] {
            assert!(native.contains(old),"missing mutation {old}");
            assert!(crate::plcopen_import::parse(&wrap(&native.replacen(old,new,1))).is_err(),"accepted mutation {old} -> {new}");
        }
        let xml=wrap(&native);
        for ty in ["BOOL","DINT","REAL"] {
            assert!(crate::plcopen_import::parse(&xml.replace("<INT/>",&format!("<{ty}/>"))).is_err());
        }
        let extra="<inVariable localId=\"999\" executionOrderId=\"999\"><position x=\"0\" y=\"0\"/><connectionPointOut/><expression>Left</expression></inVariable>";
        assert!(crate::plcopen_import::parse(&wrap(&native.replace("</LD>",&format!("{extra}</LD>")))).is_err());
        // A second coil cannot consume the first rung's comparison result.
        let second=d.rungs[0].clone();d.rungs.push(second);
        let native=portable_body(&d,"FallingLd",decl).unwrap().0;
        assert!(crate::plcopen_import::parse(&wrap(&native)).is_ok());
        let bad=native.replace("refLocalId=\"13\" formalParameter=\"OUT\"","refLocalId=\"5\" formalParameter=\"OUT\"");
        assert_ne!(bad,native);
        assert!(crate::plcopen_import::parse(&wrap(&bad)).is_err());
        let custom="<pou name=\"EQ\" pouType=\"function\"><interface><returnType><BOOL/></returnType></interface><body><ST><xhtml:p>EQ := FALSE;</xhtml:p></ST></body></pou>";
        assert!(crate::plcopen_import::parse(&xml.replace("</pous>",&format!("{custom}</pous>"))).err().unwrap().contains("Custom definitions"));
    }
    #[test]
    fn native_int_comparison_export_preserves_power_and_all_operators() {
        use crate::ladder::{CompareOp,Comparison};
        let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-falling-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for (operator,label) in [(CompareOp::Eq,"eq"),(CompareOp::Ne,"ne"),(CompareOp::Lt,"lt"),(CompareOp::Le,"le"),(CompareOp::Gt,"gt"),(CompareOp::Ge,"ge")] {
            let mut d=Document::default(); d.schema_version=8;
            d.rungs[0].branches[0].contacts[0].variable="Gate".into();
            d.rungs[0].output="Lamp".into();
            d.rungs[0].comparison=Some(Comparison {operator,left:"Left".into(),right:"Right".into()});
            let original=d.clone();
            let declarations="VAR Gate,Lamp:BOOL; Left,Right:INT; END_VAR";
            let (native,decl)=portable_body(&d,"FallingLd",declarations).unwrap();
            assert_eq!(d,original); assert_eq!(decl,declarations);
            assert!(native.contains(&format!("typeName=\"{}\"",label.to_ascii_uppercase())));
            assert!(native.contains("typeName=\"AND\""));
            assert!(!native.contains("formalParameter=\"EN\""));
            let xml=crate::plcopen::export_graphical(&format!("PROGRAM FallingLd {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingLd",&native).unwrap();
            let imported=crate::plcopen_import::parse(&xml).unwrap();
            assert_eq!(imported[0].ladder.as_ref().unwrap(),&d);
            assert_eq!(portable_body(imported[0].ladder.as_ref().unwrap(),"FallingLd",&imported[0].declarations).unwrap().0,native);
            std::fs::write(folder.join(format!("ld-compare-{label}-import-st.xml")),crate::plcopen::export(&imported[0].source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
            std::fs::write(folder.join(format!("ld-compare-{label}.xml")),xml).unwrap();
            let mut invalid=d.clone();invalid.rungs[0].comparison.as_mut().unwrap().left="40000".into();
            assert!(portable_body(&invalid,"FallingLd",declarations).is_err());
            // Constants, parallel paths and edge expansion may feed the same comparison.
            d.rungs[0].comparison.as_mut().unwrap().right="-32768".into();
            let branch=d.rungs[0].branches[0].clone(); d.rungs[0].branches.push(branch);
            d.rungs[0].branches[0].contacts[0].edge=Edge::Rising;
            let (native,expanded_declarations) = portable_body(&d,"FallingLd",declarations).unwrap();
            assert!(native.contains("<expression>-32768</expression>"));
            assert!(!native.contains("edge="));
            let xml=crate::plcopen::export_graphical(&format!("PROGRAM FallingLd {expanded_declarations} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingLd",&native).unwrap();
            let imported=crate::plcopen_import::parse(&xml).unwrap();
            assert_eq!(imported[0].ladder.as_ref().unwrap().rungs.last().unwrap().comparison.as_ref().unwrap().right,"-32768");
        }
    }
    #[test]
    fn portable_falling_export_keeps_initial_state_order_and_source() {
        let xml = falling_fixture_xml();
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-falling-tests");
        std::fs::create_dir_all(&folder).unwrap();
        for (profile,prefix) in [(crate::plcopen_import::FTrigStartup::InitialPulse,"pulse"),(crate::plcopen_import::FTrigStartup::WaitForTransition,"wait")] {
            let imported = crate::plcopen_import::parse_with_startup(&xml,Some(profile)).unwrap();
            let d = imported[0].ladder.as_ref().unwrap(); let original = d.clone();
            let (native,decl) = portable_body(d,"FallingLd",&imported[0].declarations).unwrap();
            assert_eq!(*d,original); assert!(!native.contains("edge=\"falling\""));
            assert_eq!(native.matches("<coil ").count(),8);
            assert_eq!(native.matches("<variable>A</variable>").count(),2);
            assert!(decl.contains(if prefix == "pulse" { "PLCopenLdEdge_2:BOOL:=TRUE;" } else { "PLCopenLdEdge_2:BOOL:=FALSE;" }));
            let source = format!("PROGRAM FallingLd {decl} END_PROGRAM");
            let exported = crate::plcopen::export_graphical(&source,"2026-11-10T12:00:00Z","FallingLd",&native).unwrap();
            let restored = crate::plcopen_import::parse(&exported).unwrap();
            assert_eq!(restored[0].ladder.as_ref().unwrap().rungs.len(),8);
            let (again,_) = portable_body(restored[0].ladder.as_ref().unwrap(),"FallingLd",&restored[0].declarations).unwrap();
            assert_eq!(native,again);
            std::fs::write(folder.join(format!("ld-{prefix}-native.xml")),exported).unwrap();
            let collision = format!("{}\nVAR plcopenldedge_1:BOOL; END_VAR",imported[0].declarations);
            let (native,decl) = portable_body(d,"FallingLd",&collision).unwrap();
            assert!(!native.contains("<variable>PLCopenLdEdge_1</variable>"));
            assert!(decl.contains("plcopenldedge_1:BOOL"));
            let mut mixed = d.clone(); mixed.rungs.truncate(1);
            for (variable,output,coil) in [("Lamp","Latched",Coil::Set),("Reset","Latched",Coil::Reset),("Latched","Other",Coil::Normal)] {
                let mut rung = d.rungs[1].clone(); rung.output = output.into(); rung.coil = coil;
                rung.branches = vec![Branch { contacts:vec![Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(), variable:variable.into(),normally_closed:false,edge:Edge::Level }] }];
                mixed.rungs.push(rung);
            }
            let decl = format!("{}\nVAR Reset,Latched:BOOL; END_VAR",imported[0].declarations);
            let (native,decl) = portable_body(&mixed,"FallingLd",&decl).unwrap();
            let exported = crate::plcopen::export_graphical(&format!("PROGRAM FallingLd {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FallingLd",&native).unwrap();
            crate::plcopen_import::parse(&exported).unwrap();
            std::fs::write(folder.join(format!("ld-coils-{prefix}-native.xml")),exported).unwrap();
            let mut boundary = d.clone(); boundary.rungs = vec![d.rungs[0].clone();32];
            assert_eq!(portable_body(&boundary,"FallingLd",&imported[0].declarations).unwrap().0.matches("<coil ").count(),128);
            boundary.rungs.push(d.rungs[0].clone());
            assert!(portable_body(&boundary,"FallingLd",&imported[0].declarations).unwrap_err().contains("Use ST export"));
        }
    }
    #[test]
    #[ignore = "requires independent portable LD falling resaves"]
    fn portable_falling_consumer_resaves_preserve_state_and_declarations() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        for name in ["ld-negated-eq.xml","ld-negated-eq-normalized.xml","ld-negated-ne.xml","ld-negated-ne-normalized.xml","ld-negated-le.xml","ld-negated-le-normalized.xml","ld-negated-gt.xml","ld-negated-gt-normalized.xml","ld-negated-ge.xml","ld-negated-ge-normalized.xml","ld-negated-lt-negated.xml","ld-negated-lt-set.xml","ld-negated-lt-reset.xml","ld-negated-lt.xml","ld-negated-lt-normalized.xml","ld-wait-native.xml","ld-pulse-native.xml","ld-coils-wait-native.xml","ld-coils-pulse-native.xml","ld-rise-native.xml","ld-mixed-wait-native.xml","ld-mixed-pulse-native.xml","ld-write-wait-native.xml","ld-write-pulse-native.xml","ld-compare-eq.xml","ld-compare-ne.xml","ld-compare-lt.xml","ld-compare-le.xml","ld-compare-gt.xml","ld-compare-ge.xml","ld-combined-wait.xml","ld-combined-pulse.xml","ld-swapped-and-lt.xml","ld-direct-lt.xml","ld-direct-lt-normalized.xml","ld-typed-int.xml","ld-shared-self.xml","ld-shared-constant.xml"] {
            let before = crate::plcopen_import::parse(&std::fs::read_to_string(root.join("fbd-falling-tests").join(name)).unwrap()).unwrap();
            let after = crate::plcopen_import::parse(&std::fs::read_to_string(root.join("fbd-falling-beremiz").join(name)).unwrap()).unwrap();
            assert_eq!(before[0].ladder,after[0].ladder,"{name}");
            assert_eq!(before[0].declarations,after[0].declarations,"{name}");
        }
    }
    #[test]
    fn falling_contacts_require_profile_and_preserve_startup_in_st() {
        let xml = falling_fixture_xml();
        assert!(crate::plcopen_import::parse(&xml).is_err());
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fbd-falling-tests");
        std::fs::create_dir_all(&folder).unwrap(); std::fs::write(folder.join("ld-raw.xml"),&xml).unwrap();
        for (profile,edge,file) in [
            (crate::plcopen_import::FTrigStartup::InitialPulse,Edge::FallingInitialPulse,"ld-pulse-st.xml"),
            (crate::plcopen_import::FTrigStartup::WaitForTransition,Edge::Falling,"ld-wait-st.xml")
        ] {
            let imported = crate::plcopen_import::parse_with_startup(&xml,Some(profile)).unwrap();
            let d = imported[0].ladder.as_ref().unwrap();
            assert_eq!(d.rungs[0].branches[0][1].edge,edge);
            assert_eq!(d.rungs[1].branches[0][0].edge,edge);
            assert!(d.rungs[0].comment.contains("LD falling-edge source profile selected at import"));
            let source = d.compile("FallingLd",&imported[0].declarations).unwrap();
            assert!(source.contains(if edge == Edge::FallingInitialPulse { "_Previous : BOOL := TRUE;" } else { "_Previous : BOOL := FALSE;" }));
            assert!(source.find("_Sample := A;").unwrap() < source.find("Lamp :=").unwrap());
            assert_eq!(toml::from_str::<Document>(&toml::to_string(d).unwrap()).unwrap(),*d);
            assert!(body(d,"FallingLd",&imported[0].declarations).is_err());
            std::fs::write(folder.join(file),crate::plcopen::export(&source,"2026-11-10T12:00:00Z").unwrap()).unwrap();
            for bad in [xml.replace("negated=\"false\" edge=\"falling\"","negated=\"true\" edge=\"falling\""),xml.replace("edge=\"falling\"","edge=\"unknown\"")] {
                assert!(crate::plcopen_import::parse_with_startup(&bad,Some(profile)).is_err());
            }
        }
    }
    #[test]
    #[ignore = "requires independent Beremiz LD falling resave"]
    fn falling_contact_consumer_resave_preserves_both_profiles() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        for profile in [crate::plcopen_import::FTrigStartup::InitialPulse,crate::plcopen_import::FTrigStartup::WaitForTransition] {
            let before = crate::plcopen_import::parse_with_startup(&std::fs::read_to_string(root.join("fbd-falling-tests/ld-raw.xml")).unwrap(),Some(profile)).unwrap();
            let after = crate::plcopen_import::parse_with_startup(&std::fs::read_to_string(root.join("fbd-falling-beremiz/ld-raw.xml")).unwrap(),Some(profile)).unwrap();
            assert_eq!(before[0].ladder,after[0].ladder);
            assert_eq!(before[0].declarations,after[0].declarations);
        }
    }
    #[test]
    fn rising_contacts_round_trip_and_sample_even_when_power_is_blocked() {
        let mut original = fixture();
        original.rungs[0].branches[0].contacts[1].normally_closed = false;
        original.rungs[0].branches[0].contacts[1].edge = Edge::Rising;
        let xml = export(&original);
        let imported = crate::plcopen_import::parse(&xml).unwrap();
        assert_eq!(imported[0].ladder.as_ref().unwrap(), &original);
        let source = imported[0]
            .ladder
            .as_ref()
            .unwrap()
            .compile("P", DECL)
            .unwrap();
        assert!(source.contains("_Sample := B;"));
        assert!(source.find("_Sample := B;").unwrap() < source.find("Output :=").unwrap());
        let again = export(imported[0].ladder.as_ref().unwrap());
        assert_eq!(
            crate::plcopen_import::parse(&again).unwrap()[0]
                .ladder
                .as_ref()
                .unwrap(),
            &original
        );
        for broken in [
            xml.replace("edge=\"rising\"", "edge=\"falling\""),
            xml.replace("edge=\"rising\"", "edge=\"unknown\""),
            xml.replace(
                "negated=\"false\" edge=\"rising\"",
                "negated=\"true\" edge=\"rising\"",
            ),
        ] {
            assert!(crate::plcopen_import::parse(&broken).is_err());
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("ld-rising.xml"), xml).unwrap();
        std::fs::write(folder.join("ld-rising-roundtrip.xml"), again).unwrap();
        let shared = shared_rails()
            .replace("<connection refLocalId=\"1\" formalParameter=\"OUT\"/></connectionPointIn><connectionPointOut/><variable>C", "<connection refLocalId=\"2\"/></connectionPointIn><connectionPointOut/><variable>C")
            .replace("negated=\"false\" height=\"40\" width=\"60\"><position x=\"100\" y=\"20\"", "negated=\"false\" edge=\"rising\" height=\"40\" width=\"60\"><position x=\"100\" y=\"20\"");
        let expanded = crate::plcopen_import::parse(&shared).unwrap();
        let ladder = expanded[0].ladder.as_ref().unwrap();
        assert_eq!(ladder.rungs[0].branches[0].contacts[0].edge, Edge::Rising);
        // The shared rising contact stays one contact in front of a nested connection.
        assert!(ladder.rungs[0].nests());
        assert_eq!(
            ladder
                .compile("P", DECL)
                .unwrap()
                .matches("_Sample := A;")
                .count(),
            1
        );
        std::fs::write(folder.join("ld-rising-shared.xml"), shared).unwrap();
        std::fs::write(
            folder.join("ld-rising-shared-roundtrip.xml"),
            export(ladder),
        )
        .unwrap();
    }
    #[test]
    fn unsupported_or_ambiguous_ladder_is_rejected() {
        let mut d = fixture();
        d.rungs[0].enabled = false;
        assert!(body(&d, "P", DECL).is_err());
        let mut d = fixture();
        d.rungs[0].branches[0].contacts[0].edge = Edge::Falling;
        assert!(body(&d, "P", DECL).is_err());
        let xml = export(&fixture());
        for broken in [
            xml.replace("refLocalId=\"1\"", "refLocalId=\"99999\""),
            xml.replace("executionOrderId=\"2\"", "executionOrderId=\"1\""),
            xml.replace("negated=\"false\"", "negated=\"false\" edge=\"falling\""),
            xml.replace("<variable>A</variable>", "<variable>A OR B</variable>"),
            xml.replace("storage=\"set\"", "storage=\"unknown\""),
            xml.replace("formalParameter=\"OUT\"", "formalParameter=\"Q\""),
        ] {
            assert!(crate::plcopen_import::parse(&broken).is_err());
        }
    }
    #[test]
    fn plcopen_zero_local_id_preserves_graph_and_validation() {
        let xml = export(&fixture());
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
        assert_eq!(imported[0].ladder, expected[0].ladder);
        for broken in [
            zero.replace("executionOrderId=\"1\"", "executionOrderId=\"0\""),
            zero.replace(&format!("localId=\"{}\"", &other[1]), "localId=\"0\""),
            zero.replace("refLocalId=\"0\"", "refLocalId=\"999\""),
        ] {
            assert!(crate::plcopen_import::parse(&broken).is_err());
        }
    }
    #[test]
    fn unnamed_single_rail_outputs_preserve_ladder_logic() {
        let original = export(&fixture());
        let unnamed = original.replace(" formalParameter=\"OUT\"", "");
        for xml in [
            unnamed.clone(),
            original.replace(
                "<connectionPointOut formalParameter=\"OUT\">",
                "<connectionPointOut>",
            ),
            original.replace(" formalParameter=\"OUT\"/>", "/>"),
        ] {
            let imported = crate::plcopen_import::parse(&xml).unwrap();
            assert_eq!(imported[0].ladder.as_ref().unwrap(), &fixture());
            let again = export(imported[0].ladder.as_ref().unwrap());
            assert_eq!(
                crate::plcopen_import::parse(&again).unwrap()[0]
                    .ladder
                    .as_ref()
                    .unwrap(),
                &fixture()
            );
        }
        for bad in [
            unnamed.replacen(
                "<connectionPointOut>",
                "<connectionPointOut formalParameter=\"Q\">",
                1,
            ),
            unnamed.replacen(
                "<connectionPointOut>",
                "<connectionPointOut/><connectionPointOut>",
                1,
            ),
            unnamed.replacen(
                "refLocalId=\"1\"",
                "refLocalId=\"1\" formalParameter=\"Q\"",
                1,
            ),
        ] {
            assert!(crate::plcopen_import::parse(&bad).is_err());
        }
    }
    #[test]
    fn rail_output_names_are_case_insensitive_and_still_unambiguous() {
        let xml = export(&fixture());
        for spelling in ["out", "Out", "oUt"] {
            let renamed = xml.replace(
                "formalParameter=\"OUT\"",
                &format!("formalParameter=\"{spelling}\""),
            );
            let imported = crate::plcopen_import::parse(&renamed).unwrap();
            assert_eq!(imported[0].ladder.as_ref().unwrap(), &fixture());
            assert!(crate::plcopen_import::parse(&renamed.replace(
                &format!("formalParameter=\"{spelling}\""),
                "formalParameter=\"q\""
            ))
            .is_err());
            let bad_contact = renamed.replacen(
                "<connectionPointOut/>",
                "<connectionPointOut formalParameter=\"out\"/>",
                1,
            );
            assert!(crate::plcopen_import::parse(&bad_contact).is_err());
        }
    }
}
