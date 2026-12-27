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
            let output = ctx.run(input, |ctx| {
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
