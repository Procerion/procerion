//! Insert a newline with conservative ST indentation; never generate block endings.
use st_language::{Dialect, Kind};
fn continuation(
    source: &str,
    byte: usize,
    tokens: &[st_language::Token],
    newline: &str,
) -> Option<(String, usize)> {
    let mut stack = Vec::new();
    for token in tokens.iter().filter(|token| {
        token.bytes.start < byte && !matches!(token.kind, Kind::Comment | Kind::String)
    }) {
        for (offset, character) in source[token.bytes.clone()].char_indices() {
            let at = token.bytes.start + offset;
            if at >= byte {
                break;
            }
            match character {
                '(' | '[' => stack.push((character, at)),
                ')' | ']'
                    if stack.last().is_some_and(|(open, _)| {
                        matches!((*open, character), ('(', ')') | ('[', ']'))
                    }) =>
                {
                    stack.pop();
                }
                ')' | ']' => stack.clear(),
                _ => {}
            }
        }
    }
    let &(open, at) = stack.last()?;
    let line = source[..at].rfind('\n').map_or(0, |index| index + 1);
    let base: String = source[line..at]
        .chars()
        .take_while(|c| matches!(c, ' ' | '\t'))
        .collect();
    if base.len() > 1024 {
        return None;
    }
    let child = format!("{base}    ");
    let after = byte
        + source[byte..]
            .chars()
            .take_while(|c| matches!(c, ' ' | '\t'))
            .map(char::len_utf8)
            .sum::<usize>();
    let close = if open == '(' { ')' } else { ']' };
    let empty = source[at + 1..byte].chars().all(|c| c.is_whitespace())
        && source[after..].starts_with(close);
    let mut text = if empty {
        source[..at + 1].to_owned()
    } else {
        source[..byte].to_owned()
    };
    text.push_str(newline);
    text.push_str(&child);
    let cursor = text.chars().count();
    if empty {
        text.push_str(newline);
        text.push_str(&base);
    }
    text.push_str(&source[after..]);
    (text.len() <= 1_000_000).then_some((text, cursor))
}
pub fn edit(source: &str, cursor: usize, dialect: Dialect) -> Option<(String, usize)> {
    let byte = st_language::char_to_byte(source, cursor);
    let tokens = st_language::lex(source, dialect);
    if tokens.iter().any(|token| {
        matches!(token.kind, Kind::Comment | Kind::String)
            && token.bytes.start < byte
            && byte <= token.bytes.end
    }) {
        return None;
    }
    let newline = if source
        .find('\n')
        .is_some_and(|index| index > 0 && source.as_bytes()[index - 1] == b'\r')
    {
        "\r\n"
    } else {
        "\n"
    };
    let start = source[..byte].rfind('\n').map_or(0, |index| index + 1);
    let prefix = &source[start..byte];
    let closing_only = !prefix.trim().is_empty()
        && prefix
            .trim()
            .chars()
            .all(|c| matches!(c, ')' | ']' | ';' | ','));
    if !closing_only {
        if let Some(edit) = continuation(source, byte, &tokens, newline) {
            return Some(edit);
        }
    }
    let mut indentation: String = prefix
        .chars()
        .take_while(|c| matches!(c, ' ' | '\t'))
        .collect();
    let line_tokens: Vec<_> = tokens
        .iter()
        .filter(|token| {
            token.bytes.start >= start
                && token.bytes.end <= byte
                && !matches!(token.kind, Kind::Comment | Kind::Whitespace)
        })
        .collect();
    let last = line_tokens
        .last()
        .filter(|token| token.kind == Kind::Keyword)
        .map(|token| source[token.bytes.clone()].to_uppercase())
        .unwrap_or_default();
    let mut open = matches!(
        last.as_str(),
        "THEN"
            | "DO"
            | "ELSE"
            | "OF"
            | "REPEAT"
            | "STRUCT"
            | "TYPE"
            | "VAR"
            | "VAR_INPUT"
            | "VAR_OUTPUT"
            | "VAR_IN_OUT"
            | "VAR_TEMP"
            | "VAR_GLOBAL"
            | "VAR_EXTERNAL"
    );
    // Align a standalone closing line with its matching opener, including nested blocks.
    let first = line_tokens
        .first()
        .map(|token| source[token.bytes.clone()].to_uppercase())
        .unwrap_or_default();
    // Track enclosing control blocks so CASE ELSE cannot bind to an outer IF.
    let mut controls = Vec::new();
    for token in tokens
        .iter()
        .filter(|token| token.bytes.end <= start && token.kind == Kind::Keyword)
    {
        let word = source[token.bytes.clone()].to_uppercase();
        match word.as_str() {
            "IF" | "CASE" | "FOR" | "WHILE" | "REPEAT" => controls.push(word),
            "END_IF" | "END_CASE" | "END_FOR" | "END_WHILE" | "END_REPEAT" => {
                let expected = word.trim_start_matches("END_");
                if controls.last().is_some_and(|last| last == expected) {
                    controls.pop();
                } else {
                    controls.clear();
                }
            }
            _ => {}
        }
    }
    let in_case = controls.last().is_some_and(|word| word == "CASE");
    let label = in_case
        && line_tokens
            .last()
            .is_some_and(|token| source[token.bytes.clone()].ends_with(':'))
        && crate::st_reindent::case_label(source, &line_tokens);
    open |= label;
    let family = match first.as_str() {
        "ELSE" if in_case => Some(("CASE", "END_CASE")),
        _ if label => Some(("CASE", "END_CASE")),
        "END_IF" | "ELSE" | "ELSIF" => Some(("IF", "END_IF")),
        "END_FOR" => Some(("FOR", "END_FOR")),
        "END_WHILE" => Some(("WHILE", "END_WHILE")),
        "END_CASE" => Some(("CASE", "END_CASE")),
        "END_REPEAT" | "UNTIL" => Some(("REPEAT", "END_REPEAT")),
        "END_VAR" => Some(("VAR", "END_VAR")),
        _ => None,
    };
    let mut replacement = None;
    if closing_only {
        if let Some(closing) = line_tokens
            .iter()
            .rev()
            .find(|token| matches!(&source[token.bytes.clone()], ")" | "]"))
        {
            let mut model = crate::st_delimiters::Delimiters::default();
            model.prepare(source);
            let cursor = source[..closing.bytes.start].chars().count();
            if let Some((_, open)) = model.at(source, cursor) {
                let open_byte = st_language::char_to_byte(source, open);
                let line = source[..open_byte].rfind('\n').map_or(0, |index| index + 1);
                indentation = source[line..open_byte]
                    .chars()
                    .take_while(|c| matches!(c, ' ' | '\t'))
                    .collect();
                replacement = Some(prefix.len() - prefix.trim_start_matches([' ', '\t']).len());
            }
        }
    }
    if let Some((opener, closer)) = family {
        let mut depth = 0usize;
        for token in tokens
            .iter()
            .rev()
            .filter(|token| token.bytes.end <= start && token.kind == Kind::Keyword)
        {
            let word = source[token.bytes.clone()].to_uppercase();
            if word == closer {
                depth += 1;
            }
            let is_open = word == opener
                || (opener == "VAR"
                    && matches!(
                        word.as_str(),
                        "VAR_INPUT"
                            | "VAR_OUTPUT"
                            | "VAR_IN_OUT"
                            | "VAR_TEMP"
                            | "VAR_GLOBAL"
                            | "VAR_EXTERNAL"
                    ));
            if is_open {
                if depth > 0 {
                    depth -= 1;
                    continue;
                }
                let opener_start = source[..token.bytes.start]
                    .rfind('\n')
                    .map_or(0, |index| index + 1);
                let leading = &source[opener_start..token.bytes.start];
                if leading.chars().all(|c| matches!(c, ' ' | '\t')) {
                    indentation = leading.to_owned();
                    if label || (first == "ELSE" && in_case) {
                        indentation.push_str("    ");
                    }
                    replacement = Some(prefix.len() - prefix.trim_start_matches([' ', '\t']).len());
                }
                break;
            }
        }
    }
    let insertion = format!("{newline}{indentation}{}", if open { "    " } else { "" });
    if indentation.len() > 1024 || source.len() + insertion.len() > 1_000_000 {
        return None;
    }
    let mut result = String::with_capacity(source.len() + insertion.len());
    if let Some(old_indent) = replacement {
        result.push_str(&source[..start]);
        result.push_str(&indentation);
        result.push_str(&source[start + old_indent..byte]);
    } else {
        result.push_str(&source[..byte]);
    }
    let position = result.chars().count() + insertion.chars().count();
    result.push_str(&insertion);
    result.push_str(&source[byte..]);
    Some((result, position))
}
/// Open a blank line without splitting or replacing existing line content.
pub fn open_line(
    source: &str,
    cursor: usize,
    above: bool,
    dialect: Dialect,
) -> Option<(String, usize)> {
    let byte = st_language::char_to_byte(source, cursor);
    let start = source[..byte].rfind('\n').map_or(0, |index| index + 1);
    let mut end = source[byte..]
        .find('\n')
        .map_or(source.len(), |index| byte + index);
    if end > start && source.as_bytes().get(end - 1) == Some(&b'\r') {
        end -= 1;
    }
    let original_indent: String = source[start..end]
        .chars()
        .take_while(|c| matches!(c, ' ' | '\t'))
        .collect();
    let newline = if source
        .find('\n')
        .is_some_and(|index| index > 0 && source.as_bytes()[index - 1] == b'\r')
    {
        "\r\n"
    } else {
        "\n"
    };
    let indentation = if above {
        original_indent
    } else {
        edit(source, source[..end].chars().count(), dialect)
            .map(|(text, cursor)| {
                let at = st_language::char_to_byte(&text, cursor);
                let line = text[..at].rfind('\n').map_or(0, |index| index + 1);
                text[line..at].to_owned()
            })
            .unwrap_or(original_indent)
    };
    if indentation.len() > 1024 || source.len() + indentation.len() + newline.len() > 1_000_000 {
        return None;
    }
    let at = if above { start } else { end };
    let mut text = source[..at].to_owned();
    if !above {
        text.push_str(newline);
    }
    text.push_str(&indentation);
    let cursor = text.chars().count();
    if above {
        text.push_str(newline);
    }
    text.push_str(&source[at..]);
    Some((text, cursor))
}
/// Remove indentation back to the previous four-column stop, preserving following text.
pub fn backspace(source: &str, cursor: usize, dialect: Dialect) -> Option<(String, usize)> {
    let byte = st_language::char_to_byte(source, cursor);
    let start = source[..byte].rfind('\n').map_or(0, |index| index + 1);
    let prefix = &source[start..byte];
    if prefix.is_empty() || !prefix.chars().all(|c| matches!(c, ' ' | '\t')) {
        return None;
    }
    if st_language::lex(source, dialect).iter().any(|token| {
        matches!(token.kind, Kind::Comment | Kind::String)
            && token.bytes.start < byte
            && byte <= token.bytes.end
    }) {
        return None;
    }
    let mut column = 0;
    let mut positions = vec![(start, 0)];
    for (offset, ch) in prefix.char_indices() {
        column = if ch == '\t' {
            (column / 4 + 1) * 4
        } else {
            column + 1
        };
        positions.push((start + offset + ch.len_utf8(), column));
    }
    let target = (column - 1) / 4 * 4;
    let keep = positions.iter().rev().find(|(_, col)| *col <= target)?.0;
    let mut text = source[..keep].to_owned();
    text.push_str(&source[byte..]);
    Some((text, source[..keep].chars().count()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn open_line_preserves_original_content_unicode_and_crlf() {
        let source = "// Måling\r\n    Value := TRUE; // keep\r\nNext := FALSE;";
        let cursor = source[..source.find("Value").unwrap()].chars().count() + 2;
        let (above, at) = open_line(source, cursor, true, Dialect::Portable).unwrap();
        assert_eq!(
            above,
            "// Måling\r\n    \r\n    Value := TRUE; // keep\r\nNext := FALSE;"
        );
        assert_eq!(above.chars().nth(at), Some('\r'));
        let (below, at) = open_line(source, cursor, false, Dialect::Portable).unwrap();
        assert_eq!(
            below,
            "// Måling\r\n    Value := TRUE; // keep\r\n    \r\nNext := FALSE;"
        );
        assert_eq!(below.chars().nth(at), Some('\r'));
        assert_eq!(
            open_line("IF Enable THEN", 2, false, Dialect::Portable)
                .unwrap()
                .0,
            "IF Enable THEN\n    "
        );
        assert_eq!(
            open_line("", 0, true, Dialect::Portable).unwrap(),
            ("\n".into(), 0)
        );
        assert_eq!(
            open_line("", 0, false, Dialect::Portable).unwrap(),
            ("\n".into(), 1)
        );
    }
    #[test]
    fn enter_splits_empty_pairs_and_indents_multiline_calls_with_unicode_crlf() {
        for (source, cursor, expected, position) in [
            ("Call()", 5, "Call(\n    \n)", 10),
            ("    Values[]", 11, "    Values[\n        \n    ]", 20),
        ] {
            let (text, at) = edit(source, cursor, Dialect::Portable).unwrap();
            assert_eq!(text, expected);
            assert_eq!(at, position);
        }
        let source = "// Måling\r\n    Call(First, Second);";
        let cursor = source[..source.find(" Second").unwrap()].chars().count();
        let (text, at) = edit(source, cursor, Dialect::Portable).unwrap();
        assert_eq!(text, "// Måling\r\n    Call(First,\r\n        Second);");
        assert_eq!(text.chars().nth(at), Some('S'));
        let source = "Call(\n    A,\n    B,";
        assert_eq!(
            edit(source, source.chars().count(), Dialect::Portable)
                .unwrap()
                .0,
            "Call(\n    A,\n    B,\n    "
        );
    }
    #[test]
    fn enter_realigns_a_standalone_closing_parenthesis_with_its_call() {
        let source = "Call(\n    Value\n    );";
        assert_eq!(
            edit(source, source.chars().count(), Dialect::Portable)
                .unwrap()
                .0,
            "Call(\n    Value\n);\n"
        );
        let nested = "Outer(\n    Inner(\n        Value\n        ),";
        assert_eq!(
            edit(nested, nested.chars().count(), Dialect::Portable)
                .unwrap()
                .0,
            "Outer(\n    Inner(\n        Value\n    ),\n    "
        );
        let source = "'Call()'";
        assert!(edit(source, 6, Dialect::Portable).is_none());
        assert!(edit("// Call()", 8, Dialect::Portable).is_none());
    }
    #[test]
    fn backspace_uses_visual_stops_without_changing_code_or_literal_content() {
        for (prefix, expected) in [
            ("        ", "    "),
            ("      ", "    "),
            ("   ", ""),
            ("\t  ", "\t"),
            ("  \t", ""),
        ] {
            let source = format!("// Unicode: \u{f8}\r\n{prefix}Value:=1;");
            let cursor = source[..source.find("Value").unwrap()].chars().count();
            let (text, position) = backspace(&source, cursor, Dialect::Portable).unwrap();
            assert_eq!(text, format!("// Unicode: \u{f8}\r\n{expected}Value:=1;"));
            assert_eq!(text.chars().nth(position), Some('V'));
        }
        for source in ["Value", "", "(* comment\n    ", "'literal\n    "] {
            assert!(backspace(source, source.chars().count(), Dialect::Portable).is_none());
        }
    }

    #[test]
    fn block_starters_add_one_level_and_plain_lines_preserve_indentation() {
        for line in [
            "IF TRUE THEN",
            "FOR I:=1 TO 3 DO",
            "WHILE TRUE DO",
            "ELSE",
            "REPEAT",
            "VAR_INPUT",
        ] {
            let source = format!("    {line}");
            let (text, position) =
                edit(&source, source.chars().count(), Dialect::Portable).unwrap();
            assert!(text.ends_with("\n        "), "{line}");
            assert_eq!(position, text.chars().count());
        }
        let source = "\tValue:=1;";
        assert_eq!(
            edit(source, source.len(), Dialect::Portable).unwrap().0,
            "\tValue:=1;\n\t"
        );
    }
    #[test]
    fn case_labels_and_else_use_the_nearest_control_block() {
        for label in ["1:", "1, 2:", "-3..5:", "Mode#Ready:"] {
            let source = format!("CASE State OF\n        {label}");
            let (text, position) =
                edit(&source, source.chars().count(), Dialect::Portable).unwrap();
            assert_eq!(text, format!("CASE State OF\n    {label}\n        "));
            assert_eq!(position, text.chars().count());
        }
        let source = "IF Enabled THEN\n    CASE State OF\n        1: State:=2;\n            ELSE";
        assert_eq!(
            edit(source, source.len(), Dialect::Portable).unwrap().0,
            "IF Enabled THEN\n    CASE State OF\n        1: State:=2;\n        ELSE\n            "
        );
        let source = "CASE State OF\n    1: IF Enabled THEN\n            ELSE";
        // An inline IF opener is not reformatted, but is still recognized as the nearest block.
        assert!(edit(source, source.len(), Dialect::Portable)
            .unwrap()
            .0
            .ends_with("            ELSE\n                "));
        let source = "VAR\n    Value:";
        assert!(edit(source, source.len(), Dialect::Portable)
            .unwrap()
            .0
            .ends_with("Value:\n    "));
    }

    #[test]
    fn closing_lines_align_with_the_matching_nested_opener() {
        for (source, expected) in [
            (
                "IF A THEN\n    IF B THEN\n        END_IF;",
                "IF A THEN\n    IF B THEN\n    END_IF;\n    ",
            ),
            (
                "IF A THEN\n    IF B THEN\n    END_IF;\n    ELSE",
                "IF A THEN\n    IF B THEN\n    END_IF;\nELSE\n    ",
            ),
            (
                "VAR\n    Value:INT;\n    END_VAR",
                "VAR\n    Value:INT;\nEND_VAR\n",
            ),
            (
                "CASE Value OF\n    1: Value:=2;\n        END_CASE;",
                "CASE Value OF\n    1: Value:=2;\nEND_CASE;\n",
            ),
        ] {
            let (text, cursor) = edit(source, source.chars().count(), Dialect::Portable).unwrap();
            assert_eq!(text, expected);
            assert_eq!(cursor, text.chars().count());
        }
    }

    #[test]
    fn crlf_unicode_and_mid_line_suffix_are_preserved() {
        let source = "PROGRAM Main\r\n    M\u{e5}ling:=1; Other:=2;";
        let byte = source.find(" Other").unwrap();
        let (text, cursor) =
            edit(source, source[..byte].chars().count(), Dialect::Portable).unwrap();
        assert_eq!(
            text,
            "PROGRAM Main\r\n    M\u{e5}ling:=1;\r\n     Other:=2;"
        );
        assert_eq!(text.chars().nth(cursor), Some(' '));
        for source in ["(* IF TRUE THEN", "'THEN", "// IF TRUE THEN"] {
            assert!(edit(source, source.len(), Dialect::Portable).is_none());
        }
    }
}
