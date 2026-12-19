//! Local delimiter matching with exact-source guards and character offsets.
use eframe::egui;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Default)]
pub struct Delimiters {
    source: String,
    length: usize,
    positions: BTreeSet<usize>,
    pairs: BTreeMap<usize, usize>,
    blocks: BTreeMap<usize, std::ops::Range<usize>>,
    block_pairs: BTreeMap<usize, std::ops::Range<usize>>,
}
impl Delimiters {
    pub fn prepare(&mut self, source: &str) {
        if self.source == source {
            return;
        }
        self.source = source.to_owned();
        self.positions.clear();
        self.pairs.clear();
        self.blocks.clear();
        self.block_pairs.clear();
        let mut block_stack = Vec::new();
        let mut stack = Vec::new();
        let mut position = 0;
        for token in st_language::lex(source, st_language::Dialect::Portable) {
            let text = &source[token.bytes.clone()];
            if token.kind == st_language::Kind::Keyword {
                let word = text.to_ascii_uppercase();
                let range = position..position + text.chars().count();
                if let Some(end) = st_language::structure::expected(&word) {
                    self.blocks.insert(position, range.clone());
                    block_stack.push((end, range));
                } else if word.starts_with("END_") {
                    self.blocks.insert(position, range.clone());
                    if block_stack.last().is_some_and(|(end, _)| *end == word) {
                        let (_, open) = block_stack.pop().unwrap();
                        self.block_pairs.insert(open.start, range.clone());
                        self.block_pairs.insert(range.start, open);
                    } else {
                        block_stack.clear();
                    }
                }
            }
            let excluded = matches!(
                token.kind,
                st_language::Kind::Comment | st_language::Kind::String
            );
            for character in source[token.bytes].chars() {
                if !excluded && matches!(character, '(' | ')' | '[' | ']') {
                    self.positions.insert(position);
                    if matches!(character, '(' | '[') {
                        stack.push((character, position));
                    } else if stack.last().is_some_and(|(open, _)| {
                        matches!((*open, character), ('(', ')') | ('[', ']'))
                    }) {
                        let (_, start) = stack.pop().unwrap();
                        self.pairs.insert(start, position);
                        self.pairs.insert(position, start);
                    } else {
                        stack.clear();
                    }
                }
                position += 1;
            }
        }
        self.length = position;
    }
    pub fn at(&self, source: &str, cursor: usize) -> Option<(usize, usize)> {
        if source != self.source || cursor > self.length {
            return None;
        }
        let at = if self.positions.contains(&cursor) {
            cursor
        } else {
            cursor.checked_sub(1)?
        };
        self.pairs.get(&at).map(|&partner| (at, partner))
    }
    fn matching_ranges(
        &self,
        source: &str,
        cursor: usize,
    ) -> Option<(std::ops::Range<usize>, std::ops::Range<usize>)> {
        if source != self.source || cursor > self.length {
            return None;
        }
        if !self.positions.contains(&cursor) {
            if let Some((_, range)) = self
                .blocks
                .range(..=cursor)
                .next_back()
                .filter(|(_, range)| cursor <= range.end)
            {
                return self
                    .block_pairs
                    .get(&range.start)
                    .map(|other| (range.clone(), other.clone()));
            }
        }
        self.at(source, cursor)
            .map(|(first, second)| (first..first + 1, second..second + 1))
    }
    pub fn matching_target(&self, source: &str, cursor: usize) -> Option<usize> {
        self.matching_ranges(source, cursor)
            .map(|(_, other)| other.start)
    }
    pub fn expanded_range(
        &self,
        source: &str,
        current: std::ops::Range<usize>,
    ) -> Option<std::ops::Range<usize>> {
        if source != self.source || current.start > current.end || current.end > self.length {
            return None;
        }
        let mut best: Option<std::ops::Range<usize>> = None;
        let mut consider = |range: std::ops::Range<usize>| {
            if range.start <= current.start
                && current.end <= range.end
                && range.len() > current.len()
                && best
                    .as_ref()
                    .is_none_or(|best| (range.len(), range.start) < (best.len(), best.start))
            {
                best = Some(range);
            }
        };
        let mut position = 0;
        for token in st_language::lex(source, st_language::Dialect::Portable) {
            let end = position + source[token.bytes].chars().count();
            if !matches!(
                token.kind,
                st_language::Kind::Whitespace | st_language::Kind::Operator
            ) {
                consider(position..end);
            }
            position = end;
        }
        for (&open, &close) in &self.pairs {
            if open < close {
                consider(open + 1..close);
                consider(open..close + 1);
            }
        }
        for (&open, close) in &self.block_pairs {
            if open < close.start {
                consider(open..close.end);
            }
        }
        position = 0;
        for line in source.split_inclusive('\n') {
            let leading = line.chars().take_while(|c| c.is_whitespace()).count();
            let length = line.trim().chars().count();
            consider(position + leading..position + leading + length);
            position += line.chars().count();
        }
        consider(0..self.length);
        best
    }
    pub fn paint(&self, ui: &egui::Ui, output: &egui::text_edit::TextEditOutput, source: &str) {
        if !output.response.has_focus() {
            return;
        }
        let Some(cursor) = output
            .cursor_range
            .map(|range| range.as_ccursor_range())
            .filter(|range| range.primary.index == range.secondary.index)
        else {
            return;
        };
        let Some((first, second)) = self.matching_ranges(source, cursor.primary.index) else {
            return;
        };
        let painter = ui
            .painter()
            .with_clip_rect(ui.clip_rect().intersect(output.text_clip_rect));
        let color = egui::Color32::from_rgb(143, 205, 222);
        for range in [first, second] {
            let start = output
                .galley
                .pos_from_ccursor(egui::text::CCursor::new(range.start))
                .translate(output.galley_pos.to_vec2());
            let end = output
                .galley
                .pos_from_ccursor(egui::text::CCursor::new(range.end))
                .translate(output.galley_pos.to_vec2());
            let rect = egui::Rect::from_min_max(start.min, egui::pos2(end.left(), start.bottom()));
            if painter.clip_rect().intersects(rect) {
                painter.rect_filled(rect, 1., color.linear_multiply(0.14));
                painter.rect_stroke(
                    rect,
                    1.,
                    egui::Stroke::new(1_f32, color),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_growth_follows_word_expression_line_and_enclosing_block() {
        let source = "// Måling\r\nIF Enable THEN\r\n    Value := (Counter + 1);\r\nEND_IF;";
        let mut model = Delimiters::default();
        model.prepare(source);
        let start = source[..source.find("Counter").unwrap()].chars().count();
        let mut range = start + 2..start + 2;
        for expected in [
            "Counter",
            "Counter + 1",
            "(Counter + 1)",
            "Value := (Counter + 1);",
            "IF Enable THEN\r\n    Value := (Counter + 1);\r\nEND_IF",
            source,
        ] {
            range = model.expanded_range(source, range).unwrap();
            assert_eq!(
                source
                    .chars()
                    .skip(range.start)
                    .take(range.len())
                    .collect::<String>(),
                expected
            );
        }
        assert!(model.expanded_range(source, range).is_none());
        assert!(model
            .expanded_range(&format!("{source} "), start..start)
            .is_none());
    }
    #[test]
    fn matching_blocks_follow_nested_structure_and_reject_unbalanced_sources() {
        let source = "// Måling\r\nPROGRAM P\r\nVAR A:INT; END_VAR\r\nIF TRUE THEN\r\n FOR A:=0 TO 2 DO\r\n END_FOR;\r\nEND_IF;\r\nEND_PROGRAM";
        let mut model = Delimiters::default();
        model.prepare(source);
        let position = |word: &str| source[..source.find(word).unwrap()].chars().count();
        for (open, close) in [
            ("PROGRAM", "END_PROGRAM"),
            ("VAR", "END_VAR"),
            ("IF TRUE", "END_IF"),
            ("FOR A", "END_FOR"),
        ] {
            let a = position(open);
            let b = position(close);
            assert_eq!(model.matching_target(source, a + 1), Some(b));
            assert_eq!(model.matching_target(source, b + 2), Some(a));
        }
        assert!(model
            .matching_target(&format!("{source} "), position("IF TRUE"))
            .is_none());
        let ignored = "// IF END_IF\n'FOR END_FOR' (* VAR END_VAR *)";
        model.prepare(ignored);
        for cursor in 0..ignored.chars().count() {
            assert!(model.matching_target(ignored, cursor).is_none());
        }
        model.prepare("IF TRUE THEN END_WHILE;");
        assert!(model
            .matching_target("IF TRUE THEN END_WHILE;", 0)
            .is_none());
    }
    #[test]
    fn nested_delimiters_ignore_strings_comments_and_keep_unicode_crlf_positions() {
        let source = "å := F(A[2], '([)]'); // )\r\n(* [ (* ) *) ] *)";
        let mut model = Delimiters::default();
        model.prepare(source);
        let chars: Vec<_> = source.chars().collect();
        let open = chars.iter().position(|c| *c == '(').unwrap();
        let close = source[..source.find("; //").unwrap()].chars().count() - 1;
        assert_eq!(model.at(source, open), Some((open, close)));
        assert_eq!(model.at(source, close + 1), Some((close, open)));
        let bracket = chars.iter().position(|c| *c == '[').unwrap();
        assert_eq!(model.at(source, bracket), Some((bracket, bracket + 2)));
        let string = source[..source.find("'([)]'").unwrap()].chars().count();
        assert!(model.at(source, string + 2).is_none());
        assert!(model.at(&format!("{source} "), open).is_none());
        model.prepare("([)]");
        for cursor in 0..=4 {
            assert!(model.at("([)]", cursor).is_none());
        }
        model.prepare("()(");
        assert!(model.at("()(", 2).is_none());
    }
}
