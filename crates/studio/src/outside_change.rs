//! The open project's file was written by something else (Studio 0.999.377): an agent through
//! `procerion-cli`, a script, Git or a synchronised folder. Studio asks before the next save would
//! write over it.
use crate::i18n::{format, tr};
use crate::Studio;
use eframe::egui;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// How often the file is looked at.
const EVERY: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Watched {
    path: PathBuf,
    stamp: Option<(SystemTime, u64)>,
    content: u64,
    looked: Option<Instant>,
    /// The user is asked.
    changed: bool,
}

fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let file = std::fs::metadata(path).ok()?;
    Some((file.modified().ok()?, file.len()))
}

fn content(path: &Path) -> Option<u64> {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::fs::read(path).ok()?.hash(&mut hasher);
    Some(hasher.finish())
}

impl Watched {
    /// The file as it is now is the one Studio has.
    pub fn seen(&mut self, path: &Path) {
        *self = Self {
            path: path.to_owned(),
            stamp: stamp(path),
            content: content(path).unwrap_or_default(),
            looked: Some(Instant::now()),
            changed: false,
        };
    }

    /// Whether the file has other content than Studio last read or wrote. A file that is
    /// away for a moment, as while it is replaced, has not changed.
    fn look(&mut self, path: &Path) -> bool {
        if self.path != path {
            self.seen(path);
        }
        let now = stamp(path);
        if now.is_none() || now == self.stamp {
            return false;
        }
        let Some(new) = content(path) else {
            return false;
        };
        self.stamp = now;
        new != self.content
    }
}

impl Studio {
    pub(crate) fn outside_change_window(&mut self, ctx: &egui::Context) {
        let Some(path) = self.project_path.clone() else {
            return;
        };
        if !self.watched.changed {
            if self.watched.looked.is_some_and(|at| at.elapsed() < EVERY) {
                return;
            }
            self.watched.looked = Some(Instant::now());
            ctx.request_repaint_after(EVERY);
            self.watched.changed = self.watched.look(&path);
            if !self.watched.changed {
                return;
            }
        }
        let unsaved = self.has_unsaved_changes();
        let mut load = false;
        let mut keep = false;
        egui::Modal::new(egui::Id::unique("outside-change")).show(ctx, |ui| {
            ui.set_max_width(480.);
            ui.heading(tr("The project file has changed"));
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            ui.label(format("{} was saved by another program, for example an AI assistant.", &[&name]));
            ui.label(if unsaved {
                tr("You have changes that are not saved. If you load the file, they are lost. If you keep yours, the next save replaces the file.")
            } else {
                tr("If you keep the version you have open, the next save replaces the file.")
            });
            crate::page::dialog_buttons(ui, |ui| {
                load = crate::page::primary(ui, true, tr("Load the file")).clicked();
                keep = ui.button(tr("Keep mine")).clicked();
            });
        });
        if load {
            let was = self.active_device;
            // Loading tells itself what went wrong, and leaves the project as it was then.
            self.load_project(&path);
            self.watched.seen(&path);
            if was.is_some_and(|id| self.instances.iter().any(|d| d.id == id)) {
                self.select_device(was);
            }
        } else if keep {
            self.watched.seen(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_written_by_something_else_is_noticed_once() {
        let folder = std::env::temp_dir().join(format!("procerion-outside-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("A.procerion");
        std::fs::write(&file, "one").unwrap();
        let mut watched = Watched::default();
        assert!(!watched.look(&file), "the first look only learns it");
        assert!(!watched.look(&file));
        std::fs::write(&file, "three").unwrap();
        assert!(watched.look(&file));
        watched.seen(&file);
        assert!(!watched.look(&file));
        std::fs::remove_file(&file).unwrap();
        assert!(!watched.look(&file), "a file that is away is not a change");
        // Written again with the same content.
        std::fs::write(&file, "three").unwrap();
        assert!(!watched.look(&file));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn studio_asks_before_it_writes_over_another_programs_work() {
        let folder =
            std::env::temp_dir().join(format!("procerion-outside-ask-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("A.procerion");
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nEND_PROGRAM\n".into();
        studio.project_path = Some(file.clone());
        assert!(studio.save_project(false), "{}", studio.project_message);
        let ctx = egui::Context::default();
        let frame = |studio: &mut Studio| {
            studio.watched.looked = None;
            let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
                studio.outside_change_window(ctx)
            });
            studio.watched.changed
        };
        assert!(!frame(&mut studio), "its own save is no surprise");
        let other = std::fs::read_to_string(&file)
            .unwrap()
            .replace("PROGRAM Main\\n", "PROGRAM Main\\n(* x *)\\n");
        std::fs::write(&file, other).unwrap();
        assert!(frame(&mut studio));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
