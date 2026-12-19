//! Reversible selection growth, guarded by source and current selection.
use std::ops::Range;
#[derive(Default)]
pub struct History {
    source: String,
    expected: Option<Range<usize>>,
    steps: Vec<Range<usize>>,
}
impl History {
    pub fn expand(
        &mut self,
        source: &str,
        current: Range<usize>,
        target: Option<Range<usize>>,
    ) -> Option<Range<usize>> {
        if self.source != source || self.expected.as_ref() != Some(&current) {
            self.source = source.to_owned();
            self.steps.clear();
            self.expected = None;
        }
        let target = target?;
        self.steps.push(current);
        self.expected = Some(target.clone());
        Some(target)
    }
    pub fn can_shrink(&self, source: &str, current: &Range<usize>) -> bool {
        self.source == source && self.expected.as_ref() == Some(current) && !self.steps.is_empty()
    }
    pub fn shrink(&mut self, source: &str, current: &Range<usize>) -> Option<Range<usize>> {
        if !self.can_shrink(source, current) {
            self.steps.clear();
            self.expected = None;
            return None;
        }
        let target = self.steps.pop()?;
        self.expected = Some(target.clone());
        Some(target)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shrinking_restores_exact_selections_but_rejects_changed_source_or_manual_selection() {
        let mut history = History::default();
        assert_eq!(history.expand("Counter", 2..2, Some(0..7)), Some(0..7));
        assert_eq!(history.shrink("Counter", &(0..7)), Some(2..2));
        history.expand("Counter", 2..2, Some(0..7));
        assert!(history.shrink("Counter ", &(0..7)).is_none());
        history.expand("Counter", 2..2, Some(0..7));
        assert!(history.shrink("Counter", &(0..3)).is_none());
        assert!(!history.can_shrink("Counter", &(0..7)));
    }
}
