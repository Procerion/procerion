//! Menus that stay open until something in them is chosen: many hold a number to set or a box to
//! tick. egui's own close at any click in them; a choice here closes its menu with [`close`].
use egui::containers::menu::{is_in_menu, MenuButton, MenuConfig, SubMenuButton};
use egui::{Button, InnerResponse, IntoAtoms, Popup, PopupCloseBehavior, Response, Ui, UiKind};

const STAYS: PopupCloseBehavior = PopupCloseBehavior::CloseOnClickOutside;

/// A button that opens a menu, and in a menu one that opens a submenu.
pub fn button<'a, R>(
    ui: &mut Ui,
    label: impl IntoAtoms<'a>,
    contents: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<Option<R>> {
    if is_in_menu(ui) {
        let (response, inner) = SubMenuButton::new(label).ui(ui, contents);
        return InnerResponse::new(inner.map(|i| i.inner), response);
    }
    from_button(ui, Button::new(label), contents)
}

/// The same with a button of its own look.
pub fn from_button<'a, R>(
    ui: &mut Ui,
    button: Button<'a>,
    contents: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<Option<R>> {
    let (response, inner) = if is_in_menu(ui) {
        SubMenuButton::from_button(button).ui(ui, contents)
    } else {
        MenuButton::from_button(button)
            .config(MenuConfig::new().close_behavior(STAYS))
            .ui(ui, contents)
    };
    InnerResponse::new(inner.map(|i| i.inner), response)
}

/// The menu of a right click on `response`.
pub fn context<R>(
    response: &Response,
    contents: impl FnOnce(&mut Ui) -> R,
) -> Option<InnerResponse<R>> {
    Popup::context_menu(response)
        .close_behavior(STAYS)
        .show(contents)
}

/// Closes the menu `ui` stands in, and those it was opened from.
pub fn close(ui: &Ui) {
    ui.close_kind(UiKind::Menu);
}
