//! Symbol Configuration (Studio 0.999.193, Procerion runtime v0.42.0): which variables the HMI
//! gateway on the PLC may read and which it may also write, as CODESYS's Symbol Configuration.
//! Kept per PLC in the project and sent as `symbols.json` with the program; the runtime limits
//! the gateway's login to it. Studio itself (a user login) is never limited.
//!
//! A listed structure or function block instance covers its members, and paths are compared
//! without regard to case, as in the runtime ([`procerion_runtime::symbols`] is not linked here;
//! the rules are the same).
use crate::icons::Icon;
use crate::{Studio, Tab};
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The file in the program package.
pub const FILE: &str = "symbols.json";
/// The first runtime that takes it.
const RUNTIME: [u64; 3] = [0, 42, 0];
/// As many as the runtime takes.
pub const MAX_SYMBOLS: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Read,
    ReadWrite,
}

impl Access {
    pub fn label(self) -> &'static str {
        match self {
            Access::Read => crate::i18n::tr("Read"),
            Access::ReadWrite => crate::i18n::tr("Read and write"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub path: String,
    pub access: Access,
}

/// The symbol configuration of a PLC.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub symbols: Vec<Entry>,
}

impl Settings {
    /// The entry that covers `path`: its own, else the nearest structure or instance above it.
    pub fn covering(&self, path: &str) -> Option<&Entry> {
        let mut key = path.trim().to_owned();
        loop {
            if let Some(entry) = self
                .symbols
                .iter()
                .find(|e| e.path.trim().eq_ignore_ascii_case(&key))
            {
                return Some(entry);
            }
            let cut = key.rfind(['.', '['])?;
            key.truncate(cut);
        }
    }

    pub fn access(&self, path: &str) -> Option<Access> {
        self.covering(path).map(|e| e.access)
    }

    /// Lists `path` with `access`, or takes it out (none). Kept sorted by path.
    pub fn set(&mut self, path: &str, access: Option<Access>) {
        let path = path.trim();
        self.symbols
            .retain(|e| !e.path.trim().eq_ignore_ascii_case(path));
        if let Some(access) = access.filter(|_| !path.is_empty()) {
            self.symbols.push(Entry {
                path: path.to_owned(),
                access,
            });
            self.symbols.sort_by_key(|e| e.path.to_ascii_uppercase());
        }
    }

    /// `symbols.json` for the runtime.
    pub fn file(&self) -> Result<String, String> {
        if self.symbols.len() > MAX_SYMBOLS {
            return Err(crate::i18n::format(
                "The symbol configuration has more than {} symbols.",
                &[&MAX_SYMBOLS.to_string()],
            ));
        }
        let mut seen = BTreeSet::new();
        for entry in &self.symbols {
            if let Some(problem) = path_problem(&entry.path) {
                return Err(format!("{}: {problem}", entry.path));
            }
            if !seen.insert(entry.path.trim().to_ascii_uppercase()) {
                return Err(crate::i18n::format(
                    "{} is listed twice in the symbol configuration.",
                    &[entry.path.trim()],
                ));
            }
        }
        let symbols: Vec<Entry> = self
            .symbols
            .iter()
            .map(|e| Entry {
                path: e.path.trim().to_owned(),
                access: e.access,
            })
            .collect();
        serde_json::to_string_pretty(&serde_json::json!({"format": 1, "symbols": symbols}))
            .map_err(|e| e.to_string())
    }

    /// What `needs` (path → what it must be able to do) has that the configuration does not give.
    pub fn missing(&self, needs: &[(String, Access)]) -> Vec<(String, Access)> {
        needs
            .iter()
            .filter(|(path, access)| self.access(path).is_none_or(|given| given < *access))
            .cloned()
            .collect()
    }
}

/// Why `path` cannot be a symbol path; none when it can.
pub fn path_problem(path: &str) -> Option<&'static str> {
    let path = path.trim();
    if path.is_empty() {
        return Some(crate::i18n::tr("Enter a variable path."));
    }
    if path.len() > 512 || path.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Some(crate::i18n::tr(
            "A variable path has no spaces or control characters.",
        ));
    }
    None
}

/// What the HMIs on the PLC use: every bound path to read, and with writes on, the paths their
/// buttons and inputs write.
pub fn hmi_needs(hmis: &[plc_studio::visu_project::Hmi], writes: bool) -> Vec<(String, Access)> {
    let mut needs: std::collections::BTreeMap<String, Access> = std::collections::BTreeMap::new();
    for hmi in hmis {
        for path in plc_studio::hmi_gateway::bound_paths(&hmi.design) {
            needs
                .entry(path.to_ascii_uppercase())
                .or_insert(Access::Read);
        }
        if writes {
            let written = hmi
                .design
                .commands()
                .into_iter()
                .map(|c| c.path)
                // Acknowledging a PLC alarm writes its _Ack (Studio 0.999.196).
                .chain(plc_studio::hmi_gateway::plc_acknowledge_paths(&hmi.design))
                .chain(hmi.design.inputs().map(|(path, _)| path.to_owned()));
            for path in written
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
            {
                needs.insert(path.to_ascii_uppercase(), Access::ReadWrite);
            }
        }
    }
    needs.into_iter().collect()
}

/// What the MQTT brokers of a `datasources.json` publish: each path, to be read (Studio
/// 0.999.278; the runtime refuses the package otherwise from v0.77.0).
pub fn publish_needs(
    setup: &plc_runtime_client::datasources::DataSetup,
    services: &[plc_runtime_client::extensions::ServiceUse],
) -> Vec<(String, Access)> {
    let mut needs: std::collections::BTreeMap<String, Access> = setup
        .mqtt
        .iter()
        .flat_map(|broker| broker.publish.iter())
        .map(|publish| publish.path.trim().to_ascii_uppercase())
        .filter(|path| !path.is_empty())
        .map(|path| (path, Access::Read))
        .collect();
    // The services of extensions, Home Assistant's among them (Studio 0.999.293): what they read
    // is read, what they write is read and write.
    let used = services.iter().flat_map(|service| {
        service
            .reads
            .iter()
            .map(|path| (path, false))
            .chain(service.writes.iter().map(|path| (path, true)))
    });
    for (path, writes) in used {
        {
            let path = path.trim().to_ascii_uppercase();
            if path.is_empty() {
                continue;
            }
            let access = if writes {
                Access::ReadWrite
            } else {
                Access::Read
            };
            let held = needs.entry(path).or_insert(access);
            *held = (*held).max(access);
        }
    }
    needs.into_iter().collect()
}

/// Whether a runtime of `version` ("procerion-runtime 0.42.0") takes a symbol configuration.
pub fn supported(version: &str) -> bool {
    crate::plc_services::version_at_least(version, &RUNTIME)
}

/// The editor's own state.
#[derive(Default)]
pub struct View {
    filter: String,
    only_listed: bool,
    new_path: String,
    /// VAR_ACCESS of the build source, read again once a second: (when, paths, problems).
    access: Option<(std::time::Instant, AccessPaths)>,
}

type AccessPaths = Result<(Vec<crate::var_access::AccessPath>, Vec<(usize, String)>), String>;

impl Studio {
    /// The menu's «Symbol Configuration …»: makes the PLC's configuration (with the signals its
    /// HMI on the PLC uses) and opens it.
    pub(super) fn begin_symbol_configuration(&mut self, owner: Option<u64>) {
        let tr = crate::i18n::tr;
        let Some(index) = owner.and_then(|id| self.instances.iter().position(|d| d.id == id))
        else {
            self.project_message = tr("A symbol configuration belongs to a PLC: add a device with the Procerion runtime first.").into();
            return;
        };
        if self.instances[index].entry.package.id != "org.procerion.runtime" {
            self.project_message = tr("The symbol configuration limits the HMI gateway of the Procerion runtime; this device has another runtime.").into();
            return;
        }
        let runtime = &mut self.instances[index].runtime;
        if runtime.symbols.is_none() {
            let mut settings = Settings::default();
            if let (Some(hmi), Ok(hmis)) = (&runtime.plc_hmi, &runtime.plc_hmi_hmis) {
                for (path, access) in hmi_needs(hmis, hmi.writes) {
                    settings.set(&path, Some(access));
                }
            }
            for (path, access) in runtime.mqtt_publish_needs() {
                if settings.access(&path).is_none() {
                    settings.set(&path, Some(access));
                }
            }
            runtime.symbols = Some(settings);
        }
        self.select_device(owner);
        self.open(Tab::Symbols);
    }

    /// The tree row under a Procerion PLC, when it has a symbol configuration.
    pub(super) fn symbol_tree_row(&mut self, ui: &mut egui::Ui, index: usize) {
        let tr = crate::i18n::tr;
        let id = self.instances[index].id;
        let Some(count) = self.instances[index]
            .runtime
            .symbols
            .as_ref()
            .map(|s| s.symbols.len())
        else {
            return;
        };
        let selected = self.active == Tab::Symbols && self.active_device == Some(id);
        let response = crate::icon_tree_row(
            ui,
            Icon::Symbols,
            &format!("{} ({count})", tr("Symbol Configuration")),
            selected,
        )
        .on_hover_text(tr("What the HMI gateway on the PLC may read and write"));
        if response.clicked() {
            self.select_device(Some(id));
            self.open(Tab::Symbols);
        }
        procerion_ui::menu::context(&response, |ui| {
            if ui.button(tr("Åpne")).clicked() {
                self.select_device(Some(id));
                self.open(Tab::Symbols);
                procerion_ui::menu::close(ui);
            }
            ui.separator();
            if ui.button(tr("Slett …")).clicked() {
                self.symbol_remove = Some(id);
                procerion_ui::menu::close(ui);
            }
        });
    }

    /// Asks before the configuration goes; without it the gateway reaches every variable again.
    pub(super) fn symbol_dialogs(&mut self, ctx: &egui::Context) {
        let tr = crate::i18n::tr;
        let Some(id) = self.symbol_remove else { return };
        let mut keep = true;
        let mut decided = false;
        egui::Window::new(tr("Delete the symbol configuration")).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).collapsible(false).resizable(false).open(&mut keep).show(ctx, |ui| {
            ui.label(tr("Without a symbol configuration the HMI gateway on the PLC reaches every variable again, from the next upload."));
            crate::page::dialog_buttons(ui, |ui| {
                if crate::page::danger(ui, true, tr("Slett")).clicked() {
                    if let Some(device) = self.instances.iter_mut().find(|d| d.id == id) {
                        device.runtime.symbols = None;
                    }
                    if self.active == Tab::Symbols && self.active_device == Some(id) {
                        self.close(Tab::Symbols);
                    }
                    decided = true;
                }
                if ui.button(tr("Avbryt")).clicked() {
                    decided = true;
                }
            });
        });
        if decided || !keep {
            self.symbol_remove = None;
        }
    }

    /// The editor: the last build's variables with what the gateway may do with each.
    pub(super) fn symbols_ui(&mut self, ui: &mut egui::Ui) {
        let tr = crate::i18n::tr;
        let Some(index) = self
            .instances
            .iter()
            .position(|d| Some(d.id) == self.active_device)
        else {
            ui.label(tr("Velg en enhet i prosjekttreet."));
            return;
        };
        let mut view = std::mem::take(&mut self.symbol_view);
        if view
            .access
            .as_ref()
            .is_none_or(|(when, _)| when.elapsed().as_secs_f32() > 1.)
        {
            let calls = self.instances[index].runtime.task.entries();
            let paths = self
                .configured_build_source()
                .map(|source| crate::var_access::parse(&source, &calls));
            view.access = Some((std::time::Instant::now(), paths));
        }
        let device_name = self.instances[index].name.clone();
        let runtime = &mut self.instances[index].runtime;
        let Some(mut settings) = runtime.symbols.clone() else {
            self.symbol_view = view;
            if crate::page::empty(
                ui,
                crate::icons::Icon::Symbols,
                tr("No symbol configuration"),
                tr("Without one, the HMI on the PLC reaches every variable. With one, only those you list."),
                Some(tr("Add symbol configuration")),
            ) {
                self.begin_symbol_configuration(self.active_device);
            }
            return;
        };
        let version = runtime.connected_version().map(str::to_owned);
        let needs = match (&runtime.plc_hmi, &runtime.plc_hmi_hmis) {
            (Some(hmi), Ok(hmis)) => hmi_needs(hmis, hmi.writes),
            _ => Vec::new(),
        };
        let published = runtime.mqtt_publish_needs();
        let variables: Vec<(String, String)> = runtime
            .built_variables()
            .map(|(_, v)| v.iter().map(|v| (v.path.clone(), v.kind.clone())).collect())
            .unwrap_or_default();
        crate::page::header(
            ui,
            crate::icons::Icon::Symbols,
            tr("Symbol Configuration"),
            &device_name,
            tr("The HMI gateway on the PLC may read only the variables listed here, and write only those marked «Read and write». Studio itself always reaches every variable. A structure or function block instance covers its members. Sent with the next upload (Procerion runtime v0.42.0 or newer)."),
            |_| (),
        );
        if let Some(version) = version.filter(|v| !supported(v)) {
            ui.colored_label(crate::theme::warning(), crate::i18n::format("The connected runtime ({}) cannot take a symbol configuration; update it to v0.42.0 or newer.", &[&version]));
        }
        // As the build sees it: with the program's VAR_ACCESS paths.
        let missing = match view.access.as_ref().map(|(_, a)| a) {
            Some(Ok((paths, _))) => crate::var_access::merged(&settings, paths).missing(&needs),
            _ => settings.missing(&needs),
        };
        if !missing.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(crate::theme::warning(), crate::i18n::format("The HMI on the PLC uses {} signals that are not here; the build stops until they are.", &[&missing.len().to_string()]))
                    .on_hover_text(missing.iter().map(|(p, a)| format!("{p} · {}", a.label())).collect::<Vec<_>>().join("\n"));
                if ui.button(tr("Add the HMI's signals")).clicked() {
                    for (path, access) in &missing {
                        settings.set(path, Some(*access));
                    }
                }
            });
        }
        let access_paths: &[crate::var_access::AccessPath] =
            match view.access.as_ref().map(|(_, a)| a) {
                Some(Ok((paths, _))) => paths,
                _ => &[],
            };
        let merged = crate::var_access::merged(&settings, access_paths);
        let unpublished = match view.access.as_ref().map(|(_, a)| a) {
            Some(Ok((paths, _))) => crate::var_access::merged(&settings, paths).missing(&published),
            _ => settings.missing(&published),
        };
        if !unpublished.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(crate::theme::warning(), crate::i18n::format("MQTT or extensions on the PLC use {} variables that are not here, or not for writing; the build stops until they are.", &[&unpublished.len().to_string()]))
                    .on_hover_text(unpublished.iter().map(|(p, a)| format!("{p} · {}", a.label())).collect::<Vec<_>>().join("\n"));
                if ui.button(tr("Add what MQTT and extensions use")).clicked() {
                    for (path, access) in &unpublished {
                        settings.set(path, Some(*access));
                    }
                }
            });
        }
        if let Some((_, Ok((paths, problems)))) = &view.access {
            if !paths.is_empty() || !problems.is_empty() {
                egui::CollapsingHeader::new(crate::i18n::format("VAR_ACCESS in the program: {}", &[&paths.len().to_string()]))
                    .id_salt("symbol-var-access")
                    .default_open(!problems.is_empty())
                    .show(ui, |ui| {
                        ui.weak(tr("Access paths the program declares with VAR_ACCESS go into the symbol configuration at every build: read only, or read and write with READ_WRITE. The list here is not changed; a path it gives only reading gets writing when the source says READ_WRITE."));
                        for (line, problem) in problems {
                            ui.colored_label(crate::theme::error(), crate::i18n::format("Line {}: {}", &[&line.to_string(), problem]));
                        }
                        egui::Grid::new("symbol-var-access-rows").num_columns(5).striped(true).show(ui, |ui| {
                            for path in paths {
                                ui.label(&path.name);
                                ui.monospace(&path.path).on_hover_text(&path.written);
                                ui.weak(&path.datatype);
                                ui.label(path.access.label());
                                let built = variables.is_empty() || variables.iter().any(|(p, _)| {
                                    p.eq_ignore_ascii_case(&path.path)
                                        || p.to_ascii_uppercase().starts_with(&format!("{}.", path.path.to_ascii_uppercase()))
                                        || p.to_ascii_uppercase().starts_with(&format!("{}[", path.path.to_ascii_uppercase()))
                                });
                                if !built {
                                    ui.colored_label(crate::theme::warning(), tr("Not in the last build"));
                                } else if settings.access(&path.path).is_some_and(|a| a >= path.access) {
                                    ui.weak(tr("Already in the list"));
                                } else {
                                    ui.weak(tr("Added at the build"));
                                }
                                ui.end_row();
                            }
                        });
                    });
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Filter"));
            ui.add(
                crate::theme::field(&mut view.filter)
                    .desired_width(212.)
                    .hint_text(crate::theme::hint(tr("Path or type"))),
            );
            ui.checkbox(&mut view.only_listed, tr("Only listed"));
            ui.separator();
            ui.label(crate::i18n::format(
                "{} listed",
                &[&settings.symbols.len().to_string()],
            ));
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(
                crate::theme::field(&mut view.new_path)
                    .desired_width(352.)
                    .hint_text(crate::theme::hint(tr("A path, for example MAININSTANCE.PUMP"))),
            );
            let problem = path_problem(&view.new_path);
            if ui
                .add_enabled(problem.is_none(), egui::Button::new(tr("Add")))
                .on_disabled_hover_text(problem.unwrap_or_default())
                .clicked()
            {
                settings.set(&view.new_path, Some(Access::Read));
                view.new_path.clear();
            }
        });
        ui.separator();
        let filter = view.filter.trim().to_ascii_uppercase();
        let shown = |path: &str, kind: &str| {
            filter.is_empty()
                || path.to_ascii_uppercase().contains(&filter)
                || kind.to_ascii_uppercase().contains(&filter)
        };
        // The build's variables, then listed paths the build does not have.
        let mut rows: Vec<(String, String, bool)> = variables
            .iter()
            .filter(|(p, k)| shown(p, k))
            .map(|(p, k)| (p.clone(), k.clone(), true))
            .collect();
        for entry in &settings.symbols {
            let path = entry.path.trim();
            if shown(path, "") && !variables.iter().any(|(p, _)| p.eq_ignore_ascii_case(path)) {
                rows.push((path.to_owned(), String::new(), false));
            }
        }
        if view.only_listed {
            rows.retain(|(path, _, _)| settings.access(path).is_some());
        }
        let mut build = false;
        if variables.is_empty() {
            if rows.is_empty() {
                build = crate::page::empty(
                    ui,
                    crate::icons::Icon::Symbols,
                    tr("No variables to show yet"),
                    tr("Build the program to choose from its variables."),
                    Some(tr("Build")),
                );
            } else {
                ui.weak(tr("Build the program to choose from its variables."));
            }
        }
        let height = ui.text_style_height(&egui::TextStyle::Body) + 8.;
        egui::ScrollArea::vertical().id_salt("symbol-configuration").show_rows(ui, height, rows.len(), |ui, range| {
            egui::Grid::new("symbol-rows").num_columns(4).striped(true).show(ui, |ui| {
                for (path, kind, built) in &rows[range] {
                    let own = settings.symbols.iter().find(|e| e.path.trim().eq_ignore_ascii_case(path)).map(|e| e.access);
                    let covering = settings.covering(path).map(|e| e.path.clone());
                    let mut listed = own.is_some();
                    if ui.checkbox(&mut listed, "").changed() {
                        settings.set(path, listed.then_some(Access::Read));
                    }
                    if *built {
                        ui.monospace(path);
                    } else {
                        ui.colored_label(crate::theme::warning(), egui::RichText::new(path).monospace()).on_hover_text(tr("Not in the last build: a structure or instance covers its members; otherwise check the name."));
                    }
                    ui.weak(kind);
                    match own {
                        Some(mut access) => {
                            egui::ComboBox::from_id_salt(("symbol-access", path)).selected_text(access.label()).show_ui(ui, |ui| {
                                for choice in [Access::Read, Access::ReadWrite] {
                                    ui.selectable_value(&mut access, choice, choice.label());
                                }
                            });
                            if Some(access) != own {
                                settings.set(path, Some(access));
                            }
                        }
                        None => match (covering, merged.access(path)) {
                            (Some(parent), _) => {
                                ui.weak(crate::i18n::format("through {}", &[&parent]));
                            }
                            (None, Some(access)) => {
                                ui.weak(crate::i18n::format("VAR_ACCESS · {}", &[access.label()]));
                            }
                            (None, None) => {
                                ui.label("");
                            }
                        },
                    }
                    ui.end_row();
                }
            });
        });
        if self.instances[index].runtime.symbols.as_ref() != Some(&settings) {
            self.instances[index].runtime.symbols = Some(settings);
        }
        self.symbol_view = view;
        if build {
            self.build_active_program();
            self.message_tab = 1;
            self.show_messages = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_instance_covers_its_members_and_the_file_is_what_the_runtime_reads() {
        let mut settings = Settings::default();
        settings.set("MAININSTANCE.PUMP", Some(Access::Read));
        settings.set("MainInstance.Pump.Setpoint", Some(Access::ReadWrite));
        settings.set("G.VALUES", Some(Access::Read));
        assert_eq!(settings.access("maininstance.pump.run"), Some(Access::Read));
        assert_eq!(
            settings.access("MAININSTANCE.PUMP.SETPOINT"),
            Some(Access::ReadWrite)
        );
        assert_eq!(settings.access("G.VALUES[2]"), Some(Access::Read));
        assert_eq!(settings.access("MAININSTANCE.PUMPS"), None);
        // Setting again replaces, whatever the case; none takes it out.
        settings.set("g.values", Some(Access::ReadWrite));
        assert_eq!(settings.symbols.len(), 3);
        settings.set("G.Values", None);
        assert_eq!(settings.symbols.len(), 2);
        let file: serde_json::Value = serde_json::from_str(&settings.file().unwrap()).unwrap();
        assert_eq!(file["format"], 1);
        assert_eq!(file["symbols"][0]["path"], "MAININSTANCE.PUMP");
        assert_eq!(file["symbols"][1]["access"], "read_write");
        settings.symbols.push(Entry {
            path: "a b".into(),
            access: Access::Read,
        });
        assert!(settings.file().is_err());
    }

    #[test]
    fn what_the_hmi_needs_and_what_is_missing() {
        let mut settings = Settings::default();
        settings.set("MAIN.LEVEL", Some(Access::Read));
        settings.set("MAIN.SETPOINT", Some(Access::Read));
        let needs = vec![
            ("MAIN.LEVEL".to_owned(), Access::Read),
            ("MAIN.SETPOINT".to_owned(), Access::ReadWrite),
            ("MAIN.ALARM".to_owned(), Access::Read),
        ];
        assert_eq!(
            settings.missing(&needs),
            vec![
                ("MAIN.SETPOINT".to_owned(), Access::ReadWrite),
                ("MAIN.ALARM".to_owned(), Access::Read)
            ]
        );
        for (path, access) in settings.missing(&needs) {
            settings.set(&path, Some(access));
        }
        assert!(settings.missing(&needs).is_empty());
        assert!(supported("procerion-runtime 0.42.0") && supported("v0.43.1"));
        assert!(!supported("procerion-runtime 0.41.0"));
    }

    #[test]
    fn the_project_keeps_it_with_the_plc_as_toml() {
        #[derive(Serialize, Deserialize)]
        struct Holder {
            symbols: Option<Settings>,
        }
        let mut settings = Settings::default();
        settings.set("MAIN.LEVEL", Some(Access::ReadWrite));
        let text = toml::to_string(&Holder {
            symbols: Some(settings.clone()),
        })
        .unwrap();
        let back: Holder = toml::from_str(&text).unwrap();
        assert_eq!(back.symbols, Some(settings));
        // An empty configuration is still one: the gateway sees nothing.
        let text = toml::to_string(&Holder {
            symbols: Some(Settings::default()),
        })
        .unwrap();
        assert_eq!(
            toml::from_str::<Holder>(&text).unwrap().symbols,
            Some(Settings::default())
        );
    }

    #[test]
    fn the_build_takes_the_file_only_when_the_hmi_on_the_plc_has_its_signals() {
        use plc_studio::visu_design::{Design, Input, Kind, Preset, Widget};
        let mut panel = crate::runtime::RuntimePanel::default();
        let mut settings = Settings::default();
        settings.set("MAIN.LEVEL", Some(Access::Read));
        panel.symbols = Some(settings);
        // Not for another runtime's package.
        assert_eq!(panel.symbols_file_for_test(""), Ok(None));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
        let catalog = plc_catalog::RuntimeCatalog::discover(&root);
        panel.select(
            catalog
                .packages
                .iter()
                .find(|p| p.id == "org.procerion.runtime")
                .unwrap()
                .clone(),
        );
        let (name, text) = panel.symbols_file_for_test("").unwrap().unwrap();
        assert_eq!(name, FILE);
        assert!(text.contains("MAIN.LEVEL"));
        // The HMI on the PLC shows Main.Level and writes Main.Setpoint from an input.
        let mut design = Design::default();
        for (binding, input) in [("Main.Level", false), ("Main.Setpoint", true)] {
            let mut numeric = Widget::new(Preset::builtin(Kind::Numeric), 0, design.canvas);
            numeric.preset.binding = binding.into();
            numeric.preset.input = input.then(Input::default);
            design.widgets.push(numeric);
        }
        panel.plc_hmi = Some(crate::plc_hmi::Settings {
            port: 8790,
            writes: true,
        });
        panel.plc_hmi_hmis = Ok(vec![plc_studio::visu_project::Hmi {
            id: "visu".into(),
            name: "Visu".into(),
            design,
        }]);
        let error = panel.symbols_file_for_test("").unwrap_err();
        assert!(error.contains("MAIN.SETPOINT"), "{error}");
        panel
            .symbols
            .as_mut()
            .unwrap()
            .set("Main.Setpoint", Some(Access::Read));
        assert!(
            panel.symbols_file_for_test("").is_err(),
            "a written signal needs read and write"
        );
        panel
            .symbols
            .as_mut()
            .unwrap()
            .set("Main.Setpoint", Some(Access::ReadWrite));
        assert!(panel.symbols_file_for_test("").unwrap().is_some());
        // Without writes on the PLC, reading is enough.
        panel.plc_hmi = Some(crate::plc_hmi::Settings {
            port: 8790,
            writes: false,
        });
        panel
            .symbols
            .as_mut()
            .unwrap()
            .set("Main.Setpoint", Some(Access::Read));
        assert!(panel.symbols_file_for_test("").unwrap().is_some());
        // VAR_ACCESS in the source goes into the file, and one that cannot be read stops the build.
        let source =
            "VAR_ACCESS Set : Config0.Res0.MainInstance.Setpoint : REAL READ_WRITE; END_VAR";
        let (_, text) = panel.symbols_file_for_test(source).unwrap().unwrap();
        let file: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(
            file.access("MAININSTANCE.SETPOINT"),
            Some(Access::ReadWrite)
        );
        assert_eq!(
            panel
                .symbols
                .as_ref()
                .unwrap()
                .access("MainInstance.Setpoint"),
            None,
            "the project's own list stays as it is"
        );
        let error = panel
            .symbols_file_for_test("VAR_ACCESS Set MainInstance.X : INT; END_VAR")
            .unwrap_err();
        assert!(error.contains("VAR_ACCESS"), "{error}");
        // A connected runtime before v0.42.0 cannot take it, and the build says so.
        let old: plc_runtime_client::Snapshot = serde_json::from_value(serde_json::json!({
            "version": "procerion-runtime 0.41.0", "state": "RUNNING", "test_server": false,
            "capabilities": {"status": true, "start_stop": true, "deploy": true, "debug": false},
        }))
        .unwrap();
        panel.snapshot = Some(old);
        assert!(panel
            .symbols_file_for_test("")
            .unwrap_err()
            .contains("v0.42.0"));
    }

    /// Studio 0.999.278: what MQTT publishes must be in the symbol configuration, and a
    /// structure or instance that is listed covers it.
    #[test]
    fn the_build_stops_until_the_configuration_gives_out_what_mqtt_publishes() {
        let mut panel = crate::runtime::RuntimePanel::default();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
        let catalog = plc_catalog::RuntimeCatalog::discover(&root);
        panel.select(
            catalog
                .packages
                .iter()
                .find(|p| p.id == "org.procerion.runtime")
                .unwrap()
                .clone(),
        );
        let mut broker = crate::data_sources::Broker::new("Out");
        broker.url = "mqtt://broker.local".into();
        broker.publish = serde_json::from_value(serde_json::json!([
            {"topic": "plant/level", "path": "Level", "type": "REAL"},
            {"topic": "plant/pump", "path": "Pump", "type": "BOOL"},
        ]))
        .unwrap();
        panel.data_sources = Some(crate::data_sources::Settings {
            brokers: vec![broker],
            ..Default::default()
        });
        let instance = panel.task.instance.to_ascii_uppercase();
        assert_eq!(
            panel.mqtt_publish_needs(),
            [
                (format!("{instance}.LEVEL"), Access::Read),
                (format!("{instance}.PUMP"), Access::Read)
            ]
        );
        // Without a symbol configuration nothing is limited.
        assert_eq!(panel.symbols_file_for_test(""), Ok(None));
        let mut settings = Settings::default();
        settings.set(&format!("{instance}.Level"), Some(Access::Read));
        panel.symbols = Some(settings);
        let error = panel.symbols_file_for_test("").unwrap_err();
        assert!(
            error.contains(&format!("{instance}.PUMP")) && !error.contains(".LEVEL"),
            "{error}"
        );
        // The instance listed covers its members.
        panel
            .symbols
            .as_mut()
            .unwrap()
            .set(&instance, Some(Access::Read));
        assert!(panel.symbols_file_for_test("").unwrap().is_some());
    }

    /// Studio 0.999.318: what an extension writes must be given out for writing, and the editor
    /// knows it from the last build when no setup tool has been open since the project opened.
    #[test]
    fn what_an_extension_writes_needs_read_and_write_after_the_build_too() {
        let mut panel = crate::runtime::RuntimePanel::default();
        let mut item = crate::extension_setup::Use::new("org.procerion.ocpp");
        item.service = None;
        panel.extensions = vec![item];
        assert!(panel.mqtt_publish_needs().is_empty());
        let service: plc_runtime_client::extensions::ServiceUse = serde_json::from_value(serde_json::json!({
            "id": "org.procerion.ocpp", "version": "0.1.0",
            "reads": ["MAIN_1.EV1_LIMITA"], "writes": ["MAIN_1.EV1_ONLINE"]
        }))
        .unwrap();
        panel.built_services.borrow_mut().insert("org.procerion.ocpp".into(), service);
        assert_eq!(
            panel.mqtt_publish_needs(),
            [("MAIN_1.EV1_LIMITA".into(), Access::Read), ("MAIN_1.EV1_ONLINE".into(), Access::ReadWrite)]
        );
        let mut settings = Settings::default();
        settings.set("MAIN_1.EV1_LIMITA", Some(Access::Read));
        settings.set("MAIN_1.EV1_ONLINE", Some(Access::Read));
        assert_eq!(
            settings.missing(&panel.mqtt_publish_needs()),
            [("MAIN_1.EV1_ONLINE".into(), Access::ReadWrite)]
        );
    }
}
