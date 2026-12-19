//! Non-editing semantic error overlays, valid only for an exact source snapshot.
use crate::{build_diagnostics, semantic::Finding};
use eframe::egui;
pub struct Mark {
    pub range: std::ops::Range<usize>,
    pub error: bool,
    pub message: String,
    pub suggestion: String,
    local: bool,
}
pub struct Marks {
    source: String,
    pub items: Vec<Mark>,
}
impl Marks {
    pub fn new<'a>(
        source: &str,
        findings: impl Iterator<Item = &'a Finding>,
        declarations: bool,
    ) -> Self {
        let mut items: Vec<Mark> = findings
            .filter(|finding| matches!(finding.severity.as_str(), "error" | "warning"))
            .filter_map(|finding| {
                let range = if declarations {
                    crate::fbd_compile::declaration_range(source, &finding.location)
                } else {
                    build_diagnostics::range(source, &finding.location)
                }?;
                Some(Mark {
                    range,
                    error: finding.severity == "error",
                    message: finding.location.message.clone(),
                    suggestion: finding.suggestion.clone(),
                    local: false,
                })
            })
            .collect();
        if items.iter().any(|mark| mark.range.is_empty()) {
            let mut position = 0;
            let tokens: std::collections::BTreeMap<_, _> =
                st_language::lex(source, st_language::Dialect::Portable)
                    .into_iter()
                    .filter_map(|token| {
                        let text = &source[token.bytes];
                        let start = position;
                        position += text.chars().count();
                        if matches!(
                            token.kind,
                            st_language::Kind::Whitespace | st_language::Kind::Comment
                        ) {
                            None
                        } else {
                            Some((
                                start,
                                start
                                    + text
                                        .chars()
                                        .take_while(|c| *c != '\n' && *c != '\r')
                                        .count(),
                            ))
                        }
                    })
                    .collect();
            for mark in &mut items {
                if mark.range.is_empty() {
                    if let Some(end) = tokens.get(&mark.range.start) {
                        mark.range.end = *end;
                    }
                }
            }
        }
        Self {
            source: source.into(),
            items,
        }
    }
    pub fn current(&self, source: &str) -> bool {
        self.source == source
    }
    pub fn local(source: &str, dialect: st_language::Dialect) -> Self {
        let findings: Vec<_> = build_diagnostics::local_structure(source, dialect)
            .into_iter()
            .map(|location| Finding {
                location,
                severity: "error".into(),
                suggestion: String::new(),
            })
            .collect();
        let mut marks = Self::new(source, findings.iter(), false);
        for mark in &mut marks.items {
            mark.local = true;
        }
        marks
    }
    /// Borrow current findings without cloning the source or diagnostic strings per frame.
    fn combined<'a>(&'a self, source: &str, compiler: Option<&'a Self>) -> Vec<&'a Mark> {
        let mut items: Vec<&Mark> = Vec::new();
        // Prefer the compiler version of identical findings, including its suggestion.
        for model in compiler
            .into_iter()
            .chain(std::iter::once(self))
            .filter(|model| model.current(source))
        {
            for mark in &model.items {
                if !items.iter().any(|old| {
                    old.range == mark.range
                        && old.error == mark.error
                        && old.message == mark.message
                }) {
                    items.push(mark);
                }
            }
        }
        items.sort_by_key(|mark| (mark.range.start, !mark.error, mark.local));
        items
    }
    fn tooltip(ui: &mut egui::Ui, items: &[&Mark], indices: &[usize]) {
        ui.set_max_width(480.);
        for (position, &index) in indices.iter().enumerate() {
            if position > 0 {
                ui.separator();
            }
            let mark = items[index];
            ui.weak(if mark.local {
                crate::i18n::tr("Local syntax check")
            } else {
                "Compiler diagnostics"
            });
            ui.colored_label(
                if mark.error {
                    crate::theme::error()
                } else {
                    crate::theme::accent()
                },
                if mark.error { crate::i18n::tr("Error") } else { crate::i18n::tr("Warning") },
            );
            ui.label(&mark.message);
            if !mark.suggestion.trim().is_empty() {
                ui.add_space(4.);
                ui.label(&mark.suggestion);
            }
        }
    }
    pub fn paint(
        &self,
        ui: &mut egui::Ui,
        output: &mut egui::text_edit::TextEditOutput,
        source: &str,
        id: egui::Id,
        gutter: egui::Rect,
        compiler: Option<&Self>,
    ) {
        let items = self.combined(source, compiler);
        if items.is_empty() {
            return;
        }
        let mut rows: std::collections::BTreeMap<usize, Vec<usize>> =
            std::collections::BTreeMap::new();
        for (index, mark) in items.iter().enumerate() {
            let start = output
                .galley
                .pos_from_ccursor(egui::text::CCursor::new(mark.range.start))
                .translate(output.galley_pos.to_vec2());
            let end = output
                .galley
                .pos_from_ccursor(egui::text::CCursor::new(mark.range.end))
                .translate(output.galley_pos.to_vec2());
            let right = end.left().max(start.left() + 5.);
            let color = if mark.error {
                egui::Color32::from_rgb(245, 105, 105)
            } else {
                crate::theme::accent()
            };
            let rect = egui::Rect::from_min_max(start.min, egui::pos2(right, start.bottom()));
            if ui.is_rect_visible(rect) {
                let mut points = Vec::new();
                let mut x = start.left();
                let mut high = false;
                while x < right {
                    points.push(egui::pos2(x, start.bottom() - if high { 2. } else { 0. }));
                    x += 2.;
                    high = !high;
                }
                points.push(egui::pos2(right, start.bottom()));
                ui.painter()
                    .add(egui::Shape::line(points, egui::Stroke::new(1_f32, color)));
                ui.interact(
                    rect,
                    id.with(("semantic-mark", index)),
                    egui::Sense::hover(),
                )
                .on_hover_ui(|ui| Self::tooltip(ui, &items, &[index]));
            }
            let line = source
                .chars()
                .take(mark.range.start)
                .filter(|c| *c == '\n')
                .count();
            rows.entry(line).or_default().push(index);
        }
        for (line, indices) in rows {
            let first = *indices
                .iter()
                .find(|&&i| items[i].error)
                .unwrap_or(&indices[0]);
            let mark = items[first];
            let position = output
                .galley
                .pos_from_ccursor(egui::text::CCursor::new(mark.range.start))
                .translate(output.galley_pos.to_vec2());
            let rect = egui::Rect::from_center_size(
                egui::pos2(gutter.left() + 7., position.center().y),
                egui::vec2(12., position.height()),
            );
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let color = if mark.error {
                crate::theme::error()
            } else {
                crate::theme::accent()
            };
            if mark.error {
                ui.painter().circle_filled(rect.center(), 3.5, color);
            } else {
                ui.painter().add(egui::Shape::convex_polygon(
                    vec![
                        rect.center_top() + egui::vec2(0., 3.),
                        rect.left_bottom() - egui::vec2(0., 3.),
                        rect.right_bottom() - egui::vec2(0., 3.),
                    ],
                    color,
                    egui::Stroke::NONE,
                ));
            }
            let response = ui
                .interact(
                    rect,
                    id.with(("diagnostic-gutter", line)),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_ui(|ui| Self::tooltip(ui, &items, &indices));
            #[cfg(test)]
            ui.ctx()
                .data_mut(|data| data.insert_temp(id.with(("diagnostic-gutter-rect", line)), rect));
            if response.clicked() {
                let range = egui::text::CCursorRange::two(
                    egui::text::CCursor::new(mark.range.start),
                    egui::text::CCursor::new(mark.range.end),
                );
                output.state.cursor.set_char_range(Some(range));
                output.state.clone().store(ui.ctx(), id);
                output.cursor_range = Some(egui::text::CursorRange {
                    primary: output.galley.from_ccursor(range.primary),
                    secondary: output.galley.from_ccursor(range.secondary),
                });
                output.response.request_focus();
                ui.ctx().request_repaint();
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marks_use_unicode_character_locations_and_reject_changed_source() {
        let source = "// m\u{00e5}ling\r\nMotor := TRUE;";
        let finding = Finding {
            severity: "error".into(),
            suggestion: String::new(),
            location: build_diagnostics::Diagnostic {
                source: "Main".into(),
                object: None,
                line: 2,
                column: 1,
                message: "Unknown name".into(),
                code_line: "Motor := TRUE;".into(),
            },
        };
        let marks = Marks::new(source, std::iter::once(&finding), false);
        assert_eq!(marks.items.len(), 1);
        let range = &marks.items[0].range;
        assert_eq!(
            source
                .chars()
                .skip(range.start)
                .take(range.len())
                .collect::<String>(),
            "Motor"
        );
        assert!(marks.current(source));
        assert!(!marks.current(&format!("{source} ")));
    }
    #[test]
    fn fbd_declaration_marks_translate_generated_line_numbers() {
        let source = "VAR\n Motor:MissingType;\nEND_VAR";
        let finding = Finding {
            severity: "warning".into(),
            suggestion: String::new(),
            location: build_diagnostics::Diagnostic {
                source: "Diagram".into(),
                object: Some(2),
                line: 3,
                column: 8,
                message: "Unknown type".into(),
                code_line: " Motor:MissingType;".into(),
            },
        };
        let marks = Marks::new(source, std::iter::once(&finding), true);
        assert_eq!(marks.items.len(), 1);
        assert!(!marks.items[0].error);
    }
    #[test]
    fn current_local_and_compiler_findings_are_merged_without_stale_ranges() {
        let source = "VAR_GLOBAL\n    Motor :\nEND_VAR";
        let local = Marks::local(source, st_language::Dialect::Portable);
        assert_eq!(local.items.len(), 1);
        let finding = Finding {
            severity: "error".into(),
            suggestion: "Complete the variable type.".into(),
            location: build_diagnostics::locate(source, 3, 1, "Unexpected END_VAR".into()),
        };
        let compiler = Marks::new(source, std::iter::once(&finding), false);
        let items = local.combined(source, Some(&compiler));
        assert_eq!(items.len(), 2);
        assert!(items.iter().any(|m| m.local));
        assert!(items
            .iter()
            .any(|m| !m.local && m.suggestion == "Complete the variable type."));
        let edited = format!("// shifted\n{source}");
        let current = Marks::local(&edited, st_language::Dialect::Portable);
        let items = current.combined(&edited, Some(&compiler));
        assert_eq!(items.len(), 1);
        assert!(items[0].local);
        assert!(local.combined(&edited, Some(&compiler)).is_empty());
    }
    #[test]
    fn identical_findings_are_deduplicated_but_warnings_remain_separate() {
        let source = "PROGRAM P END_PROGRAM";
        let finding = Finding {
            severity: "error".into(),
            suggestion: "Compiler suggestion".into(),
            location: build_diagnostics::locate(source, 1, 1, "Example issue".into()),
        };
        let mut local = Marks::new(source, std::iter::once(&finding), false);
        local.items[0].local = true;
        local.items[0].suggestion.clear();
        let compiler = Marks::new(source, std::iter::once(&finding), false);
        let items = local.combined(source, Some(&compiler));
        assert_eq!(items.len(), 1);
        assert!(!items[0].local);
        assert_eq!(items[0].suggestion, "Compiler suggestion");
        local.items[0].error = false;
        assert_eq!(local.combined(source, Some(&compiler)).len(), 2);
    }
}
