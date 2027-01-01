//! Dragging a variable to a graph (0.999.370): a chip with its name and type follows the pointer,
//! the places that take it light up, and the chip says what a drop there does, or why it cannot.
use crate::watch_trend::Signal;
use eframe::egui;
use std::sync::Arc;

/// What the place under the pointer does with the variable, for one frame.
#[derive(Clone)]
struct Verdict {
    frame: u64,
    answer: Result<String, String>,
}

fn verdict_id() -> egui::Id {
    egui::Id::unique("variable-drag-verdict")
}

/// The variable being dragged.
pub fn dragged(ctx: &egui::Context) -> Option<Arc<Signal>> {
    egui::DragAndDrop::payload::<Signal>(ctx)
}

/// Marks a place that takes variables while one is dragged: a faint edge everywhere, and a clear
/// one under the pointer. `answer` is what a drop does, or why it cannot be done.
pub fn target(ui: &egui::Ui, rect: egui::Rect, answer: Result<String, String>) {
    let over = ui.rect_contains_pointer(rect);
    let color = match (&answer, over) {
        (Err(_), true) => crate::theme::error(),
        (Err(_), false) => return,
        (Ok(_), _) => crate::theme::accent(),
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3., color.gamma_multiply(if over { 0.14 } else { 0.05 }));
    painter.rect_stroke(
        rect,
        3.,
        egui::Stroke::new(if over { 2_f32 } else { 1_f32 }, color.gamma_multiply(if over { 1. } else { 0.5 })),
        egui::StrokeKind::Inside,
    );
    if over {
        let verdict = Verdict { frame: ui.ctx().cumulative_pass_nr(), answer };
        ui.ctx().data_mut(|d| d.insert_temp(verdict_id(), verdict));
    }
}

/// The chip at the pointer. Called last in a frame, after the places it may be dropped.
pub fn chip(ctx: &egui::Context) {
    let Some(signal) = dragged(ctx) else { return };
    let Some(pointer) = ctx.input(|i| i.pointer.interact_pos()) else { return };
    let frame = ctx.cumulative_pass_nr();
    let verdict = ctx
        .data(|d| d.get_temp::<Verdict>(verdict_id()))
        .filter(|v| v.frame == frame)
        .map(|v| v.answer);
    let edge = match &verdict {
        Some(Ok(_)) => crate::theme::accent(),
        Some(Err(_)) => crate::theme::error(),
        None => crate::theme::border(),
    };
    ctx.set_cursor_icon(match &verdict {
        Some(Err(_)) => egui::CursorIcon::NoDrop,
        Some(Ok(_)) => egui::CursorIcon::Copy,
        None => egui::CursorIcon::Grabbing,
    });
    egui::Area::new(egui::Id::unique("variable-drag-chip"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .fixed_pos(pointer + egui::vec2(14., 12.))
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(crate::theme::panel())
                .stroke(egui::Stroke::new(1.5_f32, edge))
                .corner_radius(5.)
                .inner_margin(egui::Margin::symmetric(9, 5))
                .shadow(egui::epaint::Shadow { offset: [0, 3], blur: 10, spread: 0, color: egui::Color32::from_black_alpha(90) })
                .show(ui, |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(crate::spelling::shown(&signal.path)).strong());
                        ui.label(egui::RichText::new(&signal.kind).small().color(crate::theme::type_color()));
                    });
                    match &verdict {
                        Some(Ok(text)) => ui.label(egui::RichText::new(text).small().color(crate::theme::accent())),
                        Some(Err(text)) => ui.label(egui::RichText::new(text).small().color(crate::theme::error())),
                        None => ui.label(egui::RichText::new(crate::i18n::tr("Drop it on a graph")).small().color(crate::theme::muted())),
                    };
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signal() -> Signal {
        Signal { path: "MAIN.SPEED".into(), kind: "REAL".into(), program: "build".into(), target: 1 }
    }

    /// The texts of one frame with the pointer at `at`, over a place that answers `answer`.
    fn texts(answer: Result<String, String>, at: egui::Pos2) -> Vec<String> {
        let ctx = egui::Context::default();
        let place = egui::Rect::from_min_size(egui::pos2(100., 100.), egui::vec2(200., 100.));
        let mut shown = Vec::new();
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 600.))),
                events: vec![egui::Event::PointerMoved(at)],
                ..Default::default()
            };
            let output = procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::DragAndDrop::set_payload(ctx, signal());
                egui::CentralPanel::default().show(ctx, |ui| target(ui, place, answer.clone()));
                chip(ctx);
            });
            shown = output
                .shapes
                .iter()
                .filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some(t.galley.text().to_owned()) } else { None })
                .collect();
        }
        shown
    }

    #[test]
    fn the_chip_shows_the_variable_and_what_a_drop_does() {
        let yes = texts(Ok("Add to the graph".into()), egui::pos2(150., 150.));
        assert!(yes.contains(&"MAIN.SPEED".to_owned()) && yes.contains(&"REAL".to_owned()), "{yes:?}");
        assert!(yes.contains(&"Add to the graph".to_owned()), "{yes:?}");
        let no = texts(Err("Full".into()), egui::pos2(150., 150.));
        assert!(no.contains(&"Full".to_owned()), "{no:?}");
        let beside = texts(Ok("Add to the graph".into()), egui::pos2(500., 400.));
        assert!(beside.contains(&"MAIN.SPEED".to_owned()) && !beside.contains(&"Add to the graph".to_owned()), "{beside:?}");
        assert!(beside.contains(&crate::i18n::tr("Drop it on a graph").to_owned()));
    }
}
