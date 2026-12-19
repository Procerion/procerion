//! Focus-scoped Execute editing using the same conservative ST indentation helpers.
use eframe::egui;
pub fn handle(ctx: &egui::Context, id: egui::Id, source: &mut String, editable: bool) {
    if !editable || !ctx.memory(|memory| memory.has_focus(id)) {
        return;
    }
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    let Some(cursor) = state.cursor.char_range() else {
        return;
    };
    let selection = cursor.primary.index.min(cursor.secondary.index)
        ..cursor.primary.index.max(cursor.secondary.index);
    let event = ctx.input(|input| {
        let events: Vec<_> = input
            .events
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    egui::Event::Text(_)
                        | egui::Event::Paste(_)
                        | egui::Event::Key { pressed: true, .. }
                )
            })
            .collect();
        if events.len() != 1 {
            return None;
        }
        match events[0] {
            egui::Event::Key { key, modifiers, .. } => Some((*key, *modifiers)),
            _ => None,
        }
    });
    let Some((key, modifiers)) = event else {
        return;
    };
    let replacement = match (key, modifiers) {
        (egui::Key::Enter, egui::Modifiers::NONE) if selection.is_empty() => {
            crate::st_enter::edit(source, selection.start, st_language::Dialect::Portable)
                .map(|(text, cursor)| (text, cursor..cursor))
        }
        (egui::Key::Tab, egui::Modifiers::NONE) if selection.is_empty() => {
            crate::st_indent::tab(source, selection.start)
                .map(|(text, cursor)| (text, cursor..cursor))
        }
        (egui::Key::Tab, egui::Modifiers::NONE) => crate::st_indent::edit(source, selection, false),
        (egui::Key::Tab, egui::Modifiers::SHIFT) => crate::st_indent::edit(source, selection, true),
        _ => None,
    };
    let Some((text, range)) = replacement else {
        return;
    };
    if !ctx.input_mut(|input| input.consume_key(modifiers, key)) {
        return;
    }
    let mut undoer = state.undoer();
    undoer.add_undo(&(cursor, source.clone()));
    *source = text;
    let after = egui::text::CCursorRange::two(
        egui::text::CCursor::new(range.start),
        egui::text::CCursor::new(range.end),
    );
    undoer.add_undo(&(after, source.clone()));
    state.set_undoer(undoer);
    state.cursor.set_char_range(Some(after));
    state.store(ctx, id);
}
