//! Source locations carried through the assembled ST and compiler log.
use serde::{Deserialize, Serialize};
#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct Diagnostic {
    pub source: String,
    pub object: Option<usize>,
    pub line: usize,
    pub column: usize,
    pub message: String,
    pub code_line: String,
}
pub use procerion_codegen::assembly::marker;
pub fn locate(source: &str, line: usize, column: usize, message: String) -> Diagnostic {
    let mut result = Diagnostic {
        source: "ST source".into(),
        object: None,
        line,
        column,
        message,
        code_line: String::new(),
    };
    let mut base = 0;
    for (index, text) in source.lines().enumerate().take(line) {
        if let Some(json) = text
            .strip_prefix("(* @procerion-source ")
            .and_then(|s| s.strip_suffix(" *)"))
        {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(json) {
                result.source = value["source"].as_str().unwrap_or("ST source").into();
                result.object = value["object"].as_u64().map(|n| n as usize);
                // A marker that resumes an object counts from the line it gives.
                let first = value["line"].as_u64().unwrap_or(1).max(1) as usize;
                base = (index + 1).saturating_sub(first - 1);
            }
        }
        result.code_line = text.into();
    }
    result.line = line.saturating_sub(base).max(1);
    result
}
/// `NOT` on an integer variable, for the build messages and the ST checks menu.
pub fn not_on_integer(name: &str, datatype: &str) -> String {
    crate::i18n::format(
        "NOT på heltallet {} ({}) er ikke tillatt i IEC 61131-3, og kompilatorene gir ulikt svar. Bruk BOOL, eller WORD for bitvis invers",
        &[name, datatype],
    )
}
/// An octal literal: removed in IEC 61131-3:2025, with the same value in hex when known.
pub(crate) fn octal_literal(text: &str, hex: Option<&str>) -> String {
    match hex {
        Some(hex) => crate::i18n::format(
            "Oktal literal {}: fjernet i IEC 61131-3:2025. Skriv {} i stedet.",
            &[text, hex],
        ),
        None => crate::i18n::format("Oktal literal {}: fjernet i IEC 61131-3:2025.", &[text]),
    }
}
/// Local hints do not gate compilation; the external parser remains authoritative.
pub fn local_structure(source: &str, dialect: st_language::Dialect) -> Vec<Diagnostic> {
    st_language::structure::check(source, dialect)
        .into_iter()
        .map(|issue| {
            use st_language::structure::IssueKind;
            let message = match issue.kind {
                IssueKind::Declaration(message) => crate::i18n::tr(message).to_owned(),
                IssueKind::MissingEnd(end) => crate::i18n::format("Mangler avslutning: {}", &[end]),
                IssueKind::UnexpectedEnd(end) => {
                    crate::i18n::format("Uventet avslutning: {}", &[end])
                }
                IssueKind::UnclosedComment => crate::i18n::tr("Uavsluttet blokk-kommentar").into(),
                IssueKind::UnclosedString => crate::i18n::tr("Uavsluttet tekststreng").into(),
                IssueKind::NotOnInteger { name, datatype } => not_on_integer(&name, &datatype),
                IssueKind::OctalLiteral { text, hex } => octal_literal(&text, hex.as_deref()),
            };
            let column = source
                .chars()
                .take(issue.range.start)
                .collect::<String>()
                .rsplit('\n')
                .next()
                .unwrap_or("")
                .chars()
                .count()
                + 1;
            locate(source, issue.line, column, message)
        })
        .collect()
}
pub fn preflight(source: &str) -> Vec<Diagnostic> {
    st_language::declarations::check(source, st_language::Dialect::Codesys)
        .into_iter()
        .map(|issue| {
            let message = match issue.kind {
                st_language::structure::IssueKind::Declaration(message) => crate::i18n::tr(message),
                _ => unreachable!(),
            };
            let column = source
                .chars()
                .take(issue.range.start)
                .collect::<String>()
                .rsplit('\n')
                .next()
                .unwrap_or("")
                .chars()
                .count()
                + 1;
            locate(source, issue.line, column, message.into())
        })
        .collect()
}
pub fn log(issues: &[Diagnostic]) -> String {
    let mut text = format!(
        "Pre-build validation failed: {} error(s). Compiler was not started.\n",
        issues.len()
    );
    for issue in issues {
        text.push_str(&format!(
            "{}:{}:{}: {}\n    {}\nPROCERION_DIAGNOSTIC {}\n",
            issue.source,
            issue.line,
            issue.column,
            issue.message,
            issue.code_line,
            serde_json::to_string(issue).unwrap()
        ));
    }
    text
}
pub fn range(source: &str, diagnostic: &Diagnostic) -> Option<std::ops::Range<usize>> {
    let line = source.lines().nth(diagnostic.line.checked_sub(1)?)?;
    if line.trim() != diagnostic.code_line.trim() {
        return None;
    }
    let start = if diagnostic.line == 1 {
        0
    } else {
        source
            .chars()
            .enumerate()
            .filter(|(_, c)| *c == '\n')
            .nth(diagnostic.line - 2)?
            .0
            + 1
    };
    let column = diagnostic
        .column
        .saturating_sub(1)
        .min(line.trim_end_matches('\r').chars().count());
    let offset = start + column;
    // Compiler columns and editor selections use characters; lexical spans use bytes.
    // Expand only an identifier beginning exactly at the reported position.
    let byte = source
        .char_indices()
        .nth(offset)
        .map_or(source.len(), |(byte, _)| byte);
    let end = st_language::lex(source, st_language::Dialect::Portable)
        .into_iter()
        .find(|token| token.bytes.start == byte && token.kind == st_language::Kind::Identifier)
        .map_or(offset, |token| offset + source[token.bytes].chars().count());
    Some(offset..end)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_structure_points_to_openers_with_unicode_and_crlf() {
        let source = "// m\u{00e5}ling\r\nPROGRAM Main\r\nVAR Flag:BOOL; END_VAR\r\nIF Flag THEN\r\nEND_PROGRAM";
        let issues = local_structure(source, st_language::Dialect::Portable);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].line, 4);
        assert_eq!(issues[0].column, 1);
        assert!(issues[0].message.contains("END_IF"));
        assert!(range(source, &issues[0]).is_some());
        assert!(preflight(source).is_empty());
    }
    #[test]
    fn local_structure_ignores_balanced_comments_and_strings_and_reports_unclosed_ones() {
        let source =
            "PROGRAM P VAR Text:STRING := 'END_IF'; END_VAR (* IF TRUE THEN *) END_PROGRAM";
        assert!(local_structure(source, st_language::Dialect::Portable).is_empty());
        assert!(
            local_structure("PROGRAM P\n(* unclosed", st_language::Dialect::Portable)
                .iter()
                .any(|issue| issue.line == 2 && issue.message.contains("comment"))
        );
        assert!(local_structure(
            "VAR\nText:STRING:='unclosed",
            st_language::Dialect::Portable
        )
        .iter()
        .any(|issue| issue.message.contains("string")));
    }
    #[test]
    fn not_on_an_integer_variable_is_a_local_hint_but_does_not_stop_the_build() {
        let source = "PROGRAM main\n    VAR\n        WAGOtest1 : INT;\n    END_VAR\n\n    WAGOtest1 := NOT WAGOtest1;\nEND_PROGRAM\n";
        let issues = local_structure(source, st_language::Dialect::Portable);
        assert_eq!(issues.len(), 1);
        assert_eq!((issues[0].line, issues[0].column), (6, 22));
        assert!(
            issues[0].message.contains("WAGOtest1 (INT)"),
            "{}",
            issues[0].message
        );
        assert!(preflight(source).is_empty());
    }

    #[test]
    fn navigation_selects_identifiers_without_selecting_comments_or_punctuation() {
        let source = "(* note *)\r\n  Motor_2 := TRUE;\r\n";
        let mut diagnostic = Diagnostic {
            source: "Main".into(),
            object: None,
            line: 2,
            column: 3,
            message: String::new(),
            code_line: "  Motor_2 := TRUE;".into(),
        };
        let selected = range(source, &diagnostic).unwrap();
        assert_eq!(
            source
                .chars()
                .skip(selected.start)
                .take(selected.len())
                .collect::<String>(),
            "Motor_2"
        );
        diagnostic.column = 11;
        assert!(range(source, &diagnostic).unwrap().is_empty());
        diagnostic.column = 4;
        assert!(range(source, &diagnostic).unwrap().is_empty());
        diagnostic.line = 1;
        diagnostic.column = 4;
        diagnostic.code_line = "(* note *)".into();
        assert!(range(source, &diagnostic).unwrap().is_empty());
        diagnostic.code_line = "changed".into();
        assert!(range(source, &diagnostic).is_none());
        let unicode = "(* \u{f8} *)\r\n\tM\u{e5}ling := 1;";
        diagnostic.line = 2;
        diagnostic.column = 2;
        diagnostic.code_line = "\tM\u{e5}ling := 1;".into();
        let selected = range(unicode, &diagnostic).unwrap();
        assert_eq!(
            unicode
                .chars()
                .skip(selected.start)
                .take(selected.len())
                .collect::<String>(),
            "M\u{e5}ling"
        );
    }
    #[test]
    fn maps_dependency_error_to_original_gvl_line() {
        let source = format!(
            "{}VAR_GLOBAL\n Enable:BOOL:=FALSE;\n Motor :\nEND_VAR\n{}PROGRAM P END_PROGRAM",
            marker("GVL", Some(2)),
            marker("Main", None)
        );
        let issues = preflight(&source);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].source, "GVL");
        assert_eq!(issues[0].object, Some(2));
        assert_eq!(issues[0].line, 3);
        assert_eq!(issues[0].column, 2);
        assert!(log(&issues).contains("GVL:3:2"));
        let original = "VAR_GLOBAL\n Enable:BOOL:=FALSE;\n Motor :\nEND_VAR";
        assert!(range(original, &issues[0]).is_some());
        assert!(range(&original.replace("Motor :", "Fixed:BOOL;"), &issues[0]).is_none());
        let escaped = marker("A*)B", Some(1));
        assert!(!escaped.contains("A*)B"));
        assert_eq!(
            locate(&format!("{escaped}X"), 2, 1, "error".into()).source,
            "A*)B"
        );
    }
}
