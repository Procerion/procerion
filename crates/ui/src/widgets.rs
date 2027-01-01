//! Fields, buttons, cards and dialogs, one way in every program.
use crate::look::*;
use egui::{vec2, Color32, FontId, Painter, Rect, RichText, Sense, Stroke};

/// A one-line text field as high as the buttons beside it (egui's own is 4 pt lower).
pub fn field(text: &mut dyn egui::TextBuffer) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).margin(egui::Margin::symmetric(6, 4))
}

/// What an empty field is for. egui gives a plain text the theme's `override_text_color`, so it
/// looked like something already written there; a colour of its own keeps it faint.
pub fn hint(text: impl Into<RichText>) -> RichText {
    text.into().color(muted().gamma_multiply(0.75))
}

/// A small explanation or detail, fainter than what the page is about.
pub fn note(ui: &mut egui::Ui, text: impl Into<RichText>) -> egui::Response {
    ui.label(text.into().small().color(muted()))
}

/// The heading of a table column, or the name before a field.
pub fn column(ui: &mut egui::Ui, title: &str) -> egui::Response {
    ui.label(RichText::new(title).size(12.5).color(muted()))
}

/// Buttons and menus of this `ui` stand flat, as in a toolbar: framed only under the pointer.
pub fn flat(ui: &mut egui::Ui) {
    let inactive = &mut ui.visuals_mut().widgets.inactive;
    inactive.weak_bg_fill = Color32::TRANSPARENT;
    inactive.bg_stroke = Stroke::NONE;
}

/// A small rounded mark, such as a count of errors or «Unsaved changes».
pub fn pill(ui: &mut egui::Ui, label: &str, color: Color32) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), FontId::proportional(12.), color);
    let (rect, response) = ui.allocate_exact_size(galley.size() + vec2(16., 4.), Sense::hover());
    ui.painter()
        .rect_filled(rect, rect.height() / 2., color.gamma_multiply(0.16));
    ui.painter()
        .galley(rect.center() - galley.size() / 2., galley, color);
    response
}

/// A coloured dot before a state.
pub fn dot(ui: &mut egui::Ui, color: Color32) -> egui::Response {
    let height = ui.spacing().interact_size.y;
    let (rect, response) = ui.allocate_exact_size(vec2(10., height), Sense::hover());
    ui.painter().circle_filled(rect.center(), 4., color);
    response
}

/// The button a page or dialog is there for, in the accent colour.
pub fn primary(ui: &mut egui::Ui, enabled: bool, label: &str) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(label).color(on_accent())).fill(accent()),
    )
}

/// The button that deletes or resets something, in the colour of an error.
pub fn danger(ui: &mut egui::Ui, enabled: bool, label: &str) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(label).color(error())).stroke(Stroke::new(1_f32, error())),
    )
}

/// The cross that takes a row away or closes a message.
pub fn cross(ui: &mut egui::Ui, hover: &str) -> egui::Response {
    ui.scope(|ui| {
        flat(ui);
        ui.add(egui::Button::new(RichText::new("×").size(16.).color(muted())).small())
    })
    .inner
    .on_hover_text(hover)
}

/// The bottom row of a dialog: the first button added stands at the right end.
pub fn dialog_buttons<R>(ui: &mut egui::Ui, buttons: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.add_space(6.);
    let height = ui.spacing().interact_size.y + 4.;
    let size = vec2(ui.available_width(), height);
    ui.allocate_ui_with_layout(
        size,
        egui::Layout::right_to_left(egui::Align::Center),
        buttons,
    )
    .inner
}

/// A dialog in the middle of the window with the rest dimmed. True when Esc or a click beside
/// it closes it.
pub fn dialog(
    ctx: &egui::Context,
    title: &str,
    width: f32,
    contents: impl FnOnce(&mut egui::Ui),
) -> bool {
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(16.);
    egui::Modal::new(egui::Id::unique(("dialog", title)))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(width.min(ctx.content_rect().width() - 60.));
            ui.label(RichText::new(title).size(16.).strong());
            ui.add_space(4.);
            contents(ui);
        })
        .should_close()
}

/// A titled card on a page.
pub fn card<R>(ui: &mut egui::Ui, title: &str, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    card_with(ui, title, |_| (), contents)
}

/// A card with buttons at the right end of its title.
pub fn card_with<R>(
    ui: &mut egui::Ui,
    title: &str,
    buttons: impl FnOnce(&mut egui::Ui),
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    // The page may keep more room between its cards than there is inside them.
    let spacing = ui.ctx().global_style().spacing.item_spacing;
    egui::Frame::new()
        .fill(panel())
        .stroke(Stroke::new(1_f32, border()))
        .corner_radius(6)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = spacing;
            if !title.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(title).strong().size(15.));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), buttons);
                });
                ui.add_space(4.);
            }
            crate::wide_table::on(panel(), || contents(ui))
        })
        .inner
}

/// A message across the page: a mark in its colour, the text, and a cross when it can be
/// closed (`close` is its hover text). True when it was.
pub fn message(ui: &mut egui::Ui, color: Color32, text: &str, close: Option<&str>) -> bool {
    let mut closed = false;
    let frame = egui::Frame::new()
        .fill(color.gamma_multiply(0.1))
        .corner_radius(4)
        .inner_margin(egui::Margin {
            left: 14,
            right: 8,
            top: 5,
            bottom: 5,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // The row is as high as the text, so one line stands in the middle.
            ui.spacing_mut().interact_size.y = 0.;
            ui.horizontal(|ui| {
                let room = if close.is_some() { 34. } else { 0. };
                ui.allocate_ui(vec2(ui.available_width() - room, 0.), |ui| {
                    ui.add(egui::Label::new(text).wrap());
                });
                if let Some(hover) = close {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        closed = cross(ui, hover).clicked();
                    });
                }
            });
        });
    let rect = frame.response.rect;
    let mark = Rect::from_min_size(rect.min, vec2(4., rect.height()));
    ui.painter().rect_filled(mark, 2., color);
    closed
}

/// The top of a page: the picture, the name, what it belongs to, and what it is for behind «?»
/// (`about` names that button for a screen reader). `commands` stand after them.
pub fn header<R>(
    ui: &mut egui::Ui,
    picture: impl FnOnce(&Painter, Rect),
    [title, owner]: [&str; 2],
    [about, help]: [&str; 2],
    commands: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let id = egui::Id::unique(("page-help", title));
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    ui.add_space(2.);
    let inner = ui
        .horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            let (rect, _) = ui.allocate_exact_size(vec2(20., 24.), Sense::hover());
            picture(
                ui.painter(),
                Rect::from_center_size(rect.center(), vec2(18., 18.)),
            );
            ui.label(RichText::new(title).heading());
            if !owner.is_empty() {
                ui.label(RichText::new(owner).color(muted()));
            }
            if !help.is_empty() {
                let color = if open { accent() } else { muted() };
                let button = ui.add(
                    egui::Button::new(RichText::new("?").strong().color(color))
                        .corner_radius(10.)
                        .min_size(vec2(20., 20.))
                        .small(),
                );
                button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, about));
                if button.on_hover_text(help).clicked() {
                    open = !open;
                }
            }
            commands(ui)
        })
        .inner;
    ui.data_mut(|d| d.insert_temp(id, open));
    if open && !help.is_empty() {
        egui::Frame::new()
            .fill(toolbar())
            .corner_radius(4.)
            .inner_margin(8.)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(help).color(muted()));
            });
    }
    ui.add_space(2.);
    inner
}

/// Under this height a page without content shows its words and the button, not the picture.
const LOW_PAGE: f32 = 190.;

/// What an empty page shows: its picture, what is missing, why one would want it, and the
/// button that adds it. True when the button was pressed.
pub fn empty(
    ui: &mut egui::Ui,
    picture: impl FnOnce(&Painter, Rect),
    title: &str,
    text: &str,
    action: Option<&str>,
) -> bool {
    let mut pressed = false;
    // A low pane has room for the words only, and they matter most.
    if ui.available_height() < LOW_PAGE {
        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(title).strong());
            if let Some(action) = action {
                pressed = primary(ui, true, action).clicked();
            }
        });
        if !text.is_empty() {
            ui.add(egui::Label::new(RichText::new(text).color(muted())).wrap());
        }
        return pressed;
    }
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.16).clamp(12., 110.));
        let (rect, _) = ui.allocate_exact_size(vec2(64., 64.), Sense::hover());
        ui.painter().circle_filled(rect.center(), 32., toolbar());
        picture(
            ui.painter(),
            Rect::from_center_size(rect.center(), vec2(28., 28.)),
        );
        ui.add_space(8.);
        ui.label(RichText::new(title).size(16.));
        if !text.is_empty() {
            ui.add_space(2.);
            ui.allocate_ui(vec2(ui.available_width().min(460.), 0.), |ui| {
                ui.label(RichText::new(text).color(muted()));
            });
        }
        if let Some(action) = action {
            ui.add_space(8.);
            pressed = primary(ui, true, action).clicked();
        }
        ui.add_space(12.);
    });
    pressed
}
