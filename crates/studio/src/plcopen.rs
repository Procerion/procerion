//! PLCopen TC6 2.01 source interchange. Graphical programs are lowered to ST.
//! Deliberately reject declarations we cannot represent without loss.
use std::collections::BTreeSet;
use std::sync::LazyLock;

static SIMPLE_LITERAL: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
    r#"(?i)^(?:TRUE|FALSE|[+-]?(?:[0-9]+(?:\.[0-9]*)?(?:E[+-]?[0-9]+)?|[0-9]+#[0-9A-F_]+)|(?:[A-Z_][A-Z0-9_]*#)[A-Z0-9_.:+-]+|'(?:[^']|'')*'|\"(?:[^\"]|\"\")*\")$"#
).expect("Static literal pattern")
});

pub(super) fn simple_literal(text: &str) -> bool {
    SIMPLE_LITERAL.is_match(text)
        || (!text.is_empty()
            && text
                .split('.')
                .all(|part| crate::add_device::valid_name(part, &[]).is_ok()))
}

pub(super) fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
        .replace('\r', "&#13;")
        .replace('\n', "&#10;")
        .replace('\t', "&#9;")
}
fn identifier(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .enumerate()
            .all(|(i, b)| b.is_ascii_alphabetic() || b == b'_' || (i > 0 && b.is_ascii_digit()))
}
fn datatype(name: &str) -> Result<String, String> {
    if !identifier(name) {
        return Err(format!("PLCopen XML: unsupported datatype token '{name}'."));
    }
    let upper = match name.to_ascii_uppercase().as_str() {
        "DATE_AND_TIME" => "DT".into(),
        "TIME_OF_DAY" => "TOD".into(),
        other => other.to_owned(),
    };
    Ok(
        if [
            "BOOL", "SINT", "INT", "DINT", "LINT", "USINT", "UINT", "UDINT", "ULINT", "BYTE",
            "WORD", "DWORD", "LWORD", "REAL", "LREAL", "TIME", "DATE", "DT", "TOD",
        ]
        .contains(&upper.as_str())
        {
            format!("<{upper}/>")
        } else if upper == "STRING" || upper == "WSTRING" {
            format!("<{} />", upper.to_ascii_lowercase())
        } else {
            format!("<derived name=\"{}\"/>", escape(name))
        },
    )
}

struct Parser<'a> {
    source: &'a str,
    tokens: Vec<st_language::Token>,
    at: usize,
}
impl<'a> Parser<'a> {
    fn integer(&mut self) -> Result<i64, String> {
        let sign = if self.text() == "-" {
            self.at += 1;
            -1i64
        } else {
            if self.text() == "+" {
                self.at += 1;
            }
            1
        };
        self.take()
            .parse::<i128>()
            .map_err(|_| "Expected a bounded integer literal.".to_owned())?
            .checked_mul(i128::from(sign))
            .and_then(|value| i64::try_from(value).ok())
            .ok_or("Integer overflow.".into())
    }
    fn datatype(&mut self, depth: usize) -> Result<String, String> {
        if depth > 8 {
            return Err("PLCopen datatype nesting exceeds 8.".into());
        }
        let name = self.take();
        if name == "(" {
            let mut values = String::new();
            let mut used = BTreeSet::new();
            loop {
                let name = self.take();
                crate::add_device::valid_name(name, &[]).map_err(str::to_owned)?;
                if !used.insert(name.to_ascii_uppercase()) || used.len() > 1024 {
                    return Err("Duplicate enum member or more than 1024 members.".into());
                }
                let value = if self.text() == ":" {
                    self.at += 1;
                    self.expect("=")?;
                    format!(" value=\"{}\"", self.integer()?)
                } else {
                    String::new()
                };
                values.push_str(&format!("<value name=\"{}\"{value}/>", escape(name)));
                if self.text() != "," {
                    break;
                }
                self.at += 1;
            }
            self.expect(")")?;
            return Ok(format!("<enum><values>{values}</values></enum>"));
        }
        if name.eq_ignore_ascii_case("ARRAY") {
            self.expect("[")?;
            let mut dimensions = String::new();
            let mut count = 0;
            let mut elements = 1i64;
            loop {
                let lower = self.integer()?;
                self.expect(".")?;
                self.expect(".")?;
                let upper = self.integer()?;
                let length = upper
                    .checked_sub(lower)
                    .and_then(|x| x.checked_add(1))
                    .filter(|n| *n > 0)
                    .ok_or("Invalid array bounds")?;
                elements = elements
                    .checked_mul(length)
                    .filter(|n| *n <= 1_000_000)
                    .ok_or("Array exceeds 1,000,000 elements")?;
                count += 1;
                if count > 4 {
                    return Err("Arrays support at most four dimensions.".into());
                }
                dimensions.push_str(&format!("<dimension lower=\"{lower}\" upper=\"{upper}\"/>"));
                if self.text() != "," {
                    break;
                }
                self.at += 1;
            }
            self.expect("]")?;
            self.expect("OF")?;
            let base = self.datatype(depth + 1)?;
            return Ok(format!(
                "<array>{dimensions}<baseType>{base}</baseType></array>"
            ));
        }
        if name.eq_ignore_ascii_case("STRUCT") {
            return self.variable_list("struct", "END_STRUCT", depth + 1, false);
        }
        if (name.eq_ignore_ascii_case("STRING") || name.eq_ignore_ascii_case("WSTRING"))
            && matches!(self.text(), "[" | "(")
        {
            let end = if self.take() == "[" { "]" } else { ")" };
            let length = self.integer()?;
            if !(1..=65535).contains(&length) {
                return Err("String length must be 1–65535.".into());
            }
            self.expect(end)?;
            return Ok(format!(
                "<{} length=\"{length}\"/>",
                name.to_ascii_lowercase()
            ));
        }
        if name.eq_ignore_ascii_case("UNION") {
            return Err("PLCopen TC6 2.01 has no native UNION representation. A vendor extension needs an explicit design; no STRUCT substitution is performed.".into());
        }
        if ["POINTER", "REFERENCE", "REF_TO"].contains(&name.to_ascii_uppercase().as_str()) {
            return Err("This datatype is not supported by PLCopen interchange yet.".into());
        }
        datatype(name)
    }
    fn text(&self) -> &'a str {
        self.tokens
            .get(self.at)
            .map_or("", |t| &self.source[t.bytes.clone()])
    }
    fn take(&mut self) -> &'a str {
        let text = self.text();
        self.at += 1;
        text
    }
    fn expect(&mut self, value: &str) -> Result<(), String> {
        if self.text().eq_ignore_ascii_case(value) {
            self.at += 1;
            Ok(())
        } else {
            Err(format!(
                "PLCopen XML: expected {value}, found '{}'.",
                self.text()
            ))
        }
    }
    fn initial_value(&mut self, depth: usize, nodes: &mut usize) -> Result<(String, u64), String> {
        *nodes += 1;
        if depth > 8 || *nodes > 10000 {
            return Err("Initializer exceeds nesting/node limits.".into());
        }
        if self.text() == "[" {
            self.at += 1;
            let mut xml = String::from("<arrayValue>");
            let mut total = 0u64;
            loop {
                let repeated = self.text().bytes().all(|b| b.is_ascii_digit())
                    && !self.text().is_empty()
                    && self
                        .tokens
                        .get(self.at + 1)
                        .is_some_and(|t| &self.source[t.bytes.clone()] == "(");
                let count = if repeated {
                    let count = self.integer()?;
                    if !(1..=1_000_000).contains(&count) {
                        return Err("Invalid initializer repetition count.".into());
                    }
                    self.expect("(")?;
                    count as u64
                } else {
                    1
                };
                let (value, weight) = self.initial_value(depth + 1, nodes)?;
                if repeated {
                    self.expect(")")?;
                }
                total = weight
                    .checked_mul(count)
                    .and_then(|n| total.checked_add(n))
                    .filter(|n| *n <= 1_000_000)
                    .ok_or("Initializer exceeds 1,000,000 scalar values")?;
                xml.push_str(&format!(
                    "<value repetitionValue=\"{count}\">{value}</value>"
                ));
                if self.text() != "," {
                    break;
                }
                self.at += 1;
            }
            self.expect("]")?;
            xml.push_str("</arrayValue>");
            return Ok((xml, total));
        }
        if self.text() == "(" {
            self.at += 1;
            let mut xml = String::from("<structValue>");
            let mut used = BTreeSet::new();
            let mut total = 0u64;
            loop {
                let member = self.take();
                crate::add_device::valid_name(member, &[]).map_err(str::to_owned)?;
                if !used.insert(member.to_ascii_uppercase()) {
                    return Err("Duplicate struct initializer member.".into());
                }
                self.expect(":")?;
                self.expect("=")?;
                let (value, weight) = self.initial_value(depth + 1, nodes)?;
                total = total
                    .checked_add(weight)
                    .filter(|n| *n <= 1_000_000)
                    .ok_or("Initializer exceeds scalar limits")?;
                xml.push_str(&format!(
                    "<value member=\"{}\">{value}</value>",
                    escape(member)
                ));
                if self.text() != "," {
                    break;
                }
                self.at += 1;
            }
            self.expect(")")?;
            xml.push_str("</structValue>");
            return Ok((xml, total));
        }
        let start = self
            .tokens
            .get(self.at)
            .ok_or("Missing initializer")?
            .bytes
            .start;
        while !self.text().is_empty() && !matches!(self.text(), "," | ";" | "]" | ")") {
            self.at += 1;
        }
        let end = self
            .tokens
            .get(self.at)
            .map_or(self.source.len(), |t| t.bytes.start);
        let literal = self.source[start..end].trim();
        if !simple_literal(literal) {
            return Err("Unsupported initializer expression.".into());
        }
        Ok((format!("<simpleValue value=\"{}\"/>", escape(literal)), 1))
    }
    fn initial(&mut self) -> Result<String, String> {
        if self.text() != ":" {
            return Ok(String::new());
        }
        self.at += 1;
        self.expect("=")?;
        Ok(format!(
            "<initialValue>{}</initialValue>",
            self.initial_value(0, &mut 0)?.0
        ))
    }
    fn variables(&mut self) -> Result<String, String> {
        let section = match self.take().to_ascii_uppercase().as_str() {
            "VAR" => "localVars",
            "VAR_INPUT" => "inputVars",
            "VAR_OUTPUT" => "outputVars",
            "VAR_IN_OUT" => "inOutVars",
            "VAR_TEMP" => "tempVars",
            "VAR_EXTERNAL" => "externalVars",
            "VAR_GLOBAL" => "globalVars",
            _ => return Err("PLCopen XML: unsupported variable section.".into()),
        };
        self.variable_list(section, "END_VAR", 0, true)
    }
    fn variable_list(
        &mut self,
        section: &str,
        end: &str,
        depth: usize,
        qualifiers: bool,
    ) -> Result<String, String> {
        let mut attributes = String::new();
        if qualifiers
            && ["RETAIN", "NON_RETAIN", "CONSTANT"]
                .contains(&self.text().to_ascii_uppercase().as_str())
        {
            let attribute = match self.take().to_ascii_uppercase().as_str() {
                "RETAIN" => "retain",
                "NON_RETAIN" => "nonretain",
                _ => "constant",
            };
            attributes = format!(" {attribute}=\"true\"");
        }
        let mut xml = format!("<{section}{attributes}>");
        let mut used = BTreeSet::new();
        while !self.text().eq_ignore_ascii_case(end) {
            let mut names = Vec::new();
            loop {
                let name = self.take();
                if !identifier(name) || !used.insert(name.to_ascii_uppercase()) {
                    return Err(format!(
                        "PLCopen XML: invalid or duplicate variable '{name}'."
                    ));
                }
                names.push(name);
                if self.text() != "," {
                    break;
                }
                self.at += 1;
            }
            let address = if self.text().eq_ignore_ascii_case("AT") {
                self.at += 1;
                let start = self
                    .tokens
                    .get(self.at)
                    .ok_or("Missing address")?
                    .bytes
                    .start;
                while !self.text().is_empty() && self.text() != ":" {
                    self.at += 1;
                }
                let end = self
                    .tokens
                    .get(self.at)
                    .ok_or("Missing ':' after address")?
                    .bytes
                    .start;
                Some(self.source[start..end].trim())
            } else {
                None
            };
            self.expect(":")?;
            let kind = self.datatype(depth)?;
            let initial = self.initial()?;
            if section == "externalVars" && !initial.is_empty() {
                return Err("External declarations cannot have initial values.".into());
            }
            self.expect(";")?;
            for name in names {
                xml.push_str(&format!(
                    "<variable name=\"{}\"{}><type>{kind}</type>",
                    escape(name),
                    address.map_or(String::new(), |a| format!(" address=\"{}\"", escape(a)))
                ));
                xml.push_str(&initial);
                xml.push_str("</variable>");
            }
        }
        self.expect(end)?;
        xml.push_str(&format!("</{section}>"));
        Ok(xml)
    }
    fn global_name(&self) -> Result<String, String> {
        let end = self
            .tokens
            .get(self.at)
            .ok_or("Missing global declaration")?
            .bytes
            .start;
        for line in self.source[..end].lines().rev() {
            if line.trim() == "(* @procerion-end-source *)" {
                break;
            }
            if let Some(json) = line
                .trim()
                .strip_prefix("(* @procerion-source ")
                .and_then(|s| s.strip_suffix(" *)"))
            {
                let value: serde_json::Value =
                    serde_json::from_str(json).map_err(|e| e.to_string())?;
                let name = value["source"].as_str().ok_or("Missing GVL source name")?;
                crate::add_device::valid_name(name, &[]).map_err(str::to_owned)?;
                return Ok(name.into());
            }
        }
        Err(
            "PLCopen GVL export requires a named source-bundle boundary; no name will be guessed."
                .into(),
        )
    }
}

/// Export all POUs in the device-scoped source bundle; never omit unsupported objects.
pub fn export(source: &str, created: &str) -> Result<String, String> {
    export_inner(source, created, None)
}

/// Receives a validated graphical body from our exporter, never user XML.
pub(super) fn export_graphical(
    source: &str,
    created: &str,
    name: &str,
    body: &str,
) -> Result<String, String> {
    export_inner(source, created, Some((name, body))).map(|xml| xml.replacen(
        "Source interchange only. FBD/LD lowered to ST; no tasks, hardware or deployment configuration.",
        "Native graph and source dependencies. No tasks, hardware or deployment configuration.", 1))
}

fn latch_interface(native: &str, interface: &str) -> Result<String, String> {
    let ns = "http://www.plcopen.org/xml/tc6_0201";
    let graph = crate::plcopen_import::tree(&format!(
        "<wrapper xmlns=\"{ns}\" xmlns:xhtml=\"http://www.w3.org/1999/xhtml\">{native}</wrapper>"
    ))?;
    let declarations = crate::plcopen_import::tree(&format!(
        "<interface xmlns=\"{ns}\">{interface}</interface>"
    ))?;
    let mut added = String::new();
    let mut instances = BTreeSet::new();
    for block in graph
        .children
        .iter()
        .flat_map(|body| &body.children)
        .filter(|node| node.name == "block")
    {
        let kind = block.attr("typeName")?;
        if !kind.eq_ignore_ascii_case("SR")
            && !kind.eq_ignore_ascii_case("RS")
            && !kind.eq_ignore_ascii_case("R_TRIG")
            && !kind.eq_ignore_ascii_case("F_TRIG")
            && !kind.eq_ignore_ascii_case("TON")
            && !kind.eq_ignore_ascii_case("TOF")
            && !kind.eq_ignore_ascii_case("TP")
            && !kind.eq_ignore_ascii_case("CTU")
            && !kind.eq_ignore_ascii_case("CTD")
            && !kind.eq_ignore_ascii_case("CTUD")
        {
            continue;
        }
        let instance = block.attr("instanceName")?;
        if !identifier(instance) || !instances.insert(instance.to_ascii_uppercase()) {
            return Err("Invalid or shared native latch instance.".into());
        }
        let matches: Vec<_> = declarations
            .children
            .iter()
            .flat_map(|group| &group.children)
            .filter(|v| {
                v.name == "variable"
                    && v.attrs
                        .get("name")
                        .is_some_and(|name| name.eq_ignore_ascii_case(instance))
            })
            .collect();
        if matches.len() > 1 {
            return Err("Duplicate latch instance declaration.".into());
        }
        if let Some(variable) = matches.first() {
            let ty = variable.one("type")?;
            let compatible = ty.children.len() == 1
                && ty.children[0].name == "derived"
                && ty.children[0].attr("name")?.eq_ignore_ascii_case(kind)
                && variable.children.iter().all(|c| c.name == "type");
            let local = declarations.children.iter().any(|group| {
                group.name == "localVars"
                    && group.attrs.is_empty()
                    && group.children.iter().any(|v| std::ptr::eq(v, *variable))
            });
            if !compatible || !local {
                return Err(
                    "Generated latch instance conflicts with an existing declaration.".into(),
                );
            }
        } else {
            added.push_str(&format!(
                "<variable name=\"{}\"><type><derived name=\"{}\"/></type></variable>",
                escape(instance),
                escape(kind)
            ));
        }
    }
    if added.is_empty() {
        Ok(interface.into())
    } else {
        Ok(format!("{interface}<localVars>{added}</localVars>"))
    }
}

fn export_inner(
    source: &str,
    created: &str,
    graphical: Option<(&str, &str)>,
) -> Result<String, String> {
    if source.len() > 1_048_576
        || source.chars().any(|c| {
            (c < ' ' && !matches!(c, '\n' | '\r' | '\t')) || c == '\u{fffe}' || c == '\u{ffff}'
        })
    {
        return Err("PLCopen XML: source exceeds 1 MiB or contains invalid XML characters.".into());
    }
    let tokens = st_language::lex(source, st_language::Dialect::Portable);
    if tokens
        .iter()
        .any(|t| t.kind == st_language::Kind::Extension)
    {
        return Err("PLCopen XML: vendor-specific syntax is not supported.".into());
    }
    let tokens = tokens
        .into_iter()
        .filter(|t| {
            !matches!(
                t.kind,
                st_language::Kind::Whitespace | st_language::Kind::Comment
            )
        })
        .collect();
    let mut parser = Parser {
        source,
        tokens,
        at: 0,
    };
    let mut pous = String::new();
    let mut data_types = String::new();
    let mut globals = String::new();
    let mut global_names = BTreeSet::new();
    let mut used = BTreeSet::new();
    while !parser.text().is_empty() {
        if parser.text().eq_ignore_ascii_case("TYPE") {
            parser.at += 1;
            while !parser.text().eq_ignore_ascii_case("END_TYPE") {
                let name = parser.take();
                if !identifier(name) || !used.insert(name.to_ascii_uppercase()) {
                    return Err("Invalid or duplicate datatype name.".into());
                }
                parser.expect(":")?;
                let base = parser.datatype(0)?;
                let initial = parser.initial()?;
                if parser.text() == ";" {
                    parser.at += 1;
                } else if !parser.text().eq_ignore_ascii_case("END_TYPE") {
                    return Err("Expected datatype terminator.".into());
                }
                data_types.push_str(&format!(
                    "<dataType name=\"{}\"><baseType>{base}</baseType>{initial}</dataType>",
                    escape(name)
                ));
            }
            parser.expect("END_TYPE")?;
            continue;
        }
        if parser.text().eq_ignore_ascii_case("VAR_GLOBAL") {
            let name = parser.global_name()?;
            let key = name.to_ascii_uppercase();
            if !global_names.contains(&key) && !used.insert(key.clone()) {
                return Err("GVL name conflicts with another source object.".into());
            }
            global_names.insert(key);
            let section = parser.variables()?.replacen(
                "<globalVars",
                &format!("<globalVars name=\"{}\"", escape(&name)),
                1,
            );
            globals.push_str(&section);
            continue;
        }
        let (kind,end)=match parser.take().to_ascii_uppercase().as_str(){
            "PROGRAM"=>("program","END_PROGRAM"),"FUNCTION_BLOCK"=>("functionBlock","END_FUNCTION_BLOCK"),"FUNCTION"=>("function","END_FUNCTION"),
            _=>return Err("PLCopen XML export supports POUs, supported TYPE declarations and named GVL source sections. Configuration/runtime declarations are not exported.".into())
        };
        let name = parser.take();
        if !identifier(name) || !used.insert(name.to_ascii_uppercase()) {
            return Err(format!(
                "PLCopen XML: invalid or duplicate POU name '{name}'."
            ));
        }
        let mut interface = String::new();
        if kind == "function" {
            parser.expect(":")?;
            interface.push_str(&format!("<returnType>{}</returnType>", parser.datatype(0)?));
        }
        while parser.text().to_ascii_uppercase().starts_with("VAR") {
            interface.push_str(&parser.variables()?);
        }
        let start = parser
            .tokens
            .get(parser.at.saturating_sub(1))
            .ok_or("Missing POU header")?
            .bytes
            .end;
        while !parser.text().is_empty() && !parser.text().eq_ignore_ascii_case(end) {
            if [
                "PROGRAM",
                "FUNCTION",
                "FUNCTION_BLOCK",
                "TYPE",
                "VAR_GLOBAL",
            ]
            .contains(&parser.text().to_ascii_uppercase().as_str())
            {
                return Err("PLCopen XML: unexpected declaration inside POU body.".into());
            }
            parser.at += 1;
        }
        let finish = parser
            .tokens
            .get(parser.at)
            .ok_or("Missing POU body terminator")?
            .bytes
            .start;
        parser.expect(end)?;
        let body = &source[start..finish];
        let body = if let Some((target, native)) = graphical.filter(|(target, _)| *target == name) {
            // A chart may also be a function block; FBD and LD stay programs.
            if kind != "program" && !(kind == "functionBlock" && native.starts_with("<SFC>")) {
                return Err(format!("PLCopen XML: {target} must be a program."));
            }
            interface = latch_interface(native, &interface)?;
            native.to_owned()
        } else {
            format!("<ST><xhtml:p>{}</xhtml:p></ST>", escape(body))
        };
        pous.push_str(&format!("<pou name=\"{}\" pouType=\"{kind}\"><interface>{interface}</interface><body>{body}</body></pou>\n",escape(name)));
    }
    if pous.is_empty() && data_types.is_empty() && globals.is_empty() {
        return Err("PLCopen XML: no source objects to export.".into());
    }
    let configurations = if globals.is_empty() {
        "<configurations/>".into()
    } else {
        format!("<configurations><configuration name=\"ProcerionSourceGlobals\">{globals}</configuration></configurations>")
    };
    if graphical.is_some_and(|(_, native)| {
        native.contains("typeName=\"SR\"")
            || native.contains("typeName=\"RS\"")
            || native.contains("typeName=\"R_TRIG\"")
            || native.contains("typeName=\"F_TRIG\"")
            || native.contains("typeName=\"TON\"")
            || native.contains("typeName=\"TOF\"")
            || native.contains("typeName=\"TP\"")
            || native.contains("typeName=\"CTU\"")
            || native.contains("typeName=\"CTD\"")
            || native.contains("typeName=\"CTUD\"")
    }) && (used.contains("SR")
        || used.contains("RS")
        || used.contains("R_TRIG")
        || used.contains("F_TRIG")
        || used.contains("TON")
        || used.contains("TOF")
        || used.contains("TP")
        || used.contains("CTU")
        || used.contains("CTD")
        || used.contains("CTUD"))
    {
        return Err("Custom SR/RS definitions conflict with standard native latch export.".into());
    }
    if graphical.is_some_and(|(name, _)| !used.contains(&name.to_ascii_uppercase())) {
        return Err("PLCopen XML: native program is missing from source bundle.".into());
    }
    Ok(format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<project xmlns=\"http://www.plcopen.org/xml/tc6_0201\" xmlns:xhtml=\"http://www.w3.org/1999/xhtml\"><fileHeader companyName=\"Procerion\" productName=\"Procerion Logic Studio\" productVersion=\"{}\" creationDateTime=\"{}\" contentDescription=\"Source interchange only. FBD/LD lowered to ST; no tasks, hardware or deployment configuration.\"/><contentHeader name=\"Procerion source export\"><coordinateInfo><fbd><scaling x=\"1\" y=\"1\"/></fbd><ld><scaling x=\"1\" y=\"1\"/></ld><sfc><scaling x=\"1\" y=\"1\"/></sfc></coordinateInfo></contentHeader><types><dataTypes>{data_types}</dataTypes><pous>{pous}</pous></types><instances>{configurations}</instances></project>",env!("CARGO_PKG_VERSION"),escape(created)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interfaces_and_source_are_preserved() {
        let xml=export("FUNCTION Clamp : REAL VAR_INPUT X:REAL; END_VAR Clamp := X; END_FUNCTION PROGRAM Main VAR RETAIN A,B:INT:=-15; T:TON; END_VAR IF A < B THEN A := B; END_IF; END_PROGRAM","2026-11-09T12:00:00Z").unwrap();
        assert!(xml.contains("<returnType><REAL/></returnType><inputVars>"));
        assert!(xml.contains("<localVars retain=\"true\">"));
        assert_eq!(xml.matches("simpleValue value=\"-15\"").count(), 2);
        assert!(xml.contains("<derived name=\"TON\"/>"));
        assert!(xml.contains("IF A &lt; B THEN"));
    }
    #[test]
    fn unsupported_or_incomplete_content_never_silently_disappears() {
        for source in [
            "",
            "PROGRAM X VAR A:ARRAY[3..1] OF INT; END_VAR END_PROGRAM",
            "VAR_GLOBAL X:BOOL; END_VAR",
            "TYPE T:UNION END_UNION END_TYPE",
            "PROGRAM X",
            "PROGRAM X END_PROGRAM PROGRAM x END_PROGRAM",
            "PROGRAM X VAR A:INT END_VAR END_PROGRAM",
            "PROGRAM X\0END_PROGRAM",
        ] {
            assert!(export(source, "2026-11-09T12:00:00Z").is_err(), "{source}");
        }
    }
    #[test]
    fn strings_comments_and_physical_addresses() {
        let xml=export("PROGRAM Main VAR X AT %IX0.0:BOOL; S:STRING:='END_VAR; <&'; END_VAR (* END_PROGRAM *) S := 'END_PROGRAM'; END_PROGRAM","2026-11-09T12:00:00Z").unwrap();
        assert!(xml.contains("address=\"%IX0.0\""));
        assert!(xml.contains("&lt;&amp;"));
        assert!(xml.contains("S := &apos;END_PROGRAM&apos;;"));
        assert!(xml.contains("(* END_PROGRAM *)"));
        let directory =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("source.xml"), xml).unwrap();
    }
    #[test]
    fn graphical_source_uses_the_existing_compilers() {
        let mut document = crate::networks::Document::demo();
        document.networks.truncate(1);
        let fbd = crate::fbd_compile::with_declarations(&document, "Diagram", "").unwrap();
        let ld = crate::ladder::Document::default()
            .compile("Ladder", "VAR Enable,Lamp:BOOL; END_VAR")
            .unwrap();
        for (name, source) in [("fbd", fbd), ("ld", ld)] {
            let xml = export(&source, "2026-11-09T12:00:00Z").unwrap();
            assert!(xml.contains("<body><ST>"));
            let directory =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(directory.join(format!("{name}.xml")), xml).unwrap();
        }
    }
}
