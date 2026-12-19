//! View-only filters for the shared Messages list.
use eframe::egui;
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Level {
    #[default]
    All,
    Errors,
    Warnings,
    Info,
}
#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Filter {
    pub query: String,
    pub level: Level,
    pub active_only: bool,
}
impl Filter {
    pub(super) fn matches(
        &self,
        message: &str,
        source: &str,
        error: bool,
        object: Option<usize>,
        active: Option<usize>,
    ) -> bool {
        self.matches_level(
            message,
            source,
            if error { Level::Errors } else { Level::Info },
            object,
            active,
        )
    }
    pub(super) fn matches_level(
        &self,
        message: &str,
        source: &str,
        level: Level,
        object: Option<usize>,
        active: Option<usize>,
    ) -> bool {
        if self.level != Level::All && self.level != level {
            return false;
        }
        if self.active_only && (active.is_none() || object != active) {
            return false;
        }
        let text = format!("{message} {source}").to_lowercase();
        self.query
            .split_whitespace()
            .all(|term| text.contains(&term.to_lowercase()))
    }
}
pub(super) fn id() -> egui::Id {
    egui::Id::new("procerion-messages-filter")
}
pub(super) fn show(ui: &mut egui::Ui) -> (Filter, bool) {
    let mut filter = ui
        .ctx()
        .data_mut(|data| data.get_temp::<Filter>(id()))
        .unwrap_or_default();
    let before = filter.clone();
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut filter.query)
                .desired_width(220.)
                .char_limit(256)
                .hint_text(crate::i18n::tr("Search messages...")),
        )
        .on_hover_text(
            crate::i18n::tr("Search description and source. All words must match; letter case is ignored."),
        );
        egui::ComboBox::from_id_salt("messages-level-filter")
            .width(125.)
            .selected_text(match filter.level {
                Level::All => crate::i18n::tr("All messages"),
                Level::Errors => crate::i18n::tr("Errors"),
                Level::Warnings => crate::i18n::tr("Warnings"),
                Level::Info => "Info",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut filter.level, Level::All, crate::i18n::tr("All messages"));
                ui.selectable_value(&mut filter.level, Level::Errors, crate::i18n::tr("Errors"));
                ui.selectable_value(&mut filter.level, Level::Warnings, crate::i18n::tr("Warnings"));
                ui.selectable_value(&mut filter.level, Level::Info, "Info");
            });
        ui.checkbox(&mut filter.active_only, crate::i18n::tr("Active program only"))
            .on_hover_text(
                crate::i18n::tr("Only messages for the currently open program. Project-wide guidance is hidden."),
            );
        if ui
            .add_enabled(
                !filter.query.is_empty() || filter.level != Level::All || filter.active_only,
                egui::Button::new(crate::i18n::tr("Clear filters")),
            )
            .clicked()
        {
            filter = Filter::default();
        }
    });
    ui.ctx()
        .data_mut(|data| data.insert_temp(id(), filter.clone()));
    let changed = filter != before;
    (filter, changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn message_filter_matches_description_source_words_case_and_scope() {
        let mut filter = Filter {
            query: "motor NETWORK 2".into(),
            ..Default::default()
        };
        assert!(filter.matches(
            "Motor missing input",
            "Main · Network 2",
            true,
            Some(2),
            Some(1)
        ));
        assert!(!filter.matches(
            "Motor missing input",
            "Main · Network 1",
            true,
            Some(2),
            Some(1)
        ));
        filter.query = "ÅPEN".into();
        assert!(filter.matches("Åpen inngang", "GVL", true, Some(2), Some(1)));
        filter.query.clear();
        filter.level = Level::Info;
        assert!(!filter.matches("Error", "Main", true, Some(2), Some(1)));
        assert!(filter.matches("Saved", "Project", false, None, Some(1)));
        filter.level = Level::Errors;
        filter.active_only = true;
        assert!(filter.matches("Error", "Main", true, Some(1), Some(1)));
        assert!(!filter.matches("Error", "Other", true, Some(2), Some(1)));
        assert!(!filter.matches("Error", "Main", true, Some(1), None));
    }
    #[test]
    fn clear_filters_resets_query_level_scope_and_reports_view_change() {
        let ctx = egui::Context::default();
        ctx.data_mut(|data| {
            data.insert_temp(
                id(),
                Filter {
                    query: "not found".into(),
                    level: Level::Errors,
                    active_only: true,
                },
            )
        });
        let render = |events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100., 300.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        show(ui);
                    });
                },
            )
        };
        let _ = render(vec![]);
        let output = render(vec![]);
        fn find(shape: &egui::epaint::Shape) -> Option<egui::Pos2> {
            match shape {
                egui::epaint::Shape::Text(value) if value.galley.text() == "Clear filters" => {
                    Some(value.pos + value.galley.size() / 2.)
                }
                egui::epaint::Shape::Vec(shapes) => shapes.iter().find_map(find),
                _ => None,
            }
        }
        let target = output
            .shapes
            .iter()
            .find_map(|shape| find(&shape.shape))
            .unwrap();
        for pressed in [true, false] {
            let _ = render(vec![
                egui::Event::PointerMoved(target),
                egui::Event::PointerButton {
                    pos: target,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]);
        }
        let filter = ctx.data_mut(|data| data.get_temp::<Filter>(id())).unwrap();
        assert!(filter.query.is_empty());
        assert!(filter.level == Level::All);
        assert!(!filter.active_only);
    }

    #[test]
    fn filtered_row_preserves_object_target_in_shared_messages_panel() {
        use crate::{objects, Studio, Tab};
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        studio.active_device = None;
        studio.objects.clear();
        studio.message_tab = 0;
        let mut ladder = objects::Object::new(
            None,
            "SelectedLD".into(),
            objects::Kind::Program,
            objects::Language::Ld,
            "BOOL",
        );
        ladder.ladder.rungs[0].output = "SearchCoil".into();
        let editor = ladder.ladder_editor_id();
        let original = ladder.ladder.clone();
        let mut fbd = objects::Object::new(
            None,
            "OtherFBD".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        fbd.fbd.document.networks[0].graph = crate::fbd::Graph::default();
        fbd.fbd.document.networks[0].graph.wires.clear();
        studio.objects.extend([ladder, fbd]);
        studio.active = Tab::Object(0);
        ctx.data_mut(|data| {
            data.insert_temp(
                id(),
                Filter {
                    query: "searchcoil".into(),
                    level: Level::Errors,
                    active_only: false,
                },
            )
        });
        let render = |studio: &mut Studio, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100., 400.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| studio.messages(ui));
                },
            )
        };
        let _ = render(&mut studio, vec![]);
        let output = render(&mut studio, vec![]);
        fn position(shape: &egui::epaint::Shape, text: &str) -> Option<egui::Pos2> {
            match shape {
                egui::epaint::Shape::Text(value) if value.galley.text() == text => {
                    Some(value.pos + value.galley.size() / 2.)
                }
                egui::epaint::Shape::Vec(shapes) => {
                    shapes.iter().find_map(|shape| position(shape, text))
                }
                _ => None,
            }
        }
        let source = "SelectedLD · Network 1 · Coil";
        let target = output
            .shapes
            .iter()
            .find_map(|shape| position(&shape.shape, source))
            .expect("filtered source row");
        assert!(output.shapes.iter().any(|shape| position(
            &shape.shape,
            "Showing 1 of 5 messages"
        )
        .is_some()));
        assert!(!output.shapes.iter().any(|shape| position(
            &shape.shape,
            "OtherFBD · Network 1 · Invert"
        )
        .is_some()));
        for pressed in [true, false] {
            let _ = render(
                &mut studio,
                vec![
                    egui::Event::PointerMoved(target),
                    egui::Event::PointerButton {
                        pos: target,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        assert_eq!(
            ctx.data_mut(|data| data
                .get_temp::<(usize, usize, Option<usize>)>(editor.with("ladder-selection"))),
            Some((0, 0, None))
        );
        assert_eq!(studio.objects[0].ladder, original);
    }
}
