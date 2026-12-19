//! Per-runtime project configuration history. Never issues runtime or fieldbus commands.
use super::Config;
#[derive(Clone)]
struct Change {
    before: Option<Config>,
    after: Option<Config>,
}
#[derive(Default)]
pub struct History {
    undo: Vec<Change>,
    redo: Vec<Change>,
}
impl History {
    fn sync(&mut self, current: &Option<Config>) {
        let expected = self
            .undo
            .last()
            .map(|c| &c.after)
            .or_else(|| self.redo.last().map(|c| &c.before));
        if expected.is_some_and(|value| value != current) {
            self.undo.clear();
            self.redo.clear();
        }
    }
    pub fn record(&mut self, before: Option<Config>, after: Option<Config>) {
        self.sync(&before);
        if before == after {
            return;
        }
        self.undo.push(Change { before, after });
        self.redo.clear();
        if self.undo.len() > 16 {
            self.undo.remove(0);
        }
    }
    fn undo(&mut self, current: &mut Option<Config>) {
        self.sync(current);
        if let Some(change) = self.undo.pop() {
            *current = change.before.clone();
            self.redo.push(change);
        }
    }
    fn redo(&mut self, current: &mut Option<Config>) {
        self.sync(current);
        if let Some(change) = self.redo.pop() {
            *current = change.after.clone();
            self.undo.push(change);
        }
    }
    pub fn controls(&mut self, ui: &mut eframe::egui::Ui, current: &mut Option<Config>) {
        self.sync(current);
        if ui.add_enabled(!self.undo.is_empty(),eframe::egui::Button::new(crate::i18n::tr("Undo runtime I/O"))).on_hover_text(crate::i18n::tr("Undo the last project runtime I/O configuration edit. The running PLC is unchanged. History is kept for this PLC during this session.")).clicked() {self.undo(current);}
        if ui.add_enabled(!self.redo.is_empty(),eframe::egui::Button::new(crate::i18n::tr("Redo runtime I/O"))).on_hover_text(crate::i18n::tr("Redo a project runtime I/O configuration edit. Requires a matching build before upload.")).clicked() {self.redo(current);}
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn config(enabled: bool) -> Option<Config> {
        let mut c = super::super::tests::config();
        c.enabled = enabled;
        Some(c)
    }
    #[test]
    fn dint_block_removal_undo_restores_exact_original_configuration() {
        let config = Config::import(
            include_str!("../tests/fixtures/modbus-source/modbus_master.json").into(),
        )
        .unwrap();
        let before = Some(config.clone());
        let after = super::super::removal::propose(&config, "%ID104")
            .unwrap()
            .after;
        let mut history = History::default();
        history.record(before.clone(), after.clone());
        let mut current = after.clone();
        history.undo(&mut current);
        assert_eq!(current, before);
        history.redo(&mut current);
        assert_eq!(current, after);
    }
    #[test]
    fn creation_activation_and_removal_undo_redo_as_complete_snapshots() {
        let mut history = History::default();
        let mut current = None;
        for next in [config(false), config(true), None] {
            history.record(current.clone(), next.clone());
            current = next;
        }
        history.undo(&mut current);
        assert_eq!(current, config(true));
        history.undo(&mut current);
        assert_eq!(current, config(false));
        history.undo(&mut current);
        assert!(current.is_none());
        history.redo(&mut current);
        assert_eq!(current, config(false));
        history.redo(&mut current);
        assert_eq!(current, config(true));
        history.redo(&mut current);
        assert!(current.is_none());
    }
    #[test]
    fn no_op_preserves_redo_and_new_branch_discards_it() {
        let mut h = History::default();
        let mut current = config(true);
        h.record(None, current.clone());
        h.undo(&mut current);
        h.record(current.clone(), current.clone());
        assert_eq!(h.redo.len(), 1);
        h.record(current.clone(), config(false));
        current = config(false);
        h.redo(&mut current);
        assert_eq!(current, config(false));
        assert!(h.redo.is_empty());
    }
    #[test]
    fn unrelated_replacement_cannot_replay_old_history() {
        let mut h = History::default();
        h.record(None, config(true));
        let mut replaced = config(false);
        h.undo(&mut replaced);
        assert_eq!(replaced, config(false));
        assert!(h.undo.is_empty());
        assert!(h.redo.is_empty());
        h.record(replaced.clone(), None);
        replaced = None;
        h.undo(&mut replaced);
        assert_eq!(replaced, config(false));
    }
    #[test]
    fn history_is_bounded_and_kept_independently_per_runtime() {
        let mut a = History::default();
        let mut b = History::default();
        let mut current = None;
        for index in 0..30 {
            let next = config(index % 2 == 0);
            a.record(current.clone(), next.clone());
            current = next;
        }
        assert_eq!(a.undo.len(), 16);
        let before = current.clone();
        b.undo(&mut current);
        assert_eq!(current, before);
        for _ in 0..20 {
            a.undo(&mut current);
        }
        assert_eq!(a.redo.len(), 16);
        assert!(a.undo.is_empty());
    }
}
