//! One atomic tab cell: caption, close target, active rule and separator. A tab can be dragged
//! out of the strip, and its context menu opens the document beside or below the others.
use eframe::egui;
#[derive(Default)]
pub struct Action {
    pub select: bool,
    pub close: bool,
    /// Open in a pane of its own: `Some(false)` beside, `Some(true)` below.
    pub split: Option<bool>,
    /// Where the pointer was let go after dragging the tab.
    pub dropped_at: Option<egui::Pos2>,
}
pub fn show(ui: &mut egui::Ui, title: &str, active: bool) -> Action {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let color = if active {
        crate::theme::text()
    } else {
        crate::theme::muted()
    };
    let galley = ui.painter().layout_no_wrap(title.into(), font, color);
    let width = (galley.size().x + 48.).clamp(72., 320.);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, 29.), egui::Sense::click_and_drag());
    let close_rect = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 15., rect.center().y),
        egui::vec2(22., 22.),
    );
    let close = ui
        .interact(close_rect, response.id.with("close"), egui::Sense::click())
        .on_hover_text(crate::i18n::tr("Lukk visningen; teksten beholdes i minnet"));
    let painter = ui.painter();
    let fill = if active {
        crate::theme::editor()
    } else if response.hovered() {
        crate::theme::toolbar()
    } else {
        crate::theme::header()
    };
    painter.rect_filled(rect, 0., fill);
    if close.hovered() {
        painter.rect_filled(close_rect.shrink(2.), 3., crate::theme::toolbar());
    }
    let caption = egui::Rect::from_min_max(
        rect.left_top() + egui::vec2(8., 0.),
        egui::pos2(close_rect.left() - 4., rect.bottom()),
    );
    painter
        .with_clip_rect(caption.intersect(ui.clip_rect()))
        .galley(
            egui::pos2(caption.left(), rect.center().y - galley.size().y / 2.),
            galley,
            color,
        );
    let center = close_rect.center();
    let stroke = egui::Stroke::new(
        1.2_f32,
        if close.hovered() {
            crate::theme::text()
        } else {
            crate::theme::muted()
        },
    );
    painter.line_segment(
        [center - egui::vec2(3., 3.), center + egui::vec2(3., 3.)],
        stroke,
    );
    painter.line_segment(
        [center + egui::vec2(-3., 3.), center + egui::vec2(3., -3.)],
        stroke,
    );
    painter.vline(
        rect.right(),
        rect.top() + 5. ..=rect.bottom() - 5.,
        egui::Stroke::new(1_f32, crate::theme::border()),
    );
    if active {
        painter.hline(
            rect.x_range(),
            rect.top(),
            egui::Stroke::new(2_f32, crate::theme::accent()),
        );
    }
    let mut split = None;
    let mut close_from_menu = false;
    response.context_menu(|ui| {
        if ui.button(crate::i18n::tr("Open beside")).clicked() {
            split = Some(false);
            ui.close_menu();
        }
        if ui.button(crate::i18n::tr("Open below")).clicked() {
            split = Some(true);
            ui.close_menu();
        }
        ui.separator();
        if ui.button(crate::i18n::tr("Lukk")).clicked() {
            close_from_menu = true;
            ui.close_menu();
        }
    });
    if response.dragged() {
        // A ghost of the tab follows the pointer while it is dragged.
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if let Some(pointer) = ui.ctx().pointer_interact_pos() {
            let ghost = egui::Rect::from_min_size(pointer + egui::vec2(10., 6.), rect.size());
            let layer = egui::LayerId::new(egui::Order::Tooltip, response.id.with("ghost"));
            let painter = ui.ctx().layer_painter(layer);
            painter.rect_filled(ghost, 3., crate::theme::toolbar());
            painter.rect_stroke(
                ghost,
                3.,
                egui::Stroke::new(1_f32, crate::theme::accent()),
                egui::StrokeKind::Inside,
            );
            painter.text(
                ghost.left_center() + egui::vec2(8., 0.),
                egui::Align2::LEFT_CENTER,
                title,
                egui::TextStyle::Button.resolve(ui.style()),
                crate::theme::text(),
            );
        }
    }
    let dropped_at = response
        .drag_stopped()
        .then(|| ui.ctx().pointer_latest_pos())
        .flatten();
    Action {
        select: response.clicked() && !close.clicked(),
        close: close.clicked() || close_from_menu,
        split,
        dropped_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_is_selected_by_a_click_and_reports_where_a_drag_ends() {
        use egui::{Event, Modifiers, PointerButton};
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 600.));
        let frame = |events: Vec<Event>| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut action = Action::default();
            let mut rect = egui::Rect::NOTHING;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let before = ui.cursor().min;
                    action = show(ui, "Main (PRG)", false);
                    rect = egui::Rect::from_min_size(before, egui::vec2(60., 29.));
                });
            });
            (action, rect)
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let (_, rect) = frame(vec![]);
        let at = rect.center();
        frame(vec![Event::PointerMoved(at)]);
        frame(vec![button(at, true)]);
        let (clicked, _) = frame(vec![button(at, false)]);
        assert!(clicked.select && !clicked.close && clicked.dropped_at.is_none());
        // Press, drag far away and let go.
        let away = at + egui::vec2(300., 350.);
        frame(vec![button(at, true)]);
        frame(vec![Event::PointerMoved(at + egui::vec2(40., 40.))]);
        frame(vec![Event::PointerMoved(away)]);
        let (dropped, _) = frame(vec![button(away, false)]);
        assert!(!dropped.select);
        assert_eq!(dropped.dropped_at, Some(away));
    }
}
