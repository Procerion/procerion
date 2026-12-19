//! Conservative, semantic-backed rename of plain local PROGRAM variables.
use crate::{
    build_diagnostics,
    semantic::{Report, Symbol},
};
use std::collections::BTreeSet;
pub struct Plan {
    pub text: String,
    pub lines: Vec<(usize, String, String)>,
    pub selection: std::ops::Range<usize>,
}
pub fn identifier_exists(source: &str, name: &str) -> bool {
    st_language::lex(source, st_language::Dialect::Codesys)
        .iter()
        .any(|token| {
            token.kind == st_language::Kind::Identifier
                && source[token.bytes.clone()].eq_ignore_ascii_case(name)
        })
}
pub fn prepare(source: &str, report: &Report, symbol: &Symbol, name: &str) -> Result<Plan, String> {
    if report.total > 200
        || report.definitions.len() >= 2000
        || report.symbols.len() >= 1000
        || report
            .diagnostics
            .iter()
            .any(|finding| finding.severity == "error")
    {
        return Err("Rename requires a complete, error-free analysis.".into());
    }
    if symbol.kind != "variable"
        || symbol.external
        || symbol.member_location.is_some()
        || !crate::task::program_name(source)
            .is_some_and(|program| program.eq_ignore_ascii_case(&symbol.scope))
        || !matches!(
            symbol.datatype.as_str(),
            "BOOL"
                | "SINT"
                | "USINT"
                | "INT"
                | "UINT"
                | "DINT"
                | "UDINT"
                | "LINT"
                | "ULINT"
                | "BYTE"
                | "WORD"
                | "DWORD"
                | "LWORD"
                | "REAL"
                | "LREAL"
                | "STRING"
                | "WSTRING"
                | "TIME"
        )
    {
        return Err("Only plain local variables in a PROGRAM are supported.".into());
    }
    if name.len() > 64
        || name.trim() != name
        || crate::add_device::valid_name(name, &[]).is_err()
        || !matches!(st_language::lex(name, st_language::Dialect::Codesys).as_slice(), [token] if token.kind == st_language::Kind::Identifier)
    {
        return Err("Use a non-keyword identifier of 1-64 ASCII characters.".into());
    }
    if identifier_exists(source, name) {
        return Err("The new name already occurs in this program.".into());
    }
    let declaration = build_diagnostics::range(source, &symbol.location)
        .ok_or("Declaration no longer matches source.")?;
    let mut starts = BTreeSet::from([declaration.start]);
    for usage in report.references(symbol) {
        if usage.object != symbol.location.object || !usage.kind.is_empty() {
            return Err("Cross-object or member references are not supported.".into());
        }
        let issue = build_diagnostics::Diagnostic {
            source: symbol.location.source.clone(),
            object: usage.object,
            line: usage.line,
            column: usage.column,
            message: String::new(),
            code_line: source
                .lines()
                .nth(usage.line.saturating_sub(1))
                .ok_or("Invalid reference line.")?
                .into(),
        };
        starts.insert(
            build_diagnostics::range(source, &issue)
                .ok_or("Reference no longer matches source.")?
                .start,
        );
    }
    let mut position = 0;
    let mut plain_var = false;
    let mut local = false;
    let mut edits = Vec::new();
    let mut programs = 0;
    for token in st_language::lex(source, st_language::Dialect::Codesys) {
        let text = &source[token.bytes.clone()];
        let start = position;
        position += text.chars().count();
        if token.kind == st_language::Kind::Keyword {
            match text.to_ascii_uppercase().as_str() {
                "PROGRAM" => programs += 1,
                "FUNCTION" | "FUNCTION_BLOCK" | "TYPE" | "CONFIGURATION" => {
                    return Err("Use a source containing one PROGRAM only.".into())
                }
                "VAR" => plain_var = true,
                word if word.starts_with("VAR_") || word == "END_VAR" => plain_var = false,
                _ => {}
            }
        }
        if start == declaration.start {
            local = plain_var;
        }
        if token.kind == st_language::Kind::Identifier && text.eq_ignore_ascii_case(&symbol.name) {
            if !starts.remove(&start) {
                return Err(
                    "Some occurrences cannot be resolved safely by the semantic model.".into(),
                );
            }
            edits.push(token.bytes);
        }
    }
    if programs != 1 || !local || !starts.is_empty() || edits.is_empty() {
        return Err(
            "The declaration or reference set is incomplete; rename was not prepared.".into(),
        );
    }
    let mut text = source.to_owned();
    for range in edits.iter().rev() {
        text.replace_range(range.clone(), name);
    }
    let lines = source
        .lines()
        .zip(text.lines())
        .enumerate()
        .filter(|(_, (old, new))| old != new)
        .map(|(index, (old, new))| (index + 1, old.into(), new.into()))
        .collect();
    let byte = edits[0].start;
    let start = source[..byte].chars().count();
    Ok(Plan {
        text,
        lines,
        selection: start..start + name.chars().count(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const SOURCE: &str = "PROGRAM P\r\nVAR\r\n Flag : BOOL;\r\n Text : STRING := 'Flag';\r\nEND_VAR\r\n Flag := NOT flag;\r\n// Flag\r\nEND_PROGRAM\r\n";
    fn fixture() -> (Report, Symbol) {
        let declaration = serde_json::json!({"source":"Demo","object":null,"line":3,"column":2,"message":"declaration","code_line":" Flag : BOOL;"});
        let symbol: Symbol = serde_json::from_value(serde_json::json!({"name":"FLAG","kind":"variable","scope":"P","datatype":"BOOL","location":declaration})).unwrap();
        let report = serde_json::from_value(serde_json::json!({"engine":"test","diagnostics":[],"total":0,
            "definitions":[
                {"name":"FLAG","object":null,"line":6,"column":2,"end_column":6,"target":declaration},
                {"name":"FLAG","object":null,"line":6,"column":14,"end_column":18,"target":declaration}
            ]})).unwrap();
        (report, symbol)
    }
    #[test]
    fn rename_changes_only_semantically_resolved_identifiers_and_keeps_crlf() {
        let (report, symbol) = fixture();
        let plan = prepare(SOURCE, &report, &symbol, "Enabled").unwrap();
        assert!(plan.text.contains(" Enabled : BOOL;"));
        assert!(plan.text.contains(" Enabled := NOT Enabled;"));
        assert!(plan.text.contains("STRING := 'Flag'"));
        assert!(plan.text.contains("// Flag\r\n"));
        assert_eq!(
            plan.text.matches("\r\n").count(),
            SOURCE.matches("\r\n").count()
        );
        assert_eq!(plan.lines.len(), 2);
    }
    #[test]
    fn rename_rejects_keywords_collisions_and_unresolved_or_partial_references() {
        let (mut report, symbol) = fixture();
        assert!(prepare(SOURCE, &report, &symbol, "IF").is_err());
        assert!(prepare(SOURCE, &report, &symbol, "Text").is_err());
        report.definitions.pop();
        assert!(prepare(SOURCE, &report, &symbol, "Enabled").is_err());
        report.total = 201;
        assert!(prepare(SOURCE, &report, &symbol, "Enabled").is_err());
    }
    #[test]
    #[ignore = "requires installed semantic service and PROCERION_TEST_ROOT; run in isolation"]
    fn real_semantic_model_can_prepare_a_local_rename() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let mut client = crate::semantic::Client::default();
        client.request(
            format!("{}{}", build_diagnostics::marker("Demo", None), SOURCE),
            &eframe::egui::Context::default(),
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while client.busy && std::time::Instant::now() < deadline {
            client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        std::env::set_current_dir(previous).unwrap();
        assert!(!client.busy);
        let report = client.result.as_ref().unwrap().as_ref().unwrap();
        let symbol = report
            .symbols
            .iter()
            .find(|symbol| symbol.name == "FLAG")
            .unwrap();
        let plan = prepare(SOURCE, report, symbol, "Enabled").unwrap();
        assert!(plan.text.contains("Enabled := NOT Enabled;"));
        client.request(
            format!("{}{}", build_diagnostics::marker("Demo", None), plan.text),
            &eframe::egui::Context::default(),
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while client.busy && std::time::Instant::now() < deadline {
            client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!client.busy);
        let report = client.result.as_ref().unwrap().as_ref().unwrap();
        assert!(!report
            .diagnostics
            .iter()
            .any(|finding| finding.severity == "error"));
        assert!(report.symbols.iter().any(|symbol| symbol.name == "ENABLED"));
    }
}
