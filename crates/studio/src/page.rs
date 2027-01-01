//! The top of a settings page and what a page shows while it is empty (Studio 0.999.346), so
//! alarms, recipes, data sources, KNX, libraries and the rest look like one program.

use crate::i18n::tr;
use crate::icons::Icon;
use eframe::egui::{self, Rect};

/// Icon, name and the PLC the page belongs to, with room for commands after them. `help` is
/// what the page is for: behind the «?», so it does not take the top of the page every day.
pub fn header<R>(
    ui: &mut egui::Ui,
    icon: Icon,
    title: &str,
    device: &str,
    help: &str,
    commands: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let picture = |painter: &egui::Painter, rect: Rect| crate::icons::paint_on(painter, rect, icon);
    procerion_ui::header(
        ui,
        picture,
        [title, device],
        [tr("About this page"), help],
        commands,
    )
}

pub use procerion_ui::{danger, dialog_buttons, primary};

/// What an empty page shows: its icon, what is missing, why one would want it, and the button
/// that adds it. True when the button was pressed.
pub fn empty(ui: &mut egui::Ui, icon: Icon, title: &str, text: &str, action: Option<&str>) -> bool {
    let picture = |painter: &egui::Painter, rect: Rect| crate::icons::paint_on(painter, rect, icon);
    procerion_ui::empty(ui, picture, title, text, action)
}

/// A row in the list to the left of a page or a window: the name, how many there are, and a
/// bar at the one that is shown.
pub fn navigation(ui: &mut egui::Ui, text: &str, count: Option<usize>, selected: bool) -> egui::Response {
    navigation_button(ui, text, count, selected, true)
}

pub fn navigation_button(
    ui: &mut egui::Ui,
    text: &str,
    count: Option<usize>,
    selected: bool,
    enabled: bool,
) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), egui::Sense::click());
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, text));
        if selected {
            ui.painter().rect_filled(rect, 4, crate::theme::selection());
            let bar = egui::Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height()));
            ui.painter().rect_filled(bar, 1, crate::theme::accent());
        } else if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(rect, 4, crate::theme::text().gamma_multiply(0.08));
        }
        let mut room = rect.width() - 20.0;
        if let Some(count) = count {
            let count = ui.painter().text(
                egui::pos2(rect.right() - 10.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                count,
                egui::FontId::proportional(12.0),
                crate::theme::muted(),
            );
            room -= count.width() + 8.0;
        }
        let mut job = egui::text::LayoutJob::simple(text.to_owned(), egui::FontId::proportional(14.0), crate::theme::text(), room);
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        let cut = galley.elided;
        ui.painter().galley(egui::pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0), galley, crate::theme::text());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if cut { response.on_hover_text(text) } else { response }
    })
    .inner
}

fn work_area_id() -> egui::Id {
    egui::Id::unique("studio-work-area")
}

/// Notes the room between the ribbon and the status bar, for windows that stay within it.
pub fn set_work_area(ctx: &egui::Context, area: egui::Rect) {
    ctx.data_mut(|data| data.insert_temp(work_area_id(), area));
}

/// The room between the ribbon and the status bar.
pub fn work_area(ctx: &egui::Context) -> egui::Rect {
    ctx.data(|data| data.get_temp(work_area_id()))
        .unwrap_or_else(|| ctx.content_rect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::vec2;

    #[test]
    fn the_button_of_an_empty_page_is_pressed_once() {
        let ctx = egui::Context::default();
        let mut at = None;
        let mut frame = |events: Vec<egui::Event>| {
            let mut pressed = false;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(700., 500.))),
                events,
                ..Default::default()
            };
            let output = procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    header(ui, Icon::Alarm, "Alarms", "PLC_A", "What it is for", |_| ());
                    pressed = empty(ui, Icon::Alarm, "Nothing here", "Why", Some("Add it"));
                });
            });
            for clipped in &output.shapes {
                if let egui::Shape::Text(text) = &clipped.shape {
                    if text.galley.text() == "Add it" {
                        at = Some(text.pos + text.galley.size() / 2.);
                    }
                }
            }
            (pressed, at)
        };
        frame(vec![]);
        let pos = frame(vec![]).1.expect("the button");
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        assert!(!frame(vec![egui::Event::PointerMoved(pos), button(true)]).0);
        assert!(frame(vec![button(false)]).0);
        assert!(!frame(vec![]).0);
    }
}
