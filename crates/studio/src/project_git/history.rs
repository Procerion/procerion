//! Searchable project-file versions; comparisons use captured immutable IDs.
use super::*;
#[derive(Default)]
pub(super) struct Panel {
    query: String,
    selected: String,
}
fn matches(commit: &Commit, query: &str) -> bool {
    let text = format!("{} {} {}", commit.subject, commit.date, commit.id).to_lowercase();
    query
        .split_whitespace()
        .all(|word| text.contains(&word.to_lowercase()))
}
impl Panel {
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        info: &Inspection,
        ready: bool,
    ) -> Option<String> {
        ui.label(crate::i18n::tr("Find a saved project version, then compare it with the project file on disk."));
        ui.add(
            crate::theme::field(&mut self.query)
                .hint_text(crate::theme::hint(crate::i18n::tr("Search messages, dates or commit IDs…")))
                .desired_width(ui.available_width())
                .char_limit(256),
        );
        let matching: Vec<_> = info
            .history
            .iter()
            .filter(|c| matches(c, &self.query))
            .collect();
        ui.weak(crate::i18n::format("{} matching versions out of {} loaded", &[&(matching.len()).to_string(), &(info.history.len()).to_string()]));
        if !matching.iter().any(|c| c.id == self.selected) {
            self.selected = matching.first().map(|c| c.id.clone()).unwrap_or_default();
        }
        egui::ScrollArea::vertical()
            .id_salt("project-file-history-list")
            .max_height(280.)
            .show_rows(
                ui,
                ui.spacing().interact_size.y,
                matching.len(),
                |ui, range| {
                    for index in range {
                        let commit = matching[index];
                        ui.horizontal(|ui| {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(commit.date.split('T').next().unwrap_or(&commit.date))
                                        .on_hover_text(&commit.date);
                                    if ui
                                        .add(
                                            egui::Button::new(&commit.subject)
                                                .selected(self.selected == commit.id)
                                                .min_size(egui::vec2(
                                                    ui.available_width(),
                                                    ui.spacing().interact_size.y,
                                                ))
                                                .truncate(),
                                        )
                                        .on_hover_text(&commit.subject)
                                        .clicked()
                                    {
                                        self.selected = commit.id.clone();
                                    }
                                },
                            );
                        });
                    }
                },
            );
        if matching.is_empty() {
            ui.label(if info.history.is_empty() {
                "No committed history for this project file yet."
            } else {
                "No loaded versions match. Clear the search or load older commits."
            });
        }
        let mut compare = None;
        if let Some(commit) = matching.iter().find(|c| c.id == self.selected) {
            ui.separator();
            egui::Frame::group(ui.style()).show(ui,|ui|{
                ui.strong(&commit.subject);
                ui.horizontal_wrapped(|ui|{
                    ui.label(&commit.date);
                    if ui.small_button(&commit.id[..12]).on_hover_text(crate::i18n::format("{}\nCopy full commit ID", &[&commit.id.to_string()])).clicked(){ui.ctx().copy_text(commit.id.clone());}
                });
                ui.label(crate::i18n::tr("Before: selected version → After: saved project file"));
                ui.weak(crate::i18n::tr("Review ST, FBD, LD and project configuration. Unsaved editor changes are excluded. Comparing does not restore files or change branches."));
                if ui.add_enabled(ready,egui::Button::new(crate::i18n::tr("Compare with saved project…"))).clicked(){compare=Some(commit.id.clone());}
            });
        }
        compare
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_combines_message_date_and_identity_without_reordering_versions() {
        let c = Commit {
            id: "abc123".into(),
            date: "2026-11-07T12:00:00Z".into(),
            subject: "Verify CO₂ sensor".into(),
        };
        assert!(matches(&c, "CO₂ 2026 abc"));
        assert!(matches(&c, "  SENSOR  verify "));
        assert!(!matches(&c, "sensor missing"));
        assert!(matches(&c, ""));
    }
}
