use eframe::egui;
#[derive(Default)]
pub struct GoTo {
    open: bool,
    focus: bool,
    line: String,
}
fn offset(source: &str, line: usize) -> Option<usize> {
    if line == 0 {
        return None;
    }
    if line == 1 {
        return Some(0);
    }
    source
        .chars()
        .enumerate()
        .filter(|(_, c)| *c == '\n')
        .nth(line - 2)
        .map(|(index, _)| index + 1)
}
// Lines and columns are one-based; columns count Unicode scalar values.
fn position(source: &str, input: &str) -> Option<usize> {
    let mut parts = input.trim().split(':');
    let number = |text: &str| {
        let text = text.trim();
        if text.is_empty() || !text.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        text.parse::<usize>().ok().filter(|&n| n > 0)
    };
    let line = number(parts.next()?)?;
    let column = parts.next().map(number).unwrap_or(Some(1))?;
    if parts.next().is_some() {
        return None;
    }
    let start = offset(source, line)?;
    let tail: String = source
        .chars()
        .skip(start)
        .take_while(|&c| c != '\n')
        .collect();
    let width = tail.strip_suffix('\r').unwrap_or(&tail).chars().count();
    if column - 1 > width {
        return None;
    }
    start.checked_add(column - 1)
}
impl GoTo {
    pub fn open(&mut self) {
        self.open = true;
        self.focus = true;
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        source: &str,
        cursor: usize,
    ) -> Option<std::ops::Range<usize>> {
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::G)) {
            self.open();
        }
        if !self.open {
            return None;
        }
        let id = ui.make_persistent_id("st-goto-line");
        if self.focus {
            let (line, column, _) = crate::st_position::position(source, cursor, cursor);
            self.line = format!("{line}:{column}");
            let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(self.line.chars().count()),
                )));
            state.store(ui.ctx(), id);
            // egui lets go of a selection in a field without the keyboard.
            ui.memory_mut(|m| m.request_focus(id));
        }
        let focused = ui.memory(|m| m.has_focus(id));
        let mut go =
            focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.open = false;
            return None;
        }
        let total = source.chars().filter(|c| *c == '\n').count() + 1;
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Gå til linje"));
            let response = ui.add(
                crate::theme::field(&mut self.line)
                    .id(id)
                    .desired_width(137.)
                    .hint_text(crate::theme::hint(crate::i18n::tr("linje:kolonne")))
                    .char_limit(32),
            );
            if std::mem::take(&mut self.focus) {
                response.request_focus();
            }
            ui.label(format!("1–{total}"));
            let valid = position(source, &self.line).is_some();
            go |= ui
                .add_enabled(valid, egui::Button::new(crate::i18n::tr("Gå")))
                .clicked();
            if ui
                .small_button("×")
                .on_hover_text(crate::i18n::tr("Lukk (Esc)"))
                .clicked()
            {
                self.open = false;
            }
        });
        if go {
            if let Some(index) = position(source, &self.line) {
                self.open = false;
                return Some(index..index);
            }
        }
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opening_prefills_and_selects_current_position_without_changing_source() {
        let ctx = egui::Context::default();
        let mut goto = GoTo::default();
        goto.open();
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(goto.show(ui, "abc\nxy", 5).is_none());
                let id = ui.make_persistent_id("st-goto-line");
                let selection = egui::text_edit::TextEditState::load(ui, id)
                    .unwrap()
                    .cursor
                    .char_range()
                    .unwrap();
                assert_eq!(
                    selection
                        .primary
                        .index
                        .0
                        .abs_diff(selection.secondary.index.0),
                    3
                );
            });
        });
        assert_eq!(goto.line, "2:2");
        assert!(goto.open);
        assert!(!goto.focus);
    }
    #[test]
    fn line_column_positions_validate_unicode_crlf_and_line_end() {
        let source = "øæ\r\nabc\n";
        assert_eq!(position(source, "1:2"), Some(1));
        assert_eq!(position(source, "1:3"), Some(2));
        assert_eq!(position(source, "1:4"), None);
        assert_eq!(position(source, " 2 : 4 "), Some(7));
        assert_eq!(position(source, "3:1"), Some(8));
        assert_eq!(position(source, "2"), Some(4));
        assert_eq!(position("", "1:1"), Some(0));
        for input in [
            "0",
            "1:0",
            "2:5",
            "3:2",
            "4",
            "1:",
            ":1",
            "1:2:3",
            "-1",
            "+1",
            "999999999999999999999999999999999",
        ] {
            assert!(position(source, input).is_none(), "{input}");
        }
    }
    #[test]
    fn line_offsets_use_unicode_characters_and_include_final_empty_line() {
        assert_eq!(offset("øæ\r\nabc\n", 1), Some(0));
        assert_eq!(offset("øæ\r\nabc\n", 2), Some(4));
        assert_eq!(offset("øæ\r\nabc\n", 3), Some(8));
        assert_eq!(offset("øæ\r\nabc\n", 4), None);
        assert_eq!(offset("", 1), Some(0));
        assert_eq!(offset("a", 0), None);
        assert_eq!(offset("a", usize::MAX), None);
    }
}
