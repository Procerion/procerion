//! Compact, searchable navigation for changed diagram elements.
use eframe::egui;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Status {
    Added,
    Removed,
    Changed,
}
impl Status {
    pub(super) fn from_presence(before: bool, after: bool) -> Self {
        match (before, after) {
            (false, true) => Self::Added,
            (true, false) => Self::Removed,
            _ => Self::Changed,
        }
    }
    fn shown(self) -> &'static str {
        crate::i18n::tr(match self {
            Self::Added => "Lagt til",
            Self::Removed => "Fjernet",
            Self::Changed => "Endret",
        })
    }
    fn color(self) -> egui::Color32 {
        match self {
            Self::Added => crate::theme::success(),
            Self::Removed => crate::theme::error(),
            Self::Changed => crate::theme::text(),
        }
    }
}
pub(super) struct Entry {
    pub(super) key: String,
    pub(super) caption: String,
    pub(super) count: usize,
    pub(super) status: Status,
}
fn matches(entry: &Entry, query: &str) -> bool {
    let text = format!("{} {}", entry.key, entry.caption).to_lowercase();
    query
        .split_whitespace()
        .all(|word| text.contains(&word.to_lowercase()))
}
pub(super) fn show(ui: &mut egui::Ui, entries: &[Entry], selected: &mut String, id: egui::Id) {
    ui.strong(crate::i18n::tr("Changed elements"));
    let query_id = id.with("element-query");
    let mut query = ui
        .ctx()
        .data_mut(|d| d.get_temp::<String>(query_id))
        .unwrap_or_default();
    let status_id = id.with("element-status");
    let mut status = ui
        .ctx()
        .data_mut(|d| d.get_temp::<Option<Status>>(status_id))
        .flatten();
    ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_id_salt(status_id)
            .selected_text(status.map_or(crate::i18n::tr("All statuses"), Status::shown))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut status, None, crate::i18n::tr("All statuses"));
                for option in [Status::Added, Status::Removed, Status::Changed] {
                    let count = entries.iter().filter(|e| e.status == option).count();
                    ui.selectable_value(
                        &mut status,
                        Some(option),
                        format!("{} ({count})", option.shown()),
                    );
                }
            });
        ui.add(
            crate::theme::field(&mut query)
                .hint_text(crate::theme::hint(crate::i18n::tr("Search changed elements…")))
                .char_limit(256)
                .desired_width(272.),
        );
        if ui
            .add_enabled(
                !query.is_empty() || status.is_some(),
                egui::Button::new(crate::i18n::tr("Clear filters")),
            )
            .clicked()
        {
            query.clear();
            status = None;
        }
        if ui
            .selectable_label(selected.is_empty(), crate::i18n::tr("All properties"))
            .clicked()
        {
            selected.clear();
        }
    });
    ui.ctx()
        .data_mut(|d| d.insert_temp(query_id, query.clone()));
    ui.ctx().data_mut(|d| d.insert_temp(status_id, status));
    let filtered: Vec<_> = entries
        .iter()
        .filter(|e| status.is_none_or(|s| s == e.status) && matches(e, &query))
        .collect();
    let position = filtered.iter().position(|e| e.key == *selected);
    ui.horizontal_wrapped(|ui| {
        ui.label(crate::i18n::format("{} of {} changed elements", &[&(filtered.len()).to_string(), &(entries.len()).to_string()]));
        if ui
            .add_enabled(
                position.is_some_and(|p| p > 0),
                egui::Button::new(crate::i18n::tr("Previous element")),
            )
            .clicked()
        {
            *selected = filtered[position.unwrap() - 1].key.clone();
        }
        if ui
            .add_enabled(
                !filtered.is_empty() && position.is_none_or(|p| p + 1 < filtered.len()),
                egui::Button::new(crate::i18n::tr("Next element")),
            )
            .clicked()
        {
            *selected = filtered[position.map_or(0, |p| p + 1)].key.clone();
        }
    });
    if filtered.is_empty() {
        ui.weak(crate::i18n::tr("No changed elements match. Clear filters to show all elements."));
    }
    let row_height = ui.text_style_height(&egui::TextStyle::Button) + 8.;
    let reveal_id = id.with("element-reveal-state");
    let previous = ui
        .ctx()
        .data_mut(|d| d.get_temp::<(String, String, Option<Status>)>(reveal_id));
    let reveal = previous.as_ref() != Some(&(selected.clone(), query.clone(), status));
    let position = filtered.iter().position(|e| e.key == *selected);
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(id.with("element-list"))
        .max_height(130.);
    if reveal {
        let offset = ui
            .ctx()
            .data_mut(|d| d.get_temp::<f32>(id.with("element-offset")))
            .unwrap_or(0.);
        let height = ui
            .ctx()
            .data_mut(|d| d.get_temp::<f32>(id.with("element-height")))
            .unwrap_or(130.);
        if let Some(row) = position {
            let top = row as f32 * (row_height + ui.spacing().item_spacing.y);
            if top < offset {
                scroll = scroll.vertical_scroll_offset(top);
            } else if top + row_height > offset + height {
                scroll = scroll.vertical_scroll_offset((top + row_height - height).max(0.));
            }
        } else if selected.is_empty() {
            scroll = scroll.vertical_scroll_offset(0.);
        }
    }
    let output = scroll.show_rows(ui, row_height, filtered.len(), |ui, range| {
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(id.with("element-visible-range"), range.clone()));
        for entry in &filtered[range] {
            ui.push_id(&entry.key, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(row_height);
                    let width = (ui.available_width() - 170.).max(50.);
                    if ui
                        .add_sized(
                            [width, row_height - 4.],
                            egui::Button::new(super::super::display_line(&entry.caption))
                                .selected(*selected == entry.key)
                                .wrap_mode(egui::TextWrapMode::Truncate),
                        )
                        .on_hover_text(format!(
                            "{}\n{}",
                            super::super::display_line(&entry.caption),
                            entry.key
                        ))
                        .clicked()
                    {
                        *selected = entry.key.clone();
                    }
                    ui.colored_label(entry.status.color(), entry.status.shown());
                    ui.label(super::fields_text(entry.count));
                });
            });
        }
    });
    ui.ctx().data_mut(|d| {
        d.insert_temp(reveal_id, (selected.clone(), query, status));
        d.insert_temp(id.with("element-offset"), output.state.clamped_offset().y);
        d.insert_temp(id.with("element-height"), output.inner_rect.height());
    });
    if !selected.is_empty() && !filtered.iter().any(|e| e.key == *selected) {
        if let Some(entry) = entries.iter().find(|e| e.key == *selected) {
            ui.weak(crate::i18n::format("Selected element is outside filters: {}", &[&(super::super::display_line(&entry.caption)).to_string()]));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presence_distinguishes_added_removed_and_existing_elements() {
        assert_eq!(Status::from_presence(false, true), Status::Added);
        assert_eq!(Status::from_presence(true, false), Status::Removed);
        assert_eq!(Status::from_presence(true, true), Status::Changed);
    }
    #[test]
    fn search_uses_both_names_and_identity_and_requires_all_words() {
        let entry = Entry {
            key: "blocks[#42]".into(),
            caption: "PreviousPressure → CurrentPressure · Pumpe".into(),
            count: 2,
            status: Status::Changed,
        };
        assert!(matches(&entry, "previouspressure PUMPE"));
        assert!(matches(&entry, "currentpressure #42"));
        assert!(!matches(&entry, "pressure timer"));
        assert!(matches(&entry, "  "));
    }
    #[test]
    fn external_selection_reveals_virtual_row_and_unchanged_selection_keeps_scroll() {
        let entries: Vec<_> = (0..2000)
            .map(|i| Entry {
                key: format!("blocks[#{i}]"),
                caption: format!("Block {i}"),
                count: 1,
                status: Status::Changed,
            })
            .collect();
        let ctx = egui::Context::default();
        let id = egui::Id::unique("element-reveal-test");
        let frame = |selected: &mut String| {
            let _ = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(600., 400.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| show(ui, &entries, selected, id));
                },
            );
        };
        let mut selected = String::new();
        frame(&mut selected);
        selected = "blocks[#1999]".into();
        frame(&mut selected);
        frame(&mut selected);
        assert!(ctx
            .data_mut(|d| d.get_temp::<std::ops::Range<usize>>(id.with("element-visible-range")))
            .unwrap()
            .contains(&1999));
        let offset = ctx
            .data_mut(|d| d.get_temp::<f32>(id.with("element-offset")))
            .unwrap();
        frame(&mut selected);
        assert!(
            (ctx.data_mut(|d| d.get_temp::<f32>(id.with("element-offset")))
                .unwrap()
                - offset)
                .abs()
                < 0.1
        );
        selected = "blocks[#2]".into();
        frame(&mut selected);
        frame(&mut selected);
        assert!(ctx
            .data_mut(|d| d.get_temp::<std::ops::Range<usize>>(id.with("element-visible-range")))
            .unwrap()
            .contains(&2));
        ctx.data_mut(|d| d.insert_temp(id.with("element-query"), "missing".to_owned()));
        frame(&mut selected);
        assert_eq!(selected, "blocks[#2]");
        ctx.data_mut(|d| d.insert_temp(id.with("element-query"), String::new()));
        frame(&mut selected);
        frame(&mut selected);
        assert!(ctx
            .data_mut(|d| d.get_temp::<std::ops::Range<usize>>(id.with("element-visible-range")))
            .unwrap()
            .contains(&2));
    }
    #[test]
    fn filtering_preserves_hidden_selection_and_renders_large_lists_in_small_windows() {
        let entries: Vec<_> = (0..2000)
            .map(|i| Entry {
                key: format!("blocks[#{i}]"),
                caption: format!("Block {i} · Pressure"),
                count: 3,
                status: Status::Changed,
            })
            .collect();
        let ctx = egui::Context::default();
        let id = egui::Id::unique("element-browser-test");
        let mut selected = "blocks[#1999]".to_owned();
        for query in ["missing", "Pressure", "#1999"] {
            ctx.data_mut(|d| d.insert_temp(id.with("element-query"), query.to_owned()));
            let _ = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(420., 350.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| show(ui, &entries, &mut selected, id));
                },
            );
            assert_eq!(selected, "blocks[#1999]");
        }
    }
}
