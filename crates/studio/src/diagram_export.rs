//! The program's diagrams for the electrical design (Studio 0.999.374), so OpenECraft or another
//! design tool can show them as pages: each time the project is saved, the FBD and Ladder
//! networks and SFC charts are written as SVG in the folder `diagrams` beside the project file,
//! with `index.json` that says what each is.
//!
//! A diagram has a permanent ID, kept in the project: it is the file's name, and it stays when
//! the network or the program is renamed, moved or changed. A copy gets an ID of its own. The IDs
//! are given when the export is switched on, and stay if it is switched off again.
//!
//! Files are written only when they changed, so the time and the hash say when a diagram did,
//! and only files the index lists are ever removed.
use crate::diagram_pages::{self as pages, Paper};
use crate::i18n::tr;
use crate::objects::Language;
use crate::Studio;
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub const FOLDER: &str = "diagrams";
pub const INDEX: &str = "index.json";
const FORMAT: u32 = 1;

/// Kept with the project while the export is on.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub paper: Paper,
}

/// `diagrams/index.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Index {
    pub format: u32,
    pub project: ProjectRef,
    pub paper: PaperRef,
    /// In the order of the project tree and the networks in each program.
    pub diagrams: Vec<Diagram>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectRef {
    pub id: String,
    pub name: String,
    /// The project file, beside the folder.
    pub file: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PaperRef {
    pub name: String,
    pub width_mm: f32,
    pub height_mm: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Diagram {
    pub id: String,
    pub title: String,
    /// The PLC the program belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controller: Option<String>,
    pub program: String,
    /// `FBD`, `LD` or `SFC`.
    pub language: String,
    /// The network's number in the program, from 1; none for a chart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<usize>,
    /// SHA-256 over the sheets: the diagram changed when this did.
    pub sha256: String,
    pub sheets: Vec<Sheet>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sheet {
    pub file: String,
    pub sha256: String,
}

fn sha256(text: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(text))
}

/// A new ID: random, never used before.
fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    // Each `RandomState` is keyed by the system's random numbers.
    let random = || std::collections::hash_map::RandomState::new().build_hasher().finish();
    let nonce = format!(
        "{:?}:{}:{}:{:x}:{:x}",
        std::time::SystemTime::now(),
        std::process::id(),
        SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        random(),
        random()
    );
    format!("dgm-{}", &sha256(nonce.as_bytes())[..32])
}
/// The ID is a file name, so nothing else than ours is taken from a project file.
fn valid_id(id: &str) -> bool {
    id.len() == 36 && id.starts_with("dgm-") && id[4..].bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
/// `dgm-….svg` or `dgm-…-2.svg`.
fn valid_file(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".svg") else { return false };
    let Some((id, rest)) = stem.split_at_checked(36) else {
        return false;
    };
    valid_id(id)
        && (rest.is_empty()
            || rest
                .strip_prefix('-')
                .is_some_and(|n| !n.is_empty() && n.len() < 5 && n.bytes().all(|b| b.is_ascii_digit())))
}
fn sheet_file(id: &str, number: usize) -> String {
    if number == 0 {
        format!("{id}.svg")
    } else {
        format!("{id}-{}.svg", number + 1)
    }
}

/// Where a diagram stands in the project.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    owner: Option<u64>,
    program: String,
    language: Language,
    /// The FBD network's number in its document, the Ladder network's place, 0 for a chart.
    at: u64,
}
impl Place {
    fn same_program(&self, other: &Self) -> bool {
        self.owner == other.owner && self.language == other.language && self.program.eq_ignore_ascii_case(&other.program)
    }
}
/// A diagram as it was last saved: its place, its content without the ID, and the ID.
struct Known {
    place: Place,
    content: String,
    uid: String,
}
fn content<T: Clone + Serialize>(value: &T, clear: impl Fn(&mut T)) -> String {
    let mut value = value.clone();
    clear(&mut value);
    serde_json::to_string(&value).unwrap_or_default()
}

/// The diagrams of the saved project, to give an ID back to a diagram that lost it: undo brings
/// back a diagram from before it had one.
fn known(saved: &str) -> Vec<Known> {
    #[derive(Deserialize)]
    struct Project {
        #[serde(default)]
        objects: Vec<Object>,
    }
    #[derive(Deserialize)]
    struct Object {
        owner: Option<u64>,
        name: String,
        language: Language,
        #[serde(default)]
        fbd: Option<crate::networks::Document>,
        #[serde(default)]
        ladder: Option<crate::ladder::Document>,
        #[serde(default)]
        sfc: Option<crate::sfc::Chart>,
    }
    let Ok(project) = toml::from_str::<Project>(saved) else {
        return Vec::new();
    };
    let mut all = Vec::new();
    for o in project.objects {
        let mut push = |at, content, uid: String| {
            if valid_id(&uid) {
                all.push(Known {
                    place: Place {
                        owner: o.owner,
                        program: o.name.clone(),
                        language: o.language,
                        at,
                    },
                    content,
                    uid,
                });
            }
        };
        match o.language {
            Language::Fbd => o
                .fbd
                .into_iter()
                .flat_map(|d| d.networks)
                .for_each(|n| push(n.id, content(&n, |n| n.uid.clear()), n.uid.clone())),
            Language::Ld => o
                .ladder
                .into_iter()
                .flat_map(|d| d.rungs)
                .enumerate()
                .for_each(|(k, r)| push(k as u64, content(&r, |r| r.uid.clear()), r.uid.clone())),
            Language::Sfc => o
                .sfc
                .into_iter()
                .for_each(|c| push(0, content(&c, |c| c.uid.clear()), c.uid.clone())),
            _ => {}
        }
    }
    all
}

struct Slot<'a> {
    place: Place,
    content: String,
    uid: &'a mut String,
}
/// Gives each diagram an ID of its own: the one it has, else the one it had when the project was
/// saved, else a new one.
fn give_ids(mut slots: Vec<Slot>, saved: &[Known]) {
    let mut used: BTreeSet<String> = BTreeSet::new();
    // Of several with one ID, the one in the program it was saved in keeps it.
    for k in 0..slots.len() {
        let uid = slots[k].uid.clone();
        if !valid_id(&uid) {
            slots[k].uid.clear();
            continue;
        }
        if used.contains(&uid) {
            continue;
        }
        let home = saved.iter().find(|s| s.uid == uid);
        let same: Vec<usize> = (k..slots.len()).filter(|&i| *slots[i].uid == uid).collect();
        let score = |i: usize| {
            home.map_or(0, |h| {
                usize::from(h.place.same_program(&slots[i].place)) * 2 + usize::from(h.place == slots[i].place)
            })
        };
        // The first of the best.
        let keeps = same.iter().copied().rev().max_by_key(|&i| score(i)).unwrap_or(k);
        for i in same {
            if i != keeps {
                slots[i].uid.clear();
            }
        }
        used.insert(uid);
    }
    for by_content in [true, false] {
        for slot in slots.iter_mut().filter(|s| s.uid.is_empty()) {
            let found = saved.iter().find(|s| {
                !used.contains(&s.uid)
                    && s.place.same_program(&slot.place)
                    && if by_content {
                        s.content == slot.content
                    } else {
                        s.place.at == slot.place.at
                    }
            });
            if let Some(found) = found {
                *slot.uid = found.uid.clone();
                used.insert(found.uid.clone());
            }
        }
    }
    for slot in slots.iter_mut().filter(|s| s.uid.is_empty()) {
        *slot.uid = new_id();
    }
}

/// What an export did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Written {
    pub diagrams: usize,
    pub changed: usize,
    pub removed: usize,
}

fn put(path: &Path, text: &str) -> Result<bool, String> {
    if std::fs::read(path).is_ok_and(|now| now == text.as_bytes()) {
        return Ok(false);
    }
    let staged = path.with_extension(format!("{}.tmp", std::process::id()));
    let failed = |e: std::io::Error| format!("{}: {e}", path.display());
    std::fs::write(&staged, text).map_err(failed)?;
    std::fs::rename(&staged, path).map_err(|e| {
        let _ = std::fs::remove_file(&staged);
        failed(e)
    })?;
    Ok(true)
}

/// Writes the sheets and the index that lists them, and removes the sheets the last index listed
/// that are no more. The index comes last, so it never names a sheet that is not there.
fn write(folder: &Path, index: &Index, sheets: &[(String, String)]) -> Result<Written, String> {
    let at = folder.join(INDEX);
    let old: Option<Index> = match std::fs::read_to_string(&at) {
        Ok(text) => Some(serde_json::from_str(&text).map_err(|_| {
            crate::i18n::format(
                "{} is not the index of exported diagrams. Move it away first.",
                &[&at.display().to_string()],
            )
        })?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("{}: {e}", at.display())),
    };
    if let Some(old) = old
        .as_ref()
        .filter(|old| !old.project.file.eq_ignore_ascii_case(&index.project.file))
    {
        // Another project in the same folder; a renamed project file takes its diagrams along.
        let plain = Path::new(&old.project.file)
            .file_name()
            .is_some_and(|name| name == Path::new(&old.project.file).as_os_str());
        if plain && folder.with_file_name(&old.project.file).is_file() {
            return Err(crate::i18n::format(
                "The folder {} has the diagrams of {}. Keep the two projects in folders of their own.",
                &[&folder.display().to_string(), &old.project.file],
            ));
        }
    }
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    // Git on Windows may otherwise change the line ends in a clone, and the hashes with them.
    let attributes = folder.join(".gitattributes");
    if !attributes.exists() {
        put(&attributes, "* -text\n")?;
    }
    let mut done = Written {
        diagrams: index.diagrams.len(),
        ..Default::default()
    };
    let mut changed = BTreeSet::new();
    for (name, text) in sheets {
        if put(&folder.join(name), text)? {
            changed.insert(name.as_str());
        }
    }
    done.changed = index
        .diagrams
        .iter()
        .filter(|d| d.sheets.iter().any(|s| changed.contains(s.file.as_str())))
        .count();
    put(
        &at,
        &format!("{}\n", serde_json::to_string_pretty(index).map_err(|e| e.to_string())?),
    )?;
    let now: BTreeSet<&str> = sheets.iter().map(|(name, _)| name.as_str()).collect();
    for sheet in old.iter().flat_map(|old| &old.diagrams).flat_map(|d| &d.sheets) {
        if valid_file(&sheet.file) && !now.contains(sheet.file.as_str()) && std::fs::remove_file(folder.join(&sheet.file)).is_ok() {
            done.removed += 1;
        }
    }
    Ok(done)
}

/// The window «Diagrams for the electrical design».
#[derive(Default)]
pub struct Dialog {
    open: bool,
    message: String,
}

impl Studio {
    fn diagram_settings(&self) -> Option<&Settings> {
        self.project_info.as_ref()?.diagrams.as_ref()
    }

    /// Before the project is saved: an ID to each diagram that has none, while the export is on.
    pub(crate) fn give_diagram_ids(&mut self) {
        if self.diagram_settings().is_none() {
            return;
        }
        let mut seen = BTreeSet::new();
        let mut settled = true;
        for o in self.objects.iter().filter(|o| o.library.is_none()) {
            let mut take = |uid: &str| settled &= valid_id(uid) && seen.insert(uid.to_owned());
            match o.language {
                Language::Fbd => o.fbd.document.networks.iter().for_each(|n| take(&n.uid)),
                Language::Ld => o.ladder.rungs.iter().for_each(|r| take(&r.uid)),
                Language::Sfc => take(&o.sfc.uid),
                _ => {}
            }
        }
        if settled {
            return;
        }
        let saved = known(&self.saved_project);
        let mut slots = Vec::new();
        for o in self.objects.iter_mut().filter(|o| o.library.is_none()) {
            let place = |at| Place {
                owner: o.owner,
                program: o.name.clone(),
                language: o.language,
                at,
            };
            match o.language {
                Language::Fbd => {
                    for n in &mut o.fbd.document.networks {
                        slots.push(Slot {
                            place: place(n.id),
                            content: content(n, |n| n.uid.clear()),
                            uid: &mut n.uid,
                        });
                    }
                }
                Language::Ld => {
                    for (k, r) in o.ladder.rungs.iter_mut().enumerate() {
                        slots.push(Slot {
                            place: place(k as u64),
                            content: content(r, |r| r.uid.clear()),
                            uid: &mut r.uid,
                        });
                    }
                }
                Language::Sfc => slots.push(Slot {
                    place: place(0),
                    content: content(&o.sfc, |c| c.uid.clear()),
                    uid: &mut o.sfc.uid,
                }),
                _ => {}
            }
        }
        give_ids(slots, &saved);
    }

    /// The diagrams of the project as pages: what the index says of each, and its sheets.
    fn diagram_index(&self, file: &str, paper: Paper) -> (Index, Vec<(String, String)>) {
        let mut diagrams = Vec::new();
        let mut files = Vec::new();
        for o in self.objects.iter().filter(|o| o.library.is_none()) {
            let controller = o
                .owner
                .and_then(|id| self.instances.iter().find(|d| d.id == id))
                .map(|d| d.name.clone());
            let mut add = |uid: &str, title: String, language: &str, network: Option<usize>, sheets: Vec<String>| {
                let listed: Vec<Sheet> = sheets
                    .iter()
                    .enumerate()
                    .map(|(k, s)| Sheet {
                        file: sheet_file(uid, k),
                        sha256: sha256(s.as_bytes()),
                    })
                    .collect();
                let all = listed.iter().map(|s| s.sha256.as_str()).collect::<Vec<_>>().join("\n");
                files.extend(listed.iter().map(|s| s.file.clone()).zip(sheets));
                diagrams.push(Diagram {
                    id: uid.to_owned(),
                    title,
                    controller: controller.clone(),
                    program: o.name.clone(),
                    language: language.into(),
                    network,
                    sha256: sha256(all.as_bytes()),
                    sheets: listed,
                });
            };
            match o.language {
                Language::Fbd => {
                    for (k, n) in o.fbd.document.networks.iter().enumerate() {
                        add(
                            &n.uid,
                            pages::network_title(&o.name, k + 1, &n.name),
                            "FBD",
                            Some(k + 1),
                            pages::fbd_pages(&o.name, k + 1, n, paper),
                        );
                    }
                }
                Language::Ld => {
                    for (k, r) in o.ladder.rungs.iter().enumerate() {
                        add(
                            &r.uid,
                            pages::network_title(&o.name, k + 1, &r.name),
                            "LD",
                            Some(k + 1),
                            pages::ladder_pages(&o.name, k + 1, r, paper),
                        );
                    }
                }
                Language::Sfc => add(&o.sfc.uid, o.name.clone(), "SFC", None, pages::sfc_pages(&o.name, &o.sfc, paper)),
                _ => {}
            }
        }
        let [width_mm, height_mm] = paper.size();
        let info = self.project_info.as_ref();
        let index = Index {
            format: FORMAT,
            project: ProjectRef {
                id: info.map(|i| i.id.clone()).unwrap_or_default(),
                name: info.map(|i| i.name.clone()).unwrap_or_default(),
                file: file.to_owned(),
            },
            paper: PaperRef {
                name: paper.name().into(),
                width_mm,
                height_mm,
            },
            diagrams,
        };
        (index, files)
    }

    /// After the project is saved to `project`: the diagrams beside it. None when the export is
    /// off.
    pub(crate) fn export_diagrams(&self, project: &Path) -> Option<Result<Written, String>> {
        let paper = self.diagram_settings()?.paper;
        let file = project.file_name()?.to_string_lossy().into_owned();
        let (index, files) = self.diagram_index(&file, paper);
        Some(write(&project.with_file_name(FOLDER), &index, &files))
    }
    /// What the status line says after the project was saved.
    pub(crate) fn export_after_save(&mut self, project: &Path) -> String {
        let text = match self.export_diagrams(project) {
            None => return String::new(),
            Some(Ok(done)) => crate::i18n::format(
                "{} diagrams for the electrical design, {} changed",
                &[&done.diagrams.to_string(), &done.changed.to_string()],
            ),
            Some(Err(error)) => crate::i18n::format("The diagrams could not be exported: {}", &[&error]),
        };
        self.diagram_dialog.message = text.clone();
        format!(" · {text}")
    }

    pub(crate) fn open_diagram_pages(&mut self) {
        self.diagram_dialog = Dialog {
            open: true,
            message: String::new(),
        };
    }

    pub(crate) fn diagram_pages_window(&mut self, ctx: &egui::Context) {
        if !self.diagram_dialog.open {
            return;
        }
        let folder: Option<PathBuf> = self.project_path.as_ref().map(|p| p.with_file_name(FOLDER));
        let mut settings = self.diagram_settings().cloned();
        let mut rows: Vec<(String, String)> = Vec::new();
        for o in self.objects.iter().filter(|o| o.library.is_none()) {
            match o.language {
                Language::Fbd => rows.extend(
                    o.fbd
                        .document
                        .networks
                        .iter()
                        .enumerate()
                        .map(|(k, n)| (pages::network_title(&o.name, k + 1, &n.name), n.uid.clone())),
                ),
                Language::Ld => rows.extend(
                    o.ladder
                        .rungs
                        .iter()
                        .enumerate()
                        .map(|(k, r)| (pages::network_title(&o.name, k + 1, &r.name), r.uid.clone())),
                ),
                Language::Sfc => rows.push((o.name.clone(), o.sfc.uid.clone())),
                _ => {}
            }
        }
        let (mut save, mut close) = (false, false);
        let away = procerion_ui::dialog(ctx, tr("Diagrams for the electrical design"), 620., |ui| {
            ui.label(tr("The FBD and Ladder networks and SFC charts as pages (SVG) in the folder «diagrams» beside the project file, for OpenECraft or another design tool to show. Each diagram has an ID that stays when it is renamed, moved or changed."));
            ui.add_space(6.);
            let mut on = settings.is_some();
            if ui
                .checkbox(&mut on, tr("Write the diagrams each time the project is saved"))
                .changed()
            {
                settings = on.then(Settings::default);
            }
            crate::theme::note(
                ui,
                tr("Studio 0.999.373 and older cannot open the project once this has been switched on."),
            );
            if let Some(settings) = &mut settings {
                ui.add_space(4.);
                ui.horizontal(|ui| {
                    ui.label(tr("Page size"));
                    egui::ComboBox::from_id_salt("diagram-paper")
                        .selected_text(settings.paper.name())
                        .show_ui(ui, |ui| {
                            for paper in Paper::ALL {
                                ui.selectable_value(&mut settings.paper, paper, paper.name());
                            }
                        });
                    crate::theme::note(ui, tr("Landscape. A diagram too large to read on one page gets several sheets."));
                });
                ui.add_space(8.);
                if rows.is_empty() {
                    ui.label(tr("The project has no programs in FBD, Ladder or SFC."));
                } else {
                    let height = (ctx.content_rect().height() - 420.).clamp(80., 320.);
                    egui::ScrollArea::vertical()
                        .max_height(height)
                        .auto_shrink([false, true])
                        .show_rows(ui, ui.spacing().interact_size.y, rows.len(), |ui, shown| {
                            for (title, uid) in &rows[shown] {
                                ui.horizontal(|ui| {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if uid.is_empty() {
                                            crate::theme::note(ui, tr("gets its ID when saved"));
                                        } else if ui.button(tr("Copy ID")).on_hover_text(uid.as_str()).clicked() {
                                            ctx.copy_text(uid.clone());
                                        }
                                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                            ui.add(egui::Label::new(title).truncate())
                                        });
                                    });
                                });
                            }
                        });
                }
            }
            if !self.diagram_dialog.message.is_empty() {
                ui.add_space(6.);
                ui.label(&self.diagram_dialog.message);
            }
            crate::page::dialog_buttons(ui, |ui| {
                if settings.is_some() {
                    save = crate::page::primary(ui, true, tr("Save and export")).clicked();
                }
                close = ui.button(tr("Lukk")).clicked();
                if let Some(folder) = folder.as_ref().filter(|f| f.is_dir()) {
                    if ui.button(tr("Open the folder")).clicked() {
                        if let Err(error) = crate::user_templates::reveal(folder) {
                            self.diagram_dialog.message = error;
                        }
                    }
                }
            });
        });
        if settings.as_ref() != self.diagram_settings() {
            if self.project_info.is_none() {
                self.project_info = Some(crate::project_info::Information::new(self.project_name()));
            }
            // Switched off, the diagrams keep their IDs: switched on again, the links still hold.
            if let Some(info) = &mut self.project_info {
                info.diagrams = settings;
            }
            self.project_dirty = true;
            self.dirty_checked = None;
        }
        if save {
            self.save_project(false);
        }
        if close || away {
            self.diagram_dialog.open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objects::{Kind, Object};

    fn studio() -> Studio {
        let mut studio = Studio::new();
        for (name, language) in [("Pumps", Language::Fbd), ("Lamps", Language::Ld), ("Batch", Language::Sfc)] {
            studio.objects.push(Object::new(None, name.into(), Kind::Program, language, ""));
        }
        studio.objects[0].fbd.document = crate::networks::Document::demo();
        studio.objects[1].ladder.rungs.push(crate::ladder::Rung {
            name: "Second".into(),
            ..Default::default()
        });
        studio.project_info = Some(crate::project_info::Information::new("Plant".into()));
        studio
    }
    fn ids(studio: &Studio) -> Vec<String> {
        let o = &studio.objects;
        let mut all: Vec<String> = o[0].fbd.document.networks.iter().map(|n| n.uid.clone()).collect();
        all.extend(o[1].ladder.rungs.iter().map(|r| r.uid.clone()));
        all.push(o[2].sfc.uid.clone());
        all
    }
    fn temp(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("procerion-diagrams-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }
    fn index(folder: &Path) -> Index {
        serde_json::from_str(&std::fs::read_to_string(folder.join(FOLDER).join(INDEX)).unwrap()).unwrap()
    }

    #[test]
    fn a_project_without_the_export_has_no_ids_and_no_files() {
        let folder = temp("off");
        let mut studio = studio();
        studio.project_path = Some(folder.join("Plant.procerion"));
        assert!(studio.save_project(false), "{}", studio.project_message);
        assert!(!studio.saved_project.contains("uid"));
        assert!(!folder.join(FOLDER).exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_ids_stay_through_renames_moves_undo_and_reopening() {
        let folder = temp("ids");
        let mut studio = studio();
        studio.project_info.as_mut().unwrap().diagrams = Some(Settings::default());
        let path = folder.join("Plant.procerion");
        studio.project_path = Some(path.clone());
        let before = studio.objects[1].ladder.clone();
        assert!(studio.save_project(false), "{}", studio.project_message);
        let first = ids(&studio);
        assert!(first.iter().all(|id| valid_id(id)));
        assert_eq!(first.iter().collect::<BTreeSet<_>>().len(), first.len());
        let written = index(&folder);
        assert_eq!(written.diagrams.iter().map(|d| d.id.clone()).collect::<Vec<_>>(), first);
        assert_eq!(written.diagrams[0].sheets[0].file, format!("{}.svg", first[0]));

        // Renamed, moved and changed: the same IDs.
        studio.objects[0].name = "Pumping".into();
        studio.objects[0].fbd.document.networks[0].name = "Main pump".into();
        studio.objects[0].fbd.document.networks.swap(0, 1);
        studio.objects[1].ladder.rungs[0].output = "Other".into();
        assert!(studio.save_project(false));
        let second = ids(&studio);
        assert_eq!([&second[1], &second[0]], [&first[0], &first[1]]);
        assert_eq!(second[2..], first[2..]);

        // Undo past the first save brings back networks without IDs, one of them moved.
        let mut old = before;
        old.rungs.insert(
            0,
            crate::ladder::Rung {
                name: "New".into(),
                ..Default::default()
            },
        );
        studio.objects[1].ladder = old;
        assert!(studio.save_project(false));
        let third = ids(&studio);
        assert_eq!(third[4], first[3], "the unchanged network is recognised by its content");
        assert!(!first.contains(&third[3]) || third[3] == first[2]);

        let mut opened = Studio::new();
        assert!(opened.load_project(&path), "{}", opened.project_message);
        assert!(opened.save_project(false));
        assert_eq!(ids(&opened), third);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_copy_gets_an_id_of_its_own_and_the_original_keeps_its() {
        let mut studio = studio();
        studio.project_info.as_mut().unwrap().diagrams = Some(Settings::default());
        studio.give_diagram_ids();
        studio.saved_project = studio.project_text().unwrap();
        let first = ids(&studio);
        // The copy stands before the original in the project.
        let mut copy = Object::new(None, "Copy".into(), Kind::Program, Language::Fbd, "");
        copy.fbd.document = studio.objects[0].fbd.document.clone();
        studio.objects.insert(0, copy);
        studio.give_diagram_ids();
        assert_eq!(studio.objects[1].fbd.document.networks[0].uid, first[0]);
        let own = &studio.objects[0].fbd.document.networks[0].uid;
        assert!(valid_id(own) && !first.contains(own));
        let document = &mut studio.objects[1].fbd.document;
        let id = document.networks[0].id;
        document.duplicate_network(id).unwrap();
        assert!(document.networks[1].uid.is_empty());
    }

    #[test]
    fn only_changed_files_are_written_and_only_our_own_are_removed() {
        let folder = temp("files");
        let mut studio = studio();
        studio.project_info.as_mut().unwrap().diagrams = Some(Settings::default());
        let path = folder.join("Plant.procerion");
        studio.project_path = Some(path.clone());
        assert!(studio.save_project(false));
        assert_eq!(
            studio.export_diagrams(&path).unwrap(),
            Ok(Written {
                diagrams: 5,
                changed: 0,
                removed: 0
            })
        );
        std::fs::write(folder.join(FOLDER).join("notes.svg"), "mine").unwrap();
        let gone = studio.objects[1].ladder.rungs.remove(1).uid;
        studio.objects[2].sfc.steps[0].name = "Filling".into();
        assert_eq!(
            studio.export_diagrams(&path).unwrap(),
            Ok(Written {
                diagrams: 4,
                changed: 1,
                removed: 1
            })
        );
        assert!(!folder.join(FOLDER).join(format!("{gone}.svg")).exists());
        assert!(folder.join(FOLDER).join("notes.svg").exists());

        // Another project beside this one does not take over its folder.
        let other = folder.join("Other.procerion");
        let refused = studio.export_diagrams(&other).unwrap().unwrap_err();
        assert!(refused.contains("Plant.procerion"), "{refused}");
        // The project file renamed: the folder goes with it.
        std::fs::rename(&path, &other).unwrap();
        assert!(studio.export_diagrams(&other).unwrap().is_ok());
        assert_eq!(index(&folder).project.file, "Other.procerion");
        // A file that is not ours is left alone.
        std::fs::write(folder.join(FOLDER).join(INDEX), "{\"mine\": 1}").unwrap();
        assert!(studio.export_diagrams(&other).unwrap().is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_id_from_a_project_file_cannot_name_another_place() {
        for bad in [
            "",
            "../x",
            "dgm-../../../../../../../../../../aaaaaaa",
            "dgm-ABCDEF0123456789ABCDEF0123456789",
        ] {
            assert!(!valid_id(bad), "{bad}");
        }
        let id = new_id();
        assert!(valid_id(&id) && valid_file(&sheet_file(&id, 0)) && valid_file(&sheet_file(&id, 11)));
        assert!(!valid_file("index.json") && !valid_file(&format!("{id}-x.svg")) && !valid_file("dgm-æøåæøåæøåæøåæøåæøåæ.svg"));
    }

    #[test]
    #[ignore = "writes to PROCERION_UI_PREVIEW"]
    fn write_a_preview_of_the_window() {
        let Some(folder) = crate::ui_preview::folder() else { return };
        for (n, (language, index)) in [("nb", 1), ("de", 2)].into_iter().enumerate() {
            let mut studio = studio();
            crate::i18n::set_index(index);
            studio.project_info.as_mut().unwrap().diagrams = Some(Settings::default());
            if n == 1 {
                studio.give_diagram_ids();
            }
            studio.open_diagram_pages();
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, crate::theme::Theme::Dark);
            let svg = crate::ui_preview::render(&ctx, egui::vec2(900., 560.), |ctx| studio.diagram_pages_window(ctx));
            std::fs::write(folder.join(format!("diagram-window-{language}.svg")), svg).unwrap();
        }
        crate::i18n::set_index(0);
    }

    /// A contactor-and-pump program in Ladder: what the two templates do not show.
    fn pumps() -> Studio {
        use crate::ladder::{Branch, Coil, Contact, Edge, ParallelCoil, Rung, Timer, TimerKind};
        let on = |name: &str| Contact::on(name, false);
        let off = |name: &str| Contact::on(name, true);
        let block = |instance: &str, flow: &str| crate::ladder_blocks::LdBlock {
            type_name: "FB_Pump".into(),
            instance: instance.into(),
            inputs: [("Speed".to_owned(), "SpeedSetpoint".to_owned()), ("Ramp".to_owned(), "T#5s".to_owned())].into(),
            outputs: [("Flow".to_owned(), flow.to_owned())].into(),
            ..Default::default()
        };
        let mut start = on("StartButton");
        start.parallel = vec![Branch { contacts: vec![on("Running")] }, Branch { contacts: vec![on("RemoteStart")] }];
        let mut reset = on("ResetButton");
        reset.edge = Edge::Rising;
        let mut studio = Studio::new();
        let source = "FUNCTION_BLOCK FB_Pump\nVAR_INPUT\n    Speed : REAL;\n    Ramp : TIME;\nEND_VAR\nVAR_OUTPUT\n    Flow : REAL;\nEND_VAR\nFlow := Speed;\nEND_FUNCTION_BLOCK\n";
        let mut pump = Object::new(None, "FB_Pump".into(), Kind::FunctionBlock, Language::St, "");
        pump.source = source.into();
        let mut program = Object::new(None, "Pumps".into(), Kind::Program, Language::Ld, "");
        program.declarations = "PROGRAM Pumps\nVAR\n    StartButton, StopButton, RemoteStart, ResetButton, Enabled, LowLevel : BOOL;\n    Running, PumpFault, Ready, PumpLamp, FaultLamp : BOOL;\n    StartDelay : TIME;\n    SpeedSetpoint, FlowA, FlowB, FlowC, FlowD : REAL;\n    PumpA, PumpB, PumpC, PumpD : FB_Pump;\nEND_VAR\n".into();
        program.ladder.rungs = vec![
            Rung {
                name: "Start and stop".into(),
                comment: "Start or RemoteStart for two seconds; then it holds itself until Stop, low level or a fault.".into(),
                branches: vec![Branch { contacts: vec![start, off("StopButton"), off("LowLevel"), off("PumpFault")] }],
                timer: Some(Timer { kind: TimerKind::Ton, preset_ms: 2000, elapsed: "StartDelay".into() }),
                output: "Running".into(),
                coils: vec![ParallelCoil { output: "PumpLamp".into(), coil: Coil::Normal }],
                ..Rung::default()
            },
            Rung {
                name: "Four pumps in series".into(),
                comment: "Four function blocks in one network: it is cut between two of them.".into(),
                branches: vec![Branch { contacts: vec![on("Running"), on("Enabled"), off("LowLevel"), off("PumpFault")] }],
                block: Some(block("PumpA", "FlowA")),
                more_blocks: vec![block("PumpB", "FlowB"), block("PumpC", "FlowC"), block("PumpD", "FlowD")],
                output: "Ready".into(),
                ..Rung::default()
            },
            Rung { name: "Reset".into(), branches: vec![Branch { contacts: vec![reset] }], output: "PumpFault".into(), coil: Coil::Reset, ..Rung::default() },
            Rung { name: "Fault lamp".into(), enabled: false, branches: vec![Branch { contacts: vec![on("PumpFault")] }], output: "FaultLamp".into(), ..Rung::default() },
        ];
        program.ladder.raise_schema();
        studio.objects = vec![pump, program];
        studio.project_info = Some(crate::project_info::Information::new("Pumps".into()));
        studio
    }

    /// `examples/diagram-export` is what Studio writes; with `PROCERION_WRITE_TEMPLATES=1` it is
    /// written again.
    #[test]
    fn the_examples_are_what_studio_writes() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let with_packages = || {
            let mut studio = Studio::new();
            studio.runtimes = plc_catalog::RuntimeCatalog::discover(&root.join("packages"));
            studio
        };
        let template = |file: &str| {
            let mut studio = with_packages();
            assert!(studio.load_template_project(&root.join("templates").join(file), "Example"), "{}", studio.project_message);
            studio
        };
        let examples = [
            ("pumps", "Pumps.procerion", Paper::A4, pumps()),
            ("ventilation", "Ventilation.procerion", Paper::A3, template("12-ventilation/Ventilation.procerion")),
            ("brewing", "Brewing.procerion", Paper::AnsiB, template("13-brewing-sfc/BrewingSfc.procerion")),
        ];
        let rewrite = std::env::var_os("PROCERION_WRITE_TEMPLATES").is_some();
        for (name, file, paper, mut studio) in examples {
            // The same IDs every time.
            let fixed = |what: &str| sha256(format!("example:{name}:{what}").as_bytes())[..32].to_owned();
            let info = studio.project_info.as_mut().unwrap();
            info.id = format!("prj-{}", fixed("project"));
            info.name = file.trim_end_matches(".procerion").into();
            info.diagrams = Some(Settings { paper });
            for o in &mut studio.objects {
                let uid = |at: u64| format!("dgm-{}", fixed(&format!("{}:{at}", o.name)));
                match o.language {
                    Language::Fbd => o.fbd.document.networks.iter_mut().for_each(|n| n.uid = uid(n.id)),
                    Language::Ld => o.ladder.rungs.iter_mut().enumerate().for_each(|(k, r)| r.uid = uid(k as u64)),
                    Language::Sfc => o.sfc.uid = uid(0),
                    _ => {}
                }
            }
            studio.give_diagram_ids();
            let folder = root.join("examples/diagram-export").join(name);
            let project = folder.join(file);
            let text = studio.project_text().unwrap();
            if rewrite {
                std::fs::create_dir_all(&folder).unwrap();
                std::fs::write(&project, &text).unwrap();
                studio.export_diagrams(&project).unwrap().unwrap();
            }
            let hint = format!("examples/diagram-export/{name} is not what Studio writes: run the test with PROCERION_WRITE_TEMPLATES=1");
            assert!(std::fs::read_to_string(&project).is_ok_and(|saved| saved == text), "{hint}");
            let (index, sheets) = studio.diagram_index(file, paper);
            for (sheet, text) in &sheets {
                assert!(std::fs::read_to_string(folder.join(FOLDER).join(sheet)).is_ok_and(|saved| saved == *text), "{sheet}: {hint}");
            }
            let saved: Index = serde_json::from_str(&std::fs::read_to_string(folder.join(FOLDER).join(INDEX)).unwrap()).unwrap();
            assert_eq!(saved, index, "{hint}");
            let on_disk = std::fs::read_dir(folder.join(FOLDER)).unwrap().count();
            assert_eq!(on_disk, sheets.len() + 2, "{hint}");
            // It opens as any project.
            let mut opened = with_packages();
            assert!(opened.load_project(&project), "{}", opened.project_message);
        }
    }

    #[test]
    fn the_window_switches_the_export_on() {
        let mut studio = studio();
        studio.open_diagram_pages();
        let ctx = egui::Context::default();
        for _ in 0..2 {
            let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| studio.diagram_pages_window(ctx));
        }
        assert!(studio.diagram_dialog.open && studio.diagram_settings().is_none());
        studio.project_info.as_mut().unwrap().diagrams = Some(Settings { paper: Paper::AnsiB });
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| studio.diagram_pages_window(ctx));
        assert_eq!(studio.diagram_settings().unwrap().paper, Paper::AnsiB);
        let text = studio.project_text().unwrap();
        assert!(text.contains("paper = \"AnsiB\""), "{text}");
    }
}
