use std::ops::Range;
pub fn toggle(source: &str, selected: Range<usize>) -> Option<(String, Range<usize>)> {
    let chars: Vec<_> = source.chars().collect();
    let first = selected.start.min(selected.end).min(chars.len());
    let last = selected.start.max(selected.end).min(chars.len());
    let start = chars[..first]
        .iter()
        .rposition(|c| *c == '\n')
        .map_or(0, |i| i + 1);
    let effective_end = if last > first && chars.get(last - 1) == Some(&'\n') {
        last - 1
    } else {
        last
    };
    let end = chars[effective_end..]
        .iter()
        .position(|c| *c == '\n')
        .map_or(chars.len(), |i| effective_end + i);
    let offsets: Vec<_> = source
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(source.len()))
        .collect();
    let section = &source[offsets[start]..offsets[end]];
    let nonempty: Vec<_> = section
        .split('\n')
        .filter(|line| !line.trim().is_empty())
        .collect();
    if nonempty.is_empty() {
        return None;
    }
    let remove = nonempty
        .iter()
        .all(|line| line.trim_start_matches([' ', '\t']).starts_with("//"));
    let lines: Vec<_> = section
        .split('\n')
        .map(|line| {
            if line.trim().is_empty() {
                return line.to_owned();
            }
            let body = line.trim_start_matches([' ', '\t']);
            let prefix = &line[..line.len() - body.len()];
            if remove {
                let body = &body[2..];
                format!("{prefix}{}", body.strip_prefix(' ').unwrap_or(body))
            } else {
                format!("{prefix}// {body}")
            }
        })
        .collect();
    let replacement = lines.join("\n");
    let mut result = source[..offsets[start]].to_owned();
    result.push_str(&replacement);
    result.push_str(&source[offsets[end]..]);
    Some((result, start..start + replacement.chars().count()))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn toggles_unicode_crlf_and_does_not_include_next_line() {
        let source = "  ø := TRUE;\r\n\tB := FALSE;\r\nC := 1;";
        let end = source.chars().position(|c| c == '\n').unwrap() + 1;
        let (text, range) = toggle(source, 0..end).unwrap();
        assert_eq!(text, "  // ø := TRUE;\r\n\tB := FALSE;\r\nC := 1;");
        assert_eq!(toggle(&text, range).unwrap().0, source);
        let (text, range) = toggle(source, 0..source.chars().count()).unwrap();
        assert_eq!(toggle(&text, range).unwrap().0, source);
        assert!(toggle(" \r\n", 0..0).is_none());
    }
    #[test]
    fn mixed_comments_and_blank_lines_roundtrip() {
        let source = "// old\n\n  new";
        let (text, range) = toggle(source, 0..source.chars().count()).unwrap();
        assert_eq!(text, "// // old\n\n  // new");
        assert_eq!(toggle(&text, range).unwrap().0, source);
    }
}
