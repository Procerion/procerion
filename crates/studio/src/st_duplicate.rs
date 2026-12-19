use std::ops::Range;
pub fn lines(source: &str, selection: Range<usize>) -> (String, Range<usize>) {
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
        .map_or(chars.len(), |i| stop + i + 1);
    let offsets: Vec<_> = source
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(source.len()))
        .collect();
    let section = &source[offsets[start]..offsets[end]];
    let separator = if section.ends_with('\n') {
        ""
    } else if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut text = source[..offsets[end]].to_owned();
    text.push_str(separator);
    let selected_start = end + separator.chars().count();
    text.push_str(section);
    text.push_str(&source[offsets[end]..]);
    (
        text,
        selected_start..selected_start + section.chars().count(),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicates_complete_lines_preserving_endings_and_selecting_the_copy() {
        assert_eq!(lines("ø\r\nB", 0..3), ("ø\r\nø\r\nB".into(), 3..6));
        assert_eq!(lines("A\r\nø", 3..3), ("A\r\nø\r\nø".into(), 6..7));
        assert_eq!(lines("A\nB\nC", 0..4), ("A\nB\nA\nB\nC".into(), 4..8));
        assert_eq!(lines("", 0..0), ("\n".into(), 1..1));
        assert_eq!(lines("A\n", 2..2), ("A\n\n".into(), 3..3));
    }
}
