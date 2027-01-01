//! Live Ladder binding issues belong in Messages, with guarded source navigation.
use crate::ladder::LadderEditor;
use crate::{ladder, objects, theme, Studio, Tab};
use eframe::egui;

#[derive(Clone)]
pub(super) struct LadderMessage {
    object: usize,
    issue: ladder::LocalIssue,
    source: String,
}
impl LadderMessage {
    pub(super) fn key(&self) -> String {
        format!("LD:{}:{}:{}", self.object, self.source, self.issue.message)
    }

    pub(super) fn matches(
        &self,
        filter: &crate::message_filter::Filter,
        active: Option<usize>,
    ) -> bool {
        filter.matches(
            &self.issue.message,
            &self.source,
            true,
            Some(self.object),
            active,
        )
    }
}
impl Studio {
    pub(super) fn ladder_messages(&self, ctx: &egui::Context) -> Vec<LadderMessage> {
        self.objects
            .iter()
            .enumerate()
            .filter(|(_, object)| {
                object.owner == self.active_device && object.language == objects::Language::Ld
            })
            .flat_map(|(index, object)| {
                object
                    .ladder
                    .local_issues(ctx, object.ladder_editor_id(), &object.declarations)
                    .into_iter()
                    .map(move |issue| LadderMessage {
                        object: index,
                        source: issue.source(&object.name),
                        issue,
                    })
            })
            .collect()
    }
    pub(super) fn reveal_ladder_message(
        &mut self,
        ctx: &egui::Context,
        message: &LadderMessage,
    ) -> bool {
        if let Some(object) = self.objects.get(message.object).filter(|object| {
            object.owner == self.active_device && object.language == objects::Language::Ld
        }) {
            if object.ladder.reveal_local_issue(
                ctx,
                object.ladder_editor_id(),
                &object.declarations,
                &message.issue,
            ) {
                self.open(Tab::Object(message.object));
                return true;
            }
        }
        false
    }
    pub(super) fn ladder_message_rows(&mut self, ui: &mut egui::Ui, messages: &[LadderMessage]) {
        let mut chosen = None;
        for (row, message) in messages.iter().enumerate() {
            let key = message.key();
            let active = crate::message_navigation::selected(ui.ctx(), &key);
            let response=theme::table_row(ui,&[crate::i18n::tr("Error"),&message.issue.message,&message.source],&[1.,7.,2.],row,active,false).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(crate::i18n::format("{}\n{}\nClick to open the source. Local checks for all bindings in enabled networks. Compiler checks are still required.", &[&message.source.to_string(), &message.issue.message.to_string()]));
            if crate::message_navigation::scroll_to(ui.ctx(), &key) {
                ui.scroll_to_rect(response.rect, Some(egui::Align::Center));
            }
            if response.clicked() {
                chosen = Some(message.clone());
            }
        }
        if let Some(message) = chosen {
            if self.reveal_ladder_message(ui.ctx(), &message) {
                crate::message_navigation::select(ui.ctx(), message.key());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn studio() -> Studio {
        let mut studio = Studio::new();
        studio.active_device = None;
        studio.objects.clear();
        studio.message_tab = 0;
        studio.show_messages = true;
        let mut object = objects::Object::new(
            None,
            "BrokenLD".into(),
            objects::Kind::Program,
            objects::Language::Ld,
            "BOOL",
        );
        object.ladder.rungs[0].output = "MissingCoil".into();
        studio.objects.push(object);
        studio.active = Tab::Object(0);
        studio
    }
    fn text_position(shape: &egui::epaint::Shape, text: &str) -> Option<egui::Pos2> {
        match shape {
            egui::epaint::Shape::Text(value) if value.galley.text() == text => {
                Some(value.pos + value.galley.size() / 2.)
            }
            egui::epaint::Shape::Vec(shapes) => {
                shapes.iter().find_map(|shape| text_position(shape, text))
            }
            _ => None,
        }
    }
    #[test]
    fn messages_refresh_without_duplicates_and_ignore_other_devices_and_disabled_networks() {
        let ctx = egui::Context::default();
        let mut studio = studio();
        let original = studio.objects[0].ladder.clone();
        let first = studio.ladder_messages(&ctx);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].source, "BrokenLD · Network 1 · Coil");
        assert_eq!(studio.ladder_messages(&ctx).len(), 1);
        let mut other = objects::Object::new(
            None,
            "Other".into(),
            objects::Kind::Program,
            objects::Language::Ld,
            "BOOL",
        );
        other.ladder.rungs[0].output = "Missing".into();
        other.owner = Some(99);
        studio.objects.push(other);
        assert_eq!(studio.ladder_messages(&ctx).len(), 1);
        studio.objects[0].ladder.rungs[0].enabled = false;
        assert!(studio.ladder_messages(&ctx).is_empty());
        studio.objects[0].ladder = original;
        studio.objects[0].ladder.rungs[0].output = "Lamp".into();
        assert!(studio.ladder_messages(&ctx).is_empty());
        studio.objects[0].declarations = "VAR Motor : END_VAR".into();
        let issues = studio.ladder_messages(&ctx);
        assert_eq!(issues.len(), 1);
        assert!(issues[0].source.ends_with("Declarations"));
        let object = &studio.objects[0];
        assert!(object.ladder.reveal_local_issue(
            &ctx,
            object.ladder_editor_id(),
            &object.declarations,
            &issues[0].issue
        ));
        assert_eq!(
            ctx.data_mut(|data| data
                .get_temp::<bool>(object.ladder_editor_id().with("ladder-declaration-dialog"))),
            Some(true)
        );
    }
    #[test]
    fn missing_contact_and_coil_have_separate_rows_and_message_click_marks_network() {
        let ctx = egui::Context::default();
        let mut studio = studio();
        studio.objects[0].ladder.rungs[0].output = "Lamp".into();
        let mut rung = ladder::Rung {
            uid: String::new(), label: String::new(),
            output: String::new(),
            ..Default::default()
        };
        rung.branches[0][0].variable.clear();
        studio.objects[0].ladder.rungs.push(rung);
        let original = studio.objects[0].ladder.clone();
        let id = studio.objects[0].ladder_editor_id();
        assert_eq!(studio.ladder_messages(&ctx).len(), 2);
        let render = |studio: &mut Studio, events| {
            procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400., 1000.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::Panel::bottom("both-issues")
                        .exact_size(250.)
                        .show(ctx, |ui| studio.messages(ui));
                    egui::CentralPanel::default().show(ctx, |ui| studio.document(ui));
                },
            )
        };
        let _ = render(&mut studio, vec![]);
        let output = render(&mut studio, vec![]);
        let target = output
            .shapes
            .iter()
            .find_map(|shape| text_position(&shape.shape, "BrokenLD · Network 2 · B1 · Contact 1"))
            .expect("contact issue row");
        assert!(output.shapes.iter().any(|shape| text_position(
            &shape.shape,
            "BrokenLD · Network 2 · Coil"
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
            ctx.data_mut(
                |data| data.get_temp::<(usize, usize, Option<usize>)>(id.with("ladder-selection"))
            ),
            Some((1, 0, Some(0)))
        );
        assert_eq!(studio.objects[0].ladder, original);
    }

    #[test]
    fn one_error_is_rendered_once_in_messages_at_small_and_large_window_sizes() {
        fn count(shape: &egui::epaint::Shape, text: &str) -> usize {
            match shape {
                egui::epaint::Shape::Text(value) => usize::from(value.galley.text() == text),
                egui::epaint::Shape::Vec(shapes) => {
                    shapes.iter().map(|shape| count(shape, text)).sum()
                }
                _ => 0,
            }
        }
        for height in [500., 1100.] {
            let ctx = egui::Context::default();
            let mut studio = studio();
            let message = studio.ladder_messages(&ctx)[0].issue.message.clone();
            let mut output = None;
            for _ in 0..2 {
                output = Some(procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1200., height),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::Panel::bottom("messages-regression")
                            .exact_size(160.)
                            .show(ctx, |ui| studio.messages(ui));
                        egui::CentralPanel::default().show(ctx, |ui| studio.document(ui));
                    },
                ));
            }
            let output = output.unwrap();
            assert_eq!(
                output
                    .shapes
                    .iter()
                    .map(|shape| count(&shape.shape, &message))
                    .sum::<usize>(),
                1,
                "height={height}"
            );
            let position = output
                .shapes
                .iter()
                .find_map(|shape| text_position(&shape.shape, &message))
                .unwrap();
            assert!(position.y > height - 160. && position.y < height);
            assert!(!output.shapes.iter().any(|shape| text_position(
                &shape.shape,
                "Edit bindings"
            )
            .is_some()));
        }
    }

    #[test]
    fn small_message_panel_error_row_opens_exact_source_without_editing() {
        let ctx = egui::Context::default();
        let mut studio = studio();
        let original = studio.objects[0].ladder.clone();
        let id = studio.objects[0].ladder_editor_id();
        let render = |studio: &mut Studio, events| {
            procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100., 600.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::Panel::bottom("message-panel-test")
                        .exact_size(160.)
                        .show(ctx, |ui| studio.messages(ui));
                    egui::CentralPanel::default().show(ctx, |ui| studio.document(ui));
                },
            )
        };
        let _ = render(&mut studio, vec![]);
        let output = render(&mut studio, vec![]);
        let source = "BrokenLD · Network 1 · Coil";
        let target = output
            .shapes
            .iter()
            .find_map(|shape| text_position(&shape.shape, source))
            .expect("clickable message source");
        assert!(target.y < 600.);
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
            ctx.data_mut(
                |data| data.get_temp::<(usize, usize, Option<usize>)>(id.with("ladder-selection"))
            ),
            Some((0, 0, None))
        );
        assert_eq!(studio.objects[0].ladder, original);
    }
}
