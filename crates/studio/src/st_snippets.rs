//! Prepare built-in block completions for the current indentation and line endings.
use std::ops::Range;
pub struct Prepared {
    pub insert: String,
    pub selection: Range<usize>,
    pub fields: Vec<Range<usize>>,
    pub exit: usize,
}
/// Explain why a catalog insertion would split a token or insert code into prose.
pub fn insertion_problem(
    source: &str,
    selected: &Range<usize>,
    dialect: st_language::Dialect,
) -> Option<&'static str> {
    let start = st_language::char_to_byte(source, selected.start);
    let end = st_language::char_to_byte(source, selected.end);
    for token in st_language::lex(source, dialect) {
        if !matches!(
            token.kind,
            st_language::Kind::Comment | st_language::Kind::String
        ) {
            continue;
        }
        let text = &source[token.bytes.clone()];
        let unfinished = if token.kind == st_language::Kind::Comment {
            text.starts_with("//") || !text.ends_with("*)")
        } else {
            text.len() < 2 || !text.ends_with(text.chars().next().unwrap())
        };
        let inside = |at| {
            token.bytes.start < at && (at < token.bytes.end || at == token.bytes.end && unfinished)
        };
        if inside(start) || inside(end) {
            return Some("Move the caret outside the comment or string to insert a code block.");
        }
    }
    if selected.is_empty()
        && source[end..]
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
    {
        return Some("Move the caret to the end of the name, or select the text to replace.");
    }
    None
}
/// Byte range to replace when inserting from the explicit snippet catalog.
pub fn insertion_range(
    source: &str,
    selected: Range<usize>,
    body: &str,
    dialect: st_language::Dialect,
) -> Option<Range<usize>> {
    if selected.start > selected.end || selected.end > source.chars().count() {
        return None;
    }
    if insertion_problem(source, &selected, dialect).is_some() {
        return None;
    }
    let start = st_language::char_to_byte(source, selected.start);
    let end = st_language::char_to_byte(source, selected.end);
    if !selected.is_empty() {
        return Some(start..end);
    }
    let completion = st_language::complete(source, selected.end, dialect, true);
    let prefix = &source[completion.replace.start..end];
    let keyword = body.split_whitespace().next()?;
    if !prefix.is_empty()
        && keyword
            .to_ascii_uppercase()
            .starts_with(&prefix.to_ascii_uppercase())
    {
        Some(completion.replace)
    } else {
        Some(end..end)
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Surround {
    If,
    IfElse,
    While,
    For,
    Repeat,
}
/// Surround the complete selected lines; never cut a statement at the selection boundary.
pub fn surround_if(
    source: &str,
    selected: Range<usize>,
    dialect: st_language::Dialect,
) -> Option<(Range<usize>, Prepared)> {
    surround(source, selected, dialect, Surround::If)
}
pub fn surround(
    source: &str,
    selected: Range<usize>,
    dialect: st_language::Dialect,
    kind: Surround,
) -> Option<(Range<usize>, Prepared)> {
    if selected.is_empty() || selected.start > selected.end || selected.end > source.chars().count()
    {
        return None;
    }
    let first = st_language::char_to_byte(source, selected.start);
    let last = st_language::char_to_byte(source, selected.end);
    let start = source[..first].rfind('\n').map_or(0, |at| at + 1);
    let probe = if last > start && source.as_bytes()[last - 1] == b'\n' {
        last - 1
    } else {
        last
    };
    let mut end = source[probe..]
        .find('\n')
        .map_or(source.len(), |at| probe + at);
    if end > start && source.as_bytes()[end - 1] == b'\r' {
        end -= 1;
    }
    let content = source.get(start..end)?;
    if content.trim().is_empty() {
        return None;
    }
    // Refuse boundaries inside multi-line comments/strings, but allow whole comments within the block.
    for token in st_language::lex(source, dialect) {
        if matches!(
            token.kind,
            st_language::Kind::Comment | st_language::Kind::String
        ) && ((token.bytes.start < start && start < token.bytes.end)
            || (token.bytes.start < end && end < token.bytes.end))
        {
            return None;
        }
    }
    let indent: String = content
        .chars()
        .take_while(|c| matches!(c, ' ' | '\t'))
        .collect();
    if indent.len() > 1024 {
        return None;
    }
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let lines = content
        .split('\n')
        .map(|line| format!("    {}", line.trim_end_matches('\r')))
        .collect::<Vec<_>>()
        .join(newline);
    let (header, footer) = match kind {
        Surround::If => ("IF condition THEN", format!("{indent}END_IF;")),
        Surround::IfElse => (
            "IF condition THEN",
            format!("{indent}ELSE{newline}{indent}    {newline}{indent}END_IF;"),
        ),
        Surround::While => ("WHILE condition DO", format!("{indent}END_WHILE;")),
        Surround::For => ("FOR index := 0 TO 10 DO", format!("{indent}END_FOR;")),
        Surround::Repeat => (
            "REPEAT",
            format!("{indent}UNTIL condition{newline}{indent}END_REPEAT;"),
        ),
    };
    let prefix = format!("{indent}{header}{newline}{lines}{newline}");
    let insert = format!("{prefix}{footer}");
    if source.len() - (end - start) + insert.len() > 1_000_000 {
        return None;
    }
    let base = source[..start].chars().count();
    let mut fields = match kind {
        Surround::For => ["index", "0", "10"]
            .into_iter()
            .map(|name| {
                let at = base + indent.chars().count() + header.find(name).unwrap();
                at..at + name.len()
            })
            .collect::<Vec<_>>(),
        Surround::Repeat => {
            let at =
                base + prefix.chars().count() + footer[..footer.find("condition")?].chars().count();
            std::iter::once(at..at + "condition".len()).collect::<Vec<_>>()
        }
        _ => {
            let at = base + indent.chars().count() + header.find("condition")?;
            std::iter::once(at..at + "condition".len()).collect::<Vec<_>>()
        }
    };
    let selection = fields.first()?.clone();
    let exit = base + insert.chars().count();
    if matches!(kind, Surround::IfElse) {
        let at = base
            + prefix.chars().count()
            + indent.chars().count()
            + 4
            + newline.chars().count()
            + indent.chars().count()
            + 4;
        fields.push(at..at);
    }
    Some((
        start..end,
        Prepared {
            insert,
            selection: selection.clone(),
            fields,
            exit,
        },
    ))
}
pub fn prepare(source: &str, replace: Range<usize>, body: &str) -> Option<Prepared> {
    let placeholder = match body {
        "IF condition THEN\n    \nEND_IF;"
        | "IF condition THEN\n    \nELSE\n    \nEND_IF;"
        | "WHILE condition DO\n    \nEND_WHILE;"
        | "REPEAT\n    \nUNTIL condition\nEND_REPEAT;" => "condition",
        "FOR index := 0 TO 10 DO\n    \nEND_FOR;" => "index",
        "CASE value OF\n    0: ;\nELSE\n    ;\nEND_CASE;" => "value",
        _ => return None,
    };
    source.get(replace.clone())?;
    let start = source[..replace.start]
        .rfind('\n')
        .map_or(0, |index| index + 1);
    let indent: String = source[start..replace.start]
        .chars()
        .take_while(|c| matches!(c, ' ' | '\t'))
        .collect();
    if indent.len() > 1024 {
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
    let insert = body
        .split('\n')
        .collect::<Vec<_>>()
        .join(&format!("{newline}{indent}"));
    let mut raw_fields = vec![(body.find(placeholder)?, placeholder.len())];
    if body.starts_with("FOR ") {
        raw_fields.push((body.find("0 TO")?, 1));
        raw_fields.push((body.find("10 DO")?, 2));
    }
    if body.starts_with("CASE ") {
        raw_fields.push((body.find("0: ")?, 1));
    }
    let mut offset = 0;
    for line in body.split_inclusive('\n') {
        let content = line.trim_end_matches('\n');
        if content.trim().is_empty() && !content.is_empty() {
            raw_fields.push((offset + content.len(), 0));
        } else if content.starts_with("    ") && (content.trim() == ";" || content.contains("0: ;"))
        {
            raw_fields.push((offset + content.find(';')?, 0));
        }
        offset += line.len();
    }
    let base = source[..replace.start].chars().count();
    let map = |at: usize| {
        base + body[..at].chars().count()
            + body[..at].bytes().filter(|c| *c == b'\n').count()
                * (newline.chars().count() + indent.chars().count() - 1)
    };
    let fields: Vec<_> = raw_fields
        .into_iter()
        .map(|(at, length)| map(at)..map(at + length))
        .collect();
    let selection = fields.first()?.clone();
    let exit = base + insert.chars().count();
    Some(Prepared {
        insert,
        selection,
        fields,
        exit,
    })
}
#[derive(Default)]
pub struct Session {
    source: String,
    fields: Vec<Range<usize>>,
    current: usize,
    exit: usize,
}
impl Session {
    pub fn start(&mut self, source: &str, prepared: &Prepared) {
        self.source = source.to_owned();
        self.fields = prepared.fields.clone();
        self.current = 0;
        self.exit = prepared.exit;
    }
    pub fn cancel(&mut self) {
        *self = Self::default();
    }
    pub fn active(&self) -> bool {
        !self.fields.is_empty()
    }
    pub fn can_step(&self, source: &str, selected: &Range<usize>) -> bool {
        self.source == source
            && self
                .fields
                .get(self.current)
                .is_some_and(|field| field.start <= selected.start && selected.end <= field.end)
    }
    pub fn sync(&mut self, source: &str, selected: &Range<usize>) {
        if !self.active() {
            return;
        }
        if self.source != source {
            let old: Vec<_> = self.source.chars().collect();
            let new: Vec<_> = source.chars().collect();
            let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
            let suffix = old[prefix..]
                .iter()
                .rev()
                .zip(new[prefix..].iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            let old_end = old.len() - suffix;
            let field = &self.fields[self.current];
            if prefix < field.start || old_end > field.end {
                self.cancel();
                return;
            }
            let delta = new.len() as isize - old.len() as isize;
            self.fields[self.current].end =
                self.fields[self.current].end.saturating_add_signed(delta);
            for (index, field) in self.fields.iter_mut().enumerate() {
                if index != self.current && field.start >= old_end {
                    field.start = field.start.saturating_add_signed(delta);
                    field.end = field.end.saturating_add_signed(delta);
                }
            }
            if self.exit >= old_end {
                self.exit = self.exit.saturating_add_signed(delta);
            }
            self.source = source.to_owned();
        }
        if !self.can_step(source, selected) {
            self.cancel();
        }
    }
    pub fn step(
        &mut self,
        source: &str,
        selected: &Range<usize>,
        previous: bool,
    ) -> Option<Range<usize>> {
        self.sync(source, selected);
        if !self.can_step(source, selected) {
            return None;
        }
        if previous {
            self.current = self.current.saturating_sub(1);
        } else if self.current + 1 < self.fields.len() {
            self.current += 1;
        } else {
            let at = self.exit;
            self.cancel();
            return Some(at..at);
        }
        Some(self.fields[self.current].clone())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn surround_loops_preserve_body_and_track_unicode_field_edits() {
        let source = "// before\n    condition := index + 10;\n// after";
        let start = source.find("condition").unwrap();
        let end = source.find("// after").unwrap();
        let selected = start..end;
        for (kind, header, footer) in [
            (Surround::For, "FOR index := 0 TO 10 DO", "END_FOR;"),
            (Surround::Repeat, "REPEAT", "END_REPEAT;"),
        ] {
            let (replace, prepared) = surround(
                source,
                selected.clone(),
                st_language::Dialect::Portable,
                kind,
            )
            .unwrap();
            let mut text = source.to_owned();
            text.replace_range(replace, &prepared.insert);
            assert!(text.contains(&format!("    {header}\n        condition := index + 10;\n")));
            assert!(text.ends_with(&format!("    {footer}\n// after")));
            let field = &prepared.fields[0];
            let first = text
                .chars()
                .skip(field.start)
                .take(field.len())
                .collect::<String>();
            assert_eq!(
                first,
                if matches!(kind, Surround::For) {
                    "index"
                } else {
                    "condition"
                }
            );
            let mut session = Session::default();
            session.start(&text, &prepared);
            let replacement = "MåleTeller";
            text.replace_range(
                st_language::char_to_byte(&text, field.start)
                    ..st_language::char_to_byte(&text, field.end),
                replacement,
            );
            let caret = field.start + replacement.chars().count();
            session.sync(&text, &(caret..caret));
            assert!(session.active());
            let mut current = caret..caret;
            if matches!(kind, Surround::For) {
                for expected in ["0", "10"] {
                    current = session.step(&text, &current, false).unwrap();
                    assert_eq!(
                        text.chars()
                            .skip(current.start)
                            .take(current.len())
                            .collect::<String>(),
                        expected
                    );
                }
            }
            session.step(&text, &current, false).unwrap();
            assert!(!session.active());
        }
    }
    #[test]
    fn surround_variants_keep_body_and_offer_correct_fields() {
        let source = "\tMåling := Måling + 1;\r\n";
        for (kind, opening, closing) in [
            (Surround::IfElse, "IF condition THEN", "END_IF;"),
            (Surround::While, "WHILE condition DO", "END_WHILE;"),
        ] {
            let (replace, prepared) = surround(
                source,
                1..source.chars().count(),
                st_language::Dialect::Portable,
                kind,
            )
            .unwrap();
            let mut text = source.to_owned();
            text.replace_range(replace, &prepared.insert);
            assert!(text.starts_with(&format!("\t{opening}\r\n    \tMåling := Måling + 1;\r\n")));
            assert!(text.ends_with(&format!("\t{closing}\r\n")));
            assert_eq!(
                text.chars()
                    .skip(prepared.selection.start)
                    .take(prepared.selection.len())
                    .collect::<String>(),
                "condition"
            );
            let mut session = Session::default();
            session.start(&text, &prepared);
            let target = session.step(&text, &prepared.selection, false).unwrap();
            if matches!(kind, Surround::IfElse) {
                assert!(session.active());
                let at = st_language::char_to_byte(&text, target.start);
                assert!(text[..at].ends_with("ELSE\r\n\t    "));
                assert!(text[at..].starts_with("\r\n\tEND_IF;"));
            } else {
                assert!(!session.active());
                assert_eq!(target.start, prepared.exit);
            }
        }
    }
    #[test]
    fn surround_preserves_complete_lines_unicode_crlf_and_comments() {
        let source =
            "IF Ready THEN\r\n    Måling := 1;\r\n    // keep this\r\n    Lamp := TRUE;\r\nEND_IF;";
        let first = source.find("Måling").unwrap();
        let last = source.find("END_IF").unwrap();
        let range = source[..first].chars().count()..source[..last].chars().count();
        let (replace, prepared) =
            surround_if(source, range, st_language::Dialect::Portable).unwrap();
        let mut result = source.to_owned();
        result.replace_range(replace, &prepared.insert);
        assert_eq!(result, "IF Ready THEN\r\n    IF condition THEN\r\n        Måling := 1;\r\n        // keep this\r\n        Lamp := TRUE;\r\n    END_IF;\r\nEND_IF;");
        assert_eq!(
            result
                .chars()
                .skip(prepared.selection.start)
                .take(prepared.selection.len())
                .collect::<String>(),
            "condition"
        );
        assert!(
            surround_if("(* first\nsecond *)", 9..15, st_language::Dialect::Portable).is_none()
        );
        assert!(surround_if("   ", 0..3, st_language::Dialect::Portable).is_none());
    }
    #[test]
    fn catalog_respects_comments_strings_and_identifier_boundaries() {
        let body = st_language::SNIPPETS[0].1;
        let dialect = st_language::Dialect::Portable;
        for (source, at) in [
            ("// IF", 5),
            ("(* IF *)", 5),
            ("'IF'", 3),
            ("'IF", 3),
            ("IFEnabled", 2),
        ] {
            assert!(
                insertion_range(source, at..at, body, dialect).is_none(),
                "{source}"
            );
        }
        for source in ["(* done *)", "'done'", "// done\n", "IF"] {
            let at = source.chars().count();
            assert!(
                insertion_range(source, at..at, body, dialect).is_some(),
                "{source}"
            );
        }
        assert_eq!(
            insertion_range("IFEnabled", 0..9, body, dialect),
            Some(0..9)
        );
    }
    #[test]
    fn catalog_insertion_replaces_selected_text_or_matching_keyword_prefix_only() {
        let body = st_language::SNIPPETS
            .iter()
            .find(|(name, _)| *name == "WHILE … DO")
            .unwrap()
            .1;
        let source = "// Måling\r\n    WH";
        let end = source.chars().count();
        let range =
            insertion_range(source, end..end, body, st_language::Dialect::Portable).unwrap();
        assert_eq!(&source[range], "WH");
        let source = "Enable";
        assert_eq!(
            insertion_range(source, 6..6, body, st_language::Dialect::Portable),
            Some(6..6)
        );
        assert_eq!(
            insertion_range(source, 0..6, body, st_language::Dialect::Portable),
            Some(0..6)
        );
        for &(_, body) in st_language::SNIPPETS {
            assert!(prepare("", 0..0, body).is_some());
        }
    }
    #[test]
    fn session_tracks_unicode_field_edits_tab_order_and_cancels_unrelated_changes() {
        let prepared = prepare("", 0..0, "FOR index := 0 TO 10 DO\n    \nEND_FOR;").unwrap();
        let mut text = prepared.insert.clone();
        let mut session = Session::default();
        session.start(&text, &prepared);
        let first = prepared.selection.clone();
        let start = st_language::char_to_byte(&text, first.start);
        let end = st_language::char_to_byte(&text, first.end);
        text.replace_range(start..end, "MåleTeller");
        let selected = first.start + 10..first.start + 10;
        session.sync(&text, &selected);
        assert!(session.active());
        let lower = session.step(&text, &selected, false).unwrap();
        assert_eq!(
            text.chars()
                .skip(lower.start)
                .take(lower.len())
                .collect::<String>(),
            "0"
        );
        let at = st_language::char_to_byte(&text, lower.start);
        let end = st_language::char_to_byte(&text, lower.end);
        text.replace_range(at..end, "123");
        let caret = lower.start + 3..lower.start + 3;
        session.sync(&text, &caret);
        let lower = lower.start..lower.start + 3;
        let upper = session.step(&text, &caret, false).unwrap();
        assert_eq!(
            text.chars()
                .skip(upper.start)
                .take(upper.len())
                .collect::<String>(),
            "10"
        );
        assert_eq!(session.step(&text, &upper, true), Some(lower.clone()));
        let upper = session.step(&text, &lower, false).unwrap();
        let body = session.step(&text, &upper, false).unwrap();
        assert!(body.is_empty());
        let exit = session.step(&text, &body, false).unwrap();
        assert_eq!(exit.start, text.chars().count());
        assert!(!session.active());
        session.start(&prepared.insert, &prepared);
        session.sync(&format!("// changed\n{}", prepared.insert), &first);
        assert!(!session.active());
    }
    #[test]
    fn snippets_keep_nested_indentation_crlf_and_unicode_placeholder_ranges() {
        let mut source = "// Måling\r\n    IF".to_owned();
        let start = source.find("IF").unwrap();
        let original = source.clone();
        let snippet = prepare(
            &source,
            start..source.len(),
            "IF condition THEN\n    \nELSE\n    \nEND_IF;",
        )
        .unwrap();
        source.replace_range(start..source.len(), &snippet.insert);
        assert_eq!(
            source,
            "// Måling\r\n    IF condition THEN\r\n        \r\n    ELSE\r\n        \r\n    END_IF;"
        );
        assert_eq!(
            source
                .chars()
                .skip(snippet.selection.start)
                .take(snippet.selection.len())
                .collect::<String>(),
            "condition"
        );
        assert!(prepare(&original, start..original.len(), "IF").is_none());
    }
    #[test]
    fn repeat_and_for_select_editable_fields() {
        for (body, field) in [
            ("REPEAT\n    \nUNTIL condition\nEND_REPEAT;", "condition"),
            ("FOR index := 0 TO 10 DO\n    \nEND_FOR;", "index"),
        ] {
            let snippet = prepare("", 0..0, body).unwrap();
            assert_eq!(
                snippet
                    .insert
                    .chars()
                    .skip(snippet.selection.start)
                    .take(snippet.selection.len())
                    .collect::<String>(),
                field
            );
        }
    }
}
