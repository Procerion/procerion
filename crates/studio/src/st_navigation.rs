//! Bounded navigation history for one unchanged editor source.
use std::ops::Range;
const LIMIT: usize = 64;
#[derive(Default)]
pub struct History {
    source: String,
    back: Vec<Range<usize>>,
    forward: Vec<Range<usize>>,
}
impl History {
    pub fn clear(&mut self) {
        self.source.clear();
        self.back.clear();
        self.forward.clear();
    }
    pub fn can_back(&self) -> bool {
        !self.back.is_empty()
    }
    pub fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }
    pub fn record(&mut self, source: &str, position: Range<usize>) {
        if self.source != source {
            self.source = source.into();
            self.back.clear();
        }
        self.forward.clear();
        Self::push(&mut self.back, position);
    }
    fn push(stack: &mut Vec<Range<usize>>, position: Range<usize>) {
        if stack.last() == Some(&position) {
            return;
        }
        if stack.len() == LIMIT {
            stack.remove(0);
        }
        stack.push(position);
    }
    pub fn navigate(
        &mut self,
        source: &str,
        current: Range<usize>,
        backwards: bool,
    ) -> Result<Option<Range<usize>>, ()> {
        if self.source != source {
            self.back.clear();
            self.forward.clear();
            self.source = source.into();
            return Err(());
        }
        let (from, to) = if backwards {
            (&mut self.back, &mut self.forward)
        } else {
            (&mut self.forward, &mut self.back)
        };
        let target = from.pop();
        if target.is_some() {
            Self::push(to, current);
        }
        Ok(target)
    }
}
/// Toggle between the first non-whitespace character and the physical line start.
pub fn home(source: &str, cursor: usize) -> usize {
    let byte = st_language::char_to_byte(source, cursor);
    let start = source[..byte].rfind('\n').map_or(0, |index| index + 1);
    let line = source[start..].split(['\r', '\n']).next().unwrap_or("");
    let indentation = line
        .chars()
        .take_while(|ch| matches!(ch, ' ' | '\t'))
        .count();
    let first = source[..start].chars().count() + indentation;
    if cursor == first {
        source[..start].chars().count()
    } else {
        first
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn home_toggles_with_unicode_crlf_and_blank_lines() {
        let text = "\u{f8}\r\n\t  Value;\r\n   ";
        assert_eq!(super::home(text, 11), 6);
        assert_eq!(super::home(text, 6), 3);
        assert_eq!(super::home(text, 3), 6);
        assert_eq!(super::home(text, text.chars().count()), 14);
        assert_eq!(super::home("", 0), 0);
    }

    use super::*;
    #[test]
    fn several_hops_return_in_order_and_new_jump_discards_forward_branch() {
        let mut h = History::default();
        h.record("source", 1..1);
        h.record("source", 2..3);
        assert_eq!(h.navigate("source", 4..4, true), Ok(Some(2..3)));
        assert_eq!(h.navigate("source", 2..3, true), Ok(Some(1..1)));
        assert_eq!(h.navigate("source", 1..1, false), Ok(Some(2..3)));
        assert_eq!(h.navigate("source", 2..3, false), Ok(Some(4..4)));
        assert_eq!(h.navigate("source", 4..4, true), Ok(Some(2..3)));
        h.record("source", 2..3);
        assert!(!h.can_forward());
        h.clear();
        assert!(!h.can_back());
        assert!(!h.can_forward());
        assert!(h.source.is_empty());
    }
    #[test]
    fn edited_source_discards_positions_and_history_is_bounded() {
        let mut h = History::default();
        for n in 0..100 {
            h.record("source", n..n);
        }
        assert_eq!(h.back.len(), LIMIT);
        assert_eq!(h.back[0], 36..36);
        assert_eq!(h.navigate("edited", 0..0, true), Err(()));
        assert!(!h.can_back());
        assert!(!h.can_forward());
        h.record("edited", 2..2);
        h.record("edited", 2..2);
        assert_eq!(h.back.len(), 1);
    }
}
