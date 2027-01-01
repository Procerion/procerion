//! Read-only declaration preview; navigation is delegated to the editor's existing resolver.
use eframe::egui;
use std::ops::Range;
pub struct Definition {
    pub name: String,
    pub location: String,
    pub datatype: String,
    pub signature: String,
    pub documentation: String,
    pub rows: Vec<(usize, String, bool)>,
    pub stamp: Option<(String, u64, bool)>,
    target_source: String,
    declaration_line: usize,
    context_lines: usize,
}
impl Definition {
    pub fn new(source: &str, line: usize, name: String, location: String) -> Option<Self> {
        if line == 0 || source.lines().nth(line - 1).is_none() {
            return None;
        }
        let mut definition = Self {
            name,
            location,
            datatype: String::new(),
            signature: String::new(),
            documentation: String::new(),
            rows: Vec::new(),
            stamp: None,
            target_source: source.into(),
            declaration_line: line,
            context_lines: 9,
        };
        definition.set_context(9);
        Some(definition)
    }
    fn set_context(&mut self, lines: usize) {
        self.context_lines = lines.clamp(9, 200);
        let start = self.declaration_line.saturating_sub(4);
        self.rows = self
            .target_source
            .lines()
            .enumerate()
            .skip(start)
            .take(self.context_lines)
            .map(|(index, text)| {
                let mut preview = text.chars().take(500).collect::<String>();
                if text.chars().count() > 500 {
                    preview.push('…');
                }
                (index + 1, preview, index + 1 == self.declaration_line)
            })
            .collect();
    }
}
#[derive(Default)]
pub struct Peek {
    pub open: bool,
    pub source: String,
    pub cursor: usize,
    pub target: Option<Range<usize>>,
    pub definition: Option<Definition>,
    pub semantic: bool,
}
impl Peek {
    pub fn begin(
        &mut self,
        source: &str,
        cursor: usize,
        semantic: bool,
        definition: Option<Definition>,
        target: Option<Range<usize>>,
    ) {
        *self = Self {
            open: true,
            source: source.into(),
            cursor,
            semantic,
            definition,
            target,
        };
    }
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        id: egui::Id,
        current: bool,
        dialect: st_language::Dialect,
    ) -> bool {
        if !self.open {
            return false;
        }
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.open = false;
            return false;
        }
        let enter =
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        let mut navigate = enter && current && self.definition.is_some();
        let response = egui::Modal::new(id.with("peek-definition")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 60.).clamp(220., 760.));
            ui.heading(crate::i18n::tr("Peek Definition"));
            if !current { ui.label(crate::i18n::tr("Source or analysis changed. Close and peek again.")); }
            else if let Some(definition) = &mut self.definition {
                ui.strong(&definition.name);
                ui.weak(&definition.location);
                if !definition.datatype.is_empty() { ui.monospace(&definition.datatype); }
                if !definition.signature.is_empty() { ui.label(crate::editor::highlight(&definition.signature, dialect, ui.visuals().dark_mode)); }
                if !definition.documentation.is_empty() {
                    egui::ScrollArea::vertical().id_salt("peek-documentation").max_height((ctx.content_rect().height() * 0.18).min(140.)).show(ui, |ui| {
                        ui.label(&definition.documentation);
                    });
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Context"));
                    let mut count = definition.context_lines;
                    egui::ComboBox::from_id_salt("peek-context-lines").selected_text(crate::i18n::format("{} lines", &[&count.to_string()])).show_ui(ui, |ui| {
                        for lines in [9, 25, 75, 200] { ui.selectable_value(&mut count, lines, crate::i18n::format("{} lines", &[&lines.to_string()])); }
                    });
                    if count != definition.context_lines { definition.set_context(count); }
                    if let (Some(first), Some(last)) = (definition.rows.first(), definition.rows.last()) {
                        ui.weak(crate::i18n::format("Lines {}–{}", &[&first.0.to_string(), &last.0.to_string()]));
                    }
                });
                egui::ScrollArea::both().max_height((ctx.content_rect().height() * 0.35).min(320.)).show(ui, |ui| {
                    for (line, text, selected) in &definition.rows {
                        egui::Frame::NONE.fill(if *selected { crate::theme::accent().linear_multiply(0.12) } else { egui::Color32::TRANSPARENT }).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.monospace(format!("{line:>4}"));
                                ui.label(crate::editor::highlight(text, dialect, ui.visuals().dark_mode));
                            });
                        });
                    }
                });
                ui.weak(if self.semantic { crate::i18n::tr("Resolved by the current ST analysis.") } else { "Local source lookup. Check ST for analyzed symbol resolution." });
            } else { ui.label(crate::i18n::tr("No declaration preview is available at this position. Check ST for project symbols.")); }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.add_enabled(current && self.definition.is_some(), egui::Button::new(crate::i18n::tr("Open Declaration")).shortcut_text("Enter")).clicked() { navigate = true; }
                if ui.button(crate::i18n::tr("Close")).clicked() { self.open = false; }
            });
        });
        if navigate || response.should_close() {
            self.open = false;
        }
        navigate
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn context_expansion_is_bounded_and_keeps_declaration_and_original_source() {
        let source = (1..=400)
            .map(|n| format!("    Måling_{n} : INT;\r\n"))
            .collect::<String>();
        let mut preview =
            Definition::new(&source, 100, "Måling_100".into(), "Main:100".into()).unwrap();
        for (requested, count) in [(25, 25), (75, 75), (usize::MAX, 200), (0, 9)] {
            preview.set_context(requested);
            assert_eq!(preview.rows.len(), count);
            assert_eq!(
                preview.rows.iter().filter(|(_, _, marked)| *marked).count(),
                1
            );
            assert_eq!(
                preview
                    .rows
                    .iter()
                    .find(|(_, _, marked)| *marked)
                    .unwrap()
                    .0,
                100
            );
            assert_eq!(preview.target_source, source);
        }
        let mut end =
            Definition::new(&source, 399, "Måling_399".into(), "Main:399".into()).unwrap();
        end.set_context(200);
        assert_eq!(end.rows.last().unwrap().0, 400);
        assert!(end.rows.len() <= 200);
    }
    #[test]
    fn enter_opens_only_current_available_declarations() {
        let ctx = egui::Context::default();
        let mut peek = Peek::default();
        peek.begin(
            "Lamp:BOOL;",
            2,
            false,
            Definition::new("Lamp:BOOL;", 1, "Lamp".into(), "Main:1".into()),
            Some(0..4),
        );
        let enter = || egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        for (current, expected) in [(false, false), (true, true)] {
            let mut navigate = false;
            let _ = procerion_ui::preview::run(
                &ctx,
                egui::RawInput {
                    events: vec![enter()],
                    ..Default::default()
                },
                |ctx| {
                    navigate = peek.show(
                        ctx,
                        egui::Id::unique("test"),
                        current,
                        st_language::Dialect::Portable,
                    );
                },
            );
            assert_eq!(navigate, expected);
        }
        assert!(!peek.open);
    }
    #[test]
    fn preview_bounds_context_preserves_unicode_and_marks_declaration() {
        let source = (1..=20)
            .map(|n| format!("Måling_{n}: INT;\r\n"))
            .collect::<String>();
        let preview = Definition::new(&source, 10, "Måling_10".into(), "Main:10".into()).unwrap();
        assert_eq!(preview.rows.len(), 9);
        assert_eq!(
            preview
                .rows
                .iter()
                .find(|(_, _, selected)| *selected)
                .unwrap()
                .1,
            "Måling_10: INT;"
        );
        assert!(Definition::new(&source, 0, "".into(), "".into()).is_none());
        assert!(Definition::new(&source, 30, "".into(), "".into()).is_none());
    }
}
