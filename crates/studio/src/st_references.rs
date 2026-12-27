//! Local lexical reference navigation; no project-wide or type resolution.
use eframe::egui;
use std::ops::Range;
#[derive(Default)]
pub struct References {
    open: bool,
    source: String,
    rows: Vec<(Range<usize>, usize, String)>,
    total: usize,
    filter: String,
}
impl References {
    pub fn request(&mut self, source: &str, cursor: usize, dialect: st_language::Dialect) {
        let ranges = st_language::references(source, cursor, dialect);
        self.total = ranges.len();
        self.rows.clear();
        self.filter.clear();
        self.source = source.into();
        self.open = true;
        let mut ranges = ranges.into_iter().take(2000).peekable();
        let mut offset = 0;
        for (line_number, line) in source.split_inclusive('\n').enumerate() {
            let end = offset + line.chars().count();
            while ranges.peek().is_some_and(|range| range.start < end) {
                let range = ranges.next().unwrap();
                self.rows.push((
                    range,
                    line_number + 1,
                    line.trim().chars().take(160).collect(),
                ));
            }
            offset = end;
        }
    }
    fn visible_text(&self) -> String {
        let filter = self.filter.to_lowercase();
        self.rows
            .iter()
            .filter(|(_, _, preview)| filter.is_empty() || preview.to_lowercase().contains(&filter))
            .map(|(_, line, preview)| format!("{line}: {preview}"))
            .collect::<Vec<_>>()
            .join("\n")
    }
    pub fn show(&mut self, ui: &mut egui::Ui, source: &str) -> Option<Range<usize>> {
        if !self.open {
            return None;
        }
        let mut open = self.open;
        let mut chosen = None;
        egui::Window::new(crate::i18n::tr("Lokale symbolreferanser"))
            .id(ui.make_persistent_id("st-local-references"))
            .open(&mut open)
            .default_width(540.)
            .show(ui.ctx(), |ui| {
                if self.source != source {
                    ui.label(crate::i18n::tr(
                        "Kilden er endret; kjør referansesøket på nytt",
                    ));
                    return;
                }
                crate::theme::note(
                    ui,
                    crate::i18n::tr("Lokalt tekstbasert oppslag, inkludert deklarasjonen"),
                );
                ui.label(format!("{}: {}", crate::i18n::tr("Treff"), self.total));
                if self.total == 0 {
                    ui.label(crate::i18n::tr(
                        "Ingen entydig lokal symboldeklarasjon funnet",
                    ));
                }
                ui.add(
                    crate::theme::field(&mut self.filter)
                        .hint_text(crate::theme::hint(crate::i18n::tr("Filtrer referanser …"))),
                );
                let filter = self.filter.to_lowercase();
                if ui
                    .button(crate::i18n::tr("Kopier viste referanser"))
                    .clicked()
                {
                    ui.ctx().copy_text(self.visible_text());
                }
                egui::ScrollArea::vertical()
                    .max_height(320.)
                    .show(ui, |ui| {
                        for (range, line, preview) in &self.rows {
                            if !filter.is_empty() && !preview.to_lowercase().contains(&filter) {
                                continue;
                            }
                            if ui
                                .selectable_label(false, format!("{line}: {preview}"))
                                .clicked()
                            {
                                chosen = Some(range.clone());
                            }
                        }
                    });
                if self.total > 2000 {
                    crate::theme::note(ui, crate::i18n::tr("Viser de første 2000 treffene"));
                }
            });
        self.open = open && chosen.is_none();
        chosen
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copying_references_respects_filter_and_new_search_clears_it() {
        let source = "PROGRAM P\nVAR Lamp:BOOL; END_VAR\nLamp := TRUE;\nLamp := FALSE;";
        let mut references = References::default();
        references.request(
            source,
            source.find("Lamp :=").unwrap() + 2,
            st_language::Dialect::Portable,
        );
        references.filter = "true".into();
        assert_eq!(references.visible_text(), "3: Lamp := TRUE;");
        references.filter = "missing".into();
        assert!(references.visible_text().is_empty());
        references.request(
            source,
            source.find("Lamp :=").unwrap() + 2,
            st_language::Dialect::Portable,
        );
        assert!(references.filter.is_empty());
        assert_eq!(references.visible_text().lines().count(), 3);
    }
    #[test]
    fn source_port_references_include_declaration_and_only_selected_instance() {
        let source = include_str!("../../../examples/st/block-navigation.st");
        let cursor = source[..source.rfind("Motor.Ready").unwrap() + "Motor.Ready".len()]
            .chars()
            .count();
        let mut references = References::default();
        references.request(source, cursor, st_language::Dialect::Portable);
        assert_eq!(references.total, 3);
        assert!(references
            .rows
            .iter()
            .all(|(_, _, line)| !line.contains("Other.Ready")));
        assert!(references.open);
    }
    #[test]
    fn references_keep_unicode_character_ranges_and_line_numbers() {
        let source = "PROGRAM P\r\nVAR Øvelse : BOOL; END_VAR\r\nØvelse := NOT Øvelse;";
        let mut references = References::default();
        references.request(
            source,
            source.chars().count() - 2,
            st_language::Dialect::Portable,
        );
        assert_eq!(references.total, 3);
        assert_eq!(
            references.rows.iter().map(|r| r.1).collect::<Vec<_>>(),
            vec![2, 3, 3]
        );
        for (range, _, _) in references.rows {
            assert_eq!(
                source
                    .chars()
                    .skip(range.start)
                    .take(range.len())
                    .collect::<String>(),
                "Øvelse"
            );
        }
    }
}
