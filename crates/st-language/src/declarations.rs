//! Conservative checks for obviously unfinished plain VAR declarations.
use crate::{
    structure::{Issue, IssueKind},
    Dialect, Kind, Token,
};
pub fn check(source: &str, dialect: Dialect) -> Vec<Issue> {
    let tokens = crate::lex(source, dialect);
    let mut statement: Vec<&Token> = Vec::new();
    let mut in_var = false;
    let mut structs = 0usize;
    let mut issues = Vec::new();
    for token in &tokens {
        if matches!(token.kind, Kind::Whitespace | Kind::Comment) {
            continue;
        }
        let text = &source[token.bytes.clone()];
        let keyword = text.to_ascii_uppercase();
        if token.kind == Kind::Keyword
            && matches!(
                keyword.as_str(),
                "VAR"
                    | "VAR_GLOBAL"
                    | "VAR_INPUT"
                    | "VAR_OUTPUT"
                    | "VAR_IN_OUT"
                    | "VAR_TEMP"
                    | "VAR_EXTERNAL"
            )
        {
            in_var = true;
            statement.clear();
            structs = 0;
            continue;
        }
        if !in_var {
            continue;
        }
        if token.kind == Kind::Keyword && (keyword == "STRUCT" || keyword == "UNION") {
            structs += 1;
        }
        if token.kind == Kind::Keyword && (keyword == "END_STRUCT" || keyword == "END_UNION") {
            structs = structs.saturating_sub(1);
        }
        let closing = token.kind == Kind::Keyword && keyword == "END_VAR";
        if (text == ";" && structs == 0) || closing {
            if let Some(first) = statement.iter().find(|t| t.kind == Kind::Identifier) {
                let text_of = |t: &&Token| &source[t.bytes.clone()];
                if !statement.iter().any(|t| {
                    text_of(t).eq_ignore_ascii_case("STRUCT")
                        || text_of(t).eq_ignore_ascii_case("UNION")
                }) {
                    if let Some(colon) = statement.iter().position(|t| text_of(t) == ":") {
                        let after = &statement[colon + 1..];
                        let message = if after.is_empty() || matches!(text_of(&after[0]), "=" | ":")
                        {
                            Some("Missing datatype after ':'")
                        } else if after.last().is_some_and(|t| text_of(t) == "=") {
                            Some("Missing initializer after ':='")
                        } else if closing {
                            Some("Missing ';' before END_VAR")
                        } else {
                            None
                        };
                        if let Some(message) = message {
                            issues.push(Issue {
                                range: source[..first.bytes.start].chars().count()
                                    ..source[..first.bytes.end].chars().count(),
                                line: source[..first.bytes.start]
                                    .bytes()
                                    .filter(|&b| b == b'\n')
                                    .count()
                                    + 1,
                                kind: IssueKind::Declaration(message),
                            });
                        }
                    }
                }
            }
            statement.clear();
            if closing {
                in_var = false;
            }
        } else {
            statement.push(token);
        }
        if issues.len() >= 200 {
            break;
        }
    }
    issues
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unfinished_global_declaration_points_to_name_not_end_var() {
        let source = "VAR_GLOBAL\r\n Enable:BOOL:=FALSE;\r\n Motor : \r\nEND_VAR";
        let issues = check(source, Dialect::Portable);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].line, 3);
        assert_eq!(
            issues[0].kind,
            IssueKind::Declaration("Missing datatype after ':'")
        );
        assert_eq!(
            source
                .chars()
                .skip(issues[0].range.start)
                .take(issues[0].range.len())
                .collect::<String>(),
            "Motor"
        );
    }
    #[test]
    fn missing_initializer_or_semicolon_and_valid_forms() {
        for (source, message) in [
            ("VAR A:BOOL:=; END_VAR", "Missing initializer after ':='"),
            ("VAR A:BOOL END_VAR", "Missing ';' before END_VAR"),
        ] {
            assert_eq!(
                check(source, Dialect::Portable)[0].kind,
                IssueKind::Declaration(message)
            );
        }
        assert!(check("VAR A,B:ARRAY[0..2] OF INT; S:STRING:='; END_VAR'; X:STRUCT Y:INT; END_STRUCT; END_VAR", Dialect::Portable).is_empty());
    }
}
