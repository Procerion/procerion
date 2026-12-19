//! Stable row selection and view-only navigation through filtered local errors.
use eframe::egui;
#[derive(Clone, Default)]
struct Selection {
    key: Option<String>,
    reveal: Option<String>,
}
fn id() -> egui::Id {
    egui::Id::new("procerion-message-selection")
}
fn destination(keys: &[String], selected: Option<&str>, backward: bool) -> Option<usize> {
    if keys.is_empty() {
        return None;
    }
    let current = selected.and_then(|selected| keys.iter().position(|key| key == selected));
    Some(match current {
        Some(index) if backward => (index + keys.len() - 1) % keys.len(),
        Some(index) => (index + 1) % keys.len(),
        None if backward => keys.len() - 1,
        None => 0,
    })
}
pub(super) fn selected(ctx: &egui::Context, key: &str) -> bool {
    ctx.data_mut(|data| data.get_temp::<Selection>(id()))
        .is_some_and(|selection| selection.key.as_deref() == Some(key))
}
pub(super) fn select(ctx: &egui::Context, key: String) {
    ctx.data_mut(|data| {
        data.insert_temp(
            id(),
            Selection {
                key: Some(key.clone()),
                reveal: Some(key),
            },
        )
    });
    ctx.request_repaint();
}
pub(super) fn scroll_to(ctx: &egui::Context, key: &str) -> bool {
    ctx.data_mut(|data| {
        let state = data.get_temp_mut_or_default::<Selection>(id());
        if state.reveal.as_deref() == Some(key) {
            state.reveal = None;
            true
        } else {
            false
        }
    })
}
pub(super) fn toolbar(
    ui: &mut egui::Ui,
    keys: &[String],
    shown: usize,
    total: usize,
) -> Option<usize> {
    let mut state = ui
        .ctx()
        .data_mut(|data| data.get_temp::<Selection>(id()))
        .unwrap_or_default();
    if !state.key.as_ref().is_some_and(|key| keys.contains(key)) {
        state = Selection::default();
    }
    ui.ctx()
        .data_mut(|data| data.insert_temp(id(), state.clone()));
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        ui.small(crate::i18n::format("Showing {} of {} messages", &[&shown.to_string(), &total.to_string()]));
        if ui
            .add_enabled(!keys.is_empty(), egui::Button::new(crate::i18n::tr("Previous issue")))
            .on_hover_text(crate::i18n::tr("Open the previous visible error or warning; wraps to the last issue."))
            .clicked()
        {
            chosen = destination(keys, state.key.as_deref(), true);
        }
        if ui
            .add_enabled(!keys.is_empty(), egui::Button::new(crate::i18n::tr("Next issue")))
            .on_hover_text(crate::i18n::tr("Open the next visible error or warning; wraps to the first issue."))
            .clicked()
        {
            chosen = destination(keys, state.key.as_deref(), false);
        }
        let position = state
            .key
            .as_ref()
            .and_then(|selected| keys.iter().position(|key| key == selected))
            .map_or(0, |index| index + 1);
        ui.weak(crate::i18n::format("{} / {} issues", &[&position.to_string(), &(keys.len()).to_string()]));
    });
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn error_navigation_wraps_and_handles_filtered_or_removed_selection() {
        let keys = vec!["coil".into(), "contact".into(), "fbd".into()];
        assert_eq!(destination(&keys, None, false), Some(0));
        assert_eq!(destination(&keys, None, true), Some(2));
        assert_eq!(destination(&keys, Some("coil"), true), Some(2));
        assert_eq!(destination(&keys, Some("fbd"), false), Some(0));
        assert_eq!(destination(&keys, Some("contact"), false), Some(2));
        assert_eq!(destination(&keys, Some("removed"), false), Some(0));
        assert_eq!(destination(&[], Some("coil"), false), None);
        let ctx = egui::Context::default();
        select(&ctx, "coil".into());
        assert!(selected(&ctx, "coil"));
        assert!(scroll_to(&ctx, "coil"));
        assert!(!scroll_to(&ctx, "coil"));
    }
    #[test]
    fn buttons_navigate_filtered_errors_across_editors_without_changing_sources() {
        use crate::{message_filter, objects, Studio, Tab};
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        studio.active_device = None;
        studio.objects.clear();
        studio.message_tab = 0;
        let mut ladder = objects::Object::new(
            None,
            "OnlyLD".into(),
            objects::Kind::Program,
            objects::Language::Ld,
            "BOOL",
        );
        ladder.ladder.rungs[0].output.clear();
        ladder.ladder.rungs[0].branches[0][0].variable.clear();
        let editor = ladder.ladder_editor_id();
        let original_ld = ladder.ladder.clone();
        let mut fbd = objects::Object::new(
            None,
            "OtherFBD".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        fbd.fbd.document.networks[0].graph = crate::fbd::Graph::default();
        fbd.fbd.document.networks[0].graph.wires.clear();
        let original_fbd = fbd.fbd.document.clone();
        studio.objects.extend([ladder, fbd]);
        studio.active = Tab::Object(0);
        let render = |studio: &mut Studio, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 500.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| studio.messages(ui));
                },
            )
        };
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
        let click = |studio: &mut Studio, label: &str| {
            let _ = render(studio, vec![]);
            let output = render(studio, vec![]);
            let target = output
                .shapes
                .iter()
                .find_map(|shape| position(&shape.shape, label))
                .unwrap();
            for pressed in [true, false] {
                let _ = render(
                    studio,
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
        };
        click(&mut studio, "Next issue");
        assert_eq!(
            ctx.data_mut(|data| data
                .get_temp::<(usize, usize, Option<usize>)>(editor.with("ladder-selection"))),
            Some((0, 0, None))
        );
        click(&mut studio, "Next issue");
        assert_eq!(
            ctx.data_mut(|data| data
                .get_temp::<(usize, usize, Option<usize>)>(editor.with("ladder-selection"))),
            Some((0, 0, Some(0)))
        );
        click(&mut studio, "Next issue");
        assert!(matches!(studio.active, Tab::Object(1)));
        assert!(studio.objects[1].fbd.selected_block().is_some());
        ctx.data_mut(|data| {
            data.insert_temp(
                message_filter::id(),
                message_filter::Filter {
                    query: "OnlyLD".into(),
                    ..Default::default()
                },
            )
        });
        click(&mut studio, "Previous issue");
        assert!(matches!(studio.active, Tab::Object(0)));
        assert_eq!(
            ctx.data_mut(|data| data
                .get_temp::<(usize, usize, Option<usize>)>(editor.with("ladder-selection"))),
            Some((0, 0, Some(0)))
        );
        ctx.data_mut(|data| {
            data.insert_temp(
                message_filter::id(),
                message_filter::Filter {
                    level: message_filter::Level::Info,
                    ..Default::default()
                },
            )
        });
        let _ = render(&mut studio, vec![]);
        assert!(ctx
            .data_mut(|data| data.get_temp::<Selection>(id()))
            .unwrap()
            .key
            .is_none());
        assert_eq!(studio.objects[0].ladder, original_ld);
        assert_eq!(studio.objects[1].fbd.document, original_fbd);
    }
}
