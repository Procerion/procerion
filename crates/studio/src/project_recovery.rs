//! Separate, rotating recovery snapshots. Never writes to the original project or its .bak.
use super::*;
use sha2::{Digest, Sha256};
use std::{io::{BufRead, BufReader, Read, Write}, path::{Path, PathBuf}, sync::mpsc, time::{Duration, Instant}};
fn directory() -> PathBuf {
    plc_studio::state::path("recovery")
}
const HEADER: &str = "# Procerion recovery v1";
const INTERVAL: Duration = Duration::from_secs(30);
const LIMIT: usize = plc_studio::visu_project::MAX_PROJECT_BYTES as usize;
pub(super) struct Origin { pub project: Option<PathBuf> }
pub(super) fn origin(path: &Path) -> Result<Option<Origin>, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut reader = BufReader::new(file.take(65536));
    let mut line = String::new();
    reader.read_line(&mut line).map_err(|e| e.to_string())?;
    if line.trim_end() != HEADER {
        return if line.starts_with("# Procerion recovery") { Err("Unsupported recovery format".into()) } else { Ok(None) };
    }
    line.clear();
    reader.read_line(&mut line).map_err(|e| e.to_string())?;
    let json = line.trim_end().strip_prefix("# original-project: ").ok_or("Recovery origin is missing")?;
    let project: Option<PathBuf> = serde_json::from_str(json).map_err(|e| format!("Invalid recovery origin: {e}"))?;
    if project.as_ref().is_some_and(|path| !path.is_absolute()) { return Err("Recovery origin must be absolute".into()); }
    Ok(Some(Origin { project }))
}
fn write_snapshot(path: &Path, project: &Option<PathBuf>, text: &str) -> Result<PathBuf, String> {
    let metadata = serde_json::to_string(project).map_err(|e| e.to_string())?;
    let snapshot = format!("{HEADER}\n# original-project: {metadata}\n\n{text}");
    if snapshot.len() > LIMIT { return Err("Recovery snapshot exceeds the project size limit".into()); }
    let parent = path.parent().ok_or("Recovery directory is missing")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let temp = path.with_extension("tmp");
    let result = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&temp)?;
        file.write_all(snapshot.as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, path)
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_file(&temp);
        return Err(error.to_string());
    }
    Ok(path.to_owned())
}
struct Worker { receiver: mpsc::Receiver<Result<PathBuf, String>>, generation: u64, key: String }
#[derive(Clone)]
struct CopyEntry { path: PathBuf, project: Option<PathBuf>, modified: std::time::SystemTime, size: u64, comparison: Comparison }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Comparison { Same, Different, Unavailable, Unsaved, NotCompared }
impl Comparison {
    fn label(self) -> &'static str {
        match self {
            Self::Same => crate::i18n::tr("Identical to saved project at last refresh"),
            Self::Different => "Differs from saved project at last refresh",
            Self::Unavailable => "Saved project could not be read",
            Self::Unsaved => "Project had no saved location",
            Self::NotCompared => "Not compared with saved project",
        }
    }
}
fn bounded_text(path: &Path, budget: &mut u64) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > LIMIT as u64 || metadata.len() > *budget { return None; }
    let allowance = metadata.len();
    *budget -= allowance;
    let mut text = String::new();
    file.take(allowance + 1).read_to_string(&mut text).ok()?;
    if text.len() as u64 > allowance { return None; }
    Some(text)
}
fn compare_copy(copy: &CopyEntry, budget: &mut u64) -> Comparison {
    let Some(project) = &copy.project else { return Comparison::Unsaved; };
    // Do not contact UNC servers or device namespaces from a recovery header.
    if project.to_string_lossy().starts_with("\\\\") || project.to_string_lossy().starts_with("//") { return Comparison::NotCompared; }
    if *budget < copy.size { return Comparison::NotCompared; }
    let Some(snapshot) = bounded_text(&copy.path, budget) else { return Comparison::Unavailable; };
    let Some(saved) = bounded_text(project, budget) else { return Comparison::Unavailable; };
    let mut lines = snapshot.splitn(4, '\n');
    if lines.next() != Some(HEADER) || !lines.next().is_some_and(|line| line.starts_with("# original-project: ")) || lines.next() != Some("") {
        return Comparison::Unavailable;
    }
    match lines.next() {
        Some(body) if body == saved => Comparison::Same,
        Some(_) => Comparison::Different,
        None => Comparison::Unavailable,
    }
}
fn should_offer(copies: &[CopyEntry]) -> bool {
    copies.iter().any(|copy| copy.comparison != Comparison::Same)
}
fn discover(directory: &Path) -> Result<Vec<CopyEntry>, String> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
    };
    let mut copies = Vec::new();
    for entry in entries.take(2000).flatten() {
        if !entry.file_type().is_ok_and(|kind| kind.is_file()) { continue; }
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "procerion") { continue; }
        let Ok(metadata) = entry.metadata() else { continue; };
        if metadata.len() > LIMIT as u64 { continue; }
        let Ok(Some(origin)) = origin(&path) else { continue; };
        copies.push(CopyEntry { path, project: origin.project, modified: metadata.modified().unwrap_or(std::time::UNIX_EPOCH), size: metadata.len(), comparison: Comparison::NotCompared });
    }
    copies.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.path.cmp(&b.path)));
    copies.truncate(200);
    let mut budget = 32 * 1024 * 1024;
    for copy in &mut copies { copy.comparison = compare_copy(copy, &mut budget); }
    Ok(copies)
}
fn delete_copy(directory: &Path, copy: &CopyEntry) -> Result<(), String> {
    let parent = copy.path.parent().ok_or("Missing recovery directory")?;
    if std::fs::canonicalize(parent).map_err(|e| e.to_string())? != std::fs::canonicalize(directory).map_err(|e| e.to_string())? {
        return Err("Copy is outside the recovery directory".into());
    }
    if std::fs::symlink_metadata(&copy.path).map_err(|e| e.to_string())?.file_type().is_symlink() {
        return Err("Symbolic links cannot be deleted here".into());
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    // Hold the snapshot against concurrent writes until deletion completes.
    #[cfg(windows)] {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1 | 4);
    }
    let file = options.open(&copy.path).map_err(|e| e.to_string())?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if metadata.len() != copy.size || metadata.modified().map_err(|e| e.to_string())? != copy.modified {
        return Err("Copy changed since discovery. Refresh before deleting.".into());
    }
    if origin(&copy.path)?.is_none() { return Err("File is not a recovery copy".into()); }
    std::fs::remove_file(&copy.path).map_err(|e| e.to_string())
}
fn group_key(copy: &CopyEntry) -> (bool, PathBuf) {
    if let Some(project) = &copy.project { return (true, project.clone()); }
    // Only group the two known rotation slots of the same unsaved document/session.
    let stem = copy.path.file_stem().unwrap_or_default().to_string_lossy();
    let fields: Vec<_> = stem.split('-').collect();
    if fields.len() == 5 && fields[0] == "recovery" && fields[1..4].iter().all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())) && matches!(fields[4], "0" | "1") {
        return (false, copy.path.with_file_name(fields[..4].join("-")));
    }
    (false, copy.path.clone())
}
fn copy_groups<'a>(copies: &'a [CopyEntry], query: &str) -> Vec<Vec<&'a CopyEntry>> {
    let mut ordered: Vec<_> = copies.iter().filter(|copy| matches_copy(copy, query)).collect();
    ordered.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.path.cmp(&b.path)));
    let mut groups: Vec<Vec<&CopyEntry>> = Vec::new();
    for copy in ordered {
        let key = group_key(copy);
        if let Some(group) = groups.iter_mut().find(|group| group_key(group[0]) == key) { group.push(copy); }
        else { groups.push(vec![copy]); }
    }
    groups
}
fn matches_copy(copy: &CopyEntry, query: &str) -> bool {
    let text = format!("{} {}", copy.project.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "Unsaved project".into()), copy.path.display()).to_lowercase();
    query.split_whitespace().all(|word| text.contains(&word.to_lowercase()))
}
#[derive(Default)]
pub(super) struct Recovery {
    enabled: bool,
    startup: bool,
    query: String,
    delete_confirm: Option<PathBuf>,
    deleting: Option<mpsc::Receiver<Result<(), String>>>,
    pub(crate) browser: bool,
    scan: Option<mpsc::Receiver<Result<Vec<CopyEntry>, String>>>,
    copies: Vec<CopyEntry>,
    scan_error: Option<String>,
    session: String,
    generation: u64,
    writes: u64,
    attempted: Option<Instant>,
    last_key: Option<String>,
    worker: Option<Worker>,
    saved: Option<PathBuf>,
    error: Option<String>,
}
impl Recovery {
    pub fn enable(&mut self) {
        self.enabled = true;
        self.startup = true;
        self.session = format!("{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
        self.attempted = Some(Instant::now());
    }
    fn scan(&mut self, ctx: &egui::Context) {
        if self.scan.is_some() { return; }
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        match std::thread::Builder::new().name("recovery-discovery".into()).spawn(move || {
            let _ = sender.send(discover(&directory()));
            ctx.request_repaint();
        }) {
            Ok(_) => { self.scan = Some(receiver); self.scan_error = None; }
            Err(error) => self.scan_error = Some(error.to_string()),
        }
    }
    pub fn next_document(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.last_key = None;
        self.saved = None;
        self.error = None;
        self.attempted = Some(Instant::now());
    }
    fn poll(&mut self) {
        let Some(worker) = &self.worker else { return; };
        let result = match worker.receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Recovery worker stopped before completing".into()),
        };
        let worker = self.worker.take().unwrap();
        if worker.generation != self.generation { return; }
        match result {
            Ok(path) => { self.saved = Some(path); self.error = None; self.last_key = Some(worker.key); }
            Err(error) => self.error = Some(error),
        }
    }
    fn queue(&mut self, directory: PathBuf, project: Option<PathBuf>, text: String, ctx: &egui::Context) -> Result<(), String> {
        if self.worker.is_some() { return Ok(()); }
        let project = project.map(|path| if path.is_absolute() { Ok(path) } else { std::env::current_dir().map(|cwd| cwd.join(path)) }).transpose().map_err(|e| e.to_string())?;
        let key = format!("{}:{:?}:{:x}", self.generation, project, Sha256::digest(text.as_bytes()));
        if self.last_key.as_ref() == Some(&key) { return Ok(()); }
        let path = directory.join(format!("recovery-{}-{}-{}.procerion", self.session, self.generation, self.writes % 2));
        self.writes = self.writes.wrapping_add(1);
        let (sender, receiver) = mpsc::channel();
        let repaint = ctx.clone();
        std::thread::Builder::new().name("project-recovery".into()).spawn(move || {
            let _ = sender.send(write_snapshot(&path, &project, &text));
            repaint.request_repaint();
        }).map_err(|e| e.to_string())?;
        self.worker = Some(Worker { receiver, generation: self.generation, key });
        Ok(())
    }
    pub fn status(&self, ui: &mut egui::Ui) {
        if let Some(error) = &self.error {
            ui.colored_label(crate::theme::warning(), crate::i18n::tr("Recovery error")).on_hover_text(error);
        }
    }
}
impl Studio {
    pub(super) fn recovery_tick(&mut self, ctx: &egui::Context) {
        self.recovery_browser(ctx);
        self.recovery.poll();
        if self.recovery.worker.is_some() { ctx.request_repaint_after(Duration::from_millis(100)); }
        if !self.recovery.enabled { return; }
        ctx.request_repaint_after(INTERVAL);
        if self.recovery.worker.is_some() || self.recovery.attempted.is_some_and(|at| at.elapsed() < INTERVAL) { return; }
        self.recovery.attempted = Some(Instant::now());
        if !self.has_unsaved_changes() { return; }
        let result = self.project_text().and_then(|text| self.recovery.queue(directory(), self.project_path.clone(), text, ctx));
        if let Err(error) = result { self.recovery.error = Some(error); }
    }
    fn recovery_browser(&mut self, ctx: &egui::Context) {
        if self.recovery.startup && self.recovery.scan.is_none() { self.recovery.scan(ctx); }
        if let Some(receiver) = &self.recovery.scan {
            match receiver.try_recv() {
                Ok(result) => {
                    self.recovery.scan = None;
                    match result {
                        Ok(copies) => {
                            if self.recovery.startup && should_offer(&copies) { self.recovery.browser = true; }
                            self.recovery.copies = copies;
                        }
                        Err(error) => self.recovery.scan_error = Some(error),
                    }
                    self.recovery.startup = false;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.recovery.scan = None;
                    self.recovery.startup = false;
                    self.recovery.scan_error = Some("Recovery discovery stopped".into());
                }
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(100)),
            }
        }
        if let Some(receiver) = &self.recovery.deleting {
            match receiver.try_recv() {
                Ok(result) => {
                    self.recovery.deleting = None;
                    match result { Ok(()) => self.recovery.scan(ctx), Err(error) => self.recovery.scan_error = Some(error) }
                }
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(100)),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.recovery.deleting = None;
                    self.recovery.scan_error = Some("Recovery deletion stopped".into());
                }
            }
        }
        if !self.recovery.browser { return; }
        let mut open = true;
        let mut selected = None;
        let mut remove = None;
        let mut later = false;
        egui::Window::new(crate::i18n::tr("Recovery copies")).open(&mut open).default_width(650.0).show(ctx, |ui| {
            ui.label(crate::i18n::tr("Review a saved copy before deciding whether to save it. The original project is unchanged."));
            crate::theme::note(ui, crate::i18n::tr("Copies may belong to another open Studio session. Scans inspect up to 2,000 directory entries and show up to 200 copies, newest first."));
            ui.add(crate::theme::field(&mut self.recovery.query).hint_text(crate::theme::hint(crate::i18n::tr("Search projects or copies…"))));
            if ui.add_enabled(self.recovery.deleting.is_none(), egui::Button::new(crate::i18n::tr("Refresh"))).clicked() { self.recovery.scan(ctx); }
            if self.recovery.scan.is_some() { ui.spinner(); }
            if let Some(error) = &self.recovery.scan_error { ui.colored_label(crate::theme::warning(), error); }
            let busy = self.runtime.busy() || self.instances.iter().any(|d| d.runtime.busy());
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                let groups = copy_groups(&self.recovery.copies, &self.recovery.query);
                if groups.is_empty() {
                    ui.label(if self.recovery.copies.is_empty() { crate::i18n::tr("No recovery copies found.") } else { "No copies match your search." });
                }
                for group in groups {
                    let newest = group[0];
                    let title = newest.project.as_ref().and_then(|path| path.file_name()).map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| "Unsaved project".into());
                    ui.push_id(group_key(newest), |ui| {
                        ui.group(|ui| {
                            ui.strong(crate::i18n::format("{} · {} copies", &[&title.to_string(), &(group.len()).to_string()]));
                            if let Some(project) = &newest.project { crate::theme::note(ui, project.display().to_string()); }
                            ui.label(if self.recovery.query.trim().is_empty() { crate::i18n::tr("Newest copy") } else { "Newest matching copy" });
                            let mut render_copy = |ui: &mut egui::Ui, copy: &CopyEntry| {
                    ui.group(|ui| {
                        let age = copy.modified.elapsed().unwrap_or_default().as_secs();
                        let timestamp = copy.modified.duration_since(std::time::UNIX_EPOCH).map(|time| crate::project_report::utc_date(time.as_secs())).unwrap_or_else(|_| "Unknown time".into());
                        crate::theme::note(ui, crate::i18n::format("{} · {} min {} s ago · {} bytes", &[&timestamp.to_string(), &(age / 60).to_string(), &(age % 60).to_string(), &copy.size.to_string()]));
                        ui.label(copy.comparison.label());
                        crate::theme::note(ui, copy.path.file_name().unwrap_or_default().to_string_lossy());
                        if ui.add_enabled(!busy && self.recovery.deleting.is_none(), egui::Button::new(crate::i18n::tr("Open for review"))).clicked() { selected = Some(copy.path.clone()); }
                        if self.recovery.delete_confirm.as_ref() == Some(&copy.path) {
                            ui.label(crate::i18n::tr("Permanently delete this recovery copy? The original project is kept."));
                            ui.horizontal(|ui| {
                                if ui.add_enabled(self.recovery.deleting.is_none() && self.recovery.scan.is_none(), egui::Button::new(crate::i18n::tr("Delete copy permanently"))).clicked() { remove = Some(copy.clone()); }
                                if ui.button(crate::i18n::tr("Cancel")).clicked() { self.recovery.delete_confirm = None; }
                            });
                        } else if ui.add_enabled(self.recovery.deleting.is_none(), egui::Button::new(crate::i18n::tr("Delete copy…"))).clicked() {
                            self.recovery.delete_confirm = Some(copy.path.clone());
                        }
                    });
                            };
                            render_copy(ui, newest);
                            if group.len() > 1 {
                                egui::CollapsingHeader::new(crate::i18n::format("Older copies ({})", &[&(group.len() - 1).to_string()])).id_salt("older-recovery-copies").show(ui, |ui| {
                                    for copy in &group[1..] { ui.push_id(&copy.path, |ui| render_copy(ui, copy)); }
                                });
                            }
                        });
                    });
                }
            });
            if busy { ui.label(crate::i18n::tr("Wait for the current runtime operation before opening a copy.")); }
            later = ui.button(crate::i18n::tr("Later")).clicked();
        });
        if let Some(copy) = remove {
            let (sender, receiver) = mpsc::channel();
            let ctx = ctx.clone();
            match std::thread::Builder::new().name("recovery-delete".into()).spawn(move || {
                let _ = sender.send(delete_copy(&directory(), &copy));
                ctx.request_repaint();
            }) {
                Ok(_) => { self.recovery.deleting = Some(receiver); self.recovery.delete_confirm = None; }
                Err(error) => self.recovery.scan_error = Some(error.to_string()),
            }
        }
        if let Some(path) = selected { self.pending_open = Some(path); open = false; }
        self.recovery.browser = open && !later;
    }
    pub(super) fn recovery_menu(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        ui.checkbox(&mut self.recovery.enabled, crate::i18n::tr("Auto recovery (30 s)"))
            .on_hover_text(crate::i18n::tr("Writes separate recovery copies of unsaved changes. Does not save or deploy the project. This switch applies to this session."));
        if ui.button(crate::i18n::tr("Recovery copies…")).clicked() {
            self.recovery.browser = true;
            self.recovery.scan(ui.ctx());
            procerion_ui::menu::close(ui);
        }
        if ui.button(crate::i18n::tr("Open recovery snapshot…")).clicked() {
            if self.runtime.busy() || self.instances.iter().any(|d| d.runtime.busy()) {
                self.project_message = "Wait for the current runtime operation before opening another project.".into();
            } else if let Some(path) = rfd::FileDialog::new().set_title("Open a recovery copy for review")
                .set_directory(directory()).add_filter("Procerion recovery snapshot", &["procerion"]).pick_file() {
                self.pending_open = Some(path);
            }
            procerion_ui::menu::close(ui);
        }
        if let Some(path) = &self.recovery.saved {
            crate::theme::note(ui, crate::i18n::tr("Last recovery copy saved")).on_hover_text(path.display().to_string());
        }
        if let Some(error) = &self.recovery.error { ui.colored_label(crate::theme::warning(), error); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn directory() -> PathBuf {
        let path = std::env::temp_dir().join(format!("procerion-recovery-test-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&path).unwrap(); path
    }
    fn cleanup(path: &Path) {
        for entry in std::fs::read_dir(path).unwrap() {
            let entry = entry.unwrap();
            assert!(entry.file_type().unwrap().is_file());
            std::fs::remove_file(entry.path()).unwrap();
        }
        std::fs::remove_dir(path).unwrap();
    }
    fn wait(recovery: &mut Recovery) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while recovery.worker.is_some() && Instant::now() < deadline {
            recovery.poll(); std::thread::sleep(Duration::from_millis(5));
        }
        assert!(recovery.worker.is_none());
    }
    #[test]
    fn rotating_copies_are_separate_and_keep_previous_complete_snapshot_on_failure() {
        let directory = directory();
        let original = directory.join("Original.procerion");
        std::fs::write(&original, "original project").unwrap();
        let a = directory.join("copy-0.procerion"); let b = directory.join("copy-1.procerion");
        write_snapshot(&a, &Some(original.clone()), "main = 'one'").unwrap();
        write_snapshot(&b, &Some(original.clone()), "main = 'two'").unwrap();
        write_snapshot(&a, &Some(original.clone()), "main = 'three'").unwrap();
        assert!(std::fs::read_to_string(&a).unwrap().ends_with("main = 'three'"));
        assert!(std::fs::read_to_string(&b).unwrap().ends_with("main = 'two'"));
        assert_eq!(origin(&a).unwrap().unwrap().project, Some(original.clone()));
        let before = std::fs::read(&a).unwrap();
        std::fs::write(a.with_extension("tmp"), "interrupted write").unwrap();
        assert!(write_snapshot(&a, &Some(original.clone()), "main = 'four'").is_err());
        assert_eq!(std::fs::read(&a).unwrap(), before);
        assert_eq!(std::fs::read_to_string(&original).unwrap(), "original project");
        assert!(!crate::project_backup::path(&original).exists());
        cleanup(&directory);
    }
    #[test]
    fn worker_skips_unchanged_content_and_ignores_completion_for_previous_document() {
        let directory = directory();
        let mut recovery = Recovery::default(); recovery.enable();
        let ctx = egui::Context::default();
        recovery.queue(directory.clone(), None, "main = 'one'".into(), &ctx).unwrap(); wait(&mut recovery);
        assert!(recovery.saved.is_some());
        let writes = recovery.writes;
        recovery.queue(directory.clone(), None, "main = 'one'".into(), &ctx).unwrap();
        assert!(recovery.worker.is_none()); assert_eq!(recovery.writes, writes);
        recovery.queue(directory.clone(), None, "main = 'two'".into(), &ctx).unwrap();
        recovery.next_document(); wait(&mut recovery);
        assert!(recovery.saved.is_none()); assert!(recovery.last_key.is_none());
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 2);
        cleanup(&directory);
    }
    #[test]
    fn recovery_opens_named_or_unsaved_project_in_memory_without_writing_original() {
        for named in [true, false] {
            let directory = directory();
            let original = directory.join("Original.procerion");
            let snapshot = directory.join("snapshot.procerion");
            let mut studio = Studio::new();
            let mut object = objects::Object::new(None, "Flow".into(), objects::Kind::Program, objects::Language::Fbd, "BOOL");
            object.fbd.document = networks::Document::demo();
            studio.objects.push(object);
            let original_text = studio.project_text().unwrap();
            std::fs::write(&original, &original_text).unwrap();
            studio.source.push_str("\n// unsaved recovery change");
            studio.objects[0].fbd.document.networks[0].graph.blocks[0].x += 42.;
            let text = studio.project_text().unwrap();
            write_snapshot(&snapshot, &named.then_some(original.clone()), &text).unwrap();
            let mut restored = Studio::new(); restored.load_project(&snapshot);
            assert!(restored.source.contains("unsaved recovery change"), "{}", restored.project_message);
            assert_eq!(restored.objects[0].fbd.document.networks[0].graph.blocks[0].x, 82.);
            assert_eq!(restored.project_path, named.then_some(original.clone()));
            assert!(restored.has_unsaved_changes());
            assert!(!restored.runtime.busy());
            assert_eq!(std::fs::read_to_string(&original).unwrap(), original_text);
            cleanup(&directory);
        }
    }
    #[test]
    fn malformed_recovery_origin_does_not_replace_open_project() {
        let directory = directory(); let snapshot = directory.join("bad.procerion");
        let mut studio = Studio::new(); studio.source.push_str("\n// keep this source");
        let before = studio.project_text().unwrap();
        std::fs::write(&snapshot, format!("{HEADER}\n# original-project: \"relative.procerion\"\n{before}")).unwrap();
        studio.load_project(&snapshot);
        assert_eq!(studio.project_text().unwrap(), before);
        assert!(studio.project_message.contains("absolute"));
        cleanup(&directory);
    }
    #[test]
    fn worker_reports_write_error_and_keeps_source_untouched() {
        let directory = directory(); let blocked = directory.join("blocked");
        std::fs::write(&blocked, "keep").unwrap();
        let mut recovery = Recovery::default(); recovery.enable();
        recovery.queue(blocked.clone(), None, "main = 'one'".into(), &egui::Context::default()).unwrap();
        wait(&mut recovery);
        assert!(recovery.error.is_some()); assert!(recovery.saved.is_none());
        assert_eq!(std::fs::read_to_string(&blocked).unwrap(), "keep");
        cleanup(&directory);
    }
}

#[cfg(test)]
mod discovery_tests {
    use super::*;
    #[test]
    fn missing_directory_is_empty() {
        let path = std::env::temp_dir().join(format!("missing-recovery-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        assert!(discover(&path).unwrap().is_empty());
    }
    #[test]
    fn discovery_filters_partial_invalid_and_ordinary_files() {
        let path = std::env::temp_dir().join(format!("recovery-discovery-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&path).unwrap();
        let source = path.join("original.procerion");
        std::fs::write(&source, "ordinary project").unwrap();
        write_snapshot(&path.join("valid.procerion"), &Some(source.clone()), "main = 'ok'").unwrap();
        std::fs::write(path.join("partial.tmp"), HEADER).unwrap();
        std::fs::write(path.join("invalid.procerion"), format!("{HEADER}\n# original-project: invalid")).unwrap();
        let entries = discover(&path).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].project, Some(source));
        for entry in std::fs::read_dir(&path).unwrap() { std::fs::remove_file(entry.unwrap().path()).unwrap(); }
        std::fs::remove_dir(path).unwrap();
    }
}

#[cfg(test)]
mod cleanup_tests {
    use super::*;
    #[test]
    fn deletion_checks_snapshot_identity_and_preserves_original() {
        let directory = std::env::temp_dir().join(format!("recovery-cleanup-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&directory).unwrap();
        let original = directory.join("source.procerion");
        std::fs::write(&original, "original").unwrap();
        let path = directory.join("copy.procerion");
        write_snapshot(&path, &Some(original.clone()), "data").unwrap();
        let copy = discover(&directory).unwrap().remove(0);
        assert!(matches_copy(&copy, "SOURCE copy"));
        assert!(!matches_copy(&copy, "missing"));
        assert!(delete_copy(&std::env::temp_dir(), &copy).is_err());
        std::fs::write(&path, "changed snapshot").unwrap();
        assert!(delete_copy(&directory, &copy).is_err());
        write_snapshot(&path, &Some(original.clone()), "replacement data").unwrap();
        let copy = discover(&directory).unwrap().remove(0);
        delete_copy(&directory, &copy).unwrap();
        assert!(!path.exists());
        assert_eq!(std::fs::read_to_string(&original).unwrap(), "original");
        std::fs::remove_file(original).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }
}

#[cfg(test)]
mod comparison_tests {
    use super::*;
    #[test]
    fn startup_only_suppresses_exact_saved_content() {
        let directory = std::env::temp_dir().join(format!("recovery-compare-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&directory).unwrap();
        let original = directory.join("source.procerion");
        std::fs::write(&original, "main = 'saved'\n").unwrap();
        let path = directory.join("copy.procerion");
        write_snapshot(&path, &Some(original.clone()), "main = 'saved'\n").unwrap();
        let mut copies = discover(&directory).unwrap();
        assert_eq!(copies[0].comparison, Comparison::Same);
        assert!(!should_offer(&copies));
        assert!(!should_offer(&[]));
        let mut budget = 0;
        assert_eq!(compare_copy(&copies[0], &mut budget), Comparison::NotCompared);
        std::fs::write(&original, "main = 'changed'\n").unwrap();
        copies = discover(&directory).unwrap();
        assert_eq!(copies[0].comparison, Comparison::Different);
        assert!(should_offer(&copies));
        std::fs::remove_file(&original).unwrap();
        assert_eq!(discover(&directory).unwrap()[0].comparison, Comparison::Unavailable);
        write_snapshot(&path, &None, "unsaved").unwrap();
        assert_eq!(discover(&directory).unwrap()[0].comparison, Comparison::Unsaved);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }
}

#[cfg(test)]
mod grouping_tests {
    use super::*;
    fn copy(name: &str, project: Option<&str>, seconds: u64) -> CopyEntry {
        CopyEntry { path: PathBuf::from(name), project: project.map(PathBuf::from), modified: std::time::UNIX_EPOCH + Duration::from_secs(seconds), size: 0, comparison: Comparison::NotCompared }
    }
    #[test]
    fn groups_by_full_project_path_and_orders_newest_first() {
        let copies = vec![copy("old.procerion", Some("a/Plant.procerion"), 1), copy("other.procerion", Some("b/Plant.procerion"), 2), copy("new.procerion", Some("a/Plant.procerion"), 3)];
        let groups = copy_groups(&copies, "");
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].len(), 2);
        assert_eq!(groups[0][0].path, PathBuf::from("new.procerion"));
        assert_eq!(groups[0][1].path, PathBuf::from("old.procerion"));
        let filtered = copy_groups(&copies, "OLD");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0][0].path, PathBuf::from("old.procerion"));
        assert!(copy_groups(&copies, "missing").is_empty());
    }
    #[test]
    fn unrelated_unsaved_documents_are_not_combined() {
        let copies = vec![copy("recovery-12-123-0-0.procerion", None, 1), copy("recovery-12-123-0-1.procerion", None, 2), copy("recovery-12-123-1-0.procerion", None, 3), copy("custom-a.procerion", None, 4), copy("custom-b.procerion", None, 5)];
        let groups = copy_groups(&copies, "");
        assert_eq!(groups.len(), 4);
        assert_eq!(groups[3].len(), 2);
        assert_eq!(groups[3][0].path, PathBuf::from("recovery-12-123-0-1.procerion"));
    }
}
