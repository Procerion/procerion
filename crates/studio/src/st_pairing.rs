//! Atomic bracket edits; leaves ordinary typing and paste to TextEdit.
use std::ops::Range;
#[derive(Clone, Copy)]
pub enum Input {
    Text(char),
    Backspace,
}
pub struct Edit {
    pub text: String,
    pub selection: Range<usize>,
}
fn code_position(source: &str, cursor: usize) -> bool {
    let mut start = 0;
    let length = source.chars().count();
    for token in st_language::lex(source, st_language::Dialect::Portable) {
        let end = start + source[token.bytes].chars().count();
        if matches!(
            token.kind,
            st_language::Kind::Comment | st_language::Kind::String
        ) && start < cursor
            && (cursor < end || cursor == end && end == length)
        {
            return false;
        }
        start = end;
    }
    true
}
pub fn edit(source: &str, selection: Range<usize>, input: Input) -> Option<Edit> {
    if matches!(input, Input::Text(character) if !matches!(character, '(' | '[' | ')' | ']' | '*'))
    {
        return None;
    }
    let chars: Vec<_> = source.chars().collect();
    let start = selection.start;
    let end = selection.end;
    if start > end || end > chars.len() || !code_position(source, start) {
        return None;
    }
    let splice = |range: Range<usize>, replacement: &str, selection| {
        let mut text: String = chars[..range.start].iter().collect();
        text.push_str(replacement);
        text.extend(&chars[range.end..]);
        Edit { text, selection }
    };
    match input {
        Input::Text(open @ ('(' | '[')) => {
            if start == end
                && chars
                    .get(start)
                    .is_some_and(|c| !c.is_whitespace() && !matches!(c, ')' | ']' | ',' | ';'))
            {
                return None;
            }
            let close = if open == '(' { ')' } else { ']' };
            let middle: String = chars[start..end].iter().collect();
            Some(splice(
                start..end,
                &format!("{open}{middle}{close}"),
                start + 1..end + 1,
            ))
        }
        Input::Text(close @ (')' | ']')) if start == end && chars.get(start) == Some(&close) => {
            let mut model = crate::st_delimiters::Delimiters::default();
            model.prepare(source);
            model
                .at(source, start)
                .filter(|(at, partner)| *at == start && *partner < start)?;
            Some(Edit {
                text: source.to_owned(),
                selection: start + 1..start + 1,
            })
        }
        Input::Backspace
            if start == end
                && start > 0
                && matches!(
                    (chars[start - 1], chars.get(start)),
                    ('(', Some(')')) | ('[', Some(']'))
                ) =>
        {
            Some(splice(start - 1..start + 1, "", start - 1..start - 1))
        }
        // Starting an ST block comment must not leave the auto-inserted ')'.
        Input::Text('*')
            if start == end
                && start > 0
                && chars[start - 1] == '('
                && chars.get(start) == Some(&')') =>
        {
            Some(splice(start..start + 1, "*", start + 1..start + 1))
        }
        _ => None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pairs_wrap_unicode_skip_closers_delete_empty_pairs_and_preserve_comment_start() {
        let wrapped = edit("Måling", 0..6, Input::Text('(')).unwrap();
        assert_eq!(wrapped.text, "(Måling)");
        assert_eq!(wrapped.selection, 1..7);
        let added = edit("A := ", 5..5, Input::Text('[')).unwrap();
        assert_eq!(added.text, "A := []");
        assert_eq!(added.selection, 6..6);
        let skipped = edit("F()", 2..2, Input::Text(')')).unwrap();
        assert_eq!(skipped.text, "F()");
        assert_eq!(skipped.selection, 3..3);
        let deleted = edit("F()", 2..2, Input::Backspace).unwrap();
        assert_eq!(deleted.text, "F");
        assert_eq!(deleted.selection, 1..1);
        assert_eq!(edit("()", 1..1, Input::Text('*')).unwrap().text, "(*");
        assert!(edit("Value", 0..0, Input::Text('(')).is_none());
        assert!(edit(")", 0..0, Input::Text(')')).is_none());
    }
    #[test]
    fn pairing_leaves_comments_strings_and_invalid_ranges_to_normal_typing() {
        for source in [
            "// text",
            "(* text",
            "'text",
            "\"text",
            "(* nested (* text *)",
        ] {
            let end = source.chars().count();
            assert!(
                edit(source, end..end, Input::Text('(')).is_none(),
                "{source}"
            );
        }
        assert!(edit("'()'", 2..2, Input::Backspace).is_none());
        assert!(edit("abc", 4..4, Input::Text('[')).is_none());
    }
}
