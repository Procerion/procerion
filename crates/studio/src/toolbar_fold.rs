//! Toolbars of the diagram editors that fold to one row (Studio 0.999.279): in a low pane the
//! FBD and Ladder toolbars took most of the document before the diagram began. Folded, an
//! editor shows only what is used all the time; the rest is one click away, and its keyboard
//! shortcuts work either way.

use eframe::egui;

/// Below this height left for the editor, its toolbar starts folded until the user chooses.
pub const LOW_PANE: f32 = 520.0;

fn key(editor: &str) -> egui::Id {
    egui::Id::new(("toolbar-folded", editor))
}

/// Whether the toolbar of `editor` is folded: the user's last choice (kept between sessions),
/// else folded when the pane is low.
pub fn folded(ui: &egui::Ui, editor: &str) -> bool {
    let chosen = ui.ctx().data_mut(|d| d.get_persisted::<bool>(key(editor)));
    // Tests click the tools of a whole toolbar whatever the size of their screen.
    if cfg!(test) {
        return chosen.unwrap_or(false);
    }
    chosen.unwrap_or_else(|| ui.available_height() < LOW_PANE)
}

/// The button that folds and unfolds the toolbar of `editor`; remembers the choice.
pub fn toggle(ui: &mut egui::Ui, editor: &str, folded: bool) -> egui::Response {
    let (glyph, tip) = if folded {
        ("disclosure-right", "Vis alle verktøy")
    } else {
        ("disclosure-down", "Vis færre verktøy")
    };
    let response = crate::icons::tool(ui, true, glyph, crate::i18n::tr(tip));
    if response.clicked() {
        ui.ctx()
            .data_mut(|d| d.insert_persisted(key(editor), !folded));
    }
    response
}

#[cfg(test)]
pub fn set_for_test(ctx: &egui::Context, editor: &str, folded: Option<bool>) {
    ctx.data_mut(|d| match folded {
        Some(folded) => d.insert_persisted(key(editor), folded),
        None => d.remove::<bool>(key(editor)),
    });
}
