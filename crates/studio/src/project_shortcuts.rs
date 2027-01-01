use super::*;
// consume_key uses logical matching, which allows extra Shift/Alt modifiers.
// Opening a native file picker must leave editor-specific combinations untouched.
pub(super) fn consume_open_shortcut(input: &mut egui::InputState) -> bool {
    let Some(index) = input.events.iter().position(|event| {
        matches!(event,
        egui::Event::Key { key: egui::Key::O, pressed: true, modifiers, .. }
            if modifiers.matches_exact(egui::Modifiers::COMMAND))
    }) else {
        return false;
    };
    input.events.remove(index);
    true
}

impl Studio {
    pub(super) fn project_shortcuts(&mut self, ctx: &egui::Context) {
        if self.pending_exit || self.pending_new || self.pending_open.is_some() {
            return;
        }
        let save_as = egui::Modifiers {
            shift: true,
            ..egui::Modifiers::COMMAND
        };
        if ctx.input_mut(|i| i.consume_key(save_as, egui::Key::S)) {
            self.save_project(true);
        } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S)) {
            self.save_project(false);
        } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::N)) {
            self.pending_new = true;
        } else if ctx.input_mut(consume_open_shortcut) {
            self.choose_project();
        }
    }
    pub(super) fn refresh_project_title(&mut self, ctx: &egui::Context) {
        let interval = std::time::Duration::from_millis(250);
        let elapsed = self.dirty_checked.map(|at| at.elapsed());
        if elapsed.is_none_or(|elapsed| elapsed >= interval) {
            self.project_dirty = self.has_unsaved_changes();
            self.dirty_checked = Some(std::time::Instant::now());
        }
        if ctx.input(|i| !i.events.is_empty()) {
            ctx.request_repaint_after(interval);
        }
        let title = format!(
            "Procerion · {}{}",
            self.project_name(),
            if self.project_dirty { " *" } else { "" }
        );
        if title != self.viewport_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.viewport_title = title;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn open_project_requires_exact_modifiers_and_the_letter_o() {
        let ctx = egui::Context::default();
        for (key, modifiers, expected) in [
            (egui::Key::O, egui::Modifiers::COMMAND, true),
            (
                egui::Key::O,
                egui::Modifiers::COMMAND | egui::Modifiers::CTRL,
                true,
            ),
            (
                egui::Key::O,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                false,
            ),
            (
                egui::Key::O,
                egui::Modifiers::COMMAND | egui::Modifiers::ALT,
                false,
            ),
            (egui::Key::O, egui::Modifiers::NONE, false),
            (
                egui::Key::Num0,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                false,
            ),
        ] {
            let _ = procerion_ui::preview::run(
                &ctx,
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |ctx| {
                    assert_eq!(ctx.input_mut(consume_open_shortcut), expected);
                    assert_eq!(
                        ctx.input(|input| input.events.len()),
                        usize::from(!expected)
                    );
                },
            );
        }
    }
    #[test]
    fn new_shortcut_uses_existing_change_guard_and_title_tracks_dirty_state() {
        let mut studio = Studio::new();
        let ctx = egui::Context::default();
        studio.source.clear();
        studio.refresh_project_title(&ctx);
        assert!(!studio.viewport_title.ends_with('*'));
        studio.source.push_str("\n(* edit *)");
        studio.dirty_checked = None;
        studio.refresh_project_title(&ctx);
        assert!(studio.viewport_title.ends_with('*'));
        let _ = procerion_ui::preview::run(
            &ctx,
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::N,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                }],
                ..Default::default()
            },
            |ctx| studio.project_shortcuts(ctx),
        );
        assert!(studio.pending_new);
        assert!(studio.source.contains("(* edit *)"));
    }
}
