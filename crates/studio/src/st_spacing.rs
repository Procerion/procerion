//! Conservative assignment spacing. All non-whitespace tokens must remain byte-identical.
use st_language::{Dialect, Kind};
use std::ops::Range;
pub struct Edit {
    pub text: String,
    pub selection: Range<usize>,
}
pub fn normalize(
    source: &str,
    selected: Range<usize>,
    dialect: Dialect,
) -> Result<Edit, &'static str> {
    normalize_scope(source, selected, dialect, 0..source.len(), None)
}
pub fn normalize_lines(
    source: &str,
    selected: Range<usize>,
    dialect: Dialect,
) -> Result<Edit, &'static str> {
    if selected.is_empty() || selected.start > selected.end || selected.end > source.chars().count()
    {
        return Err("Select ST lines before normalizing assignment spacing.");
    }
    let first = st_language::char_to_byte(source, selected.start);
    let last = st_language::char_to_byte(source, selected.end);
    let start = source[..first].rfind('\n').map_or(0, |at| at + 1);
    let end = if source[..last].ends_with('\n') {
        last
    } else {
        source[last..]
            .find('\n')
            .map_or(source.len(), |at| last + at)
    };
    normalize_scope(source, selected, dialect, start..end, None)
}
pub fn normalize_chosen_lines(
    source: &str,
    selected: Range<usize>,
    dialect: Dialect,
    lines: &std::collections::BTreeSet<usize>,
) -> Result<Edit, &'static str> {
    normalize_scope(source, selected, dialect, 0..source.len(), Some(lines))
}
fn normalize_scope(
    source: &str,
    selected: Range<usize>,
    dialect: Dialect,
    scope: Range<usize>,
    chosen: Option<&std::collections::BTreeSet<usize>>,
) -> Result<Edit, &'static str> {
    if source.len() > 1_000_000
        || selected.start > selected.end
        || selected.end > source.chars().count()
    {
        return Err("Source or selection exceeds editor limits.");
    }
    let mut line_starts = Vec::new();
    if chosen.is_some() {
        line_starts.push(0);
        line_starts.extend(source.match_indices('\n').map(|(at, _)| at + 1));
    }
    let tokens = st_language::lex(source, dialect);
    let mut edits = Vec::new();
    for token in &tokens {
        let at = token.bytes.start;
        if at < scope.start
            || at + 2 > scope.end
            || token.kind != Kind::Operator
            || !source[at..].starts_with(":=")
        {
            continue;
        }
        if chosen.is_some_and(|lines| {
            !lines.contains(&line_starts.partition_point(|&start| start <= at))
        }) {
            continue;
        }
        let mut start = at;
        while start > 0 && matches!(source.as_bytes()[start - 1], b' ' | b'\t') {
            start -= 1;
        }
        let mut end = at + 2;
        while end < source.len() && matches!(source.as_bytes()[end], b' ' | b'\t') {
            end += 1;
        }
        if start == 0
            || matches!(source.as_bytes()[start - 1], b'\r' | b'\n')
            || end == source.len()
            || matches!(source.as_bytes()[end], b'\r' | b'\n')
        {
            continue;
        }
        if &source[start..end] == " := " {
            continue;
        }
        if edits
            .last()
            .is_some_and(|range: &Range<usize>| range.end > start)
        {
            return Err("Assignment spacing could not be resolved safely.");
        }
        edits.push(start..end);
        if edits.len() > 20_000 {
            return Err("Too many spacing changes in one operation.");
        }
    }
    let mut text = String::with_capacity(source.len());
    let mut previous = 0;
    for range in &edits {
        text.push_str(&source[previous..range.start]);
        text.push_str(" := ");
        previous = range.end;
    }
    text.push_str(&source[previous..]);
    if text.len() > 1_000_000 {
        return Err("Normalized source exceeds the 1 MB editor limit.");
    }
    let significant = |text: &str| {
        st_language::lex(text, dialect)
            .into_iter()
            .filter(|token| token.kind != Kind::Whitespace)
            .map(|token| (token.kind, text[token.bytes].to_owned()))
            .collect::<Vec<_>>()
    };
    if significant(source) != significant(&text) {
        return Err("Spacing was cancelled because token text changed.");
    }
    let mut byte_offsets = source
        .char_indices()
        .map(|(byte, _)| byte)
        .collect::<Vec<_>>();
    byte_offsets.push(source.len());
    let map = |cursor: usize| {
        let mut shift = 0isize;
        for range in &edits {
            let start = byte_offsets.partition_point(|&byte| byte < range.start);
            let end = byte_offsets.partition_point(|&byte| byte < range.end);
            if cursor < start {
                break;
            }
            if cursor < end {
                return start.saturating_add_signed(shift) + (cursor - start).min(4);
            }
            shift += 4 - (end - start) as isize;
        }
        cursor.saturating_add_signed(shift)
    };
    Ok(Edit {
        selection: map(selected.start)..map(selected.end),
        text,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chosen_lines_preserve_other_assignments_and_map_selection() {
        let source = "First:=0;\r\nMåling:=1;\r\nLast:=2;";
        let selected = 0..source.chars().count();
        let chosen = std::collections::BTreeSet::from([2]);
        let edit = normalize_chosen_lines(source, selected, Dialect::Portable, &chosen).unwrap();
        assert_eq!(edit.text, "First:=0;\r\nMåling := 1;\r\nLast:=2;");
        assert_eq!(edit.selection, 0..edit.text.chars().count());
        let empty =
            normalize_chosen_lines(source, 0..0, Dialect::Portable, &Default::default()).unwrap();
        assert_eq!(empty.text, source);
    }
    #[test]
    fn selected_lines_keep_surrounding_text_exact_and_exclude_next_line_boundary() {
        let source = "Before:=0;\r\n    Måling:=1; Other:=2;\r\nAfter:=3;\r\n";
        let first = source[..source.find("Måling").unwrap()].chars().count();
        let last = source[..source.find("After").unwrap()].chars().count();
        let edit = normalize_lines(source, first..last, Dialect::Portable).unwrap();
        assert_eq!(
            edit.text,
            "Before:=0;\r\n    Måling := 1; Other := 2;\r\nAfter:=3;\r\n"
        );
        let start = st_language::char_to_byte(&edit.text, edit.selection.start);
        let end = st_language::char_to_byte(&edit.text, edit.selection.end);
        assert_eq!(&edit.text[start..end], "Måling := 1; Other := 2;\r\n");
        let partial = normalize_lines(source, first + 1..first + 2, Dialect::Portable).unwrap();
        assert_eq!(partial.text, edit.text);
        assert!(normalize_lines(source, first..first, Dialect::Portable).is_err());
    }
    #[test]
    fn assignments_keep_comments_literals_line_endings_and_unicode_positions() {
        let source = "PROGRAM P\r\nVAR Måling:INT:=0; Text:STRING := ':=  unchanged'; END_VAR\r\n// Måling:=4\r\nMåling:=Måling+1; (* := unchanged *)\r\nEND_PROGRAM";
        let at = source[..source.rfind("Måling+").unwrap()].chars().count();
        let edit = normalize(source, at..at, Dialect::Portable).unwrap();
        assert!(edit.text.contains("Måling:INT := 0;"));
        assert!(edit.text.contains("Måling := Måling+1;"));
        assert!(edit.text.contains("':=  unchanged'"));
        assert!(edit.text.contains("// Måling:=4\r\n"));
        assert!(edit.text.contains("(* := unchanged *)"));
        assert!(edit
            .text
            .chars()
            .skip(edit.selection.start)
            .collect::<String>()
            .starts_with("Måling+1"));
        assert_eq!(
            normalize(&edit.text, edit.selection.clone(), Dialect::Portable)
                .unwrap()
                .text,
            edit.text
        );
    }
    #[test]
    fn assignment_spacing_does_not_join_lines_or_change_other_operators() {
        let source = "A:=\r\n    B; C >= D; X:=Y; Z := Q;";
        let edit = normalize(source, 0..source.chars().count(), Dialect::Portable).unwrap();
        assert_eq!(edit.text, "A:=\r\n    B; C >= D; X := Y; Z := Q;");
        assert_eq!(edit.selection, 0..edit.text.chars().count());
        assert!(normalize("A:= :=B", 0..0, Dialect::Portable).is_err());
    }
}
