use eframe::egui;
use std::ops::Range;
pub struct ReplacePreviewRequest {
    pub source: String,
    pub edit: crate::st_spacing::Edit,
    pub selection: Range<usize>,
    pub count: usize,
}
struct MatchCache {
    source: String,
    query: String,
    sensitive: bool,
    whole: bool,
    code_only: bool,
    ranges: Vec<Range<usize>>,
}
#[derive(Default)]
pub struct Search {
    open: bool,
    focus_requested: bool,
    query: String,
    sensitive: bool,
    whole: bool,
    code_only: bool,
    current: Option<usize>,
    cache: Option<MatchCache>,
    replacement: String,
    pending: Option<(String, Range<usize>)>,
    message: String,
    notice: String,
    preview_request: Option<ReplacePreviewRequest>,
}
fn replace(
    source: &str,
    ranges: &[Range<usize>],
    replacement: &str,
) -> Result<(String, Range<usize>), String> {
    let offsets: Vec<_> = source
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(source.len()))
        .collect();
    let mut output = String::new();
    let mut end = 0;
    let mut first = None;
    for range in ranges {
        if range.start < end {
            continue;
        }
        let (Some(&start_byte), Some(_), Some(&last_byte)) = (
            offsets.get(range.start),
            offsets.get(range.end),
            offsets.get(end),
        ) else {
            return Err("Invalid search range".into());
        };
        output.push_str(&source[last_byte..start_byte]);
        if first.is_none() {
            let start = output.chars().count();
            first = Some(start..start + replacement.chars().count());
        }
        output.push_str(replacement);
        if output.len() > 1_000_000 {
            return Err("Replacement exceeds the 1 MB editor limit".into());
        }
        end = range.end;
    }
    output.push_str(&source[offsets[end]..]);
    if output.len() > 1_000_000 {
        return Err("Replacement exceeds the 1 MB editor limit".into());
    }
    Ok((output, first.unwrap_or(0..0)))
}
fn matches(
    source: &str,
    query: &str,
    sensitive: bool,
    whole: bool,
    code_only: bool,
) -> Vec<Range<usize>> {
    let text: Vec<_> = source.chars().collect();
    let needle: Vec<_> = query.chars().collect();
    if needle.is_empty() || needle.len() > text.len() {
        return vec![];
    }
    let excluded: Vec<bool> = if code_only {
        st_language::lex(source, st_language::Dialect::Portable)
            .into_iter()
            .flat_map(|token| {
                std::iter::repeat_n(
                    matches!(
                        token.kind,
                        st_language::Kind::Comment | st_language::Kind::String
                    ),
                    source[token.bytes].chars().count(),
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    text.windows(needle.len())
        .enumerate()
        .filter(|(start, window)| {
            let word = |ch: char| ch.is_alphanumeric() || ch == '_';
            let end = start + needle.len();
            if code_only && excluded[*start..end].iter().any(|excluded| *excluded) {
                return false;
            }
            if whole && (*start > 0 && word(text[start - 1]) || end < text.len() && word(text[end]))
            {
                return false;
            }
            window.iter().zip(&needle).all(|(a, b)| {
                if sensitive {
                    a == b
                } else {
                    a.to_lowercase().eq(b.to_lowercase())
                }
            })
        })
        .take(10000)
        .map(|(i, _)| i..i + needle.len())
        .collect()
}
impl Search {
    pub fn take_preview(&mut self) -> Option<ReplacePreviewRequest> {
        self.preview_request.take()
    }
    pub fn finish_preview(&mut self) {
        self.open = true;
        self.focus_requested = false;
    }
    pub(crate) fn preview_all(&mut self, source: &str, replacement: &str) -> bool {
        self.preview_request = None;
        if self.query.contains(['\n', '\r']) || replacement.contains(['\n', '\r']) {
            self.message =
                "Replacement preview supports single-line search and replacement text.".into();
            return false;
        }
        let ranges = matches(
            source,
            &self.query,
            self.sensitive,
            self.whole,
            self.code_only,
        );
        if ranges.is_empty() || ranges.len() >= 10000 {
            self.message =
                "Refine the search to between 1 and 9999 matches before previewing replacements."
                    .into();
            return false;
        }
        let mut end = 0;
        let ranges: Vec<_> = ranges
            .into_iter()
            .filter(|range| {
                if range.start < end {
                    false
                } else {
                    end = range.end;
                    true
                }
            })
            .collect();
        match replace(source, &ranges, replacement) {
            Ok((text, selection)) if text != source => {
                self.preview_request = Some(ReplacePreviewRequest {
                    source: source.into(),
                    edit: crate::st_spacing::Edit { text, selection },
                    selection: ranges[0].clone(),
                    count: ranges.len(),
                });
                self.pending = None;
                self.open = false;
                self.focus_requested = false;
                self.message.clear();
                true
            }
            Ok(_) => {
                self.message = "No replacement changes are needed.".into();
                false
            }
            Err(message) => {
                self.message = message;
                false
            }
        }
    }
    pub fn open_literal(
        &mut self,
        source: &str,
        query: &str,
        sensitive: bool,
        whole: bool,
        code_only: bool,
        selected: Range<usize>,
    ) -> bool {
        if query.is_empty() || query.chars().count() > 256 || query.contains(['\n', '\r']) {
            return false;
        }
        let ranges = matches(source, query, sensitive, whole, code_only);
        let Some(index) = ranges.iter().position(|range| *range == selected) else {
            return false;
        };
        self.query = query.into();
        self.sensitive = sensitive;
        self.whole = whole;
        self.code_only = code_only;
        self.cache = Some(MatchCache {
            source: source.into(),
            query: query.into(),
            sensitive,
            whole,
            code_only,
            ranges,
        });
        self.current = Some(index);
        self.replacement.clear();
        self.pending = None;
        self.preview_request = None;
        self.message.clear();
        self.notice =
            "Local literal Find/Replace in this source. Project source/declaration filters are not applied."
                .into();
        self.open();
        true
    }
    pub fn take_replacement(&mut self) -> Option<(String, Range<usize>)> {
        self.pending.take()
    }
    pub fn prefill_selection(&mut self, source: &str, range: Range<usize>) -> bool {
        let chars: Vec<char> = source.chars().collect();
        let Some(selected) = chars.get(range.clone()) else {
            return false;
        };
        if selected.is_empty()
            || selected.len() > 256
            || selected.contains(&'\n')
            || selected.contains(&'\r')
        {
            return false;
        }
        self.query = selected.iter().collect();
        let ranges = matches(
            source,
            &self.query,
            self.sensitive,
            self.whole,
            self.code_only,
        );
        self.current = ranges
            .iter()
            .position(|found| *found == range)
            .or_else(|| ranges.iter().position(|found| found.start >= range.start))
            .or_else(|| (!ranges.is_empty()).then_some(0));
        self.cache = Some(MatchCache {
            source: source.into(),
            query: self.query.clone(),
            sensitive: self.sensitive,
            whole: self.whole,
            code_only: self.code_only,
            ranges,
        });
        self.message.clear();
        self.notice.clear();
        true
    }
    #[cfg(test)]
    pub fn current_for_test(&self) -> Option<usize> {
        self.current
    }
    #[cfg(test)]
    pub fn query_for_test(&self) -> &str {
        &self.query
    }
    pub fn open(&mut self) {
        self.open = true;
        self.focus_requested = true;
    }
    pub fn show(&mut self, ui: &mut egui::Ui, source: &str) -> Option<Range<usize>> {
        let focus = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F))
            || std::mem::take(&mut self.focus_requested);
        if focus {
            self.open = true;
        }
        if !self.open {
            return None;
        }
        let mut step = 0;
        let query_id = ui.make_persistent_id("st-find-query");
        let query_focused = ui.memory(|m| m.has_focus(query_id));
        ui.input_mut(|i| {
            if i.consume_key(egui::Modifiers::SHIFT, egui::Key::F3)
                || (query_focused && i.consume_key(egui::Modifiers::SHIFT, egui::Key::Enter))
            {
                step = -1;
            } else if i.consume_key(egui::Modifiers::NONE, egui::Key::F3)
                || (query_focused && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
            {
                step = 1;
            }
            if i.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
                self.open = false;
            }
        });
        if !self.open {
            return None;
        }
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            let response = ui.add(
                crate::theme::field(&mut self.query)
                    .id(query_id)
                    .char_limit(256)
                    .hint_text(crate::theme::hint(crate::i18n::tr("Søk i denne editoren …"))),
            );
            if focus {
                response.request_focus();
            }
            changed |= response.changed();
            changed |= ui
                .checkbox(
                    &mut self.sensitive,
                    crate::i18n::tr("Skill store/små bokstaver"),
                )
                .changed();
            changed|=ui.checkbox(&mut self.whole,crate::i18n::tr("Whole word")).on_hover_text(crate::i18n::tr("Match complete identifiers. Letters, digits and underscores are word characters.")).changed();
            changed|=ui.checkbox(&mut self.code_only,crate::i18n::tr("Code only")).on_hover_text(crate::i18n::tr("Exclude ST comments and string literals from search and replacement.")).changed();
            if ui.button(crate::i18n::tr("Forrige treff")).clicked() {
                step = -1;
            }
            if ui.button(crate::i18n::tr("Neste treff")).clicked() {
                step = 1;
            }
            if ui
                .small_button("×")
                .on_hover_text(crate::i18n::tr("Lukk (Esc)"))
                .clicked()
            {
                self.open = false;
            }
        });
        if changed {
            self.notice.clear();
        }
        if !self.notice.is_empty() {
            ui.weak(&self.notice);
        }
        let stale = self.cache.as_ref().is_none_or(|cache| {
            cache.source != source
                || cache.query != self.query
                || cache.sensitive != self.sensitive
                || cache.whole != self.whole
                || cache.code_only != self.code_only
        });
        if stale {
            let ranges = matches(
                source,
                &self.query,
                self.sensitive,
                self.whole,
                self.code_only,
            );
            self.current = if ranges.is_empty() { None } else { Some(0) };
            self.cache = Some(MatchCache {
                source: source.into(),
                query: self.query.clone(),
                sensitive: self.sensitive,
                whole: self.whole,
                code_only: self.code_only,
                ranges,
            });
        }
        let ranges = &self.cache.as_ref().unwrap().ranges;
        let mut preview_all = false;
        ui.horizontal_wrapped(|ui| {
            ui.add(
                crate::theme::field(&mut self.replacement)
                    .id_salt("st-replace-text")
                    .char_limit(1024)
                    .hint_text(crate::theme::hint(crate::i18n::tr("Erstatt med …"))),
            );
            let index = self.current.unwrap_or(0);
            let single = ui
                .add_enabled(
                    !ranges.is_empty(),
                    egui::Button::new(crate::i18n::tr("Erstatt treff")),
                )
                .clicked();
            let all = ui
                .add_enabled(
                    !ranges.is_empty() && ranges.len() < 10000,
                    egui::Button::new(crate::i18n::tr("Preview Replace all…")),
                )
                .clicked();
            preview_all = all;
            if single {
                let selected = &ranges[index..index + 1];
                match replace(source, selected, &self.replacement) {
                    Ok((text, range)) if text != source => {
                        self.pending = Some((text, range));
                        self.message.clear();
                    }
                    Ok(_) => {}
                    Err(error) => self.message = error,
                }
            }
        });
        if !self.message.is_empty() {
            ui.colored_label(crate::theme::error(), &self.message);
        }
        if ranges.is_empty() {
            crate::theme::note(ui, crate::i18n::tr("Ingen treff"));
            return None;
        }
        if step != 0 {
            let index = self.current.unwrap_or(0) as isize;
            self.current = Some((index + step).rem_euclid(ranges.len() as isize) as usize);
        }
        let index = self.current.unwrap_or(0);
        crate::theme::note(
            ui,
            format!(
                "{} / {}{}",
                index + 1,
                ranges.len(),
                if ranges.len() == 10000 { "+" } else { "" }
            ),
        );
        let found = if step != 0 || changed {
            Some(ranges[index].clone())
        } else {
            None
        };
        if preview_all {
            let replacement = self.replacement.clone();
            self.preview_all(source, &replacement);
        }
        found
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn selection_prefill_anchors_current_occurrence_and_filtered_matches() {
        let mut search = super::Search::default();
        assert!(search.prefill_selection("ø foo foo foo", 6..9));
        assert_eq!(search.current, Some(1));
        assert_eq!(search.cache.as_ref().unwrap().ranges[1], 6..9);
        search.code_only = true;
        assert!(search.prefill_selection("foo (* foo *) foo", 7..10));
        assert_eq!(search.current, Some(1));
        assert_eq!(search.cache.as_ref().unwrap().ranges[1], 14..17);
        assert!(search.prefill_selection("foo (* foo *)", 7..10));
        assert_eq!(search.current, Some(0));
        assert!(search.prefill_selection("(* foo *)", 3..6));
        assert_eq!(search.current, None);
    }

    #[test]
    fn selection_prefill_preserves_options_and_rejects_invalid_selection() {
        let mut search = super::Search {
            sensitive: true,
            whole: true,
            code_only: true,
            ..Default::default()
        };
        assert!(search.prefill_selection("ø PumpCount", 2..11));
        assert_eq!(search.query, "PumpCount");
        assert!(search.sensitive && search.whole && search.code_only);
        for (source, range) in [("abc", 1..1), ("abc", 0..4), ("a\nb", 0..3), ("a\rb", 0..3)] {
            assert!(!search.prefill_selection(source, range));
            assert_eq!(search.query, "PumpCount");
        }
        assert!(!search.prefill_selection(&"x".repeat(257), 0..257));
        assert_eq!(search.query, "PumpCount");
    }

    use super::*;
    #[test]
    fn opening_project_match_prefills_literal_search_and_preserves_selected_occurrence() {
        let source = "ø PumpCount PumpCount";
        let mut search = Search {
            replacement: "OldReplacement".into(),
            pending: Some(("Old edit".into(), 0..0)),
            ..Default::default()
        };
        assert!(search.open_literal(source, "PumpCount", true, true, false, 12..21));
        assert!(search.open && search.focus_requested);
        assert_eq!(search.query, "PumpCount");
        assert_eq!(search.current, Some(1));
        assert!(
            search.sensitive
                && search.whole
                && search.replacement.is_empty()
                && search.pending.is_none()
        );
        assert!(search.notice.contains("filters are not applied"));
        assert!(!search.open_literal(source, "PumpCount", true, true, false, 0..9));
        assert_eq!(search.current, Some(1));
        assert!(!search.open_literal("a\nb", "a\nb", true, true, false, 0..3));
        assert!(!search.open_literal("", "", true, true, false, 0..0));
    }
    #[test]
    fn replace_all_preview_is_read_only_and_uses_current_filtered_nonoverlapping_matches() {
        let source = "Pump PumpExtra // Pump\nLabel := 'Pump';";
        let mut search = Search {
            query: "Pump".into(),
            whole: true,
            code_only: true,
            ..Default::default()
        };
        assert!(search.preview_all(source, "Counter"));
        assert!(search.pending.is_none());
        let request = search.take_preview().unwrap();
        assert_eq!(request.source, source);
        assert_eq!(
            request.edit.text,
            "Counter PumpExtra // Pump\nLabel := 'Pump';"
        );
        assert_eq!(request.count, 1);
        assert_eq!(request.selection, 0..4);
        search.query = "aa".into();
        search.whole = false;
        search.code_only = false;
        assert!(search.preview_all("aaaa", "X"));
        let request = search.take_preview().unwrap();
        assert_eq!(request.count, 2);
        assert_eq!(request.edit.text, "XX");
        assert!(!search.preview_all("aaaa", "X\n"));
        assert!(!search.preview_all(&"a".repeat(20000), "X"));
    }
    #[test]
    fn code_only_replace_preserves_nested_comments_and_both_string_forms() {
        let source="(* Måling 😀 PumpCount (* PumpCount *) *)\nPumpCount := 1; // PumpCount\nLabel := 'PumpCount';\nWide := \"PumpCount\";\nPumpCountExtra := 2;";
        let ranges = matches(source, "PumpCount", true, true, true);
        assert_eq!(ranges.len(), 1);
        assert_eq!(
            replace(source, &ranges, "Counter").unwrap().0,
            source.replace("PumpCount := 1", "Counter := 1")
        );
        let source = "(* Pump *) Pump";
        let mut search = Search::default();
        assert!(search.open_literal(source, "Pump", true, true, true, 11..15));
        assert!(search.whole && search.code_only);
        assert!(!search.open_literal(source, "Pump", true, true, true, 3..7));
    }
    #[test]
    fn code_only_toggle_invalidates_local_search_cache() {
        let ctx = egui::Context::default();
        let source = "Pump // Pump\nLabel := 'Pump';";
        let mut search = Search {
            open: true,
            query: "Pump".into(),
            ..Default::default()
        };
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                search.show(ui, source);
            });
        });
        assert_eq!(search.cache.as_ref().unwrap().ranges.len(), 3);
        search.code_only = true;
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                search.show(ui, source);
            });
        });
        assert_eq!(search.cache.as_ref().unwrap().ranges.len(), 1);
        assert!(search.cache.as_ref().unwrap().code_only);
    }
    #[test]
    fn whole_word_replace_preserves_identifier_prefixes_digits_and_underscores() {
        let source =
            "PumpCount PumpCountExtra _PumpCount PumpCount_ PumpCount1 (PumpCount) pumpcount";
        let ranges = matches(source, "PumpCount", true, true, false);
        assert_eq!(ranges.len(), 2);
        assert_eq!(
            replace(source, &ranges, "Counter").unwrap().0,
            "Counter PumpCountExtra _PumpCount PumpCount_ PumpCount1 (Counter) pumpcount"
        );
        assert_eq!(matches(source, "PumpCount", false, true, false).len(), 3);
        let source = "Å Måling Måling1 _Måling Måling_ (MÅLING)";
        assert_eq!(
            replace(source, &matches(source, "måling", false, true, false), "X")
                .unwrap()
                .0,
            "Å X Måling1 _Måling Måling_ (X)"
        );
    }
    #[test]
    fn whole_word_toggle_invalidates_local_search_cache() {
        let ctx = egui::Context::default();
        let source = "Pump PumpExtra Pump";
        let mut search = Search {
            open: true,
            query: "Pump".into(),
            ..Default::default()
        };
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                search.show(ui, source);
            });
        });
        assert_eq!(search.cache.as_ref().unwrap().ranges.len(), 3);
        search.whole = true;
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                search.show(ui, source);
            });
        });
        assert_eq!(search.cache.as_ref().unwrap().ranges.len(), 2);
        assert!(search.cache.as_ref().unwrap().whole);
    }
    #[test]
    fn replacement_handles_unicode_overlap_deletion_and_size_limit() {
        assert_eq!(
            replace("ø foo FOO", &[2..5, 6..9], "æ").unwrap(),
            ("ø æ æ".into(), 2..3)
        );
        assert_eq!(replace("aaaa", &[0..2, 1..3, 2..4], "X").unwrap().0, "XX");
        assert_eq!(
            replace("foo", std::slice::from_ref(&(0..3)), "").unwrap().0,
            ""
        );
        assert!(replace("foo", std::slice::from_ref(&(0..3)), &"x".repeat(1_000_001)).is_err());
    }
    #[test]
    fn navigation_wraps_and_enter_remains_available_outside_search_field() {
        let ctx = egui::Context::default();
        let mut search = Search {
            open: true,
            query: "foo".into(),
            ..Default::default()
        };
        let mut found = None;
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                search.show(ui, "ø foo foo");
            });
        });
        for expected in [6..9, 2..5] {
            let input = egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::F3,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            };
            let _ = procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    found = search.show(ui, "ø foo foo");
                });
            });
            assert_eq!(found, Some(expected));
        }
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = procerion_ui::preview::run(&ctx, input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                search.show(ui, "ø foo foo");
                assert!(ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)));
            });
        });
    }
    #[test]
    fn finds_unicode_by_character_offset_and_bounds_results() {
        assert_eq!(
            matches("øØ foo FOO", "foo", false, false, false),
            vec![3..6, 7..10]
        );
        assert_eq!(matches("øØ foo FOO", "foo", true, false, false), vec![3..6]);
        assert_eq!(matches("øØ", "Ø", false, false, false), vec![0..1, 1..2]);
        assert!(matches("text", "", false, false, false).is_empty());
        assert_eq!(
            matches(&"a".repeat(20000), "a", true, false, false).len(),
            10000
        );
    }
}
