//! Conservative operator checks on simple local variables.
use crate::{
    structure::{Issue, IssueKind},
    Dialect, Kind,
};

/// Signed and unsigned integers. IEC 61131-3 defines NOT for BOOL and the bit strings (BYTE,
/// WORD, ...) only, and compilers disagree on integers: CODESYS inverts the bits (0 -> -1),
/// STruC++ negates logically (0 -> 1).
const INTEGERS: [&str; 8] = [
    "SINT", "INT", "DINT", "LINT", "USINT", "UINT", "UDINT", "ULINT",
];

/// Octal literals (`8#17`, `INT#8#17`): IEC 61131-3:2025 removed them, though compilers still
/// take them.
fn octal(source: &str, tokens: &[crate::Token]) -> Vec<Issue> {
    let mut issues = Vec::new();
    for token in tokens.iter().filter(|t| t.kind == Kind::Number) {
        let text = &source[token.bytes.clone()];
        let mut parts = text.rsplit('#');
        let (Some(digits), Some(base)) = (parts.next(), parts.next()) else {
            continue;
        };
        if base != "8"
            || digits.is_empty()
            || !digits.bytes().all(|b| matches!(b, b'0'..=b'7' | b'_'))
        {
            continue;
        }
        let hex = u64::from_str_radix(&digits.replace('_', ""), 8)
            .ok()
            .map(|value| format!("{}16#{value:X}", &text[..text.len() - digits.len() - 2]));
        issues.push(Issue {
            range: source[..token.bytes.start].chars().count()
                ..source[..token.bytes.end].chars().count(),
            line: source[..token.bytes.start]
                .bytes()
                .filter(|&b| b == b'\n')
                .count()
                + 1,
            kind: IssueKind::OctalLiteral {
                text: text.into(),
                hex,
            },
        });
        if issues.len() >= 200 {
            break;
        }
    }
    issues
}

/// `NOT name` where `name` is a local variable declared with an integer type. Member access,
/// indexing and calls after the name are skipped, since their type is not known here. Also
/// octal literals.
pub fn check(source: &str, dialect: Dialect) -> Vec<Issue> {
    let tokens = crate::lex(source, dialect);
    let mut issues = octal(source, &tokens);
    let significant: Vec<_> = tokens
        .iter()
        .filter(|t| !matches!(t.kind, Kind::Comment | Kind::Whitespace))
        .collect();
    let text = |i: usize| &source[significant[i].bytes.clone()];
    for i in 0..significant.len().saturating_sub(1) {
        if significant[i].kind != Kind::Keyword || !text(i).eq_ignore_ascii_case("NOT") {
            continue;
        }
        let operand = significant[i + 1];
        if operand.kind != Kind::Identifier
            || significant
                .get(i + 2)
                .is_some_and(|_| matches!(text(i + 2), "." | "[" | "(" | "^"))
        {
            continue;
        }
        let name = text(i + 1);
        let Some(datatype) = crate::local_declarations(source, &tokens, operand.bytes.start)
            .into_iter()
            .find(|d| source[d.bytes.clone()].eq_ignore_ascii_case(name))
            .map(|d| d.detail.trim().to_ascii_uppercase())
        else {
            continue;
        };
        if !INTEGERS.contains(&datatype.as_str()) {
            continue;
        }
        issues.push(Issue {
            range: source[..operand.bytes.start].chars().count()
                ..source[..operand.bytes.end].chars().count(),
            line: source[..operand.bytes.start]
                .bytes()
                .filter(|&b| b == b'\n')
                .count()
                + 1,
            kind: IssueKind::NotOnInteger {
                name: name.into(),
                datatype,
            },
        });
        if issues.len() >= 200 {
            break;
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(source: &str) -> Vec<(String, String)> {
        check(source, Dialect::Portable)
            .into_iter()
            .map(|issue| match issue.kind {
                IssueKind::NotOnInteger { name, datatype } => (name, datatype),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn octal_literals_are_reported_with_the_hex_spelling() {
        let source = "PROGRAM Main\nVAR\n    A : INT := 8#17;\n    B : WORD;\nEND_VAR\nB := WORD#8#7_7;\nA := 16#8 + 2#1000 + 8;\nEND_PROGRAM\n";
        let found: Vec<_> = check(source, Dialect::Portable)
            .into_iter()
            .map(|issue| match issue.kind {
                IssueKind::OctalLiteral { text, hex } => (issue.line, text, hex),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            found,
            [
                (3, "8#17".to_string(), Some("16#F".to_string())),
                (6, "WORD#8#7_7".to_string(), Some("WORD#16#3F".to_string())),
            ]
        );
    }

    #[test]
    fn not_on_a_local_integer_is_reported_at_the_operand() {
        let source = "PROGRAM Main\nVAR\n    Test1 : INT;\n    Flag : BOOL;\n    Bits : WORD;\nEND_VAR\nTest1 := NOT Test1;\nFlag := NOT Flag;\nBits := NOT Bits;\nEND_PROGRAM\n";
        assert_eq!(found(source), [("Test1".into(), "INT".into())]);
        let issue = &check(source, Dialect::Portable)[0];
        assert_eq!(issue.line, 7);
        assert_eq!(
            source
                .chars()
                .skip(issue.range.start)
                .take(issue.range.len())
                .collect::<String>(),
            "Test1"
        );
    }

    #[test]
    fn every_integer_type_and_any_case_is_reported() {
        for datatype in INTEGERS {
            let source = format!(
                "PROGRAM P VAR n : {} := 0; END_VAR n := not N; END_PROGRAM",
                datatype.to_lowercase()
            );
            assert_eq!(
                found(&source),
                [("N".into(), datatype.into())],
                "{datatype}"
            );
        }
    }

    #[test]
    fn unknown_or_other_scope_operands_are_left_alone() {
        // Member access, indexing, calls, literals and names declared in another POU.
        let source = "PROGRAM Other VAR Leak : INT; END_VAR END_PROGRAM\nPROGRAM Main VAR Fb : TON; Arr : ARRAY[0..1] OF INT; Run : BOOL; END_VAR\nRun := NOT Fb.Q; Run := NOT Arr[0] = 1; Run := NOT Check(1); Run := NOT Leak; Run := NOT 1; (* NOT Leak *)\nEND_PROGRAM";
        assert!(found(source).is_empty());
    }
}
