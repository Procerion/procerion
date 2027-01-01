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
/// The room a tab with this title takes in the strip.
pub fn width(ui: &egui::Ui, title: &str) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(title.into(), font, egui::Color32::PLACEHOLDER);
    tab_width(galley.size().x)
}

fn tab_width(text: f32) -> f32 {
    (text + 66.).clamp(86., 320.)
}

/// The room «N ▾» takes at the end of a strip that does not hold all its tabs.
pub const MORE: f32 = 52.;

/// Which of the tabs stand in a strip `room` wide: the first ones, and always the active one,
/// in their order. The others are in the menu at the end.
pub fn fitting(widths: &[f32], active: Option<usize>, room: f32) -> Vec<usize> {
    if widths.iter().sum::<f32>() <= room {
        return (0..widths.len()).collect();
    }
    let mut left = room - MORE - active.map_or(0., |a| widths[a]);
    let mut shown = Vec::new();
    let mut full = false;
    for (index, width) in widths.iter().enumerate() {
        if active == Some(index) {
            shown.push(index);
        } else if !full && *width <= left {
            left -= width;
            shown.push(index);
        } else {
            full = true;
        }
    }
    shown
}

/// The menu with the tabs that have no room: their number and an arrow. Gives the one chosen.
pub fn more(ui: &mut egui::Ui, hidden: &[(crate::icons::Icon, String)]) -> Option<usize> {
    let mut chosen = None;
    ui.scope(|ui| {
        ui.spacing_mut().button_padding.x = 8.;
        // Room for the arrow, which is drawn: the font has no such small one.
        let label = format!("{}     ", hidden.len());
        let response = procerion_ui::menu::from_button(
            ui,
            egui::Button::new(label)
                .frame(false)
                .min_size(egui::vec2(MORE - 4., crate::theme::TAB)),
            |ui| {
                ui.set_width(240.);
                egui::ScrollArea::vertical()
                    .max_height(ui.ctx().content_rect().height() * 0.7)
                    .show(ui, |ui| {
                        for (index, (icon, title)) in hidden.iter().enumerate() {
                            let response = ui.add(
                                egui::Button::new(format!("      {title}"))
                                    .frame(false)
                                    .min_size(egui::vec2(ui.available_width(), 26.)),
                            );
                            let picture = egui::Rect::from_center_size(
                                response.rect.left_center() + egui::vec2(14., 0.),
                                egui::Vec2::splat(13.),
                            );
                            crate::icons::paint(ui, picture, *icon);
                            if response.clicked() {
                                chosen = Some(index);
                                procerion_ui::menu::close(ui);
                            }
                        }
                    });
            },
        )
        .response
        .on_hover_text(crate::i18n::tr("Documents without room in the row"));
        let arrow = egui::Rect::from_center_size(
            response.rect.right_center() - egui::vec2(14., 0.),
            egui::Vec2::splat(8.),
        );
        crate::icons::paint_glyph(
            ui.painter(),
            arrow,
            "disclosure-down",
            crate::theme::muted(),
        );
    });
    chosen
}

pub fn show(ui: &mut egui::Ui, icon: crate::icons::Icon, title: &str, active: bool) -> Action {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let color = if active {
        crate::theme::text()
    } else {
        crate::theme::muted()
    };
    let galley = ui.painter().layout_no_wrap(title.into(), font, color);
    let width = tab_width(galley.size().x);
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, crate::theme::TAB),
        egui::Sense::click_and_drag(),
    );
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
    let picture = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 17., rect.center().y),
        egui::Vec2::splat(13.),
    );
    crate::icons::paint(ui, picture, icon);
    let caption = egui::Rect::from_min_max(
        rect.left_top() + egui::vec2(30., 0.),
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
    // The × stands on the open tab and the one under the pointer, so the others stay quiet.
    if active || response.hovered() || close.hovered() {
        for y in [3., -3.] {
            painter.line_segment(
                [center - egui::vec2(3., y), center + egui::vec2(3., y)],
                stroke,
            );
        }
    }
    if !active {
        painter.vline(
            rect.right(),
            rect.top() + 8. ..=rect.bottom() - 8.,
            egui::Stroke::new(1_f32, crate::theme::border().gamma_multiply(0.6)),
        );
    }
    if active {
        painter.hline(
            rect.x_range(),
            rect.top() + 1.,
            egui::Stroke::new(2_f32, crate::theme::accent()),
        );
    }
    let mut split = None;
    let mut close_from_menu = false;
    procerion_ui::menu::context(&response, |ui| {
        if ui.button(crate::i18n::tr("Open beside")).clicked() {
            split = Some(false);
            procerion_ui::menu::close(ui);
        }
        if ui.button(crate::i18n::tr("Open below")).clicked() {
            split = Some(true);
            procerion_ui::menu::close(ui);
        }
        ui.separator();
        if ui.button(crate::i18n::tr("Lukk")).clicked() {
            close_from_menu = true;
            procerion_ui::menu::close(ui);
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
    fn the_tabs_stay_on_one_row_with_the_active_one_among_them() {
        let widths = [100., 120., 90., 200.];
        assert_eq!(fitting(&widths, Some(3), 510.), [0, 1, 2, 3]);
        // Too narrow by a little: the menu needs room too, and the active one is always there.
        assert_eq!(fitting(&widths, Some(0), 500.), [0, 1, 2]);
        assert_eq!(fitting(&widths, Some(3), 500.), [0, 1, 3]);
        assert_eq!(fitting(&widths, Some(3), 150.), [3]);
        // No tab after the first without room jumps the queue.
        assert_eq!(fitting(&[100., 200., 90.], Some(0), 290.), [0]);
        assert_eq!(fitting(&widths, None, 300.), [0, 1]);
        assert!(fitting(&[], None, 300.).is_empty());
    }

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
            let _ = procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let before = ui.cursor().min;
                    action = show(ui, crate::icons::Icon::St, "Main (PRG)", false);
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
