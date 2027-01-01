//! Where the electrical design of a project is, and whether it changed (Studio 0.999.351).
//!
//! A design in the same project folder is found by itself: in the project's own folder, the
//! folders in it, the folder above, and the folders beside it. The project remembers the file
//! by a relative path, so the whole folder can move. While Studio is in front, the design is
//! read again when its files were saved, and the project tree says when its PLC part is
//! another than the one that was imported. A design the user has chosen to follow is then taken
//! in at once when nothing about it needs a decision (Studio 0.999.363).
use crate::electrical_plan::Link;
use crate::i18n::{format, tr};
use crate::icons::Icon;
use crate::{theme, Studio};
use eframe::egui;
use plc_runtime_client::electrical::Design;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant, UNIX_EPOCH};

/// How far up a remembered path may go.
const MAX_UP: usize = 4;
/// The most entries looked at in one folder, and folders beside each other.
const MAX_ENTRIES: usize = 2000;
const MAX_FOLDERS: usize = 200;
/// The most files a design stored as a folder is followed in.
const MAX_FILES: usize = 100_000;
/// How often the files are looked at while Studio is in front.
const EVERY: Duration = Duration::from_secs(5);

/// The file extensions the installed design tools read, and those of them whose design is the
/// whole folder the file stands in.
#[derive(Clone, Debug, Default)]
pub struct Kinds {
    pub files: Vec<String>,
    pub folders: Vec<String>,
}

impl Kinds {
    pub fn installed() -> Self {
        let mut kinds = Self::default();
        for package in &crate::packages::discover().packages {
            for tool in package.design_tools() {
                kinds.files.extend(tool.files.iter().cloned());
                kinds.folders.extend(tool.folders.iter().cloned());
            }
        }
        kinds
    }
}

pub fn extension(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// The designs in the project folder `project` (the folder of the .procerion file) belongs to,
/// nearest first.
pub fn find(project: &Path, kinds: &Kinds) -> Vec<PathBuf> {
    // Hidden folders and the copies design tools leave are nobody's design.
    let looked_in = |path: &Path| {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        !name.starts_with('.') && !name.ends_with(".bak")
    };
    let list = |folder: &Path| -> (Vec<PathBuf>, Vec<PathBuf>) {
        let (mut files, mut folders) = (Vec::new(), Vec::new());
        for entry in std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .take(MAX_ENTRIES)
        {
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() && looked_in(&path) => folders.push(path),
                Ok(kind) if kind.is_file() && kinds.files.contains(&extension(&path)) => {
                    files.push(path)
                }
                _ => {}
            }
        }
        files.sort();
        folders.sort();
        folders.truncate(MAX_FOLDERS);
        (files, folders)
    };
    let mut found = Vec::new();
    for folder in [Some(project), project.parent()].into_iter().flatten() {
        let (files, folders) = list(folder);
        found.extend(files);
        for below in folders.iter().filter(|f| *f != project) {
            found.extend(list(below).0);
        }
    }
    found
}

/// `file` seen from `folder`, with `/`; none when they have too little in common.
pub fn relative(folder: &Path, file: &Path) -> Option<String> {
    let same = |a: &Component, b: &Component| {
        if cfg!(windows) {
            a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
        } else {
            a == b
        }
    };
    let from: Vec<_> = folder.components().collect();
    let to: Vec<_> = file.components().collect();
    let shared = from.iter().zip(&to).take_while(|(a, b)| same(a, b)).count();
    let up = from.len() - shared;
    if shared == 0 || up > MAX_UP || !file.is_absolute() {
        return None;
    }
    let mut parts = vec!["..".to_owned(); up];
    for part in &to[shared..] {
        match part {
            Component::Normal(name) => parts.push(name.to_str()?.to_owned()),
            _ => return None,
        }
    }
    Some(parts.join("/"))
}

/// The file a remembered path names. The path comes from a project file: it only goes a few
/// folders up and never to another drive or computer.
pub fn resolve(folder: &Path, relative: &str) -> Option<PathBuf> {
    let path = Path::new(relative);
    let mut out = folder.to_owned();
    let mut up = 0;
    if relative.is_empty() {
        return None;
    }
    for part in path.components() {
        match part {
            Component::ParentDir => {
                up += 1;
                if up > MAX_UP || !out.pop() {
                    return None;
                }
            }
            Component::Normal(name) => out.push(name),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(out)
}

/// Where a PLC's design is; `project` is the project file.
pub fn located(link: &Link, project: Option<&Path>) -> Option<PathBuf> {
    if !link.located.as_os_str().is_empty() {
        return Some(link.located.clone());
    }
    resolve(project?.parent()?, &link.file)
}

/// What tells one PLC part of a design from another. The notes are about the reading and in
/// the user's language, so they do not count.
pub fn fingerprint(design: &Design) -> String {
    let design = Design {
        notes: Vec::new(),
        ..design.clone()
    };
    let text = serde_json::to_vec(&design).unwrap_or_default();
    Sha256::digest(text)
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The names, sizes and times of the design's files: cheap to ask for, another one after a
/// save. Hidden files (caches, locks) and Procerion's own projects do not count.
fn stamp(file: &Path, kinds: &Kinds) -> Option<u64> {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    let mut add = |path: &Path, about: &std::fs::Metadata| {
        path.hash(&mut hash);
        about.len().hash(&mut hash);
        about
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .hash(&mut hash);
    };
    let about = std::fs::metadata(file).ok().filter(|m| m.is_file())?;
    add(file, &about);
    if kinds.folders.contains(&extension(file)) {
        let mut folders = vec![file.parent()?.to_owned()];
        let mut left = MAX_FILES;
        while let Some(folder) = folders.pop() {
            let mut entries: Vec<_> = std::fs::read_dir(folder)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                .collect();
            entries.sort_by_key(|e| e.file_name());
            for entry in entries {
                let path = entry.path();
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir() {
                    folders.push(path);
                } else if kind.is_file() && extension(&path) != "procerion" {
                    if left == 0 {
                        break;
                    }
                    left -= 1;
                    if let Ok(about) = entry.metadata() {
                        add(&path, &about);
                    }
                }
            }
        }
    }
    Some(hash.finish())
}

/// What is known about a design file.
#[derive(Clone, Debug, Default, PartialEq)]
struct Known {
    /// The files as they were when the design was read; none when it is not there.
    stamp: Option<u64>,
    /// The PLC part's fingerprint, or why it could not be read.
    read: Option<Result<String, String>>,
}

type Look = BTreeMap<PathBuf, Known>;

#[derive(Default)]
pub struct Watch {
    known: Look,
    looking: Option<mpsc::Receiver<Look>>,
    next: Option<Instant>,
    /// The PLCs and fingerprints the user was told about.
    told: Vec<(u64, String)>,
    /// The same for changes that were begun by themselves: each only once.
    begun: Vec<(u64, String)>,
}

/// How a PLC's design stands to what was imported.
#[derive(Clone, Debug, PartialEq)]
pub enum Standing {
    /// Not looked at yet, or nothing remembered to compare with.
    Unknown,
    Same,
    Changed,
    Missing,
    Unreadable(String),
}

impl Watch {
    #[cfg(test)]
    pub(crate) fn look_now(&mut self) {
        self.next = None;
    }
    #[cfg(test)]
    pub(crate) fn show_for_test(&mut self, file: PathBuf, fingerprint: &str) {
        let known = Known {
            stamp: Some(1),
            read: Some(Ok(fingerprint.into())),
        };
        self.known.insert(file, known);
    }
    #[cfg(test)]
    pub(crate) fn looking(&self) -> bool {
        self.looking.is_some()
    }
    fn standing(&self, link: &Link, file: &Path) -> Standing {
        match self.known.get(file) {
            None => Standing::Unknown,
            Some(Known { stamp: None, .. }) => Standing::Missing,
            Some(Known { read, .. }) => match read {
                None => Standing::Unknown,
                Some(Err(why)) => Standing::Unreadable(why.clone()),
                Some(Ok(_)) if link.taken.is_empty() => Standing::Unknown,
                Some(Ok(now)) if *now == link.taken => Standing::Same,
                Some(Ok(_)) => Standing::Changed,
            },
        }
    }
}

/// Looks at the files, and reads the designs whose files changed and are at rest.
fn look(files: Vec<PathBuf>, before: Look, read: impl Fn(&Path) -> Result<Design, String>) -> Look {
    let kinds = Kinds::installed();
    files
        .into_iter()
        .map(|file| {
            let old = before.get(&file).cloned().unwrap_or_default();
            let now = stamp(&file, &kinds);
            if now.is_none() || (now == old.stamp && old.read.is_some()) {
                let read = old.read.filter(|_| now.is_some());
                return (file, Known { stamp: now, read });
            }
            // Being written: the next look takes it.
            std::thread::sleep(Duration::from_millis(400));
            if stamp(&file, &kinds) != now {
                return (file, old);
            }
            let read = Some(read(&file).map(|design| fingerprint(&design)));
            (file, Known { stamp: now, read })
        })
        .collect()
}

impl Studio {
    /// Follows the designs the PLCs of the project came from.
    pub(crate) fn electrical_tick(&mut self, ctx: &egui::Context) {
        if let Some(looking) = &self.electrical_watch.looking {
            match looking.try_recv() {
                Ok(known) => {
                    self.electrical_watch.known = known;
                    self.electrical_watch.looking = None;
                    self.electrical_watch.next = Some(Instant::now() + EVERY);
                    self.tell_changed_designs();
                    self.take_followed_design();
                    ctx.request_repaint();
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(200));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.electrical_watch.looking = None;
                    self.electrical_watch.next = Some(Instant::now() + EVERY);
                }
            }
            return;
        }
        let mut files: Vec<PathBuf> = self
            .instances
            .iter()
            .filter_map(|d| located(d.design.as_ref()?, self.project_path.as_deref()))
            .collect();
        files.sort();
        files.dedup();
        if files.is_empty() {
            return;
        }
        // Behind another window nothing is read; the first look comes when Studio is back. A
        // followed design is drawn beside Studio, so it is.
        let followed = files.iter().any(|f| self.engineering.follows(f));
        if !followed && !ctx.input(|i| i.focused) {
            return;
        }
        let new = files
            .iter()
            .any(|f| !self.electrical_watch.known.contains_key(f));
        let wait = self.electrical_watch.next.map_or(Duration::ZERO, |at| {
            at.saturating_duration_since(Instant::now())
        });
        if !new && !wait.is_zero() {
            ctx.request_repaint_after(wait);
            return;
        }
        let before = self.electrical_watch.known.clone();
        let (sender, receiver) = mpsc::channel();
        let again = ctx.clone();
        std::thread::spawn(move || {
            let known = look(files, before, |file| {
                crate::electrical_import::reader(file).and_then(|read| read())
            });
            let _ = sender.send(known);
            again.request_repaint();
        });
        self.electrical_watch.looking = Some(receiver);
    }

    pub(crate) fn design_standing(&self, link: &Link) -> Standing {
        located(link, self.project_path.as_deref()).map_or(Standing::Unknown, |file| {
            self.electrical_watch.standing(link, &file)
        })
    }

    fn tell_changed_designs(&mut self) {
        for device in &self.instances {
            let Some(link) = &device.design else { continue };
            let Some(file) = located(link, self.project_path.as_deref()) else {
                continue;
            };
            if self.electrical_watch.standing(link, &file) != Standing::Changed {
                continue;
            }
            let Some(Some(Ok(now))) = self.electrical_watch.known.get(&file).map(|k| &k.read)
            else {
                continue;
            };
            let news = (device.id, now.clone());
            if !self.electrical_watch.told.contains(&news) {
                self.project_message = format(
                    "The electrical design {} has other cards, channels or texts than {} has. Open it from the project tree to see what changed.",
                    &[&name_of(&file), &device.name],
                );
                self.electrical_watch.told.push(news);
            }
        }
    }

    /// Begins taking in a followed design that changed. The import window decides whether it can
    /// go in by itself; it needs the PLC to be the selected one.
    fn take_followed_design(&mut self) {
        let Some(device) = self.instances.iter().find(|d| Some(d.id) == self.active_device) else { return };
        let Some(link) = &device.design else { return };
        let Some(file) = located(link, self.project_path.as_deref()) else { return };
        let Some(Some(Ok(now))) = self.electrical_watch.known.get(&file).map(|k| k.read.clone()) else { return };
        let news = (device.id, now);
        if self.electrical_watch.standing(link, &file) == Standing::Changed
            && !self.electrical_import_open()
            && !self.electrical_watch.begun.contains(&news)
            && self.engineering.follows(&file)
        {
            self.electrical_watch.begun.push(news);
            self.follow_electrical_design(file);
        }
    }

    /// Before the project is saved to `path`: the designs seen from its folder.
    pub(crate) fn relink_designs(&mut self, path: &Path) {
        let before = self.project_path.clone();
        let Some(folder) = path.parent() else { return };
        for link in self.instances.iter_mut().filter_map(|d| d.design.as_mut()) {
            if let Some(file) = located(link, before.as_deref()) {
                link.file = relative(folder, &file).unwrap_or_default();
                link.located = file;
            }
        }
    }

    /// The design this PLC's cards and variables came from, under the device view.
    pub(crate) fn design_tree_row(&mut self, ui: &mut egui::Ui, index: usize) {
        let Some(link) = &self.instances[index].design else {
            return;
        };
        let device = self.instances[index].id;
        let file = located(link, self.project_path.as_deref());
        let name = file
            .as_deref()
            .map_or_else(|| link.project.clone(), name_of);
        let (badge, about) = match self.design_standing(link) {
            Standing::Unknown => (None, String::new()),
            Standing::Same => (None, tr("The PLC has the design as it is now.").to_owned()),
            Standing::Changed => (
                Some((tr("changed").to_owned(), theme::warning())),
                tr("The design has other cards, channels or texts than the last import. Click to see what changed.").to_owned(),
            ),
            Standing::Missing => (
                Some((tr("not found").to_owned(), theme::muted())),
                tr("The file is not where it was. Click to find it.").to_owned(),
            ),
            Standing::Unreadable(why) => (Some((tr("not read").to_owned(), theme::muted())), why),
        };
        let label = format!("{} · {name}", tr("Electrical design"));
        let hover = [
            file.as_deref()
                .map(|f| f.display().to_string())
                .unwrap_or_default(),
            about,
        ];
        let hover: Vec<_> = hover.iter().filter(|t| !t.is_empty()).cloned().collect();
        let mut response = crate::tree_view::Row::new(Icon::Link, &label)
            .badge(badge)
            .show(ui);
        if !hover.is_empty() {
            response = response.on_hover_text(hover.join("\n"));
        }
        let mut import = response.clicked();
        let mut other = false;
        let mut follow = None;
        let follows = file.as_deref().is_some_and(|f| self.engineering.follows(f));
        procerion_ui::menu::context(&response, |ui| {
            let mut yes = follows;
            if ui
                .add_enabled(file.is_some(), egui::Checkbox::new(&mut yes, tr("Take in changes when the design is saved")))
                .on_hover_text(tr("Studio takes in new cards, channels and texts by itself when nothing needs a decision, and opens the import window otherwise. Only the project changes: nothing is uploaded."))
                .clicked()
            {
                follow = Some(yes);
            }
            if ui.button(tr("Import electrical design…")).clicked() {
                import = true;
                procerion_ui::menu::close(ui);
            }
            if ui.button(tr("Choose another file…")).clicked() {
                other = true;
                procerion_ui::menu::close(ui);
            }
            let folder = file
                .as_deref()
                .and_then(Path::parent)
                .filter(|f| f.is_dir());
            if ui
                .add_enabled(folder.is_some(), egui::Button::new(tr("Vis i mappa")))
                .clicked()
            {
                if let Some(Err(error)) = folder.map(crate::user_templates::reveal) {
                    self.project_message = error;
                }
                procerion_ui::menu::close(ui);
            }
        });
        if let (Some(yes), Some(file)) = (follow, &file) {
            if let Err(error) = self.engineering.follow(file, yes) {
                self.project_message = error;
            }
            self.electrical_watch.begun.clear();
            if yes {
                self.take_followed_design();
            }
        }
        if import || other {
            self.select_device(Some(device));
        }
        if other {
            self.pick_electrical_import();
        } else if import {
            self.choose_electrical_import();
        }
    }
}

pub fn name_of(file: &Path) -> String {
    file.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::electrical_plan::tests as sample;

    /// A folder of the test's own, gone afterwards.
    pub(crate) struct Folder(pub PathBuf);
    impl Folder {
        pub(crate) fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let folder = std::env::temp_dir().join(format!(
                "procerion-electrical-files-{}-{n}",
                std::process::id()
            ));
            std::fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn kinds() -> Kinds {
        Kinds {
            files: vec!["oec".into(), "oecproj".into()],
            folders: vec!["oecproj".into()],
        }
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn designs_in_the_project_folder_are_found_nearest_first() {
        let root = Folder::new();
        let at = |path: &str| root.0.join(path);
        for file in [
            "plant/plc/Plant.procerion",
            "plant/plc/own.oec",
            "plant/Plant.oecproj",
            "plant/electrical/Cabinet.OEC",
            "plant/electrical/notes.txt",
            "plant/electrical/deep/Too-deep.oec",
            "plant/.cache/hidden.oec",
            "plant/Plant.reorganized-2026-12-27.bak/Plant.oecproj",
            "other/Other.oec",
        ] {
            write(&at(file), "x");
        }
        let found = find(&at("plant/plc"), &kinds());
        assert_eq!(
            found,
            [
                at("plant/plc/own.oec"),
                at("plant/Plant.oecproj"),
                at("plant/electrical/Cabinet.OEC")
            ]
        );
        // A project beside the design, with nothing else around.
        assert_eq!(
            find(&at("other"), &kinds()).first(),
            Some(&at("other/Other.oec"))
        );
    }

    #[test]
    fn a_file_is_remembered_from_the_projects_folder_and_only_near_it() {
        let root = std::env::temp_dir();
        let folder = root.join("plant").join("plc");
        for (file, path) in [
            (root.join("plant/electrical/A.oec"), "../electrical/A.oec"),
            (folder.join("A.oec"), "A.oec"),
            (root.join("plant/A.oecproj"), "../A.oecproj"),
        ] {
            assert_eq!(relative(&folder, &file).as_deref(), Some(path));
            assert_eq!(resolve(&folder, path), Some(file.components().collect()));
        }
        let deep = folder.join("a/b/c/d/e");
        assert_eq!(relative(&deep, &root.join("A.oec")), None);
        for bad in ["", "/etc/A.oec", "../../../../../A.oec"] {
            assert_eq!(resolve(&deep, bad), None, "{bad}");
        }
        #[cfg(windows)]
        for bad in ["C:/A.oec", "C:A.oec", "//server/share/A.oec"] {
            assert_eq!(resolve(&deep, bad), None, "{bad}");
        }
        #[cfg(windows)]
        assert_eq!(relative(Path::new("C:/a"), Path::new("D:/a/A.oec")), None);
    }

    #[test]
    fn a_design_in_a_folder_changes_with_its_files_but_not_with_caches_or_the_plc_project() {
        let root = Folder::new();
        let file = root.0.join("Plant.oecproj");
        write(&file, "{}");
        write(&root.0.join("pages/1.json"), "a");
        let first = stamp(&file, &kinds());
        assert!(first.is_some());
        write(&root.0.join(".cache/open.bin"), "x");
        write(&root.0.join("plc/Plant.procerion"), "x");
        assert_eq!(stamp(&file, &kinds()), first);
        write(&root.0.join("pages/1.json"), "ab");
        assert_ne!(stamp(&file, &kinds()), first);
        assert_eq!(stamp(&root.0.join("gone.oec"), &kinds()), None);
    }

    #[test]
    fn a_design_is_read_again_only_when_its_files_changed_and_only_the_plc_part_counts() {
        let root = Folder::new();
        let file = root.0.join("A.oec");
        write(&file, "1");
        let reads = std::cell::Cell::new(0);
        let design = std::cell::RefCell::new(sample::design());
        let look = |before: Look| {
            look(vec![file.clone()], before, |_| {
                reads.set(reads.get() + 1);
                Ok(design.borrow().clone())
            })
        };
        let link = Link {
            taken: fingerprint(&sample::design()),
            ..Default::default()
        };
        let mut watch = Watch::default();
        assert_eq!(watch.standing(&link, &file), Standing::Unknown);
        watch.known = look(Look::new());
        assert_eq!(watch.standing(&link, &file), Standing::Same);
        watch.known = look(watch.known.clone());
        assert_eq!(reads.get(), 1);
        // Saved with something else changed, and another note.
        write(&file, "12");
        design.borrow_mut().notes.push("Another page".into());
        watch.known = look(watch.known.clone());
        assert_eq!(
            (reads.get(), watch.standing(&link, &file)),
            (2, Standing::Same)
        );
        write(&file, "123");
        design.borrow_mut().stations[0].cards[0].channels[0].description = "Pump 9".into();
        watch.known = look(watch.known.clone());
        assert_eq!(watch.standing(&link, &file), Standing::Changed);
        std::fs::remove_file(&file).unwrap();
        watch.known = look(watch.known.clone());
        assert_eq!(watch.standing(&link, &file), Standing::Missing);
    }
}
