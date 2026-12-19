//! Conservative block/lexical checks, not syntax or type validation.
use crate::{lex, string_terminated, Dialect, Kind};
use std::ops::Range;
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IssueKind {
    MissingEnd(&'static str),
    UnexpectedEnd(&'static str),
    UnclosedComment,
    UnclosedString,
    Declaration(&'static str),
    /// `NOT` on a variable declared with an integer type.
    NotOnInteger {
        name: String,
        datatype: String,
    },
    /// An octal literal (`8#17`), removed in IEC 61131-3:2025. `hex` is the same value as
    /// `16#…`, when it fits in 64 bits.
    OctalLiteral {
        text: String,
        hex: Option<String>,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub range: Range<usize>,
    pub line: usize,
    pub kind: IssueKind,
}
pub fn expected(word: &str) -> Option<&'static str> {
    Some(match word {
        "PROGRAM" => "END_PROGRAM",
        "FUNCTION" => "END_FUNCTION",
        "FUNCTION_BLOCK" => "END_FUNCTION_BLOCK",
        "IF" => "END_IF",
        "CASE" => "END_CASE",
        "FOR" => "END_FOR",
        "WHILE" => "END_WHILE",
        "REPEAT" => "END_REPEAT",
        "TYPE" => "END_TYPE",
        "STRUCT" => "END_STRUCT",
        "UNION" => "END_UNION",
        "CONFIGURATION" => "END_CONFIGURATION",
        "RESOURCE" => "END_RESOURCE",
        "METHOD" => "END_METHOD",
        "PROPERTY" => "END_PROPERTY",
        "INTERFACE" => "END_INTERFACE",
        "CLASS" => "END_CLASS",
        "NAMESPACE" => "END_NAMESPACE",
        "VAR" | "VAR_INPUT" | "VAR_OUTPUT" | "VAR_IN_OUT" | "VAR_TEMP" | "VAR_GLOBAL"
        | "VAR_EXTERNAL" | "VAR_CONFIG" | "VAR_ACCESS" => "END_VAR",
        _ => return None,
    })
}
fn unclosed_comment(text: &str) -> bool {
    let mut depth = 0usize;
    let mut i = 0;
    while i + 1 < text.len() {
        match &text.as_bytes()[i..i + 2] {
            b"(*" => {
                depth += 1;
                i += 2;
            }
            b"*)" => {
                depth = depth.saturating_sub(1);
                i += 2;
            }
            _ => i += 1,
        }
    }
    depth != 0
}
pub fn check(source: &str, dialect: Dialect) -> Vec<Issue> {
    let mut stack: Vec<(Range<usize>, usize, &'static str)> = Vec::new();
    let mut issues = Vec::new();
    let mut position = 0;
    let mut line = 1;
    for token in lex(source, dialect) {
        let text = &source[token.bytes];
        let range = position..position + text.chars().count();
        let at_line = line;
        position = range.end;
        line += text.bytes().filter(|&b| b == b'\n').count();
        let lexical = match token.kind {
            Kind::Comment if text.starts_with("(*") && unclosed_comment(text) => {
                Some(IssueKind::UnclosedComment)
            }
            Kind::String if !string_terminated(text) => Some(IssueKind::UnclosedString),
            _ => None,
        };
        if let Some(kind) = lexical {
            issues.push(Issue {
                range,
                line: at_line,
                kind,
            });
            continue;
        }
        if token.kind != Kind::Keyword {
            continue;
        }
        let word = text.to_ascii_uppercase();
        if let Some(end) = expected(&word) {
            stack.push((range, at_line, end));
            continue;
        }
        let closing = [
            "END_PROGRAM",
            "END_FUNCTION",
            "END_FUNCTION_BLOCK",
            "END_IF",
            "END_CASE",
            "END_FOR",
            "END_WHILE",
            "END_REPEAT",
            "END_TYPE",
            "END_STRUCT",
            "END_UNION",
            "END_CONFIGURATION",
            "END_RESOURCE",
            "END_METHOD",
            "END_PROPERTY",
            "END_INTERFACE",
            "END_CLASS",
            "END_NAMESPACE",
            "END_VAR",
        ]
        .into_iter()
        .find(|end| *end == word);
        let Some(closing) = closing else {
            continue;
        };
        if let Some(index) = stack.iter().rposition(|(_, _, end)| *end == closing) {
            for (range, line, end) in stack.drain(index + 1..) {
                issues.push(Issue {
                    range,
                    line,
                    kind: IssueKind::MissingEnd(end),
                });
            }
            stack.pop();
        } else {
            issues.push(Issue {
                range,
                line: at_line,
                kind: IssueKind::UnexpectedEnd(closing),
            });
        }
    }
    for (range, line, end) in stack {
        issues.push(Issue {
            range,
            line,
            kind: IssueKind::MissingEnd(end),
        });
    }
    issues.sort_by_key(|issue| issue.range.start);
    issues.extend(crate::declarations::check(source, dialect));
    issues.extend(crate::operators::check(source, dialect));
    issues.sort_by_key(|i| i.range.start);
    issues.truncate(200);
    issues
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn valid_nested_blocks_ignore_comments_and_strings() {
        let source = "PROGRAM P VAR Text : STRING := 'END_IF'; END_VAR IF TRUE THEN (* END_VAR *) FOR I := 1 TO 3 DO END_FOR; ELSE WHILE FALSE DO END_WHILE; END_IF; REPEAT UNTIL TRUE END_REPEAT; END_PROGRAM";
        assert!(check(source, Dialect::Portable).is_empty());
    }
    #[test]
    fn a_class_is_a_block_that_ends_with_end_class() {
        let source = "CLASS Counter\nVAR n : INT; END_VAR\nMETHOD PUBLIC Inc\nn := n + 1;\nEND_METHOD\nEND_CLASS";
        assert!(check(source, Dialect::Portable).is_empty());
        let issues = check("CLASS Counter\nVAR n : INT; END_VAR\n", Dialect::Portable);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].kind, IssueKind::MissingEnd("END_CLASS"));
    }
    #[test]
    fn a_namespace_is_a_block_that_ends_with_end_namespace() {
        let source =
            "NAMESPACE Lib\nFUNCTION F : INT\nF := 1;\nEND_FUNCTION\nEND_NAMESPACE\nUSING Lib;\n";
        assert!(check(source, Dialect::Portable).is_empty());
        let issues = check(
            "NAMESPACE Lib\nFUNCTION F : INT\nEND_FUNCTION\n",
            Dialect::Portable,
        );
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].kind, IssueKind::MissingEnd("END_NAMESPACE"));
    }
    #[test]
    fn var_config_and_var_access_end_with_end_var() {
        let source = "CONFIGURATION C\nVAR_CONFIG R.I.x AT %IX0.0 : BOOL; END_VAR\nVAR_ACCESS a : R.I.x : BOOL READ_ONLY; END_VAR\nEND_CONFIGURATION";
        assert!(check(source, Dialect::Portable).is_empty());
    }
    #[test]
    fn missing_inner_end_does_not_consume_outer_closing() {
        let issues = check(
            "PROGRAM P\nVAR X:BOOL; END_VAR\nIF X THEN\nEND_PROGRAM",
            Dialect::Portable,
        );
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].kind, IssueKind::MissingEnd("END_IF"));
        assert_eq!(issues[0].line, 3);
        assert_eq!(
            check("END_VAR", Dialect::Portable)[0].kind,
            IssueKind::UnexpectedEnd("END_VAR")
        );
    }
    #[test]
    fn unfinished_lexical_tokens_and_unicode_positions_are_reported() {
        let source = "// øæ\r\nPROGRAM P\r\n(* outer (* inner *)";
        let issues = check(source, Dialect::Portable);
        assert!(issues
            .iter()
            .any(|i| i.kind == IssueKind::UnclosedComment && i.line == 3));
        let opening = &issues[0];
        assert_eq!(
            source
                .chars()
                .skip(opening.range.start)
                .take(opening.range.len())
                .collect::<String>(),
            "PROGRAM"
        );
        assert!(check("'text$'", Dialect::Portable)
            .iter()
            .any(|i| i.kind == IssueKind::UnclosedString));
        assert!(check("'text$''", Dialect::Portable).is_empty());
    }
}
