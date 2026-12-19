use std::ops::Range;
pub fn lines(source: &str, selected: Range<usize>, down: bool) -> Option<(String, Range<usize>)> {
    let count = source.chars().count();
    let first = selected.start.min(selected.end).min(count);
    let last = selected.start.max(selected.end).min(count);
    let chars: Vec<_> = source.chars().collect();
    let start_line = chars[..first].iter().filter(|c| **c == '\n').count();
    let stop = if last > first && chars.get(last - 1) == Some(&'\n') {
        last - 1
    } else {
        last
    };
    let end_line = chars[..stop].iter().filter(|c| **c == '\n').count();
    let mut content = Vec::new();
    let mut endings = Vec::new();
    for raw in source.split_inclusive('\n') {
        let (body, ending) = if let Some(body) = raw.strip_suffix("\r\n") {
            (body, "\r\n")
        } else if let Some(body) = raw.strip_suffix('\n') {
            (body, "\n")
        } else {
            (raw, "")
        };
        content.push(body);
        endings.push(ending);
    }
    if source.is_empty() || source.ends_with('\n') {
        content.push("");
        endings.push("");
    }
    if (!down && start_line == 0) || (down && end_line + 1 >= content.len()) {
        return None;
    }
    let (new_start, new_end) = if down {
        content[start_line..=end_line + 1].rotate_right(1);
        (start_line + 1, end_line + 1)
    } else {
        content[start_line - 1..=end_line].rotate_left(1);
        (start_line - 1, end_line - 1)
    };
    let mut text = String::new();
    let mut offset = 0;
    let mut range = 0..0;
    for (index, (body, ending)) in content.iter().zip(&endings).enumerate() {
        if index == new_start {
            range.start = offset;
        }
        text.push_str(body);
        offset += body.chars().count();
        if index == new_end {
            range.end = offset;
        }
        text.push_str(ending);
        offset += ending.chars().count();
    }
    Some((text, range))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moves_unicode_blocks_preserving_line_ending_slots_and_boundaries() {
        let source = "A\r\nø\r\nB";
        let (moved, range) = lines(source, 3..6, true).unwrap();
        assert_eq!(moved, "A\r\nB\r\nø");
        assert_eq!(lines(&moved, range, false).unwrap().0, source);
        assert_eq!(lines("A\nB\nC\nD", 2..6, false).unwrap().0, "B\nC\nA\nD");
        assert!(lines("A\nB", 0..0, false).is_none());
        assert!(lines("A\nB", 2..3, true).is_none());
        assert!(lines("", 0..0, true).is_none());
    }
}
