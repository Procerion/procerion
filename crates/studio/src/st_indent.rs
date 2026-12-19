use std::ops::Range;
pub fn edit(
    source: &str,
    selection: Range<usize>,
    outdent: bool,
) -> Option<(String, Range<usize>)> {
    let chars: Vec<_> = source.chars().collect();
    let first = selection.start.min(selection.end).min(chars.len());
    let last = selection.start.max(selection.end).min(chars.len());
    let start = chars[..first]
        .iter()
        .rposition(|c| *c == '\n')
        .map_or(0, |i| i + 1);
    let stop = if last > first && chars.get(last - 1) == Some(&'\n') {
        last - 1
    } else {
        last
    };
    let end = chars[stop..]
        .iter()
        .position(|c| *c == '\n')
        .map_or(chars.len(), |i| stop + i);
    let offsets: Vec<_> = source
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(source.len()))
        .collect();
    let original = &source[offsets[start]..offsets[end]];
    let replacement = original
        .split('\n')
        .map(|line| {
            if outdent {
                if let Some(body) = line.strip_prefix('\t') {
                    return body.to_owned();
                }
                let spaces = line.chars().take(4).take_while(|c| *c == ' ').count();
                line[spaces..].to_owned()
            } else if line.trim().is_empty() {
                line.to_owned()
            } else {
                format!("    {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    if replacement == original {
        return None;
    }
    let mut text = source[..offsets[start]].to_owned();
    text.push_str(&replacement);
    text.push_str(&source[offsets[end]..]);
    let range = if first == last {
        let removed = original
            .chars()
            .count()
            .saturating_sub(replacement.chars().count());
        let added = replacement
            .chars()
            .count()
            .saturating_sub(original.chars().count());
        let cursor = first.saturating_sub(removed).max(start) + added;
        cursor..cursor
    } else {
        start..start + replacement.chars().count()
    };
    Some((text, range))
}
/// Insert spaces to the next visual four-column tab stop.
pub fn tab(source: &str, cursor: usize) -> Option<(String, usize)> {
    let byte = st_language::char_to_byte(source, cursor);
    let start = source[..byte].rfind('\n').map_or(0, |index| index + 1);
    let column = source[start..byte].chars().fold(0, |column, ch| {
        if ch == '\t' {
            (column / 4 + 1) * 4
        } else {
            column + 1
        }
    });
    let spaces = 4 - column % 4;
    if source.len() + spaces > 1_000_000 {
        return None;
    }
    let mut text = source[..byte].to_owned();
    text.push_str(&" ".repeat(spaces));
    text.push_str(&source[byte..]);
    Some((text, source[..byte].chars().count() + spaces))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn block_indent_preserves_unicode_crlf_and_line_selection_boundary() {
        let source = "ø := 1;\r\nB := 2;\r\nC := 3;";
        let (text, range) = edit(source, 0..9, false).unwrap();
        assert_eq!(text, "    ø := 1;\r\nB := 2;\r\nC := 3;");
        assert_eq!(edit(&text, range, true).unwrap().0, source);
        assert_eq!(edit("\tA\n  B\nC", 0..8, true).unwrap().0, "A\nB\nC");
        assert!(edit("A", 0..0, true).is_none());
        assert!(edit("\r\n", 0..0, false).is_none());
    }
}
