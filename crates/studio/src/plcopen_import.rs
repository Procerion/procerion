//! Bounded, namespace-aware PLCopen import. Unsupported semantics are never skipped.
use crate::objects::{Kind, Language};
use quick_xml::{events::Event, name::ResolveResult, NsReader};
use std::collections::{BTreeMap, BTreeSet};
const NS: &str = "http://www.plcopen.org/xml/tc6_0201";
const XHTML: &str = "http://www.w3.org/1999/xhtml";

#[derive(Default, Clone)]
pub(super) struct Node {
    pub(super) name: String,
    pub(super) ns: String,
    pub(super) attrs: BTreeMap<String, String>,
    pub(super) text: String,
    pub(super) children: Vec<Node>,
}

impl Node {
    pub(super) fn children(&self, allowed: &[&str]) -> Result<(), String> {
        if !self.text.trim().is_empty()
            || self
                .children
                .iter()
                .any(|n| n.ns != NS || !allowed.contains(&n.name.as_str()))
        {
            return Err(format!(
                "PLCopen import: unsupported content in '{}'.",
                self.name
            ));
        }
        Ok(())
    }
    pub(super) fn one(&self, name: &str) -> Result<&Node, String> {
        let nodes: Vec<_> = self.children.iter().filter(|n| n.name == name).collect();
        if nodes.len() != 1 {
            return Err(format!("PLCopen import: expected exactly one '{name}'."));
        }
        Ok(nodes[0])
    }
    pub(super) fn attr(&self, name: &str) -> Result<&str, String> {
        self.attrs
            .get(name)
            .map(String::as_str)
            .ok_or_else(|| format!("PLCopen import: missing {name} on {}", self.name))
    }
    pub(super) fn attrs(&self, allowed: &[&str]) -> Result<(), String> {
        if self.attrs.keys().any(|k| !allowed.contains(&k.as_str())) {
            return Err(format!(
                "PLCopen import: unsupported attribute on '{}'.",
                self.name
            ));
        }
        Ok(())
    }
    pub(super) fn empty(&self) -> Result<(), String> {
        self.children(&[])
    }
}

pub(super) fn tree(xml: &str) -> Result<Node, String> {
    if xml.len() > 1_048_576 || xml.contains('\0') {
        return Err("PLCopen XML must be UTF-8 text of at most 1 MiB.".into());
    }
    let mut reader = NsReader::from_str(xml);
    let mut stack: Vec<Node> = Vec::new();
    let mut root = None;
    let mut count = 0;
    loop {
        let (ns, event) = reader.read_resolved_event().map_err(|e| e.to_string())?;
        match event {
            Event::Start(ref element) | Event::Empty(ref element) => {
                count += 1;
                if count > 10000 || stack.len() >= 32 {
                    return Err("PLCopen XML exceeds node/depth limits.".into());
                }
                let ns = match ns {
                    ResolveResult::Bound(n) => std::str::from_utf8(n.as_ref())
                        .map_err(|e| e.to_string())?
                        .to_owned(),
                    _ => return Err("PLCopen XML requires explicit, supported namespaces.".into()),
                };
                if ns != NS && ns != XHTML {
                    return Err(format!("Unsupported XML namespace: {ns}"));
                }
                let mut node = Node {
                    name: std::str::from_utf8(element.local_name().as_ref())
                        .map_err(|e| e.to_string())?
                        .into(),
                    ns,
                    ..Default::default()
                };
                for attribute in element.attributes() {
                    let a = attribute.map_err(|e| e.to_string())?;
                    let key = std::str::from_utf8(a.key.as_ref()).map_err(|e| e.to_string())?;
                    if key == "xmlns" || key.starts_with("xmlns:") {
                        continue;
                    }
                    let value = a
                        .decoded_and_normalized_value(
                            quick_xml::XmlVersion::Implicit1_0,
                            reader.decoder(),
                        )
                        .map_err(|e| e.to_string())?
                        .into_owned();
                    if key.contains(':') {
                        let (attribute_ns, local) = reader.resolver().resolve_attribute(a.key);
                        let schema_hint = matches!(attribute_ns, ResolveResult::Bound(n)
                            if n.as_ref() == b"http://www.w3.org/2001/XMLSchema-instance")
                            && local.as_ref() == b"schemaLocation"
                            && stack.is_empty()
                            && root.is_none()
                            && node.name == "project"
                            && node.ns == NS;
                        if !schema_hint {
                            return Err("Namespaced extension attributes are not supported.".into());
                        }
                        let parts: Vec<_> = value.split_whitespace().collect();
                        let mut namespaces = BTreeSet::new();
                        if parts.is_empty()
                            || parts.len() % 2 != 0
                            || parts.chunks(2).any(|pair| {
                                ![NS, XHTML].contains(&pair[0]) || !namespaces.insert(pair[0])
                            })
                        {
                            return Err("Invalid or unsupported XML schema location hint.".into());
                        }
                        // Metadata only: never open, download or execute the referenced schema.
                        continue;
                    }
                    node.attrs.insert(key.into(), value);
                }
                if matches!(event, Event::Empty(_)) {
                    attach(node, &mut stack, &mut root)?;
                } else {
                    stack.push(node);
                }
            }
            Event::End(_) => {
                let node = stack.pop().ok_or("Unexpected closing XML tag")?;
                attach(node, &mut stack, &mut root)?;
            }
            Event::Text(t) => {
                let text = t.xml10_content().map_err(|e| e.to_string())?;
                append(&text, &mut stack)?;
            }
            Event::CData(t) => {
                let text = t.decode().map_err(|e| e.to_string())?;
                append(&text, &mut stack)?;
            }
            Event::GeneralRef(r) => {
                let text = if let Some(c) = r.resolve_char_ref().map_err(|e| e.to_string())? {
                    c.to_string()
                } else {
                    match r.decode().map_err(|e| e.to_string())?.as_ref() {
                        "amp" => "&",
                        "lt" => "<",
                        "gt" => ">",
                        "quot" => "\"",
                        "apos" => "'",
                        _ => return Err("Custom XML entities are not supported.".into()),
                    }
                    .into()
                };
                append(&text, &mut stack)?;
            }
            Event::DocType(_) | Event::PI(_) => {
                return Err("DTD and processing instructions are not supported.".into())
            }
            Event::Decl(d) => {
                if !stack.is_empty()
                    || root.is_some()
                    || d.version().map_err(|e| e.to_string())?.as_ref() != b"1.0"
                {
                    return Err("Only an initial XML 1.0 declaration is supported.".into());
                }
                if let Some(encoding) = d.encoding() {
                    let e = encoding.map_err(|e| e.to_string())?;
                    if !e.eq_ignore_ascii_case(b"UTF-8") {
                        return Err("Only UTF-8 XML is supported.".into());
                    }
                }
            }
            Event::Comment(_) => {}
            Event::Eof => break,
        }
    }
    if !stack.is_empty() {
        return Err("Incomplete XML document.".into());
    }
    root.ok_or("Empty XML document".into())
}
fn append(text: &str, stack: &mut [Node]) -> Result<(), String> {
    if let Some(node) = stack.last_mut() {
        node.text.push_str(text);
        Ok(())
    } else if text.trim().is_empty() {
        Ok(())
    } else {
        Err("Text outside XML root.".into())
    }
}
fn attach(node: Node, stack: &mut [Node], root: &mut Option<Node>) -> Result<(), String> {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(node);
    } else if root.replace(node).is_some() {
        return Err("Multiple XML roots.".into());
    }
    Ok(())
}

fn datatype(node: &Node) -> Result<String, String> {
    datatype_depth(node, 0)
}
fn datatype_depth(node: &Node, depth: usize) -> Result<String, String> {
    if depth > 8 {
        return Err("PLCopen datatype nesting exceeds 8.".into());
    }
    node.attrs(&[])?;
    node.children(&[
        "BOOL", "SINT", "INT", "DINT", "LINT", "USINT", "UINT", "UDINT", "ULINT", "BYTE", "WORD",
        "DWORD", "LWORD", "REAL", "LREAL", "TIME", "DATE", "DT", "TOD", "string", "wstring",
        "derived", "array", "struct", "enum",
    ])?;
    if node.children.len() != 1 {
        return Err("Expected one scalar datatype.".into());
    }
    let t = &node.children[0];
    if t.name == "enum" {
        t.attrs(&[])?;
        t.children(&["values"])?;
        let values = t.one("values")?;
        values.attrs(&[])?;
        values.children(&["value"])?;
        if values.children.is_empty() || values.children.len() > 1024 {
            return Err("Enums require 1–1024 members.".into());
        }
        let mut names = BTreeSet::new();
        let mut members = Vec::new();
        for v in &values.children {
            v.attrs(&["name", "value"])?;
            v.empty()?;
            let name = v.attr("name")?;
            crate::add_device::valid_name(name, &[]).map_err(str::to_owned)?;
            if !names.insert(name.to_ascii_uppercase()) {
                return Err("Duplicate enum member.".into());
            }
            let value = if let Some(value) = v.attrs.get("value") {
                format!(
                    " := {}",
                    value
                        .parse::<i64>()
                        .map_err(|_| "Only decimal integer enum values are supported")?
                )
            } else {
                String::new()
            };
            members.push(format!("{name}{value}"));
        }
        return Ok(format!("({})", members.join(", ")));
    }
    if t.name == "array" {
        t.attrs(&[])?;
        t.children(&["dimension", "baseType"])?;
        let dimensions: Vec<_> = t
            .children
            .iter()
            .filter(|n| n.name == "dimension")
            .collect();
        if dimensions.is_empty() || dimensions.len() > 4 {
            return Err("Arrays require 1–4 dimensions.".into());
        }
        let mut bounds = Vec::new();
        let mut total = 1i64;
        for dimension in dimensions {
            dimension.attrs(&["lower", "upper"])?;
            dimension.empty()?;
            let lower = dimension
                .attr("lower")?
                .parse::<i64>()
                .map_err(|_| "Invalid array bound")?;
            let upper = dimension
                .attr("upper")?
                .parse::<i64>()
                .map_err(|_| "Invalid array bound")?;
            total = upper
                .checked_sub(lower)
                .and_then(|n| n.checked_add(1))
                .filter(|n| *n > 0)
                .and_then(|n| total.checked_mul(n))
                .filter(|n| *n <= 1_000_000)
                .ok_or("Invalid or excessive array bounds")?;
            bounds.push(format!("{lower}..{upper}"));
        }
        return Ok(format!(
            "ARRAY[{}] OF {}",
            bounds.join(","),
            datatype_depth(t.one("baseType")?, depth + 1)?
        ));
    }
    if t.name == "struct" {
        return variables_depth(t, depth + 1);
    }
    t.empty()?;
    if t.name == "derived" {
        t.attrs(&["name"])?;
        let name = t.attr("name")?;
        crate::add_device::valid_name(name, &[]).map_err(str::to_owned)?;
        Ok(name.into())
    } else if t.name == "string" || t.name == "wstring" {
        t.attrs(&["length"])?;
        let suffix = if let Some(length) = t.attrs.get("length") {
            let length = length.parse::<u32>().map_err(|_| "Invalid string length")?;
            if !(1..=65535).contains(&length) {
                return Err("String length must be 1–65535.".into());
            }
            format!("[{length}]")
        } else {
            String::new()
        };
        Ok(format!("{}{suffix}", t.name.to_ascii_uppercase()))
    } else {
        t.attrs(&[])?;
        Ok(t.name.to_ascii_uppercase())
    }
}
fn variables(node: &Node) -> Result<String, String> {
    variables_depth(node, 0)
}
fn initial_value(node: &Node, depth: usize) -> Result<(String, u64), String> {
    if depth > 8 {
        return Err("Initializer nesting exceeds eight.".into());
    }
    node.children(&["simpleValue", "arrayValue", "structValue"])?;
    if node.children.len() != 1 {
        return Err("Expected exactly one initial value.".into());
    }
    let value = &node.children[0];
    if value.name == "simpleValue" {
        value.attrs(&["value"])?;
        value.empty()?;
        let text = value.attr("value")?;
        if !crate::plcopen::simple_literal(text) {
            return Err("Unsupported or malformed initializer expression.".into());
        }
        return Ok((text.into(), 1));
    }
    value.attrs(&[])?;
    value.children(&["value"])?;
    if value.children.is_empty() {
        return Err("Empty compound initializers are not supported.".into());
    }
    let array = value.name == "arrayValue";
    let mut items = Vec::new();
    let mut total = 0u64;
    let mut members = BTreeSet::new();
    for v in &value.children {
        v.attrs(if array {
            &["repetitionValue"]
        } else {
            &["member"]
        })?;
        let (text, weight) = initial_value(v, depth + 1)?;
        if array {
            let count = v.attrs.get("repetitionValue").map_or(Ok(1), |s| {
                s.parse::<u64>()
                    .map_err(|_| "Invalid array initializer repetition")
            })?;
            if !(1..=1_000_000).contains(&count) {
                return Err("Initializer repetition exceeds limits.".into());
            }
            total = weight
                .checked_mul(count)
                .and_then(|n| total.checked_add(n))
                .filter(|n| *n <= 1_000_000)
                .ok_or("Initializer exceeds 1,000,000 scalar values")?;
            items.push(if count == 1 {
                text
            } else {
                format!("{count}({text})")
            });
        } else {
            let member = v.attr("member")?;
            crate::add_device::valid_name(member, &[]).map_err(str::to_owned)?;
            if !members.insert(member.to_ascii_uppercase()) {
                return Err("Duplicate struct initializer member.".into());
            }
            total = total
                .checked_add(weight)
                .filter(|n| *n <= 1_000_000)
                .ok_or("Initializer exceeds scalar limits")?;
            items.push(format!("{member} := {text}"));
        }
    }
    Ok((
        if array {
            format!("[{}]", items.join(", "))
        } else {
            format!("({})", items.join(", "))
        },
        total,
    ))
}
fn initial(node: &Node) -> Result<String, String> {
    node.attrs(&[])?;
    Ok(format!(" := {}", initial_value(node, 0)?.0))
}
fn variables_depth(node: &Node, depth: usize) -> Result<String, String> {
    node.attrs(if node.name == "struct" {
        &[]
    } else if node.name == "globalVars" {
        &["name", "retain", "nonretain", "constant"]
    } else {
        &["retain", "nonretain", "constant"]
    })?;
    node.children(&["variable"])?;
    let keyword = match node.name.as_str() {
        "localVars" => "VAR",
        "inputVars" => "VAR_INPUT",
        "outputVars" => "VAR_OUTPUT",
        "inOutVars" => "VAR_IN_OUT",
        "tempVars" => "VAR_TEMP",
        "externalVars" => "VAR_EXTERNAL",
        "globalVars" => "VAR_GLOBAL",
        "struct" => "STRUCT",
        _ => return Err("Unsupported variable section.".into()),
    };
    let mut qualifiers = Vec::new();
    for (key, value) in &node.attrs {
        if key == "name" {
            continue;
        }
        match value.as_str() {
            "true" | "1" => qualifiers.push(match key.as_str() {
                "retain" => "RETAIN",
                "nonretain" => "NON_RETAIN",
                _ => "CONSTANT",
            }),
            "false" | "0" => {}
            _ => return Err("Invalid variable qualifier.".into()),
        }
    }
    if qualifiers.len() > 1 {
        return Err("Multiple variable qualifiers are not supported yet.".into());
    }
    let mut text = format!("{keyword} {}\n", qualifiers.join(" "));
    for v in &node.children {
        v.attrs(&["name", "address"])?;
        v.children(&["type", "initialValue"])?;
        let name = v.attr("name")?;
        crate::add_device::valid_name(name, &[]).map_err(str::to_owned)?;
        let kind = datatype_depth(v.one("type")?, depth + 1)?;
        let address = if let Some(address) = v.attrs.get("address") {
            if !address
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"%.".contains(&b))
                || !address.starts_with('%')
            {
                return Err("Unsupported physical address.".into());
            }
            format!(" AT {address}")
        } else {
            String::new()
        };
        text.push_str(&format!("    {name}{address} : {kind}"));
        if v.children.iter().any(|n| n.name == "initialValue") {
            let initial = v.one("initialValue")?;
            text.push_str(&self::initial(initial)?);
        }
        text.push_str(";\n");
    }
    text.push_str(if node.name == "struct" {
        "END_STRUCT\n"
    } else {
        "END_VAR\n"
    });
    Ok(text)
}

pub struct Pou {
    pub name: String,
    pub kind: Kind,
    pub source: String,
    pub language: Language,
    pub declarations: String,
    pub fbd: Option<crate::networks::Document>,
    pub ladder: Option<crate::ladder::Document>,
    pub sfc: Option<crate::sfc::Chart>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FTrigStartup { InitialPulse, WaitForTransition }
impl FTrigStartup {
    fn label(self) -> &'static str { match self {
        Self::InitialPulse => crate::i18n::tr("First FALSE produces one pulse"),
        Self::WaitForTransition => "Wait for a TRUE-to-FALSE transition",
    }}
}
pub(super) const F_TRIG_STARTUP_REQUIRED: &str = "F_TRIG startup behavior differs between runtime libraries (initial FALSE may pulse or remain FALSE). Import requires an explicit verified startup profile; Procerion Falling waits for a TRUE-to-FALSE transition. Use reviewed ST source or an explicit NOT/R_TRIG graph when an initial pulse is intended.";

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum TimerSource { Strucpp070 }
impl TimerSource {fn label(self)->&'static str {crate::i18n::tr("Verified STruC++ 0.7.0 runtime-defined PT")}}
pub(super) const TIMER_SOURCE_REQUIRED:&str="Native dynamic PT or zero-time TON/TOF/TP requires an explicit verified source/target timer semantics profile. Do not guess: first-call, PT changes and completed ET can differ. Use reviewed ST XML when the profile is unknown.";

pub fn parse(xml: &str) -> Result<Vec<Pou>, String> { parse_with_startup(xml, None) }
pub(super) fn parse_with_startup(xml: &str, startup: Option<FTrigStartup>) -> Result<Vec<Pou>, String> { parse_with_profiles(xml,startup,None) }
pub(super) fn parse_with_profiles(xml:&str,startup:Option<FTrigStartup>,timer_source:Option<TimerSource>)->Result<Vec<Pou>,String> {
    let root = tree(xml)?;
    if root.name != "project" || root.ns != NS {
        return Err("Expected PLCopen TC6 2.01 project.".into());
    }
    root.attrs(&[])?;
    root.children(&["fileHeader", "contentHeader", "types", "instances"])?;
    root.one("fileHeader")?.empty()?;
    let header = root.one("contentHeader")?;
    header.children(&["coordinateInfo", "Comment"])?;
    let types = root.one("types")?;
    types.attrs(&[])?;
    types.children(&["dataTypes", "pous"])?;
    types.one("dataTypes")?.children(&["dataType"])?;
    types.one("dataTypes")?.attrs(&[])?;
    let instances = root.one("instances")?;
    instances.attrs(&[])?;
    instances.children(&["configurations"])?;
    instances
        .one("configurations")?
        .children(&["configuration"])?;
    instances.one("configurations")?.attrs(&[])?;
    let pous = types.one("pous")?;
    pous.attrs(&[])?;
    pous.children(&["pou"])?;
    if pous.children.len() > 128 {
        return Err("Import requires 1–128 POUs.".into());
    }
    let mut result = Vec::new();
    let mut used = BTreeSet::new();
    for datatype_node in &types.one("dataTypes")?.children {
        datatype_node.attrs(&["name"])?;
        datatype_node.children(&["baseType", "initialValue"])?;
        let name = datatype_node.attr("name")?;
        crate::add_device::valid_name(name, &[]).map_err(str::to_owned)?;
        if !used.insert(name.to_ascii_uppercase()) {
            return Err("Duplicate source object name.".into());
        }
        let default = if datatype_node
            .children
            .iter()
            .any(|n| n.name == "initialValue")
        {
            initial(datatype_node.one("initialValue")?)?
        } else {
            String::new()
        };
        let source = format!(
            "TYPE {name} :\n{}{default};\nEND_TYPE\n",
            datatype(datatype_node.one("baseType")?)?
        );
        crate::plcopen::export(&source, "2000-01-01T00:00:00Z")?;
        result.push(Pou {
            name: name.into(),
            kind: Kind::Dut,
            source,
            language: Language::St,
            declarations: String::new(),
            fbd: None,
            ladder: None,
            sfc: None,
        });
    }
    let configurations = instances.one("configurations")?;
    if configurations.children.len() > 1 {
        return Err(
            "Multiple configuration scopes require an explicit mapping and are not imported."
                .into(),
        );
    }
    let mut global_objects: BTreeMap<String, usize> = BTreeMap::new();
    let mut global_variables: BTreeSet<(String, String)> = BTreeSet::new();
    for configuration in &configurations.children {
        configuration.attrs(&["name"])?;
        configuration.attr("name")?;
        configuration.children(&["globalVars"])?;
        if configuration.children.is_empty() {
            return Err("Only nonempty source-global containers can be imported; runtime configurations are not mapped.".into());
        }
        for global in &configuration.children {
            let name = global.attr("name")?;
            crate::add_device::valid_name(name, &[]).map_err(str::to_owned)?;
            let key = name.to_ascii_uppercase();
            let section = variables(global)?;
            for variable in &global.children {
                if !global_variables
                    .insert((key.clone(), variable.attr("name")?.to_ascii_uppercase()))
                {
                    return Err("Duplicate GVL variable.".into());
                }
            }
            if let Some(index) = global_objects.get(&key) {
                result[*index].source.push_str(&section);
            } else {
                if !used.insert(key.clone()) {
                    return Err("GVL name conflicts with another source object.".into());
                }
                global_objects.insert(key, result.len());
                result.push(Pou {
                    name: name.into(),
                    kind: Kind::Gvl,
                    source: section,
                    language: Language::St,
                    declarations: String::new(),
                    fbd: None,
                    ladder: None,
            sfc: None,
                });
            }
        }
    }
    for p in &pous.children {
        p.attrs(&["name", "pouType"])?;
        p.children(&["interface", "actions", "transitions", "body"])?;
        let name = p.attr("name")?;
        crate::add_device::valid_name(name, &[]).map_err(str::to_owned)?;
        if !used.insert(name.to_ascii_uppercase()) {
            return Err(format!("Duplicate POU: {name}"));
        }
        let (kind, keyword) = match p.attr("pouType")? {
            "program" => (Kind::Program, "PROGRAM"),
            "functionBlock" => (Kind::FunctionBlock, "FUNCTION_BLOCK"),
            "function" => (Kind::Function, "FUNCTION"),
            _ => return Err("Unsupported POU type.".into()),
        };
        let interface = p.one("interface")?;
        interface.attrs(&[])?;
        interface.children(&[
            "returnType",
            "localVars",
            "inputVars",
            "outputVars",
            "inOutVars",
            "tempVars",
            "externalVars",
        ])?;
        let return_type = if kind == Kind::Function {
            format!(" : {}", datatype(interface.one("returnType")?)?)
        } else {
            if interface.children.iter().any(|n| n.name == "returnType") {
                return Err("Only functions can have a return type.".into());
            }
            String::new()
        };
        let mut declarations = String::new();
        let mut declared_names = BTreeSet::new();
        for section in interface.children.iter().filter(|n| n.name != "returnType") {
            for variable in &section.children {
                if !declared_names.insert(variable.attr("name")?.to_ascii_uppercase()) {
                    return Err("Duplicate variable in POU interface.".into());
                }
            }
            declarations.push_str(&variables(section)?);
        }
        let body = p.one("body")?;
        body.attrs(&[])?;
        body.children(&["ST", "FBD", "LD", "SFC"])?;
        if body.children.len() != 1 {
            return Err("Expected exactly one ST, FBD, LD or SFC body.".into());
        }
        if body.children[0].name != "SFC" && p.children.iter().any(|n| (n.name == "actions" || n.name == "transitions") && !n.children.is_empty()) {
            return Err("Named actions and transitions are only imported with an SFC body.".into());
        }
        if body.children[0].name == "SFC" {
            if kind == Kind::Function {
                return Err("Native SFC import requires a PROGRAM or FUNCTION_BLOCK POU.".into());
            }
            let chart = crate::plcopen_sfc::parse(body.one("SFC")?, p, name, &declarations)?;
            let source = chart.compile_as(crate::sfc::pou_kind(kind)?, name, &declarations)?;
            result.push(Pou {
                name: name.into(),
                kind,
                source,
                language: Language::Sfc,
                declarations,
                fbd: None,
                ladder: None,
                sfc: Some(chart),
            });
            continue;
        }
        if body.children[0].name == "FBD" {
            if kind != Kind::Program {
                return Err("Native FBD import currently requires a PROGRAM POU.".into());
            }
            let coordinates = header.one("coordinateInfo")?;
            coordinates.attrs(&[])?;
            coordinates.children(&["pageSize", "fbd", "ld", "sfc"])?;
            let fbd_coordinates = coordinates.one("fbd")?;
            fbd_coordinates.attrs(&[])?;
            fbd_coordinates.children(&["scaling"])?;
            let scaling = fbd_coordinates.one("scaling")?;
            scaling.attrs(&["x", "y"])?;
            scaling.empty()?;
            if scaling.attr("x")?.parse::<f32>().ok() != Some(1.)
                || scaling.attr("y")?.parse::<f32>().ok() != Some(1.)
            {
                return Err("Native FBD import currently requires unit coordinate scaling.".into());
            }
            let document = crate::plcopen_fbd_import::parse(body.one("FBD")?, name, &declarations, startup, timer_source)?;
            let source = crate::fbd_compile::with_declarations(&document, name, &declarations)?;
            crate::plcopen::export(&source, "2000-01-01T00:00:00Z")?;
            result.push(Pou {
                name: name.into(),
                kind,
                source,
                language: Language::Fbd,
                declarations,
                fbd: Some(document),
                ladder: None,
            sfc: None,
            });
            continue;
        }
        if body.children[0].name == "LD" {
            if kind != Kind::Program {
                return Err("Native LD currently requires a PROGRAM POU.".into());
            }
            let coordinates = header.one("coordinateInfo")?;
            coordinates.attrs(&[])?;
            coordinates.children(&["pageSize", "fbd", "ld", "sfc"])?;
            let ld_coordinates = coordinates.one("ld")?;
            ld_coordinates.attrs(&[])?;
            ld_coordinates.children(&["scaling"])?;
            let scaling = ld_coordinates.one("scaling")?;
            scaling.attrs(&["x", "y"])?;
            scaling.empty()?;
            if scaling.attr("x")?.parse::<f32>().ok() != Some(1.)
                || scaling.attr("y")?.parse::<f32>().ok() != Some(1.)
            {
                return Err("Native LD currently requires unit coordinate scaling.".into());
            }
            let document = crate::plcopen_ld::parse(body.one("LD")?, name, &declarations, startup)?;
            let source = document.compile(name, &declarations)?;
            crate::plcopen::export(&source, "2000-01-01T00:00:00Z")?;
            result.push(Pou {
                name: name.into(),
                kind,
                source,
                language: Language::Ld,
                declarations,
                fbd: None,
                ladder: Some(document),
                sfc: None,
            });
            continue;
        }
        let st = body.one("ST")?;
        st.attrs(&[])?;
        if !st.text.trim().is_empty() || st.children.len() != 1 {
            return Err("ST body must contain one XHTML paragraph.".into());
        }
        let paragraph = &st.children[0];
        if paragraph.ns != XHTML || paragraph.name != "p" || !paragraph.children.is_empty() {
            return Err("Only plain XHTML ST text is currently supported.".into());
        }
        paragraph.attrs(&[])?;
        let text = &paragraph.text;
        if st_language::lex(text, st_language::Dialect::Portable)
            .iter()
            .any(|t| {
                t.kind == st_language::Kind::Keyword
                    && [
                        "PROGRAM",
                        "END_PROGRAM",
                        "FUNCTION",
                        "END_FUNCTION",
                        "FUNCTION_BLOCK",
                        "END_FUNCTION_BLOCK",
                        "TYPE",
                        "END_TYPE",
                        "CONFIGURATION",
                        "RESOURCE",
                        "VAR",
                        "VAR_GLOBAL",
                    ]
                    .contains(&text[t.bytes.clone()].to_ascii_uppercase().as_str())
            })
        {
            return Err("POU declarations inside ST body are not supported.".into());
        }
        let source =
            format!("{keyword} {name}{return_type}\n{declarations}\n{text}\nEND_{keyword}\n");
        // Reuse the conservative exporter to validate declaration/literal boundaries.
        crate::plcopen::export(&source, "2000-01-01T00:00:00Z")?;
        result.push(Pou {
            name: name.into(),
            kind,
            source,
            language: Language::St,
            declarations,
            fbd: None,
            ladder: None,
            sfc: None,
        });
    }
    if result.is_empty() || result.len() > 128 {
        return Err("Import requires 1–128 source objects.".into());
    }
    if result.iter().filter_map(|p|p.ladder.as_ref()).any(|d|d.rungs.iter().any(|r|r.comparison.is_some()))
        && result.iter().any(|p|["AND","EQ","NE","LT","LE","GT","GE"].iter().any(|n|p.name.eq_ignore_ascii_case(n))) {
        return Err("Custom definitions cannot be mapped to standard LD comparison semantics.".into());
    }
    let uses_standard_stateful = result.iter().filter_map(|p| p.fbd.as_ref()).any(|d| {
        d.networks.iter().any(|n| {
            n.graph.blocks.iter().any(|b| {
                matches!(
                    b.kind,
                    crate::fbd::BlockKind::Sr
                        | crate::fbd::BlockKind::Rs
                        | crate::fbd::BlockKind::Rising
                        | crate::fbd::BlockKind::Falling
                        | crate::fbd::BlockKind::Ton
                        | crate::fbd::BlockKind::Tof
                        | crate::fbd::BlockKind::Tp
                        | crate::fbd::BlockKind::Ctu
                        | crate::fbd::BlockKind::Ctd
                        | crate::fbd::BlockKind::Ctud
                )
            })
        })
    });
    let uses_standard_stateful=uses_standard_stateful || result.iter().filter_map(|p|p.ladder.as_ref()).any(|d|d.rungs.iter().any(|r|r.timer.is_some() || r.counter.is_some()));
    if uses_standard_stateful
        && result.iter().any(|p| {
            p.name.eq_ignore_ascii_case("SR")
                || p.name.eq_ignore_ascii_case("RS")
                || p.name.eq_ignore_ascii_case("R_TRIG")
                || p.name.eq_ignore_ascii_case("F_TRIG")
                || p.name.eq_ignore_ascii_case("TON")
                || p.name.eq_ignore_ascii_case("TOF")
                || p.name.eq_ignore_ascii_case("TP")
                || p.name.eq_ignore_ascii_case("CTU")
                || p.name.eq_ignore_ascii_case("CTD")
                || p.name.eq_ignore_ascii_case("CTUD")
        })
    {
        return Err(
            "Custom definitions cannot be mapped to standard stateful block semantics.".into(),
        );
    }
    Ok(result)
}

pub struct Pending {
    pub owner: Option<u64>,
    pub epoch: u64,
    pub path: String,
    pub pous: Vec<Pou>,
    review: Option<StartupReview>,
}
struct StartupReview {
    xml: String,
    selected: Option<FTrigStartup>,
    timer_source: Option<TimerSource>,
    needs_startup: bool,
    needs_timer: bool,
    error: Option<String>,
}
impl Pending {
    fn from_xml(owner: Option<u64>, epoch: u64, path: String, xml: String) -> Result<Self, String> {
        match parse(&xml) {
            Ok(pous) => Ok(Self { owner, epoch, path, pous, review: None }),
            Err(error) if error == F_TRIG_STARTUP_REQUIRED || error == TIMER_SOURCE_REQUIRED => {let needs_startup=error==F_TRIG_STARTUP_REQUIRED;let needs_timer=error==TIMER_SOURCE_REQUIRED;Ok(Self { owner, epoch, path, pous: Vec::new(), review: Some(StartupReview { xml, selected: None, timer_source:None,needs_startup,needs_timer,error: Some(error) }) })},
            Err(error) => Err(error),
        }
    }
    fn select_startup(&mut self, selected: Option<FTrigStartup>) {
        let Some(review) = &mut self.review else { return; };
        review.selected = selected;
        match parse_with_profiles(&review.xml, selected, review.timer_source) {
            Ok(pous) => { self.pous = pous; review.error = None; }
            Err(error) => { review.needs_startup|=error==F_TRIG_STARTUP_REQUIRED;review.needs_timer|=error==TIMER_SOURCE_REQUIRED;self.pous.clear(); review.error = Some(error); }
        }
    }
    fn select_timer_source(&mut self, selected:Option<TimerSource>) {
        let Some(review)=&mut self.review else{return;};review.timer_source=selected;
        match parse_with_profiles(&review.xml,review.selected,selected) {
            Ok(pous)=>{self.pous=pous;review.error=None;}
            Err(error)=>{review.needs_startup|=error==F_TRIG_STARTUP_REQUIRED;review.needs_timer|=error==TIMER_SOURCE_REQUIRED;self.pous.clear();review.error=Some(error);}
        }
    }

}
impl super::Studio {
    pub(super) fn choose_plcopen_import(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("PLCopen XML", &["xml"])
            .pick_file()
        {
            let result = crate::st_file::read(&path).and_then(|text| Pending::from_xml(self.active_device, self.main_epoch, path.display().to_string(), text));
            match result {
                Ok(pending) => self.plcopen_import = Some(pending),
                Err(error) => self.project_message = error,
            }
        }
    }
    fn check_plcopen_import(&self, pending: &Pending) -> Result<(), String> {
        if pending.epoch != self.main_epoch || pending.owner != self.active_device {
            return Err("Project or target changed. Reopen the import preview.".into());
        }
        if let Some(review) = &pending.review {
            if let Some(error) = &review.error { return Err(error.clone()); }
        }
        if pending.pous.is_empty() { return Err("No supported objects to import.".into()); }
        let mut names = self.object_names(pending.owner);
        if pending.pous.iter().filter_map(|p|p.ladder.as_ref()).any(|d|d.rungs.iter().any(|r|r.comparison.is_some()))
            && names.iter().any(|name|["AND","EQ","NE","LT","LE","GT","GE"].iter().any(|standard|name.eq_ignore_ascii_case(standard))) {
            return Err("Existing project definitions conflict with standard LD comparison semantics.".into());
        }
        if pending.pous.iter().filter_map(|p|p.ladder.as_ref()).any(|d|d.rungs.iter().any(|r|r.timer.is_some())) && names.iter().any(|name|["TON","TOF","TP"].iter().any(|kind|name.eq_ignore_ascii_case(kind))) {
            return Err("Existing project definitions conflict with standard LD timer semantics.".into());
        }
        if pending.pous.iter().filter_map(|p|p.ladder.as_ref()).any(|d|d.rungs.iter().any(|r|r.counter.is_some())) && names.iter().any(|name|["CTU","CTD","CTUD"].iter().any(|kind|name.eq_ignore_ascii_case(kind))) {
            return Err("Existing project definitions conflict with standard LD counter semantics.".into());
        }
        if pending.pous.iter().filter_map(|p|p.fbd.as_ref()).any(|d|d.networks.iter().any(|n|n.graph.blocks.iter().any(|b|b.kind==crate::fbd::BlockKind::Ctud))) && names.iter().any(|name|name.eq_ignore_ascii_case("CTUD")) {
            return Err("Existing project definitions conflict with standard FBD CTUD semantics.".into());
        }
        let caps = self.editor_capabilities(pending.owner);
        for pou in &pending.pous {
            crate::add_device::valid_name(&pou.name, &names).map_err(str::to_owned)?;
            if !crate::objects::permitted(&caps, pou.kind, pou.language) {
                return Err(format!(
                    "Selected target does not support {} {} objects.",
                    pou.language.label(),
                    pou.kind.label()
                ));
            }
            if let Some(document)=&pou.ladder {
                self.validate_ld_target_blocks(document,pending.owner)?;
            }
            if let Some(document)=&pou.fbd {self.validate_fbd_target_blocks(document,pending.owner)?;}
            names.push(pou.name.clone());
        }
        Ok(())
    }
    fn apply_plcopen_import(&mut self, pending: &Pending) -> Result<(), String> {
        self.check_plcopen_import(pending)?;
        let objects: Vec<_> = pending
            .pous
            .iter()
            .map(|p| {
                let mut object = crate::objects::Object::new(
                    pending.owner,
                    p.name.clone(),
                    p.kind,
                    p.language,
                    "BOOL",
                );
                object.source = p.source.clone();
                object.declarations = p.declarations.clone();
                if let Some(document) = &p.fbd {
                    object.fbd.document = document.clone();
                }
                if let Some(document) = &p.ladder {
                    object.ladder = document.clone();
                }
                if let Some(chart) = &p.sfc {
                    object.sfc = chart.clone();
                }
                object
            })
            .collect();
        let index = self.objects.len();
        self.objects.extend(objects);
        self.project_dirty = true;
        self.dirty_checked = None;
        self.open(super::Tab::Object(index));
        Ok(())
    }
    pub(super) fn plcopen_import_dialog(&mut self, ctx: &eframe::egui::Context) {
        let Some(mut pending) = self.plcopen_import.take() else {
            return;
        };
        let target = pending
            .owner
            .and_then(|id| {
                self.instances
                    .iter()
                    .find(|d| d.id == id)
                    .map(|d| d.name.as_str())
            })
            .unwrap_or("Offline workspace")
            .to_owned();
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        eframe::egui::Window::new(crate::i18n::tr("Import PLCopen XML — preview")).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).id(eframe::egui::Id::unique("plcopen-import")).open(&mut open).collapsible(false).default_width(620.).show(ctx,|ui|{
            ui.add(eframe::egui::Label::new(&pending.path).wrap());
            ui.label(crate::i18n::format("Destination: {}", &[&target.to_string()]));
            if let Some(review)=&pending.review {
                let previous=review.selected;let previous_timer=review.timer_source;let mut selected=previous;let mut timer=previous_timer;
                if review.needs_startup {
                    ui.label(crate::i18n::tr("Source falling-edge startup behavior"));
                    eframe::egui::ComboBox::from_id_salt("f-trig-source-startup").selected_text(selected.map(FTrigStartup::label).unwrap_or(crate::i18n::tr("Not specified — import blocked"))).show_ui(ui,|ui| {
                        ui.selectable_value(&mut selected,None,crate::i18n::tr("Not specified — import blocked"));for profile in [FTrigStartup::InitialPulse,FTrigStartup::WaitForTransition] {ui.selectable_value(&mut selected,Some(profile),profile.label());}
                    });
                }
                if review.needs_timer {
                    ui.label(crate::i18n::tr("Verified source and target timer behavior"));
                    eframe::egui::ComboBox::from_id_salt("timer-source-profile").selected_text(timer.map(TimerSource::label).unwrap_or(crate::i18n::tr("Not specified — import blocked"))).show_ui(ui,|ui| {
                        ui.selectable_value(&mut timer,None,crate::i18n::tr("Not specified — import blocked"));ui.selectable_value(&mut timer,Some(TimerSource::Strucpp070),TimerSource::Strucpp070.label());
                    });
                    ui.label(crate::i18n::tr("Choose only after verifying that source and target match this timer behavior. PT, Q and ET are preserved as runtime-defined calls; zero-time behavior is not normalized. Target dynamic PT support is checked separately."));
                }
                ui.label(crate::i18n::tr("Do not guess unknown source behavior. Selected profiles are recorded in network notes; no existing project or controller is changed before import."));
                if selected!=previous {pending.select_startup(selected);}
                if timer!=previous_timer {pending.select_timer_source(timer);}
            }
            let error = self.check_plcopen_import(&pending).err();
            ui.label(crate::i18n::format("{} new objects. Existing objects will not be replaced.", &[&(pending.pous.len()).to_string()]));
            ui.label(crate::i18n::tr("Source import only. Project header metadata is not imported. No task, I/O, library installation or controller changes. Check dependencies and build for the selected runtime after import."));
            eframe::egui::ScrollArea::vertical().max_height(360.).show(ui,|ui|{for p in &pending.pous{ui.collapsing(format!("{} · {} · {}",p.name,p.kind.label(),p.language.label()),|ui|{
                if let Some(document)=&p.fbd {let graph=&document.networks[0].graph;ui.label(crate::i18n::format("{} editable blocks, {} connections. Imported as one network; original network labels/comments are retained as network notes. Placement and execution order are retained; box sizes, pin placement and wire routes are normalized.", &[&(graph.blocks.len()).to_string(), &(graph.wires.len()).to_string()]));ui.add(eframe::egui::Label::new(&document.networks[0].comment).wrap());}
                if let Some(chart)=&p.sfc {ui.label(crate::i18n::format("{} SFC steps and {} transitions. Conditions and actions are kept as ST; the layout is drawn by Studio.", &[&chart.steps.len().to_string(), &chart.transitions.len().to_string()]));}
                if let Some(document)=&p.ladder {ui.label(crate::i18n::format("{} editable LD rungs. Series/parallel contacts, coil modes and execution order are retained. Layout is normalized.", &[&(document.rungs.len()).to_string()]));}
                ui.add(eframe::egui::Label::new(eframe::egui::RichText::new(&p.source).monospace()).wrap());});}});
            if let Some(error)=&error{ui.colored_label(crate::theme::error(),error);}
            crate::page::dialog_buttons(ui, |ui| {apply=crate::page::primary(ui, error.is_none(), crate::i18n::tr("Import all")).clicked();cancel=ui.button(crate::i18n::tr("Cancel")).clicked();});
        });
        if apply {
            self.project_message = match self.apply_plcopen_import(&pending) {
                Ok(()) => format!(
                    "Imported {} objects. Save the project to keep them.",
                    pending.pous.len()
                ),
                Err(error) => error,
            };
        } else if open && !cancel {
            self.plcopen_import = Some(pending);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Run validate_plcopen_beremiz.py with the pinned external checkout first"]
    fn beremiz_round_trip_preserves_imported_objects() {
        use sha2::{Digest, Sha256};
        let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        let original = target.join("plcopen-tests");
        let saved = target.join("plcopen-beremiz");
        let report: serde_json::Value = serde_json::from_slice(
            &std::fs::read(saved.join("report.json"))
                .expect("Run the Beremiz validation script first"),
        )
        .unwrap();
        assert_eq!(report["consumer"], "Beremiz");
        assert_eq!(report["commit"], "09bc6831d0d42fafc4c10c04c3678d57f12cb95b");
        let records = report["files"].as_array().unwrap();
        let mut names: Vec<_> = std::fs::read_dir(&original)
            .unwrap()
            .map(|p| p.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "xml"))
            .map(|p| p.file_name().unwrap().to_str().unwrap().to_owned())
            .collect();
        names.sort();
        assert!(!names.is_empty());
        assert_eq!(
            records
                .iter()
                .map(|r| r["name"].as_str().unwrap())
                .collect::<Vec<_>>(),
            names
        );
        let mut objects = 0;
        for record in records {
            let name = record["name"].as_str().unwrap();
            let before = std::fs::read(original.join(name)).unwrap();
            let after = std::fs::read(saved.join(name)).unwrap();
            assert_eq!(
                format!("{:x}", Sha256::digest(&before)),
                record["input_sha256"].as_str().unwrap(),
                "Stale source fixture: {name}"
            );
            assert_eq!(
                format!("{:x}", Sha256::digest(&after)),
                record["output_sha256"].as_str().unwrap(),
                "Changed consumer output: {name}"
            );
            let before = parse(std::str::from_utf8(&before).unwrap())
                .unwrap_or_else(|e| panic!("{name} original: {e}"));
            let after = parse(std::str::from_utf8(&after).unwrap())
                .unwrap_or_else(|e| panic!("{name} Beremiz output: {e}"));
            assert_eq!(before.len(), after.len(), "Source object count: {name}");
            for (a, b) in before.iter().zip(&after) {
                assert_eq!(
                    (
                        &a.name,
                        &a.kind,
                        &a.language,
                        &a.source,
                        &a.declarations,
                        &a.fbd,
                        &a.ladder
                    ),
                    (
                        &b.name,
                        &b.kind,
                        &b.language,
                        &b.source,
                        &b.declarations,
                        &b.fbd,
                        &b.ladder
                    ),
                    "Imported object differs: {name} / {}",
                    a.name
                );
                objects += 1;
            }
        }
        println!(
            "Beremiz round trip: {} files, {objects} identical imported source/graph objects",
            records.len()
        );
    }
    fn xml() -> String {
        crate::plcopen::export("FUNCTION Calculate : INT VAR_INPUT X:INT; END_VAR Calculate := X + 1; END_FUNCTION PROGRAM ImportedProgram VAR A:INT:=-15; B:BOOL:=TRUE; END_VAR (* Æ & < *) A := Calculate(A); END_PROGRAM","2026-11-09T12:00:00Z").unwrap()
    }
    #[test]
    fn st_source_round_trip_preserves_interface_literals_and_body() {
        let imported = parse(&xml()).unwrap();
        assert_eq!(imported.len(), 2);
        assert_eq!(imported[0].kind, Kind::Function);
        assert!(imported[0].source.contains("FUNCTION Calculate : INT"));
        assert!(imported[1].source.contains("A : INT := -15;"));
        assert!(imported[1].source.contains("(* Æ & < *)"));
        let regenerated = crate::plcopen::export(
            &imported
                .iter()
                .map(|p| p.source.clone())
                .collect::<Vec<_>>()
                .join("\n"),
            "2026-11-09T12:00:00Z",
        )
        .unwrap();
        assert_eq!(parse(&regenerated).unwrap().len(), 2);
    }
    #[test]
    fn namespace_prefixes_cdata_and_entities_are_handled_as_text() {
        let xml = xml().replace(" Calculate := X + 1; ", "<![CDATA[ Calculate := X + 1; ]]>");
        assert!(xml.contains("<![CDATA["));
        assert_eq!(parse(&xml).unwrap().len(), 2);
        let prefixed = xml
            .replace("xmlns=", "xmlns:tc=")
            .replace("<project ", "<tc:project ")
            .replace("</project>", "</tc:project>");
        // The root prefix alone does not put unprefixed descendants in its namespace.
        assert!(parse(&prefixed).is_err());
        let tags = regex::Regex::new(r"<(/?)([A-Za-z][A-Za-z0-9]*)([ >/])").unwrap();
        let prefixed = tags
            .replace_all(&xml.replace("xmlns=", "xmlns:tc="), "<${1}tc:${2}${3}")
            .into_owned();
        assert!(parse(&prefixed).is_ok());
        let alias = xml
            .replace("xhtml:", "html:")
            .replace("xmlns:xhtml", "xmlns:html");
        assert!(parse(&alias).is_ok());
    }
    #[test]
    fn schema_location_is_namespace_resolved_root_metadata_only() {
        let hint = format!("xmlns:s=\"http://www.w3.org/2001/XMLSchema-instance\" s:schemaLocation=\"{NS} file:///never-open-this.xsd\"");
        let with_hint = xml().replace("<project ", &format!("<project {hint} "));
        assert_eq!(parse(&with_hint).unwrap().len(), 2);
        assert_eq!(
            parse(&with_hint).unwrap()[1].source,
            parse(&xml()).unwrap()[1].source
        );
        for bad in [
            with_hint.replace("http://www.w3.org/2001/XMLSchema-instance", "urn:spoof"),
            with_hint.replace("file:///never-open-this.xsd", ""),
            with_hint.replace("s:schemaLocation", "s:type"),
            with_hint.replace(
                "<interface>",
                "<interface s:schemaLocation=\"ignored.xsd\">",
            ),
            with_hint.replace("file:///never-open-this.xsd", &format!("a.xsd {NS} b.xsd")),
        ] {
            assert!(parse(&bad).is_err());
        }
    }
    #[test]
    fn unsupported_or_hostile_content_is_rejected() {
        for broken in [
            xml().replace("tc6_0201", "wrong"),
            xml().replace("<ST>", "<FBD>").replace("</ST>", "</FBD>"),
            xml().replace(
                "<dataTypes></dataTypes>",
                "<dataTypes><dataType name=\"T\"/></dataTypes>",
            ),
            xml().replace(
                "<configurations/>",
                "<configurations><configuration name=\"PLC\"/></configurations>",
            ),
            xml().replace(
                "value=\"-15\"",
                "value=\"0; END_VAR END_PROGRAM PROGRAM Hidden END_PROGRAM\"",
            ),
            xml().replace("<interface>", "<interface><addData/>"),
            format!(
                "<!DOCTYPE project [<!ENTITY secret SYSTEM 'file:///secret'>]>{}",
                xml().replace("<?xml version=\"1.0\" encoding=\"UTF-8\"?>", "")
            ),
            format!("{}<project/>", xml()),
        ] {
            assert!(parse(&broken).is_err());
        }
        assert!(parse(&"a".repeat(1_048_577)).is_err());
        assert!(parse(&format!(
            "{}x{}",
            "<a xmlns=\"http://www.plcopen.org/xml/tc6_0201\">".repeat(33),
            "</a>".repeat(33)
        ))
        .is_err());
    }
    fn pending(studio: &super::super::Studio) -> Pending {
        Pending {
            review: None,
            owner: studio.active_device,
            epoch: studio.main_epoch,
            path: "fixture.xml".into(),
            pous: parse(&xml()).unwrap(),
        }
    }
    fn profile_fixture() -> String {
        let decl = "VAR Enable,Lamp:BOOL; END_VAR";
        let mut d = crate::networks::Document::default();
        d.networks[0].graph = crate::fbd::Graph::default();
        let g = &mut d.networks[0].graph;
        g.blocks[0].binding = "Enable".into(); g.blocks[1].kind = crate::fbd::BlockKind::Rising; g.blocks[2].binding = "Lamp".into();
        let body = crate::plcopen_fbd::body(&d,"ProfileTest",decl).unwrap().replace("R_TRIG","F_TRIG");
        crate::plcopen::export_graphical(&format!("PROGRAM ProfileTest {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","ProfileTest",&body).unwrap()
    }
    #[test]
    fn f_trig_preview_requires_choice_and_preserves_selected_semantics() {
        let mut studio = super::super::Studio::new();
        let mut pending = Pending::from_xml(studio.active_device,studio.main_epoch,"profile.xml".into(),profile_fixture()).unwrap();
        let before = studio.objects.len();
        assert!(pending.pous.is_empty()); assert!(studio.apply_plcopen_import(&pending).is_err());
        assert_eq!(studio.objects.len(),before);
        pending.select_startup(Some(FTrigStartup::InitialPulse));
        let doc = pending.pous[0].fbd.as_ref().unwrap();
        assert!(doc.networks[0].graph.blocks.iter().any(|b| b.kind == crate::fbd::BlockKind::Rising));
        assert!(doc.networks[0].graph.blocks.iter().any(|b| b.kind == crate::fbd::BlockKind::Not));
        assert!(doc.networks[0].comment.contains("first FALSE produces one pulse"));
        assert!(studio.check_plcopen_import(&pending).is_ok());
        pending.select_startup(None);
        assert!(pending.pous.is_empty()); assert!(studio.apply_plcopen_import(&pending).is_err());
        pending.select_startup(Some(FTrigStartup::WaitForTransition));
        let doc = pending.pous[0].fbd.as_ref().unwrap();
        assert!(doc.networks[0].graph.blocks.iter().any(|b| b.kind == crate::fbd::BlockKind::Falling));
        assert!(!doc.networks[0].graph.blocks.iter().any(|b| b.kind == crate::fbd::BlockKind::Rising));
        studio.apply_plcopen_import(&pending).unwrap();
        assert_eq!(studio.objects.len(),before+1);
        assert!(studio.objects.last().unwrap().fbd.document.networks[0].comment.contains("wait for a TRUE-to-FALSE transition"));
    }
    #[test]
    fn ld_falling_preview_requires_choice_and_keeps_profile_on_apply() {
        let mut studio = super::super::Studio::new();
        let mut pending = Pending::from_xml(studio.active_device,studio.main_epoch,"falling-ld.xml".into(),crate::plcopen_ld::falling_fixture_xml()).unwrap();
        assert!(pending.pous.is_empty()); assert!(studio.check_plcopen_import(&pending).is_err());
        pending.select_startup(Some(FTrigStartup::InitialPulse));
        assert_eq!(pending.pous[0].ladder.as_ref().unwrap().schema_version,9);
        studio.apply_plcopen_import(&pending).unwrap();
        assert_eq!(studio.objects.last().unwrap().ladder.rungs[0].branches[0][1].edge,crate::ladder::Edge::FallingInitialPulse);
        assert!(studio.objects.last().unwrap().ladder.rungs[0].comment.contains("first FALSE"));
    }
    #[test]
    fn f_trig_profile_does_not_bypass_other_import_errors_or_stale_targets() {
        let studio = super::super::Studio::new();
        let xml = profile_fixture().replace("<block ","<block unexpected=\"true\" ");
        let mut pending = Pending::from_xml(studio.active_device,studio.main_epoch,"invalid.xml".into(),xml).unwrap();
        pending.select_startup(Some(FTrigStartup::InitialPulse));
        assert!(pending.pous.is_empty()); assert!(studio.check_plcopen_import(&pending).is_err());
        let mut valid = Pending::from_xml(studio.active_device,studio.main_epoch,"valid.xml".into(),profile_fixture()).unwrap();
        valid.select_startup(Some(FTrigStartup::InitialPulse)); valid.epoch += 1;
        assert!(studio.check_plcopen_import(&valid).unwrap_err().contains("target changed"));
    }
    #[test]
    fn ld_comparison_preview_applies_model_and_blocks_project_collisions() {
        let mut d=crate::ladder::Document::default();d.schema_version=8;
        d.rungs[0].comparison=Some(crate::ladder::Comparison {operator:crate::ladder::CompareOp::Ge,left:"Left".into(),right:"-15".into()});
        let decl="VAR Enable,Lamp:BOOL; Left:INT; END_VAR";
        let body=crate::plcopen_ld::portable_body(&d,"ComparedProgram",decl).unwrap().0;
        let xml=crate::plcopen::export_graphical(&format!("PROGRAM ComparedProgram {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","ComparedProgram",&body).unwrap();
        let mut studio=super::super::Studio::new();
        let pending=Pending::from_xml(studio.active_device,studio.main_epoch,"comparison.xml".into(),xml.clone()).unwrap();
        let before=studio.objects.len();
        studio.apply_plcopen_import(&pending).unwrap();
        assert_eq!(studio.objects.len(),before+1);
        assert_eq!(studio.objects.last().unwrap().ladder,d);
        assert!(studio.project_dirty);
        let mut studio=super::super::Studio::new();
        studio.objects.push(crate::objects::Object::new(studio.active_device,"EQ".into(),Kind::Function,Language::St,"BOOL"));
        let pending=Pending::from_xml(studio.active_device,studio.main_epoch,"comparison.xml".into(),xml).unwrap();
        let before=studio.objects.len();
        assert!(studio.apply_plcopen_import(&pending).unwrap_err().contains("Existing project definitions"));
        assert_eq!(studio.objects.len(),before);
    }
    #[test]
    fn ld_timer_import_applies_atomically_and_respects_target_support() {
        let mut d=crate::ladder::Document::default();d.schema_version=7;
        d.rungs[0].timer=Some(crate::ladder::Timer {kind:crate::ladder::TimerKind::Ton,preset_ms:1500,elapsed:"Elapsed".into()});
        let decl="VAR Enable,Lamp:BOOL; Elapsed:TIME; END_VAR";
        let body=crate::plcopen_ld::portable_body(&d,"TimedProgram",decl).unwrap().0;
        let xml=crate::plcopen::export_graphical(&format!("PROGRAM TimedProgram {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","TimedProgram",&body).unwrap();
        let mut studio=super::super::Studio::new();
        let pending=Pending::from_xml(studio.active_device,studio.main_epoch,"timer.xml".into(),xml.clone()).unwrap();
        studio.apply_plcopen_import(&pending).unwrap();assert_eq!(studio.objects.last().unwrap().ladder,d);
        let custom=xml.replace("<dataTypes></dataTypes>","<dataTypes><dataType name=\"TON\"><baseType><BOOL/></baseType></dataType></dataTypes>");
        assert!(parse(&custom).err().unwrap().contains("Custom definitions"));
        let mut studio=super::super::Studio::new();studio.objects.push(crate::objects::Object::new(studio.active_device,"TON".into(),Kind::FunctionBlock,Language::St,""));
        let pending=Pending::from_xml(studio.active_device,studio.main_epoch,"timer.xml".into(),xml.clone()).unwrap();let before=studio.objects.len();
        assert!(studio.apply_plcopen_import(&pending).unwrap_err().contains("Existing project definitions"));assert_eq!(studio.objects.len(),before);
        let mut package=plc_catalog::RuntimePackage::parse(include_str!("../../../packages/org.procerion.openplc/package.toml")).unwrap();
        package.devices[0].editor.languages.push("ld".into());package.devices[0].editor.ld_blocks.as_mut().unwrap().retain(|kind|kind!="ton");
        let entry=plc_catalog::RuntimeCatalog {packages:vec![package],warnings:vec![]}.models().remove(0);
        let mut studio=super::super::Studio::new();studio.add_instance(crate::add_device::DeviceSelection {name:"LimitedTarget".into(),entry}).unwrap();
        let pending=Pending::from_xml(studio.active_device,studio.main_epoch,"timer.xml".into(),xml).unwrap();let before=studio.objects.len();
        assert!(studio.apply_plcopen_import(&pending).unwrap_err().contains("does not support LD timer TON"));assert_eq!(studio.objects.len(),before);
    }
    #[test]
    fn ld_counter_import_applies_atomically_and_respects_target_support() {
        for (kind,label) in [(crate::ladder::CounterKind::Ctu,"CTU"),(crate::ladder::CounterKind::Ctd,"CTD")] {
            let mut d=crate::ladder::Document::default();d.schema_version=7;
            d.rungs[0].counter=Some(crate::ladder::Counter {kind,preset:10,control:"Right".into(),value:"Count".into(),down:String::new(),load:String::new(),lower_output:false});
            let decl="VAR Enable,Right,Lamp:BOOL; Count:INT; END_VAR";
            let body=crate::plcopen_ld::portable_body(&d,"CountedProgram",decl).unwrap().0;
            let xml=crate::plcopen::export_graphical(&format!("PROGRAM CountedProgram {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","CountedProgram",&body).unwrap();
            let mut studio=super::super::Studio::new();let pending=Pending::from_xml(studio.active_device,studio.main_epoch,"counter.xml".into(),xml.clone()).unwrap();
            studio.apply_plcopen_import(&pending).unwrap();assert_eq!(studio.objects.last().unwrap().ladder,d);
            let custom=xml.replace("<dataTypes></dataTypes>",&format!("<dataTypes><dataType name=\"{label}\"><baseType><BOOL/></baseType></dataType></dataTypes>"));
            assert!(parse(&custom).err().unwrap().contains("Custom definitions"));
            let mut studio=super::super::Studio::new();studio.objects.push(crate::objects::Object::new(studio.active_device,label.into(),Kind::FunctionBlock,Language::St,""));
            let pending=Pending::from_xml(studio.active_device,studio.main_epoch,"counter.xml".into(),xml.clone()).unwrap();let before=studio.objects.len();
            assert!(studio.apply_plcopen_import(&pending).unwrap_err().contains("Existing project definitions"));assert_eq!(studio.objects.len(),before);
            let mut package=plc_catalog::RuntimePackage::parse(include_str!("../../../packages/org.procerion.openplc/package.toml")).unwrap();
            package.devices[0].editor.languages.push("ld".into());package.devices[0].editor.ld_blocks.as_mut().unwrap().retain(|kind|kind!=&label.to_ascii_lowercase());
            let entry=plc_catalog::RuntimeCatalog {packages:vec![package],warnings:vec![]}.models().remove(0);
            let mut studio=super::super::Studio::new();studio.add_instance(crate::add_device::DeviceSelection {name:"LimitedTarget".into(),entry}).unwrap();
            let pending=Pending::from_xml(studio.active_device,studio.main_epoch,"counter.xml".into(),xml).unwrap();let before=studio.objects.len();
            assert!(studio.apply_plcopen_import(&pending).unwrap_err().contains(&format!("does not support LD counter {label}")));assert_eq!(studio.objects.len(),before);
        }
    }
    #[test]
    fn raw_zero_timer_preview_remains_blocked_until_explicit_profile_selection() {
        for kind in [crate::fbd::BlockKind::Ton,crate::fbd::BlockKind::Tof,crate::fbd::BlockKind::Tp] {
            let mut d=crate::networks::Document::default();d.networks[0].graph=crate::fbd::Graph::default();d.networks[0].graph.blocks[0].binding="Enable".into();d.networks[0].graph.blocks[1].kind=kind;d.networks[0].graph.blocks[1].delay_ms=1500;d.networks[0].graph.blocks[2].binding="Lamp".into();
            let decl="VAR Enable,Lamp:BOOL; END_VAR";let body=crate::plcopen_fbd::body(&d,"RawTimer",decl).unwrap();let xml=crate::plcopen::export_graphical(&format!("PROGRAM RawTimer {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","RawTimer",&body).unwrap().replace("T#1500ms","T#0ms");
            let studio=super::super::Studio::new();let before=(studio.objects.len(),studio.source.clone(),studio.main_epoch,studio.active_device);
            let mut pending=Pending::from_xml(studio.active_device,studio.main_epoch,"raw-zero.xml".into(),xml).unwrap();assert!(pending.pous.is_empty());assert!(studio.check_plcopen_import(&pending).unwrap_err().contains("zero-time"));pending.select_timer_source(Some(TimerSource::Strucpp070));assert_eq!(pending.pous.len(),1);assert_eq!(before,(studio.objects.len(),studio.source.clone(),studio.main_epoch,studio.active_device));pending.select_timer_source(None);assert!(pending.pous.is_empty());assert!(studio.check_plcopen_import(&pending).is_err());
        }
    }
    #[test]
    fn timer_and_falling_profiles_require_independent_choices_in_one_import() {
        let decl="VAR Enable,Lamp:BOOL; Delay,Elapsed:TIME; END_VAR";let d=crate::fbd_compile::dynamic_timer_fixture(crate::fbd::BlockKind::Ton);let body=crate::plcopen_fbd::body(&d,"DynamicTimer",decl).unwrap();let dynamic=crate::plcopen::export_graphical(&format!("PROGRAM DynamicTimer {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","DynamicTimer",&body).unwrap();
        let mut edge=crate::networks::Document::default();edge.networks[0].graph=crate::fbd::Graph::default();edge.networks[0].graph.blocks[0].binding="Enable".into();edge.networks[0].graph.blocks[1].kind=crate::fbd::BlockKind::Rising;edge.networks[0].graph.blocks[2].binding="Lamp".into();let body=crate::plcopen_fbd::body(&edge,"Edge","VAR Enable,Lamp:BOOL; END_VAR").unwrap();let edge=crate::plcopen::export_graphical("PROGRAM Edge VAR Enable,Lamp:BOOL; END_VAR END_PROGRAM","2026-11-10T12:00:00Z","Edge",&body).unwrap().replace("R_TRIG","F_TRIG");let pou=edge.split("<pous>").nth(1).unwrap().split("</pous>").next().unwrap();let xml=dynamic.replace("</pous>",&format!("{pou}</pous>"));
        let studio=super::super::Studio::new();let mut pending=Pending::from_xml(studio.active_device,studio.main_epoch,"mixed.xml".into(),xml).unwrap();assert!(pending.review.as_ref().unwrap().needs_timer);assert!(pending.pous.is_empty());
        pending.select_timer_source(Some(TimerSource::Strucpp070));assert!(pending.review.as_ref().unwrap().needs_startup);assert!(pending.pous.is_empty());assert!(studio.check_plcopen_import(&pending).is_err());
        pending.select_startup(Some(FTrigStartup::WaitForTransition));assert_eq!(pending.pous.len(),2);assert!(studio.check_plcopen_import(&pending).is_ok());
        pending.select_timer_source(None);assert!(pending.pous.is_empty());assert!(studio.check_plcopen_import(&pending).is_err());pending.select_timer_source(Some(TimerSource::Strucpp070));assert_eq!(pending.pous.len(),2);
        pending.select_startup(None);assert!(pending.pous.is_empty());assert!(studio.check_plcopen_import(&pending).is_err());pending.select_startup(Some(FTrigStartup::WaitForTransition));assert_eq!(pending.pous.len(),2);assert!(studio.objects.is_empty());
    }
    #[test]
    fn timer_profile_preview_checks_target_and_can_be_revoked_without_mutation() {
        let d=crate::fbd_compile::dynamic_timer_fixture(crate::fbd::BlockKind::Ton);let decl="VAR Enable,Lamp:BOOL; Delay,Elapsed:TIME; END_VAR";let body=crate::plcopen_fbd::body(&d,"DynamicTimer",decl).unwrap();let xml=crate::plcopen::export_graphical(&format!("PROGRAM DynamicTimer {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","DynamicTimer",&body).unwrap();
        for allowed in [false,true] {
            let mut package=plc_catalog::RuntimePackage::parse(include_str!("../../../packages/org.procerion.openplc/package.toml")).unwrap();if allowed {package.devices[0].editor.fbd_dynamic_timer_pt.push("ton".into());}let entry=plc_catalog::RuntimeCatalog {packages:vec![package],warnings:vec![]}.models().remove(0);let mut studio=super::super::Studio::new();studio.add_instance(crate::add_device::DeviceSelection {name:"Target".into(),entry}).unwrap();
            let mut pending=Pending::from_xml(studio.active_device,studio.main_epoch,"dynamic.xml".into(),xml.clone()).unwrap();let before=studio.objects.len();assert!(studio.apply_plcopen_import(&pending).is_err());assert_eq!(studio.objects.len(),before);
            pending.select_timer_source(Some(TimerSource::Strucpp070));if allowed {assert!(studio.check_plcopen_import(&pending).is_ok());pending.select_timer_source(None);assert!(pending.pous.is_empty());assert!(studio.apply_plcopen_import(&pending).is_err());pending.select_timer_source(Some(TimerSource::Strucpp070));pending.epoch+=1;assert!(studio.apply_plcopen_import(&pending).is_err());pending.epoch-=1;studio.apply_plcopen_import(&pending).unwrap();assert_eq!(studio.objects.len(),before+1);}else{assert!(studio.apply_plcopen_import(&pending).unwrap_err().contains("does not support dynamic FBD"));assert_eq!(studio.objects.len(),before);}
        }
    }
    #[test]
    fn native_fbd_ctud_import_is_atomic_and_requires_explicit_target_support() {
        let d=crate::fbd_compile::ctud_fixture(true);let decl="VAR Up,Down,Reset,Load,Upper,Lower:BOOL; Count,Limit:INT; END_VAR";
        let body=crate::plcopen_fbd::body(&d,"FbdCounter",decl).unwrap();let xml=crate::plcopen::export_graphical(&format!("PROGRAM FbdCounter {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","FbdCounter",&body).unwrap();
        for allowed in [false,true] {
            let mut package=plc_catalog::RuntimePackage::parse(include_str!("../../../packages/org.procerion.openplc/package.toml")).unwrap();if allowed {package.devices[0].editor.fbd_blocks.push("ctud".into());}
            let entry=plc_catalog::RuntimeCatalog {packages:vec![package],warnings:vec![]}.models().remove(0);let mut studio=super::super::Studio::new();studio.add_instance(crate::add_device::DeviceSelection {name:"Target".into(),entry}).unwrap();
            let pending=Pending::from_xml(studio.active_device,studio.main_epoch,"ctud.xml".into(),xml.clone()).unwrap();let before=studio.objects.len();
            if allowed {studio.apply_plcopen_import(&pending).unwrap();assert_eq!(studio.objects.len(),before+1);assert!(studio.objects.last().unwrap().fbd.document.networks[0].graph.blocks.iter().any(|b|b.kind==crate::fbd::BlockKind::Ctud));}else{assert!(studio.apply_plcopen_import(&pending).unwrap_err().contains("does not support FBD block CTUD"));assert_eq!(studio.objects.len(),before);}
        }
        let mut studio=super::super::Studio::new();studio.objects.push(crate::objects::Object::new(studio.active_device,"CTUD".into(),Kind::FunctionBlock,Language::St,""));let before=studio.objects.len();
        let pending=Pending::from_xml(studio.active_device,studio.main_epoch,"ctud.xml".into(),xml).unwrap();assert!(studio.apply_plcopen_import(&pending).unwrap_err().contains("Existing project definitions"));assert_eq!(studio.objects.len(),before);
    }
    #[test]
    fn ld_counter_timer_import_requires_both_target_capabilities() {
        for (counter_kind,counter_label) in [(crate::ladder::CounterKind::Ctu,"ctu"),(crate::ladder::CounterKind::Ctud,"ctud")] {
        let mut d=crate::ladder::Document::default();d.schema_version=7;
        d.rungs[0].counter=Some(crate::ladder::Counter {kind:counter_kind,preset:2,control:"Right".into(),value:"Count".into(),down:if counter_label=="ctud" {"Down".into()}else{String::new()},load:if counter_label=="ctud" {"Load".into()}else{String::new()},lower_output:false});
        d.rungs[0].timer=Some(crate::ladder::Timer {kind:crate::ladder::TimerKind::Ton,preset_ms:1500,elapsed:"Elapsed".into()});
        let decl="VAR Enable,Down,Load,Right,Lamp:BOOL; Count:INT; Elapsed:TIME; END_VAR";
        let body=crate::plcopen_ld::portable_body(&d,"CounterTimer",decl).unwrap().0;
        let xml=crate::plcopen::export_graphical(&format!("PROGRAM CounterTimer {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","CounterTimer",&body).unwrap();
        let mut studio=super::super::Studio::new();let pending=Pending::from_xml(studio.active_device,studio.main_epoch,"mixed.xml".into(),xml.clone()).unwrap();
        studio.apply_plcopen_import(&pending).unwrap();assert_eq!(studio.objects.last().unwrap().ladder,d);
        for (missing,message) in [(counter_label,format!("does not support LD counter {}",counter_label.to_uppercase())),("ton","does not support LD timer TON".to_string())] {
            let mut package=plc_catalog::RuntimePackage::parse(include_str!("../../../packages/org.procerion.openplc/package.toml")).unwrap();
            package.devices[0].editor.languages.push("ld".into());package.devices[0].editor.ld_blocks.as_mut().unwrap().retain(|kind|kind!=missing);
            let entry=plc_catalog::RuntimeCatalog {packages:vec![package],warnings:vec![]}.models().remove(0);
            let mut studio=super::super::Studio::new();studio.add_instance(crate::add_device::DeviceSelection {name:"LimitedTarget".into(),entry}).unwrap();
            let pending=Pending::from_xml(studio.active_device,studio.main_epoch,"mixed.xml".into(),xml.clone()).unwrap();let before=studio.objects.len();
            assert!(studio.apply_plcopen_import(&pending).unwrap_err().contains(&message));assert_eq!(studio.objects.len(),before);
        }
        }
    }
    #[test]
    fn ld_ctud_import_requires_explicit_ld_support_and_preserves_project_on_rejection() {
        let mut d=crate::ladder::Document::default();d.schema_version=7;
        d.rungs[0].counter=Some(crate::ladder::Counter {kind:crate::ladder::CounterKind::Ctud,preset:2,control:"Right".into(),value:"Count".into(),down:"Down".into(),load:"Load".into(),lower_output:true});
        let decl="VAR Enable,Down,Right,Load,Lamp:BOOL; Count:INT; END_VAR";
        let body=crate::plcopen_ld::portable_body(&d,"UpDownCounter",decl).unwrap().0;
        let xml=crate::plcopen::export_graphical(&format!("PROGRAM UpDownCounter {decl} END_PROGRAM"),"2026-11-10T12:00:00Z","UpDownCounter",&body).unwrap();
        let mut studio=super::super::Studio::new();let pending=Pending::from_xml(studio.active_device,studio.main_epoch,"ctud.xml".into(),xml.clone()).unwrap();studio.apply_plcopen_import(&pending).unwrap();assert_eq!(studio.objects.last().unwrap().ladder,d);
        let custom=xml.replace("<dataTypes></dataTypes>","<dataTypes><dataType name=\"CTUD\"><baseType><BOOL/></baseType></dataType></dataTypes>");assert!(parse(&custom).err().unwrap().contains("Custom definitions"));
        let mut studio=super::super::Studio::new();studio.objects.push(crate::objects::Object::new(studio.active_device,"CTUD".into(),Kind::FunctionBlock,Language::St,""));
        let pending=Pending::from_xml(studio.active_device,studio.main_epoch,"ctud.xml".into(),xml.clone()).unwrap();let before=studio.objects.len();assert!(studio.apply_plcopen_import(&pending).unwrap_err().contains("Existing project definitions"));assert_eq!(studio.objects.len(),before);
        for declared in [None,Some(vec![]),Some(vec!["ctu".into(),"ctd".into()]),Some(vec!["ctud".into()])] {
            let allowed=declared.as_ref().is_some_and(|kinds|kinds.iter().any(|kind|kind=="ctud"));
            let mut package=plc_catalog::RuntimePackage::parse(include_str!("../../../packages/org.procerion.openplc/package.toml")).unwrap();
            package.devices[0].editor.languages.push("ld".into());package.devices[0].editor.ld_blocks=declared;
            assert!(!package.devices[0].editor.fbd_blocks.iter().any(|kind|kind=="ctud"));
            let entry=plc_catalog::RuntimeCatalog {packages:vec![package],warnings:vec![]}.models().remove(0);
            let mut studio=super::super::Studio::new();studio.add_instance(crate::add_device::DeviceSelection {name:"Target".into(),entry}).unwrap();let before=studio.objects.len();
            let pending=Pending::from_xml(studio.active_device,studio.main_epoch,"ctud.xml".into(),xml.clone()).unwrap();
            if allowed {studio.apply_plcopen_import(&pending).unwrap();assert_eq!(studio.objects.last().unwrap().ladder,d);}else{assert!(studio.apply_plcopen_import(&pending).unwrap_err().contains("does not support LD counter CTUD"));assert_eq!(studio.objects.len(),before);}
        }
    }
    #[test]
    fn project_import_is_atomic_and_never_overwrites() {
        let mut studio = super::super::Studio::new();
        let request = pending(&studio);
        let before = studio.objects.len();
        studio.apply_plcopen_import(&request).unwrap();
        assert_eq!(studio.objects.len(), before + 2);
        assert!(studio.project_dirty);
        assert!(studio.apply_plcopen_import(&request).is_err());
        assert_eq!(studio.objects.len(), before + 2);
        let mut request = pending(&studio);
        request.pous[0].name = "FreshName".into();
        assert!(studio.apply_plcopen_import(&request).is_err());
        assert_eq!(studio.objects.len(), before + 2);
    }
    #[test]
    fn stale_project_and_unsupported_target_are_rejected() {
        let mut studio = super::super::Studio::new();
        let request = pending(&studio);
        studio.main_epoch += 1;
        assert!(studio.apply_plcopen_import(&request).is_err());
        assert!(studio.objects.is_empty());
        studio.active_device = Some(999);
        let request = pending(&studio);
        assert!(studio.apply_plcopen_import(&request).is_err());
        assert!(studio.objects.is_empty());
    }
    #[test]
    fn generated_graphical_st_can_be_imported_as_st_and_an_integration_stays_blocked() {
        let mut document = crate::networks::Document::demo();
        document.networks.truncate(1);
        for source in [
            crate::fbd_compile::with_declarations(&document, "ImportedDiagram", "").unwrap(),
            crate::ladder::Document::default()
                .compile("ImportedLadder", "VAR Enable,Lamp:BOOL; END_VAR")
                .unwrap(),
        ] {
            let xml = crate::plcopen::export(&source, "2026-11-09T12:00:00Z").unwrap();
            let imported = parse(&xml).unwrap();
            assert_eq!(imported.len(), 1);
            assert_eq!(imported[0].kind, Kind::Program);
        }
        let package = plc_catalog::RuntimePackage::parse(include_str!(
            "../../../examples/packages/integration-example/package.toml"
        ))
        .unwrap();
        let entry = plc_catalog::RuntimeCatalog {
            packages: vec![package],
            warnings: vec![],
        }
        .models()
        .remove(0);
        let mut studio = super::super::Studio::new();
        studio
            .add_instance(crate::add_device::DeviceSelection {
                name: "IntegrationTarget".into(),
                entry,
            })
            .unwrap();
        let request = pending(&studio);
        assert!(studio.apply_plcopen_import(&request).is_err());
        assert!(studio.objects.is_empty());
    }
    #[test]
    fn native_objects_are_editable_fbd_and_require_each_target_block_capability() {
        let mut document = crate::networks::Document::default();
        document.networks[0].graph = crate::fbd::Graph::default();
        document.networks[0].graph.blocks[0].binding = "Enable".into();
        document.networks[0].graph.blocks[2].binding = "Lamp".into();
        let declarations = "VAR Enable,Lamp:BOOL; END_VAR";
        let native = crate::plcopen_fbd::body(&document, "NativeLogic", declarations).unwrap();
        let xml = crate::plcopen::export_graphical(
            &format!("PROGRAM NativeLogic {declarations} END_PROGRAM"),
            "2026-11-09T12:00:00Z",
            "NativeLogic",
            &native,
        )
        .unwrap();
        let package = plc_catalog::RuntimePackage::parse(include_str!(
            "../../../packages/org.procerion.openplc/package.toml"
        ))
        .unwrap();
        let entry = plc_catalog::RuntimeCatalog {
            packages: vec![package],
            warnings: vec![],
        }
        .models()
        .remove(0);
        let mut studio = super::super::Studio::new();
        studio
            .add_instance(crate::add_device::DeviceSelection {
                name: "Target".into(),
                entry,
            })
            .unwrap();
        let request = Pending {
            review: None,
            owner: studio.active_device,
            epoch: studio.main_epoch,
            path: "native.xml".into(),
            pous: parse(&xml).unwrap(),
        };
        studio.instances[0]
            .entry
            .model
            .editor
            .fbd_blocks
            .retain(|b| b != "not");
        assert!(studio.apply_plcopen_import(&request).is_err());
        assert!(studio.objects.is_empty());
        studio.instances[0]
            .entry
            .model
            .editor
            .fbd_blocks
            .push("not".into());
        studio.apply_plcopen_import(&request).unwrap();
        assert_eq!(studio.objects[0].language, Language::Fbd);
        assert_eq!(
            studio.objects[0].fbd.document.networks[0]
                .graph
                .blocks
                .len(),
            3
        );
        assert!(studio.objects[0].declarations.contains("Lamp"));
    }
    fn structured_source() -> String {
        let datatype="TYPE Temperature : REAL; Reading : STRUCT Value : Temperature; History : ARRAY[-2..2,0..1] OF REAL; Label : STRING[80]; END_STRUCT END_TYPE";
        let global="VAR_GLOBAL Values : ARRAY[0..3] OF Reading; Active : BOOL := TRUE; END_VAR VAR_GLOBAL CONSTANT Count : UINT := 4; END_VAR";
        format!("{}{}\n(* @procerion-end-source *)\n{}{}\n(* @procerion-end-source *)\nPROGRAM ImportedProgram VAR Local : Reading; Text : WSTRING(40); END_VAR Local.Value := 22.0; END_PROGRAM",crate::build_diagnostics::marker("Reading",Some(0)),datatype,crate::build_diagnostics::marker("Signals",Some(1)),global)
    }
    #[test]
    fn datatypes_globals_arrays_and_sized_strings_round_trip_as_source_objects() {
        let xml = crate::plcopen::export(&structured_source(), "2026-11-09T12:00:00Z").unwrap();
        assert!(xml.contains("<globalVars name=\"Signals\""));
        assert!(xml.contains("<struct>"));
        assert!(xml.contains("lower=\"-2\" upper=\"2\""));
        let imported = parse(&xml).unwrap();
        assert_eq!(imported.len(), 4);
        assert_eq!(imported.iter().filter(|p| p.kind == Kind::Dut).count(), 2);
        let global = imported.iter().find(|p| p.kind == Kind::Gvl).unwrap();
        assert_eq!(global.name, "Signals");
        assert_eq!(global.source.matches("VAR_GLOBAL").count(), 2);
        assert!(global.source.contains("CONSTANT"));
        let datatype = imported.iter().find(|p| p.name == "Reading").unwrap();
        assert!(datatype.source.contains("ARRAY[-2..2,0..1] OF REAL"));
        assert!(datatype.source.contains("STRING[80]"));
        let mut studio = super::super::Studio::new();
        let request = Pending {
            review: None,
            owner: None,
            epoch: studio.main_epoch,
            path: "structured.xml".into(),
            pous: imported,
        };
        studio.apply_plcopen_import(&request).unwrap();
        assert_eq!(studio.objects.len(), 4);
        let source = crate::source_bundle::assemble_entries(
            &[("Main".into(), None, "PROGRAM Main END_PROGRAM".into())],
            None,
            &studio.objects,
        );
        let again = crate::plcopen::export(&source, "2026-11-09T12:00:00Z").unwrap();
        let parsed = parse(&again).unwrap();
        assert_eq!(parsed.iter().filter(|p| p.kind == Kind::Gvl).count(), 1);
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("structured.xml"), xml).unwrap();
        std::fs::write(folder.join("structured-roundtrip.xml"), again).unwrap();
    }
    #[test]
    fn type_only_files_and_malformed_structures_are_checked() {
        let xml = crate::plcopen::export(
            "TYPE T : ARRAY[-1..1] OF STRING[12]; END_TYPE",
            "2026-11-09T12:00:00Z",
        )
        .unwrap();
        assert_eq!(parse(&xml).unwrap()[0].kind, Kind::Dut);
        for source in [
            "TYPE T : ARRAY[1..0] OF INT; END_TYPE",
            "TYPE T : ARRAY[0..1000000] OF INT; END_TYPE",
            "TYPE T : STRING[0]; END_TYPE",
            "TYPE T : STRUCT A:INT; A:BOOL; END_STRUCT END_TYPE",
            "TYPE T : POINTER TO INT; END_TYPE",
        ] {
            assert!(crate::plcopen::export(source, "2026-11-09T12:00:00Z").is_err());
        }
        let xml = crate::plcopen::export(&structured_source(), "2026-11-09T12:00:00Z").unwrap();
        for broken in [
            xml.replace("lower=\"-2\" upper=\"2\"", "lower=\"3\" upper=\"2\""),
            xml.replace("length=\"80\"", "length=\"0\""),
            xml.replace(
                "<configuration name=\"ProcerionSourceGlobals\">",
                "<configuration name=\"ProcerionSourceGlobals\"><resource name=\"CPU\"/>",
            ),
            xml.replace("<dataType name=\"Reading\">", "<dataType name=\"Signals\">"),
            xml.replace("name=\"Count\"", "name=\"Active\""),
        ] {
            assert!(parse(&broken).is_err());
        }
    }
    #[test]
    fn structured_import_requires_dut_and_gvl_target_capabilities_before_any_addition() {
        let xml = crate::plcopen::export(&structured_source(), "2026-11-09T12:00:00Z").unwrap();
        for missing in ["dut", "gvl"] {
            let package = plc_catalog::RuntimePackage::parse(include_str!(
                "../../../packages/org.procerion.openplc/package.toml"
            ))
            .unwrap();
            let mut entry = plc_catalog::RuntimeCatalog {
                packages: vec![package],
                warnings: vec![],
            }
            .models()
            .remove(0);
            entry.model.editor.objects.retain(|kind| kind != missing);
            let mut studio = super::super::Studio::new();
            studio
                .add_instance(crate::add_device::DeviceSelection {
                    name: "Restricted".into(),
                    entry,
                })
                .unwrap();
            let request = Pending {
                review: None,
                owner: studio.active_device,
                epoch: studio.main_epoch,
                path: "structured.xml".into(),
                pous: parse(&xml).unwrap(),
            };
            assert!(studio.apply_plcopen_import(&request).is_err());
            assert!(studio.objects.is_empty());
        }
    }
    fn aggregate_source() -> &'static str {
        "TYPE OperatingMode : (Idle := 0, Running := 5, Failed := -2) := Idle; Recipe : STRUCT Mode : OperatingMode := OperatingMode#Idle; Values : ARRAY[0..3] OF INT := [2(0), 1, -1]; Message : STRING[32] := 'ready'; END_STRUCT := (Mode := OperatingMode#Running, Values := [1, 2, 2(3)], Message := 'a,;()<&'); END_TYPE PROGRAM AggregateProgram VAR Current : Recipe := (Mode := OperatingMode#Failed, Values := [4(0)], Message := 'startup'); States : ARRAY[1..2] OF OperatingMode := [OperatingMode#Idle, OperatingMode#Running]; Matrix : ARRAY[0..1] OF ARRAY[0..1] OF INT := [[1,2],[3,4]]; END_VAR END_PROGRAM"
    }
    #[test]
    fn enums_type_defaults_and_nested_initializers_round_trip() {
        let xml = crate::plcopen::export(aggregate_source(), "2026-11-09T12:00:00Z").unwrap();
        assert!(xml.contains("<enum><values>"));
        assert!(xml.contains("name=\"Failed\" value=\"-2\""));
        assert!(xml.contains("<value repetitionValue=\"2\">"));
        assert!(xml.contains("<structValue>"));
        let imported = parse(&xml).unwrap();
        assert_eq!(imported.len(), 3);
        let enumeration = imported.iter().find(|p| p.name == "OperatingMode").unwrap();
        assert!(enumeration
            .source
            .contains("(Idle := 0, Running := 5, Failed := -2) := Idle"));
        let recipe = imported.iter().find(|p| p.name == "Recipe").unwrap();
        assert!(recipe.source.contains("Values := [1, 2, 2(3)]"));
        assert!(recipe.source.contains("'a,;()<&'"));
        let program = imported.iter().find(|p| p.kind == Kind::Program).unwrap();
        assert!(program.source.contains("[[1, 2], [3, 4]]"));
        let source = imported
            .iter()
            .map(|p| p.source.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let again = crate::plcopen::export(&source, "2026-11-09T12:00:00Z").unwrap();
        assert_eq!(parse(&again).unwrap().len(), 3);
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("aggregates.xml"), xml).unwrap();
        std::fs::write(folder.join("aggregates-roundtrip.xml"), again).unwrap();
    }
    #[test]
    fn malformed_enums_initializers_and_unions_are_rejected() {
        for source in [
            "TYPE T : (Idle, idle); END_TYPE",
            "TYPE T : (Idle := 1+2); END_TYPE",
            "TYPE T : (Idle) UINT; END_TYPE",
            "TYPE T : INT := 1+2; END_TYPE",
            "TYPE T : STRUCT A:INT; END_STRUCT := (A:=1,A:=2); END_TYPE",
            "PROGRAM P VAR A:ARRAY[0..1] OF INT := [0(1)]; END_VAR END_PROGRAM",
            "PROGRAM P VAR A:ARRAY[0..1] OF INT := [1000001(1)]; END_VAR END_PROGRAM",
            "PROGRAM P VAR A:INT := foo(); END_VAR END_PROGRAM",
            "PROGRAM P VAR_EXTERNAL A:INT := 1; END_VAR END_PROGRAM",
        ] {
            assert!(
                crate::plcopen::export(source, "2026-11-09T12:00:00Z").is_err(),
                "{source}"
            );
        }
        let error =
            crate::plcopen::export("TYPE T : UNION END_UNION END_TYPE", "2026-11-09T12:00:00Z")
                .unwrap_err();
        assert!(error.contains("no native UNION representation"));
        let xml = crate::plcopen::export(aggregate_source(), "2026-11-09T12:00:00Z").unwrap();
        for broken in [
            xml.replace("name=\"Running\"", "name=\"Idle\""),
            xml.replace("value=\"-2\"", "value=\"1+2\""),
            xml.replace("repetitionValue=\"2\"", "repetitionValue=\"1000001\""),
            xml.replace("member=\"Message\"", "member=\"Values\""),
            xml.replace(
                "value=\"Idle\"",
                "value=\"Idle; END_TYPE PROGRAM Hidden END_PROGRAM\"",
            ),
        ] {
            assert!(parse(&broken).is_err());
        }
    }
    #[test]
    fn native_ld_import_creates_editable_objects_and_blocks_engineering_only_targets() {
        let document = crate::ladder::Document::default();
        let declarations = "VAR Enable,Lamp:BOOL; END_VAR";
        let native = crate::plcopen_ld::body(&document, "ImportedLadder", declarations).unwrap();
        let xml = crate::plcopen::export_graphical(
            &format!("PROGRAM ImportedLadder {declarations} END_PROGRAM"),
            "2026-11-09T12:00:00Z",
            "ImportedLadder",
            &native,
        )
        .unwrap();
        let mut studio = super::super::Studio::new();
        let request = Pending {
            review: None,
            owner: None,
            epoch: studio.main_epoch,
            path: "ladder.xml".into(),
            pous: parse(&xml).unwrap(),
        };
        studio.apply_plcopen_import(&request).unwrap();
        assert_eq!(studio.objects[0].language, Language::Ld);
        assert_eq!(studio.objects[0].ladder, document);
        let package = plc_catalog::RuntimePackage::parse(include_str!(
            "../../../examples/packages/integration-example/package.toml"
        ))
        .unwrap();
        let entry = plc_catalog::RuntimeCatalog {
            packages: vec![package],
            warnings: vec![],
        }
        .models()
        .remove(0);
        let mut studio = super::super::Studio::new();
        studio
            .add_instance(crate::add_device::DeviceSelection {
                name: "Integration".into(),
                entry,
            })
            .unwrap();
        let request = Pending {
            review: None,
            owner: studio.active_device,
            epoch: studio.main_epoch,
            path: "ladder.xml".into(),
            pous: parse(&xml).unwrap(),
        };
        assert!(studio.apply_plcopen_import(&request).is_err());
        assert!(studio.objects.is_empty());
    }
}
