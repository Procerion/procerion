//! Freeze the workspace while Git changes files, then reload before editing resumes.
use super::*;
use std::{path::PathBuf, sync::mpsc, time::Duration};

#[derive(Default)]
pub(super) enum Gate {
    #[default]
    Idle,
    Applying {
        path: PathBuf,
        receiver: mpsc::Receiver<Result<String, String>>,
    },
    Reload {
        path: PathBuf,
        result: Result<String, String>,
    },
}

impl Studio {
    pub(super) fn git_update_tick(&mut self, ui: &mut egui::Ui) -> bool {
        if matches!(self.git_update, Gate::Idle) {
            let Some(request) = self.project_git.take_update_request() else {
                return false;
            };
            let path = request.path().to_owned();
            if self.project_path.as_deref() != Some(&path)
                || self.has_unsaved_changes()
                || self.runtime.busy()
                || self.instances.iter().any(|d| d.runtime.busy())
            {
                self.project_git.update_finished(self.project_path.as_deref(),Err("Update was not started. Save editor changes and wait for runtime operations before reviewing again.".into()));
                ui.request_repaint();
                return false;
            }
            let (tx, receiver) = mpsc::channel();
            match std::thread::Builder::new()
                .name("git-fast-forward".into())
                .spawn(move || {
                    let _ = tx.send(request.apply());
                }) {
                Ok(_) => self.git_update = Gate::Applying { path, receiver },
                Err(_) => {
                    self.project_git.update_finished(
                        self.project_path.as_deref(),
                        Err("Could not start update; no files were changed.".into()),
                    );
                    return false;
                }
            }
        }
        // All menus, editor shortcuts, recovery and save paths below App::ui
        // are bypassed until disk contents have been loaded or explicitly detached.
        if ui.input(|i| i.viewport().close_requested()) {
            ui.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        let mut completed = None;
        if let Gate::Applying { path, receiver } = &self.git_update {
            match receiver.try_recv() {
                Ok(result) => completed = Some((path.clone(), result)),
                Err(mpsc::TryRecvError::Disconnected) => {
                    completed = Some((
                        path.clone(),
                        Err(
                            "Update worker stopped. Disk state was reloaded for inspection.".into(),
                        ),
                    ))
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some((path, result)) = completed {
            self.git_update = Gate::Reload { path, result };
        }
        if let Gate::Reload { path, result } = &self.git_update {
            let path = path.clone();
            let result = result.clone();
            if self.load_project(&path) {
                self.project_git.update_finished(Some(&path), result);
                self.git_update = Gate::Idle;
                ui.request_repaint();
                return true;
            }
        }
        let mut detach = false;
        egui::CentralPanel::default().show(ui,|ui|{
            ui.heading(crate::i18n::tr("Updating local project"));
            match &self.git_update {
                Gate::Applying{..}=>{ui.spinner();ui.label(crate::i18n::tr("Applying reviewed Git change. Editors and saving are temporarily locked."));ui.request_repaint_after(Duration::from_millis(100));}
                Gate::Reload{result,..}=>{
                    ui.colored_label(theme::error(),crate::i18n::tr("The project on disk could not be loaded. Saving over it is blocked."));
                    ui.label(&self.project_message);
                    if let Err(error)=result{ui.label(error);}
                    ui.label(crate::i18n::tr("Fix the project on disk and retry, or keep the previous in-memory project as a detached unsaved copy. Save As will be required for that copy."));
                    if ui.button(crate::i18n::tr("Retry loading from disk")).clicked(){ui.request_repaint();}
                    if ui.button(crate::i18n::tr("Keep previous project as unsaved copy")).clicked(){detach=true;}
                }
                Gate::Idle=>{}
            }
        });
        if detach {
            self.project_path = None;
            self.saved_project.clear();
            self.project_dirty = true;
            self.dirty_checked = None;
            self.project_message="Previous in-memory project kept as an unsaved copy. The repository on disk was not overwritten.".into();
            self.project_git
                .update_finished(None, Err(self.project_message.clone()));
            self.git_update = Gate::Idle;
            ui.request_repaint();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_reload_keeps_workspace_locked_and_previous_source_until_valid_disk_load() {
        let path = std::env::temp_dir().join(format!(
            "procerion-git-reload-{}-{}.procerion",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let _cleanup = Cleanup(path.clone());
        std::fs::write(&path, "not a valid project").unwrap();
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nEND_PROGRAM".into();
        let old = studio.source.clone();
        studio.project_path = Some(path.clone());
        studio.saved_project = studio.project_text().unwrap();
        studio.git_update = Gate::Reload {
            path: path.clone(),
            result: Ok("Updated on disk".into()),
        };
        let ctx = egui::Context::default();
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            assert!(studio.git_update_tick(ctx));
        });
        assert!(matches!(studio.git_update, Gate::Reload { .. }));
        assert_eq!(studio.source, old);
        let mut incoming = Studio::new();
        incoming.source = "PROGRAM Main\nVAR Updated: BOOL; END_VAR\nEND_PROGRAM".into();
        std::fs::write(&path, incoming.project_text().unwrap()).unwrap();
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            assert!(studio.git_update_tick(ctx));
        });
        assert!(matches!(studio.git_update, Gate::Idle));
        assert_eq!(studio.source, incoming.source);
        assert!(!studio.has_unsaved_changes());
    }
}
