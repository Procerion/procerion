//! Conservative leading-whitespace edits with a non-whitespace token invariant.
use st_language::{Dialect, Kind};

fn significant(text: &str, dialect: Dialect) -> Vec<(Kind, String)> {
    st_language::lex(text, dialect)
        .into_iter()
        .filter(|token| token.kind != Kind::Whitespace)
        .map(|token| (token.kind, text[token.bytes].to_owned()))
        .collect()
}

pub fn edit_lines(
    source: &str,
    dialect: Dialect,
    selection: std::ops::Range<usize>,
) -> Result<String, &'static str> {
    let start = st_language::char_to_byte(source, selection.start.min(selection.end));
    let end = st_language::char_to_byte(source, selection.start.max(selection.end));
    if start == end {
        return Err("Select ST lines before reindenting the selection.");
    }
    let first = source[..start]
        .bytes()
        .filter(|byte| *byte == b'\n')
        .count();
    let last = source[..end].bytes().filter(|byte| *byte == b'\n').count()
        - usize::from(source.as_bytes().get(end - 1) == Some(&b'\n'));
    let formatted = edit(source, dialect)?;
    let original_lines: Vec<_> = source.split_inclusive('\n').collect();
    let formatted_lines: Vec<_> = formatted.split_inclusive('\n').collect();
    if original_lines.len() != formatted_lines.len() {
        return Err("Reindentation changed the line structure.");
    }
    let output: String = original_lines
        .iter()
        .zip(formatted_lines)
        .enumerate()
        .map(|(index, (original, formatted))| {
            if first <= index && index <= last {
                formatted
            } else {
                *original
            }
        })
        .collect();
    if output.len() > 1_000_000 {
        return Err("Reindented source exceeds the 1 MB editor limit.");
    }
    if significant(source, dialect) != significant(&output, dialect) {
        return Err("Reindentation was cancelled: token text changed.");
    }
    Ok(output)
}

pub(crate) fn case_label(source: &str, tokens: &[&st_language::Token]) -> bool {
    let Some(colon) = tokens.iter().position(|token| {
        &source[token.bytes.clone()] == ":"
            || (token.kind == Kind::Number && source[token.bytes.clone()].ends_with(':'))
    }) else {
        return false;
    };
    let embedded = tokens[colon].kind == Kind::Number;
    if (colon == 0 && !embedded)
        || tokens
            .get(colon + 1)
            .is_some_and(|token| &source[token.bytes.clone()] == "=")
    {
        return false;
    }
    tokens[..colon + usize::from(embedded)].iter().all(|token| {
        matches!(token.kind, Kind::Identifier | Kind::Number | Kind::Type)
            || (token.kind == Kind::Operator
                && matches!(&source[token.bytes.clone()], "," | "." | "-" | "+" | "#"))
    })
}

pub fn cursor(before: &str, after: &str, position: usize) -> usize {
    let byte = st_language::char_to_byte(before, position);
    let line = before[..byte].bytes().filter(|b| *b == b'\n').count();
    let start = before[..byte].rfind('\n').map_or(0, |index| index + 1);
    let column = before[start..byte].chars().count();
    let old_line = before[start..].split('\n').next().unwrap_or("");
    let new_line = after.split('\n').nth(line).unwrap_or("");
    let old_indent = old_line
        .chars()
        .take_while(|c| matches!(c, ' ' | '\t'))
        .count();
    let new_indent = new_line
        .chars()
        .take_while(|c| matches!(c, ' ' | '\t'))
        .count();
    let column = if column < old_indent {
        column.min(new_indent)
    } else {
        new_indent + column - old_indent
    };
    after
        .split_inclusive('\n')
        .take(line)
        .map(|line| line.chars().count())
        .sum::<usize>()
        + column.min(new_line.chars().count())
}

pub fn edit(source: &str, dialect: Dialect) -> Result<String, &'static str> {
    if source.len() > 1_000_000 {
        return Err("ST source exceeds the 1 MB editor limit.");
    }
    // Warnings (NOT on an integer, octal literals) do not stop reindenting.
    if st_language::structure::check(source, dialect)
        .iter()
        .any(|issue| {
            !matches!(
                issue.kind,
                st_language::structure::IssueKind::NotOnInteger { .. }
                    | st_language::structure::IssueKind::OctalLiteral { .. }
            )
        })
    {
        return Err("Resolve ST structure/declaration issues before reindenting.");
    }
    let tokens = st_language::lex(source, dialect);
    let mut stack: Vec<(&str, usize)> = Vec::new();
    let mut output = String::with_capacity(source.len());
    let mut start = 0;
    for line in source.split_inclusive('\n') {
        let end = start + line.len();
        let first_token = tokens.partition_point(|token| token.bytes.start < start);
        let last_token = tokens.partition_point(|token| token.bytes.start < end);
        let on_line: Vec<_> = tokens[first_token..last_token]
            .iter()
            .filter(|token| token.kind != Kind::Whitespace && token.kind != Kind::Comment)
            .collect();
        let protected = first_token
            .checked_sub(1)
            .and_then(|index| tokens.get(index))
            .is_some_and(|token| {
                matches!(token.kind, Kind::Comment | Kind::String)
                    && token.bytes.start < start
                    && start < token.bytes.end
            });
        let depth: usize = stack.iter().map(|(_, weight)| weight).sum();
        let first = on_line
            .first()
            .filter(|token| token.kind == Kind::Keyword)
            .map(|token| source[token.bytes.clone()].to_uppercase())
            .unwrap_or_default();
        let closing = stack.last().is_some_and(|(close, _)| *close == first);
        let case_branch = stack.last().is_some_and(|(close, _)| *close == "END_CASE")
            && (case_label(source, &on_line) || first == "ELSE");
        let branch = matches!(first.as_str(), "ELSE" | "ELSIF" | "UNTIL");
        let dedent = if closing {
            stack.last().map_or(0, |(_, weight)| *weight)
        } else if case_branch {
            stack
                .last()
                .map_or(0, |(_, weight)| weight.saturating_sub(1))
        } else if branch {
            1
        } else {
            0
        };
        let body = line.trim_start_matches([' ', '\t']);
        if protected || body.trim().is_empty() {
            output.push_str(line);
        } else {
            if depth > 256 || output.len() + body.len() + depth * 4 > 1_000_000 {
                return Err("Reindented source exceeds nesting or size limits.");
            }
            output.push_str(&"    ".repeat(depth.saturating_sub(dedent)));
            output.push_str(body);
        }
        if case_branch {
            if let Some((_, weight)) = stack.last_mut() {
                *weight = 2;
            }
        }
        for (index, token) in on_line.iter().enumerate() {
            if token.kind != Kind::Keyword {
                continue;
            }
            let word = source[token.bytes.clone()].to_uppercase();
            let open = match word.as_str() {
                "PROGRAM" => Some(("END_PROGRAM", 0)),
                "FUNCTION" => Some(("END_FUNCTION", 0)),
                "FUNCTION_BLOCK" => Some(("END_FUNCTION_BLOCK", 0)),
                "VAR" | "VAR_INPUT" | "VAR_OUTPUT" | "VAR_IN_OUT" | "VAR_TEMP" | "VAR_GLOBAL"
                | "VAR_EXTERNAL" => Some(("END_VAR", 1)),
                "IF" => Some(("END_IF", 1)),
                "CASE" => Some(("END_CASE", 1)),
                "FOR" => Some(("END_FOR", 1)),
                "WHILE" => Some(("END_WHILE", 1)),
                "REPEAT" => Some(("END_REPEAT", 1)),
                "TYPE" => Some(("END_TYPE", 1)),
                "STRUCT" => Some(("END_STRUCT", 1)),
                "CONFIGURATION" => Some(("END_CONFIGURATION", 1)),
                "RESOURCE" => Some(("END_RESOURCE", 1)),
                _ => None,
            };
            if let Some(frame) = open {
                stack.push(frame);
            } else if word == "OF"
                && stack.last().is_some_and(|(close, _)| *close == "END_CASE")
                && case_label(source, &on_line[index + 1..])
            {
                if let Some((_, weight)) = stack.last_mut() {
                    *weight = 2;
                }
            } else if stack.last().is_some_and(|(close, _)| *close == word) {
                stack.pop();
            }
        }
        start = end;
    }
    if output.len() > 1_000_000 {
        return Err("Reindented source exceeds the 1 MB editor limit.");
    }
    if significant(source, dialect) != significant(&output, dialect) {
        return Err("Reindentation was cancelled: token text changed.");
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selected_lines_use_case_context_without_changing_surrounding_lines() {
        let source = "  PROGRAM Main\r\n VAR X:INT; END_VAR\r\n CASE X OF\r\n0:\r\nX:=1;\r\n ELSE\r\nX:=2;\r\n END_CASE;\r\n END_PROGRAM\r\n";
        let start = source[..source.find("0:").unwrap()].chars().count();
        let end = source[..source.find(" ELSE").unwrap()].chars().count();
        let formatted = edit_lines(source, Dialect::Portable, start..end).unwrap();
        assert_eq!(
            formatted,
            source.replace("0:\r\nX:=1;", "    0:\r\n        X:=1;")
        );
        assert_eq!(
            edit_lines(&formatted, Dialect::Portable, start..end + 12).unwrap(),
            formatted
        );
        assert!(edit_lines(source, Dialect::Portable, 0..0).is_err());
        assert!(edit_lines(source, Dialect::Portable, usize::MAX..usize::MAX).is_err());
    }
    #[test]
    fn partial_unicode_line_selection_and_protected_comments_are_preserved() {
        let source = "PROGRAM Main\nVAR M\u{e5}ling:INT; END_VAR\nIF TRUE THEN\nM\u{e5}ling:=1;\n(* protected\n  layout\n*)\nEND_IF;\nEND_PROGRAM";
        let byte = source.rfind("M\u{e5}ling").unwrap();
        let start = source[..byte].chars().count();
        let formatted = edit_lines(source, Dialect::Portable, start + 1..start + 3).unwrap();
        assert_eq!(
            formatted,
            source.replace("\nM\u{e5}ling:=1;", "\n    M\u{e5}ling:=1;")
        );
        let start = source[..source.find("  layout").unwrap()].chars().count();
        assert_eq!(
            edit_lines(source, Dialect::Portable, start..start + 5).unwrap(),
            source
        );
    }

    #[test]
    fn case_labels_ranges_nested_blocks_and_else_reindent_idempotently() {
        let source = "PROGRAM Main\nVAR X:INT; END_VAR\nCASE X OF\n0, 1:\nX:=2;\n2..4:\nIF TRUE THEN\nCASE X OF\n0: X:=1;\nELSE\nX:=0;\nEND_CASE;\nEND_IF;\nELSE\nX:=1;\nEND_CASE;\nEND_PROGRAM";
        let expected = "PROGRAM Main\nVAR X:INT; END_VAR\nCASE X OF\n    0, 1:\n        X:=2;\n    2..4:\n        IF TRUE THEN\n            CASE X OF\n                0: X:=1;\n                ELSE\n                    X:=0;\n            END_CASE;\n        END_IF;\n    ELSE\n        X:=1;\nEND_CASE;\nEND_PROGRAM";
        let formatted = edit(source, Dialect::Portable).unwrap();
        assert_eq!(formatted, expected);
        assert_eq!(edit(&formatted, Dialect::Portable).unwrap(), formatted);
    }
    #[test]
    fn case_inline_first_arm_and_enum_labels_preserve_named_assignments() {
        let source = "PROGRAM Main\nVAR X:INT; END_VAR\nCASE X OF 0:\nCall(IN := X);\nState#Running:\nX:=1;\nEND_CASE;\nEND_PROGRAM";
        let formatted = edit(source, Dialect::Portable).unwrap();
        assert!(formatted.contains("CASE X OF 0:\n        Call(IN := X);"));
        assert!(formatted.contains("\n    State#Running:\n        X:=1;"));
        assert_eq!(edit(&formatted, Dialect::Portable).unwrap(), formatted);
    }

    #[test]
    fn cursor_tracks_same_code_character_across_changed_indentation() {
        let source = "PROGRAM Main\r\nVAR M\u{e5}ling:INT; END_VAR\r\nIF TRUE THEN\r\nM\u{e5}ling:=1;\r\nEND_IF;\r\nEND_PROGRAM\r\n";
        let after = edit(source, Dialect::Portable).unwrap();
        let byte = source.rfind("M\u{e5}ling").unwrap();
        let position = source[..byte].chars().count() + 2;
        let mapped = cursor(source, &after, position);
        assert_eq!(after.chars().nth(mapped), source.chars().nth(position));
        assert_eq!(mapped, position + 4);
        assert_eq!(
            cursor(source, &after, source.chars().count()),
            after.chars().count()
        );
    }

    #[test]
    fn nested_blocks_reindent_without_rewriting_content_and_are_idempotent() {
        let source = "PROGRAM Main\r\n VAR\r\n Value:INT;\r\n END_VAR\r\n IF Value > 0 THEN\r\nValue:=Value-1;\r\n ELSE\r\nValue:=2;\r\n END_IF;\r\nEND_PROGRAM";
        let formatted = edit(source, Dialect::Portable).unwrap();
        assert_eq!(formatted, "PROGRAM Main\r\nVAR\r\n    Value:INT;\r\nEND_VAR\r\nIF Value > 0 THEN\r\n    Value:=Value-1;\r\nELSE\r\n    Value:=2;\r\nEND_IF;\r\nEND_PROGRAM");
        assert_eq!(edit(&formatted, Dialect::Portable).unwrap(), formatted);
    }
    #[test]
    fn multiline_comment_and_string_contents_are_preserved() {
        let source = "PROGRAM Main\nVAR Text:STRING; END_VAR\nIF TRUE THEN\n(* line\n  literal indentation\n*)\nText:='IF END_VAR';\nEND_IF;\nEND_PROGRAM\n";
        let formatted = edit(source, Dialect::Portable).unwrap();
        assert!(
            formatted.contains("    (* line\n  literal indentation\n*)\n    Text:='IF END_VAR';")
        );
        assert!(edit("PROGRAM Main\nIF TRUE THEN\nEND_PROGRAM", Dialect::Portable).is_err());
        assert!(edit(
            "PROGRAM Main CASE 1 OF 1: ; END_CASE; END_PROGRAM",
            Dialect::Portable
        )
        .is_ok());
        let deeply_nested = format!(
            "PROGRAM Main\n{}{}END_PROGRAM",
            "IF TRUE THEN\n".repeat(258),
            "END_IF;\n".repeat(258)
        );
        assert!(edit(&deeply_nested, Dialect::Portable).is_err());
    }
}
