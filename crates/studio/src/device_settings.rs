//! Devices that are set up rather than programmed (Studio 0.999.363): protection relays,
//! drives, meters. An extension reads the maker's file into settings Studio keeps in the
//! project (`plc_runtime_client::device_settings`), checks them and writes the file again
//! (`engineering.rs`). Studio knows no maker: names, ranges and choices come with the settings,
//! so a project opens and reads the same without the extension.
use crate::i18n::{format, tr};
use crate::icons::Icon;
use crate::{theme, Studio, Tab};
use eframe::egui::{self, vec2, RichText};
use plc_runtime_client::device_settings::{DeviceSettings, Kind, Setting};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

pub const MAX_DEVICES: usize = 256;
/// How long the user may be typing before the extension is asked again.
const REST: Duration = Duration::from_millis(500);
/// Edits that can be taken back.
const MAX_UNDO: usize = 200;
const ROW: f32 = 26.;

/// The settings of one device in the project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stored {
    pub id: u32,
    /// `<package>/<tool>/<settings file>`: who can read, check and write it.
    pub kind: String,
    pub settings: DeviceSettings,
}

impl Stored {
    /// Gives settings new values; the ones they had.
    pub fn set(&mut self, values: BTreeMap<String, String>) -> BTreeMap<String, String> {
        values
            .into_iter()
            .filter_map(|(path, value)| {
                let setting = self.settings.setting_mut(&path)?;
                Some((path, std::mem::replace(&mut setting.value, value)))
            })
            .collect()
    }
}

pub fn validate(stored: &[Stored]) -> Result<(), String> {
    if stored.len() > MAX_DEVICES {
        return Err(format!(
            "A project keeps the settings of at most {MAX_DEVICES} devices"
        ));
    }
    let mut ids = BTreeSet::new();
    for one in stored {
        if one.id == 0
            || !ids.insert(one.id)
            || one.kind.len() > 200
            || one.kind.split('/').count() != 3
        {
            return Err("Invalid device settings in the project".into());
        }
        one.settings.check()?;
    }
    Ok(())
}

/// The settings as text for comparing two versions of a project, a line per setting.
pub fn text(settings: &DeviceSettings) -> String {
    let mut out = String::new();
    if !settings.model.is_empty() {
        out.push_str(&format!("{}\n", settings.model));
    }
    for section in &settings.sections {
        out.push_str(&format!("[{}] {}\n", section.id, section.name));
        for setting in &section.settings {
            out.push_str(&format!(
                "{} = {}\n",
                setting.id,
                setting.value.replace('\n', "\n    ")
            ));
        }
    }
    out
}

/// An edit that can be taken back: the values before it, or all the settings before a file
/// was read again.
enum Edit {
    Values(BTreeMap<String, String>),
    File(Box<DeviceSettings>),
}

#[derive(Default)]
struct Page {
    section: usize,
    search: String,
    only: Only,
    selected: String,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// The setting typed in last, so a word is one edit and not one per letter.
    typing: String,
    /// The settings the extension was last asked about, and when they last changed.
    asked: Option<u64>,
    changed: Option<(u64, Instant)>,
    /// The extension was started, or could not be.
    tried: bool,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Only {
    #[default]
    All,
    Changed,
    Problems,
}

#[derive(Default)]
pub struct Pages {
    pages: BTreeMap<u32, Page>,
    remove: Option<u32>,
    rename: Option<(u32, String)>,
}

fn stamp(settings: &DeviceSettings) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    for (path, setting) in settings.all() {
        (path, &setting.value).hash(&mut hash);
    }
    hash.finish()
}

/// What is wrong with a setting: (text, only a warning).
type Problems = BTreeMap<String, (String, bool)>;

fn cell<R>(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(
        vec2(width, ROW),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(width);
            ui.set_max_width(width);
            add(ui)
        },
    )
    .inner
}

/// The field for a value; the new value when the user changed it.
fn value_ui(ui: &mut egui::Ui, setting: &Setting, wrong: bool) -> (Option<String>, bool) {
    let width = ui.available_width() - 6.;
    if setting.read_only {
        ui.add(egui::Label::new(RichText::new(&setting.value).color(theme::muted())).truncate());
        return (None, false);
    }
    let mut value = setting.value.clone();
    if wrong {
        ui.visuals_mut().override_text_color = Some(theme::error());
    }
    match setting.kind {
        Kind::Choice => {
            let label = |value: &str| {
                let text = setting
                    .choices
                    .iter()
                    .find(|c| c.value == value)
                    .map_or("", |c| c.text.as_str());
                if text.is_empty() {
                    value.to_owned()
                } else {
                    format!("{value} · {text}")
                }
            };
            let shown = egui::ComboBox::from_id_salt("choice")
                .width(width)
                .selected_text(label(&value))
                .truncate()
                .show_ui(ui, |ui| {
                    for choice in &setting.choices {
                        ui.selectable_value(&mut value, choice.value.clone(), label(&choice.value));
                    }
                });
            (
                (value != setting.value).then_some(value),
                shown.response.clicked(),
            )
        }
        // Several lines are written below the table, where there is room.
        Kind::Logic if value.contains('\n') => {
            let first = value.lines().next().unwrap_or_default();
            let text = RichText::new(format!("{first} …")).monospace();
            (
                None,
                ui.add(egui::Button::new(text).truncate().min_size(vec2(width, 0.)))
                    .clicked(),
            )
        }
        _ => {
            let mut field = theme::field(&mut value).desired_width(width);
            if setting.kind == Kind::Logic {
                field = field.font(egui::TextStyle::Monospace);
            }
            let response = ui.add(field);
            (response.changed().then_some(value), response.has_focus())
        }
    }
}

impl Studio {
    pub(crate) fn device_settings(&self, id: u32) -> Option<&Stored> {
        self.project_info
            .as_ref()?
            .device_settings
            .iter()
            .find(|s| s.id == id)
    }

    pub(crate) fn device_settings_mut(&mut self, id: u32) -> Option<&mut Stored> {
        self.project_info
            .as_mut()?
            .device_settings
            .iter_mut()
            .find(|s| s.id == id)
    }

    fn settings_changed(&mut self) {
        self.project_dirty = true;
        self.dirty_checked = None;
    }

    /// Settings an extension read from a file: a new device, or the device `into` again.
    pub(crate) fn take_device_settings(
        &mut self,
        kind: &str,
        into: Option<u32>,
        mut settings: DeviceSettings,
    ) {
        if self.project_info.is_none() {
            self.project_info = Some(crate::project_info::Information::new(self.project_name()));
        }
        let id = match into {
            Some(id) => {
                let Some(stored) = self.device_settings_mut(id) else {
                    return;
                };
                // The project's name for the device stays.
                settings.name = stored.settings.name.clone();
                let before = std::mem::replace(&mut stored.settings, settings);
                let page = self.settings_pages.pages.entry(id).or_default();
                page.undo.push(Edit::File(Box::new(before)));
                page.redo.clear();
                id
            }
            None => {
                let list = &mut self.project_info.as_mut().unwrap().device_settings;
                if list.len() >= MAX_DEVICES {
                    self.project_message = format(
                        "A project keeps the settings of at most {} devices.",
                        &[&MAX_DEVICES.to_string()],
                    );
                    return;
                }
                let id = list.iter().map(|s| s.id).max().unwrap_or(0) + 1;
                let base = settings.name.clone();
                let mut number = 2;
                while list
                    .iter()
                    .any(|s| s.settings.name.eq_ignore_ascii_case(&settings.name))
                {
                    settings.name = format!("{base} {number}");
                    number += 1;
                }
                list.push(Stored {
                    id,
                    kind: kind.to_owned(),
                    settings,
                });
                id
            }
        };
        self.settings_changed();
        self.open(Tab::Settings(id));
    }

    fn undo_settings(&mut self, id: u32, redo: bool) {
        let Some(mut page) = self.settings_pages.pages.remove(&id) else {
            return;
        };
        let (from, to) = if redo {
            (&mut page.redo, &mut page.undo)
        } else {
            (&mut page.undo, &mut page.redo)
        };
        if let (Some(edit), Some(stored)) = (from.pop(), self.device_settings_mut(id)) {
            to.push(match edit {
                Edit::Values(values) => Edit::Values(stored.set(values)),
                Edit::File(settings) => {
                    Edit::File(Box::new(std::mem::replace(&mut stored.settings, *settings)))
                }
            });
            self.settings_changed();
        }
        page.typing.clear();
        self.settings_pages.pages.insert(id, page);
    }

    /// Asks for a file of one of the installed kinds and reads it.
    fn choose_settings_file(
        &mut self,
        tool: &crate::engineering::Installed,
        file: &plc_catalog::SettingsFile,
        ctx: &egui::Context,
    ) {
        let name = file.name_in(crate::i18n::code()).to_owned();
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(name, &file.files)
            .pick_file()
        {
            self.ask_import(&format!("{}/{}", tool.key, file.id), &path, None, ctx);
        }
    }

    /// «Device settings» in the project tree: there when the project has some, or when an
    /// installed extension reads a settings file.
    pub(crate) fn device_settings_tree(
        &mut self,
        ui: &mut egui::Ui,
        tools: &[crate::engineering::Installed],
    ) {
        let rows: Vec<(u32, String, String)> = self
            .project_info
            .iter()
            .flat_map(|i| &i.device_settings)
            .map(|s| (s.id, s.settings.name.clone(), s.settings.model.clone()))
            .collect();
        let readers: Vec<_> = tools.iter().filter(|t| !t.settings.is_empty()).collect();
        if rows.is_empty() && readers.is_empty() {
            return;
        }
        let title = format!("{} ({})", tr("Device settings"), rows.len());
        let row = crate::tree_view::Row::new(Icon::Settings, &title);
        crate::tree_view::branch(ui, "device-settings", true, true, row, |ui| {
            for (id, name, model) in rows {
                let tab = Tab::Settings(id);
                let label = if model.is_empty() {
                    name.clone()
                } else {
                    format!("{name} ({model})")
                };
                let selected = self.active == tab && self.tabs.contains(&tab);
                let response = crate::icon_tree_row(ui, Icon::Settings, &label, selected);
                if response.clicked() {
                    self.open(tab);
                }
                procerion_ui::menu::context(&response, |ui| {
                    if ui.button(tr("Åpne")).clicked() {
                        self.open(tab);
                        procerion_ui::menu::close(ui);
                    }
                    if ui.button(tr("Gi nytt navn …")).clicked() {
                        self.settings_pages.rename = Some((id, name.clone()));
                        procerion_ui::menu::close(ui);
                    }
                    ui.separator();
                    if ui.button(tr("Slett …")).clicked() {
                        self.settings_pages.remove = Some(id);
                        procerion_ui::menu::close(ui);
                    }
                });
            }
            if !readers.is_empty() {
                crate::tree_view::action_menu(ui, tr("Settings from file"), |ui| {
                    for tool in &readers {
                        for file in &tool.settings {
                            if ui
                                .button(format!("{} …", file.name_in(crate::i18n::code())))
                                .clicked()
                            {
                                let ctx = ui.ctx().clone();
                                self.choose_settings_file(tool, file, &ctx);
                                procerion_ui::menu::close(ui);
                            }
                        }
                    }
                });
            }
        });
    }

    pub(crate) fn device_settings_dialogs(&mut self, ctx: &egui::Context) {
        if let Some((id, mut name)) = self.settings_pages.rename.take() {
            let mut done = false;
            let close = procerion_ui::dialog(ctx, tr("Gi nytt navn"), 360., |ui| {
                ui.add(theme::field(&mut name).desired_width(f32::INFINITY))
                    .request_focus();
                let valid = !name.trim().is_empty() && name.len() <= 200;
                crate::page::dialog_buttons(ui, |ui| {
                    let enter = valid && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if crate::page::primary(ui, valid, tr("Gi nytt navn")).clicked() || enter {
                        if let Some(stored) = self.device_settings_mut(id) {
                            stored.settings.name = name.trim().to_owned();
                        }
                        self.settings_changed();
                        done = true;
                    }
                    done |= ui.button(tr("Avbryt")).clicked();
                });
            });
            if !done && !close {
                self.settings_pages.rename = Some((id, name));
            }
        }
        if let Some(id) = self.settings_pages.remove {
            let name = self
                .device_settings(id)
                .map(|s| s.settings.name.clone())
                .unwrap_or_default();
            let mut done = false;
            let close = procerion_ui::dialog(ctx, tr("Delete the device's settings"), 420., |ui| {
                ui.label(format("The settings of {} are removed from the project. The file they were read from and the device stay as they are.", &[&name]));
                crate::page::dialog_buttons(ui, |ui| {
                    if crate::page::danger(ui, true, tr("Slett")).clicked() {
                        if let Some(info) = &mut self.project_info {
                            info.device_settings.retain(|s| s.id != id);
                        }
                        self.settings_pages.pages.remove(&id);
                        self.engineering.checks.remove(&id);
                        self.close(Tab::Settings(id));
                        self.settings_changed();
                        done = true;
                    }
                    done |= ui.button(tr("Avbryt")).clicked();
                });
            });
            if done || close {
                self.settings_pages.remove = None;
            }
        }
    }

    /// Everything wrong with the settings: what their description says and the extension found.
    fn settings_problems(
        &self,
        id: u32,
        settings: &DeviceSettings,
        asked: Option<u64>,
        now: u64,
    ) -> Problems {
        let mut problems = Problems::new();
        // An answer about other values than these would point at the wrong thing.
        if let Some(checked) = self
            .engineering
            .checks
            .get(&id)
            .filter(|_| asked == Some(now))
        {
            for problem in &checked.problems {
                problems.insert(
                    problem.setting.clone(),
                    (problem.text.clone(), problem.warning),
                );
            }
        }
        for (path, setting) in settings.all().filter(|(_, s)| !s.read_only) {
            if let Err(why) = setting.check(&setting.value) {
                problems.insert(path, (why, false));
            }
        }
        problems
    }

    pub(crate) fn device_settings_ui(&mut self, ui: &mut egui::Ui, id: u32) {
        let Some(stored) = self.device_settings(id).cloned() else {
            ui.label(tr("The device's settings are no longer in the project."));
            return;
        };
        let mut page = self.settings_pages.pages.remove(&id).unwrap_or_default();
        let settings = &stored.settings;
        let (key, file) = stored.kind.rsplit_once('/').unwrap_or_default();
        let now = stamp(settings);
        let ctx = ui.ctx().clone();
        if !page.tried {
            page.tried = true;
            // Only an installed package's own program is started, for the settings it reads.
            let known = crate::engineering::installed()
                .iter()
                .any(|t| t.key == key && t.program.is_ok());
            if known && !cfg!(test) {
                self.start_engineering(key, &ctx);
            }
        }
        let running = self.engineering.running(key);
        if page.changed.is_none_or(|(stamp, _)| stamp != now) {
            page.changed = Some((now, Instant::now()));
        }
        if running && page.asked != Some(now) {
            match page
                .changed
                .and_then(|(_, at)| REST.checked_sub(at.elapsed()))
            {
                Some(wait) if page.asked.is_some() => ctx.request_repaint_after(wait),
                _ => {
                    self.engineering.checks.remove(&id);
                    page.asked = Some(now);
                    self.ask_check(id);
                }
            }
        }
        let problems = self.settings_problems(id, settings, page.asked, now);
        let unused: BTreeSet<String> = self
            .engineering
            .checks
            .get(&id)
            .map(|c| c.unused.iter().cloned().collect())
            .unwrap_or_default();

        let (mut save, mut read, mut undo, mut redo) = (false, false, false, false);
        let about = tr("The settings of a device that is not programmed as a PLC. An extension reads and writes the maker's file and checks the values. Nothing is sent to the device from here.");
        crate::page::header(
            ui,
            Icon::Settings,
            &settings.name,
            &settings.model,
            about,
            |ui| {
                save = ui.button(tr("Save as file…")).clicked();
                read = ui
                    .button(tr("Read a file again…"))
                    .on_hover_text(tr(
                        "Takes the values of a file into this device; can be undone.",
                    ))
                    .clicked();
                undo = crate::icons::tool(ui, !page.undo.is_empty(), "undo", tr("Angre")).clicked();
                redo =
                    crate::icons::tool(ui, !page.redo.is_empty(), "redo", tr("Gjør om")).clicked();
            },
        );
        if !running {
            procerion_ui::note(ui, tr("The extension that reads these settings is not running, so only ranges and choices are checked."));
        }
        if let Some((text, warning)) = problems.get("") {
            procerion_ui::message(
                ui,
                if *warning {
                    theme::warning()
                } else {
                    theme::error()
                },
                text,
                None,
            );
        }

        let wrong_in = |section: &str| {
            problems
                .keys()
                .filter(|p| p.split_once('/').is_some_and(|(s, _)| s == section))
                .count()
        };
        page.section = page.section.min(settings.sections.len().saturating_sub(1));
        let mut edit: Option<(String, String)> = None;
        ui.horizontal_wrapped(|ui| {
            ui.add(
                theme::field(&mut page.search)
                    .hint_text(theme::hint(tr("Search all settings")))
                    .desired_width(232.),
            );
            let changed = settings.all().filter(|(_, s)| s.is_changed()).count();
            for (only, label) in [
                (Only::All, tr("Alle").to_owned()),
                (
                    Only::Changed,
                    format("Changed from default ({})", &[&changed.to_string()]),
                ),
                (
                    Only::Problems,
                    format("Problems ({})", &[&problems.len().to_string()]),
                ),
            ] {
                if ui.selectable_label(page.only == only, label).clicked() {
                    page.only = only;
                }
            }
        });
        // A search or a filter goes through the whole device.
        let whole = !page.search.trim().is_empty() || page.only != Only::All;
        let search = page.search.trim().to_lowercase();
        let rows: Vec<(String, &Setting)> = settings
            .all()
            .filter(|(path, setting)| {
                (whole
                    || settings
                        .sections
                        .get(page.section)
                        .is_some_and(|s| path.split_once('/').is_some_and(|(id, _)| id == s.id)))
                    && match page.only {
                        Only::All => true,
                        Only::Changed => setting.is_changed(),
                        Only::Problems => problems.contains_key(path),
                    }
                    && (search.is_empty()
                        || [path, &setting.value, &setting.description]
                            .iter()
                            .any(|t| t.to_lowercase().contains(&search)))
            })
            .collect();
        let wide = ui.available_width() >= 760.;
        let height = ui.available_height();
        let detail = if page.selected.is_empty() {
            0.
        } else {
            (height * 0.34).clamp(110., 240.)
        };
        let table = (height - detail - 40.).max(120.);
        let choose = |ui: &mut egui::Ui, page: &mut Page| {
            let mut group = "";
            for (index, section) in settings.sections.iter().enumerate() {
                if section.group != group {
                    group = &section.group;
                    procerion_ui::note(ui, group);
                }
                let wrong = wrong_in(&section.id);
                let name = if section.name.is_empty() {
                    &section.id
                } else {
                    &section.name
                };
                let text = if wrong > 0 {
                    RichText::new(format!("{name} ({wrong})")).color(theme::error())
                } else {
                    RichText::new(name)
                };
                if ui
                    .selectable_label(!whole && page.section == index, text)
                    .clicked()
                {
                    page.section = index;
                    page.search.clear();
                    page.only = Only::All;
                    page.selected.clear();
                }
            }
        };
        if !wide {
            let name = settings
                .sections
                .get(page.section)
                .map_or("", |s| s.name.as_str());
            egui::ComboBox::from_id_salt("section")
                .selected_text(name)
                .show_ui(ui, |ui| choose(ui, &mut page));
        }
        // The line between the two would else take the whole page.
        ui.allocate_ui(vec2(ui.available_width(), table), |ui| {
            ui.horizontal_top(|ui| {
                if wide {
                    ui.allocate_ui_with_layout(
                        vec2(190., table),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("sections")
                                .auto_shrink(false)
                                .show(ui, |ui| choose(ui, &mut page));
                        },
                    );
                    ui.separator();
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.;
                    let full = ui.available_width() - 14.;
                    let widths = [
                        if whole { 190. } else { 120. },
                        (full * 0.32).clamp(130., 360.),
                        110.,
                    ];
                    let rest = (full - widths.iter().sum::<f32>() - 30.).max(60.);
                    ui.horizontal(|ui| {
                        for (title, width) in [
                            (tr("Setting"), widths[0]),
                            (tr("Verdi"), widths[1]),
                            (tr("Range"), widths[2]),
                            (tr("Beskrivelse"), rest),
                        ] {
                            cell(ui, width, |ui| theme::column(ui, title));
                        }
                    });
                    if rows.is_empty() {
                        procerion_ui::note(ui, tr("No settings match."));
                    }
                    egui::ScrollArea::vertical()
                        .id_salt("settings")
                        .max_height(table - ROW)
                        .auto_shrink([false, false])
                        .show_rows(ui, ROW, rows.len(), |ui, range| {
                            for (path, setting) in &rows[range] {
                                ui.push_id(path, |ui| {
                                    ui.horizontal(|ui| {
                                        let problem = problems.get(path);
                                        cell(ui, widths[0], |ui| {
                                            let name = if whole {
                                                path.as_str()
                                            } else {
                                                setting.id.as_str()
                                            };
                                            let mut text = RichText::new(name);
                                            if setting.is_changed() {
                                                text = text.strong();
                                            }
                                            if unused.contains(path) {
                                                text = text.color(theme::muted());
                                            }
                                            let label = egui::Button::selectable(
                                                page.selected == *path,
                                                text,
                                            );
                                            if ui.add(label).clicked() {
                                                page.selected = path.clone();
                                            }
                                        });
                                        cell(ui, widths[1], |ui| {
                                            let wrong =
                                                problem.is_some_and(|(_, warning)| !warning);
                                            let (new, focused) = value_ui(ui, setting, wrong);
                                            if focused {
                                                page.selected = path.clone();
                                            }
                                            if let Some(new) = new {
                                                edit = Some((path.clone(), new));
                                            }
                                        });
                                        cell(ui, widths[2], |ui| {
                                            let range = setting.range();
                                            let text =
                                                [range.as_str(), setting.unit.as_str()].join(" ");
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(text.trim())
                                                        .color(theme::muted()),
                                                )
                                                .truncate(),
                                            );
                                        });
                                        cell(ui, rest, |ui| {
                                            let text = match problem {
                                                Some((text, warning)) => {
                                                    RichText::new(text).color(if *warning {
                                                        theme::warning()
                                                    } else {
                                                        theme::error()
                                                    })
                                                }
                                                None => RichText::new(
                                                    setting
                                                        .description
                                                        .lines()
                                                        .next()
                                                        .unwrap_or_default(),
                                                ),
                                            };
                                            ui.add(egui::Label::new(text).truncate());
                                        });
                                    });
                                });
                            }
                        });
                });
            })
        });
        if let Some(setting) = settings.setting(&page.selected) {
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt("detail")
                .max_height(detail)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(&page.selected);
                        if unused.contains(&page.selected) {
                            procerion_ui::note(
                                ui,
                                tr("Not used with the other settings as they are."),
                            );
                        }
                        if setting.is_changed() && !setting.read_only {
                            procerion_ui::note(ui, format("Default: {}", &[&setting.default]));
                            if ui.small_button(tr("Use the default")).clicked() {
                                edit = Some((page.selected.clone(), setting.default.clone()));
                            }
                        }
                    });
                    if let Some((text, warning)) = problems.get(&page.selected) {
                        ui.colored_label(
                            if *warning {
                                theme::warning()
                            } else {
                                theme::error()
                            },
                            text,
                        );
                    }
                    if setting.kind == Kind::Logic {
                        let mut value = setting.value.clone();
                        let field = egui::TextEdit::multiline(&mut value)
                            .id_salt(("logic", &page.selected))
                            .code_editor()
                            .interactive(!setting.read_only)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY);
                        if ui.add(field).changed() {
                            edit = Some((page.selected.clone(), value));
                        }
                    }
                    if !setting.description.is_empty() {
                        ui.label(&setting.description);
                    }
                });
        }

        if let Some((path, value)) = edit {
            if let Some(stored) = self.device_settings_mut(id) {
                let before = stored.set([(path.clone(), value)].into());
                if page.typing != path {
                    page.undo.push(Edit::Values(before));
                    if page.undo.len() > MAX_UNDO {
                        page.undo.remove(0);
                    }
                }
                page.redo.clear();
                page.typing = path;
            }
            self.settings_changed();
            ctx.request_repaint_after(REST);
        } else if ctx.memory(|m| m.focused()).is_none() {
            page.typing.clear();
        }
        let extensions = crate::engineering::installed();
        let filter = extensions
            .iter()
            .find(|t| t.key == key)
            .and_then(|t| t.settings.iter().find(|f| f.id == file));
        self.settings_pages.pages.insert(id, page);
        if undo || redo {
            self.undo_settings(id, redo);
        }
        if save || read {
            let Some(filter) = filter else {
                self.project_message = format(
                    "No installed package has the extension {} (Extensions).",
                    &[key],
                );
                return;
            };
            let dialog = rfd::FileDialog::new()
                .add_filter(filter.name_in(crate::i18n::code()), &filter.files);
            if save {
                let name = format!(
                    "{}.{}",
                    settings
                        .name
                        .replace(['/', '\\', ':', '"', '*', '?', '<', '>', '|'], "_"),
                    filter.files[0]
                );
                if let Some(path) = dialog.set_file_name(name).save_file() {
                    self.ask_export(id, &path, &ctx);
                }
            } else if let Some(path) = dialog.pick_file() {
                self.ask_import(&stored.kind, &path, Some(id), &ctx);
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::engineering::tests::Played;
    use plc_runtime_client::device_settings::{Choice, Section};
    use plc_runtime_client::engineering::{
        Change, Checked, FromExtension, Problem, Proposal, ToExtension,
    };

    pub(crate) fn relay() -> DeviceSettings {
        let number = |id: &str, value: &str, unit: &str, min, max, about: &str| Setting {
            id: id.into(),
            value: value.into(),
            default: "5.00".into(),
            description: about.into(),
            unit: unit.into(),
            kind: Kind::Number,
            min: Some(min),
            max: Some(max),
            ..Default::default()
        };
        let enable = Setting {
            id: "E50P".into(),
            value: "Y".into(),
            description: "Phase overcurrent elements".into(),
            kind: Kind::Choice,
            choices: vec![
                Choice {
                    value: "Y".into(),
                    text: "Yes".into(),
                },
                Choice {
                    value: "N".into(),
                    text: "No".into(),
                },
            ],
            ..Default::default()
        };
        let trip = Setting {
            id: "TR".into(),
            value: "50P1T OR 51P1T\nOR IN101 AND NOT 52A".into(),
            description: "Trip equation".into(),
            kind: Kind::Logic,
            ..Default::default()
        };
        let relay = Section {
            id: "RELAY".into(),
            name: "Relay".into(),
            group: String::new(),
            settings: vec![Setting {
                id: "RID".into(),
                value: "FEEDER 1".into(),
                description: "Relay identifier".into(),
                ..Default::default()
            }],
        };
        let group = Section {
            id: "GROUP1".into(),
            name: "Overcurrent".into(),
            group: "Settings group 1".into(),
            settings: vec![
                enable,
                number(
                    "50P1P",
                    "7.50",
                    "A",
                    0.25,
                    100.,
                    "Phase instantaneous pickup",
                ),
                number(
                    "50P1D",
                    "500",
                    "cycles",
                    0.,
                    400.,
                    "Phase instantaneous delay",
                ),
                trip,
            ],
        };
        DeviceSettings {
            name: "Feeder 1".into(),
            model: "EX-50".into(),
            sections: vec![relay, group],
            ..Default::default()
        }
    }

    const KIND: &str = "org.example.relay/relay/relay";

    pub(crate) fn studio() -> Studio {
        let mut studio = crate::template_brewing::studio();
        studio.take_device_settings(KIND, None, relay());
        studio
    }

    #[test]
    fn settings_live_in_the_project_file_and_compare_line_by_line() {
        let mut studio = studio();
        studio.take_device_settings(KIND, None, relay());
        assert_eq!(
            studio.device_settings(2).unwrap().settings.name,
            "Feeder 1 2"
        );
        assert!(studio.active == Tab::Settings(2));
        let before = studio.project_text().unwrap();
        let info: toml::Value = toml::from_str(&before).unwrap();
        let stored: Vec<Stored> = info["information"]["device_settings"]
            .clone()
            .try_into()
            .unwrap();
        assert_eq!(
            stored,
            studio.project_info.as_ref().unwrap().device_settings
        );
        validate(&stored).unwrap();
        assert!(validate(&[stored[0].clone(), stored[0].clone()]).is_err());
        assert!(
            text(&stored[0].settings).contains("\n[GROUP1] Overcurrent\nE50P = Y\n50P1P = 7.50\n")
        );
    }

    #[test]
    fn an_edit_a_file_and_a_proposal_can_be_taken_back() {
        let mut studio = studio();
        let value = |studio: &Studio| {
            studio
                .device_settings(1)
                .unwrap()
                .settings
                .setting("GROUP1/50P1P")
                .unwrap()
                .value
                .clone()
        };
        let mut newer = relay();
        newer.setting_mut("GROUP1/50P1P").unwrap().value = "9.00".into();
        newer.name = "Another name in the file".into();
        studio.take_device_settings(KIND, Some(1), newer);
        assert_eq!(
            (
                value(&studio).as_str(),
                studio.device_settings(1).unwrap().settings.name.as_str()
            ),
            ("9.00", "Feeder 1")
        );
        studio.undo_settings(1, false);
        assert_eq!(value(&studio), "7.50");
        studio.undo_settings(1, true);
        assert_eq!(value(&studio), "9.00");
    }

    #[test]
    fn the_extension_is_asked_to_check_and_its_answer_counts_for_those_values_only() {
        let mut studio = studio();
        let played = Played::new(&mut studio, "org.example.relay/relay");
        let ctx = egui::Context::default();
        let frame = |studio: &mut Studio| {
            let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| studio.device_settings_ui(ui, 1));
            });
        };
        frame(&mut studio);
        let Some(ToExtension::Check {
            id,
            kind,
            item,
            settings,
        }) = played.from_studio.try_iter().last()
        else {
            panic!()
        };
        assert_eq!(
            (kind.as_str(), item.as_str(), &settings),
            ("relay", "settings:1", &relay())
        );
        let problem = Problem {
            setting: "GROUP1/TR".into(),
            text: "51P1T is not enabled".into(),
            warning: true,
        };
        played.say(
            &mut studio,
            FromExtension::Checked(Checked {
                id,
                problems: vec![problem],
                unused: Vec::new(),
            }),
        );
        let count = |studio: &Studio| {
            let settings = &studio.device_settings(1).unwrap().settings;
            studio
                .settings_problems(
                    1,
                    settings,
                    studio.settings_pages.pages[&1].asked,
                    stamp(settings),
                )
                .len()
        };
        // The delay outside its range, and what the extension said.
        assert_eq!(count(&studio), 2);
        studio
            .device_settings_mut(1)
            .unwrap()
            .set([("GROUP1/TR".to_owned(), "50P1T".to_owned())].into());
        assert_eq!(count(&studio), 1);
    }

    #[test]
    fn a_proposal_sets_only_settings_that_are_there_and_values_they_can_have() {
        let mut studio = studio();
        let played = Played::new(&mut studio, "org.example/link");
        played.say(&mut studio, FromExtension::Project { id: 1 });
        let Some(ToExtension::Project { project, .. }) = played.from_studio.try_iter().last()
        else {
            panic!()
        };
        let item = project.items.iter().find(|i| i.kind == "settings").unwrap();
        let mut propose = |id, path: &str, value: &str| {
            let values = [(path.to_owned(), value.to_owned())].into();
            let change = Change::SetSettings {
                item: item.id.clone(),
                hash: item.hash.clone(),
                values,
            };
            played.say(
                &mut studio,
                FromExtension::Propose(Proposal {
                    id,
                    title: "Settings".into(),
                    changes: vec![change],
                }),
            );
            let ctx = egui::Context::default();
            let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
                studio.engineering_window(ctx)
            });
        };
        propose(1, "GROUP1/50P1P", "900");
        propose(1, "GROUP9/50P1P", "9");
        propose(1, "GROUP1/50P1P", "9.00");
        assert_eq!(
            studio
                .device_settings(1)
                .unwrap()
                .settings
                .setting("GROUP1/50P1P")
                .unwrap()
                .value,
            "7.50"
        );
    }

    #[test]
    #[ignore = "writes previews to PROCERION_UI_PREVIEW"]
    fn write_previews_of_the_settings_page() {
        use crate::ui_preview::{folder, render};
        let folder = folder().expect("PROCERION_UI_PREVIEW");
        for (language, theme) in [
            ("en", crate::theme::Theme::Dark),
            ("nb", crate::theme::Theme::Red),
        ] {
            assert!(procerion_i18n::set_code(language));
            for width in [1200., 640.] {
                let ctx = egui::Context::default();
                crate::theme::set_for_test(&ctx, theme);
                let mut studio = studio();
                let played = Played::new(&mut studio, "org.example.relay/relay");
                studio.settings_pages.pages.insert(
                    1,
                    Page {
                        section: 1,
                        selected: "GROUP1/TR".into(),
                        ..Default::default()
                    },
                );
                let draw = |studio: &mut Studio| {
                    render(&ctx, vec2(width, 640.), |ctx| {
                        egui::CentralPanel::default()
                            .show(ctx, |ui| studio.device_settings_ui(ui, 1));
                    })
                };
                draw(&mut studio);
                let Some(ToExtension::Check { id, .. }) = played.from_studio.try_iter().last()
                else {
                    panic!()
                };
                let problem = Problem {
                    setting: "GROUP1/TR".into(),
                    text: "51P1T never operates: E51P is N".into(),
                    warning: true,
                };
                played.say(
                    &mut studio,
                    FromExtension::Checked(Checked {
                        id,
                        problems: vec![problem],
                        unused: vec!["GROUP1/50P1D".into()],
                    }),
                );
                std::fs::write(
                    folder.join(format!("device-settings-{language}-{width}.svg")),
                    draw(&mut studio),
                )
                .unwrap();
                if width < 1000. {
                    continue;
                }
                played.say(&mut studio, FromExtension::Project { id: 1 });
                let Some(ToExtension::Project { project, .. }) =
                    played.from_studio.try_iter().last()
                else {
                    panic!()
                };
                let of = |kind: &str| {
                    project
                        .items
                        .iter()
                        .find(|i| i.kind == kind)
                        .unwrap()
                        .clone()
                };
                let (main, relay) = (of("program"), of("settings"));
                let device = project.devices[0].id;
                let text = studio.main_source(Some(device)).replacen(
                    "VAR",
                    "VAR\n    PumpRunning AT %IX0.0 : BOOL; (* Pump 1 running *)",
                    1,
                );
                let changes = vec![
                    Change::SetText {
                        item: main.id,
                        hash: main.hash,
                        text,
                    },
                    Change::AddObject {
                        device,
                        kind: "gvl".into(),
                        name: "GVL_Feeder_1".into(),
                        text: "VAR_GLOBAL CONSTANT\n    Pickup50P1 : REAL := 7.50;\nEND_VAR\n"
                            .into(),
                    },
                    Change::SetSettings {
                        item: relay.id,
                        hash: "older".into(),
                        values: [("GROUP1/50P1P".to_owned(), "9.00".to_owned())].into(),
                    },
                ];
                played.say(
                    &mut studio,
                    FromExtension::Propose(Proposal {
                        id: 1,
                        title: "Changes on drawing 12".into(),
                        changes,
                    }),
                );
                let svg = render(&ctx, vec2(1000., 760.), |ctx| {
                    studio.engineering_window(ctx)
                });
                std::fs::write(folder.join(format!("engineering-{language}.svg")), svg).unwrap();
                let svg = render(&ctx, vec2(320., 300.), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| studio.project_tool_rows(ui));
                });
                std::fs::write(folder.join(format!("engineering-tree-{language}.svg")), svg)
                    .unwrap();
            }
        }
        procerion_i18n::set_code("en");
    }
}
