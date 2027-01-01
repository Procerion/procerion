use super::icons::{self, Icon};
use eframe::egui;
use plc_catalog::{AvailableModel, ModelSupport};

#[derive(Default)]
pub struct DevicePicker {
    pub open: bool,
    search: String,
    vendor: String,
    selected: Option<String>,
    name: String,
    grouped: bool,
    custom_name: bool,
}
pub struct DeviceSelection {
    pub name: String,
    pub entry: AvailableModel,
}
pub struct ProjectDevice {
    pub remote_io: Vec<crate::io_topology::Coupler>,
    /// The controller's own K-bus modules (device view, schema 15).
    pub local_io: Option<crate::device_view::LocalRack>,
    /// What the last import of an electrical design became here (Studio 0.999.349).
    pub design: Option<crate::electrical_plan::Link>,
    pub main: String,
    pub main_editor: super::editor::StEditor,
    pub id: u64,
    pub name: String,
    pub entry: AvailableModel,
    pub runtime: super::runtime::RuntimePanel,
}
impl ProjectDevice {
    pub fn new(id: u64, selection: DeviceSelection) -> Self {
        let mut runtime = super::runtime::RuntimePanel::default();
        runtime.select_model(&selection.entry);
        runtime.set_profile_name(&selection.name);
        Self {
            remote_io: Vec::new(),
            local_io: None,
            design: None,
            main: String::new(),
            main_editor: super::editor::StEditor::default(),
            id,
            name: selection.name,
            entry: selection.entry,
            runtime,
        }
    }
}
pub fn valid_name(name: &str, existing: &[String]) -> Result<(), &'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Err(crate::i18n::tr("Gi enheten et navn."));
    }
    if !name
        .bytes()
        .enumerate()
        .all(|(i, c)| c == b'_' || c.is_ascii_alphabetic() || (i > 0 && c.is_ascii_digit()))
    {
        return Err(
            crate::i18n::tr("Bruk bokstaver A–Z, tall og understrek; start med en bokstav eller understrek."),
        );
    }
    if existing.iter().any(|old| old.eq_ignore_ascii_case(name)) {
        return Err(crate::i18n::tr("Navnet finnes allerede i prosjektet."));
    }
    Ok(())
}
pub fn suggested_name(model: &AvailableModel, existing: &[String]) -> String {
    let mut base: String = model
        .model
        .id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if base.is_empty() || base.as_bytes()[0].is_ascii_digit() {
        base.insert_str(0, "Device_");
    }
    for n in 1.. {
        let name = format!("{base}_{n}");
        if valid_name(&name, existing).is_ok() {
            return name;
        }
    }
    unreachable!()
}
/// The Procerion runtime among the installed models.
pub fn procerion(models: &[AvailableModel]) -> Option<&AvailableModel> {
    models
        .iter()
        .find(|m| m.package.id == "org.procerion.runtime" && !m.model.editor.development_only)
}
fn support(entry: &AvailableModel) -> &'static str {
    if entry.package.id == "org.procerion.runtime" {
        return crate::i18n::tr("Builds, uploads, simulates on this PC and shows values");
    }
    match entry.model.support {
        ModelSupport::ControlAdapter => crate::i18n::tr("Kontrolladapter · runtime ikke verifisert"),
        ModelSupport::ApiTested => crate::i18n::tr("API-test verifisert · ingen ST-kjøring"),
        ModelSupport::EngineeringIntegration => crate::i18n::tr("Engineering integration · program build/deploy not supported"),
    }
}
/// The widths of the model list's columns.
const ICON_CELL: f32 = 24.0;
const MODEL_CELL: f32 = 290.0;
const VENDOR_CELL: f32 = 190.0;

/// A left-aligned cell of the model list, exactly `width` wide.
fn cell(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(egui::vec2(width, 24.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_width(width);
        ui.set_max_width(width);
        add(ui);
    });
}

impl DevicePicker {
    /// Opens the dialog with the Procerion runtime chosen, which is what most projects are for.
    pub fn begin(&mut self, models: &[AvailableModel], existing: &[String]) {
        self.open = true;
        self.grouped = true;
        self.selected = None;
        self.search.clear();
        self.vendor.clear();
        self.name.clear();
        self.custom_name = false;
        if let Some(model) = procerion(models) {
            self.selected = Some(model.key());
            self.name = suggested_name(model, existing);
        }
    }
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        models: &[AvailableModel],
        existing: &[String],
        project: &str,
    ) -> Option<DeviceSelection> {
        if !self.open {
            return None;
        }
        let mut open = self.open;
        let mut result = None;
        let mut close = false;
        egui::Window::new(crate::i18n::tr("Legg til enhet"))
            .id(egui::Id::unique("add-device-dialog")).open(&mut open)
            .collapsible(false).default_width(960.0).min_width(650.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Navn"));
                    if ui.add(crate::theme::field(&mut self.name).hint_text(crate::theme::hint(crate::i18n::tr("Velg en modell eller skriv et enhetsnavn"))).desired_width(f32::INFINITY)).changed() { self.custom_name = true; }
                });
                ui.horizontal(|ui| { icons::icon(ui,Icon::Plus); ui.label(crate::i18n::format("Legg til under {}", &[project])); });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.add(crate::theme::field(&mut self.search).hint_text(crate::theme::hint(crate::i18n::tr("Søk etter modell, navn eller leverandør …"))).desired_width(392.0));
                    ui.label(crate::i18n::tr("Leverandør"));
                    let vendors: std::collections::BTreeSet<_> = models.iter().map(|m| m.model.vendor.as_str()).collect();
                    egui::ComboBox::from_id_salt("model-vendor").selected_text(if self.vendor.is_empty() { crate::i18n::tr("Alle leverandører") } else { &self.vendor }).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.vendor,String::new(),crate::i18n::tr("Alle leverandører"));
                        for vendor in vendors { ui.selectable_value(&mut self.vendor,vendor.to_owned(),vendor); }
                    });
                });
                let visible: Vec<_> = models.iter().filter(|m| m.matches(&self.search, (!self.vendor.is_empty()).then_some(self.vendor.as_str()))).collect();
                if !visible.iter().any(|m| Some(m.key()) == self.selected) { self.selected = None; }
                ui.add_space(6.0);
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    // Left-aligned cells as wide as the rows' (0.999.276: centred, the columns
                    // did not line up and a long supplier ran into the version).
                    ui.horizontal(|ui| {
                        let indent = if self.grouped { ui.spacing().indent } else { 0.0 } + ICON_CELL + ui.spacing().item_spacing.x;
                        ui.add_space(indent);
                        cell(ui, MODEL_CELL, |ui| { crate::theme::column(ui, crate::i18n::tr("Modell")); });
                        cell(ui, VENDOR_CELL, |ui| { crate::theme::column(ui, crate::i18n::tr("Leverandør")); });
                        crate::theme::column(ui, crate::i18n::tr("Versjon / støtte"));
                    }); ui.separator();
                    egui::ScrollArea::vertical().id_salt("device-model-list").max_height(270.0).min_scrolled_height(180.0).show(ui, |ui| {
                        if self.grouped {
                            let categories: std::collections::BTreeSet<_> = visible.iter().map(|m| m.model.category_in(crate::i18n::code())).collect();
                            for category in categories {
                                egui::CollapsingHeader::new(category).default_open(true).show(ui, |ui| {
                                    for model in visible.iter().filter(|m| m.model.category_in(crate::i18n::code()) == category) { self.row(ui,model,existing); }
                                });
                            }
                        } else { for model in &visible { self.row(ui,model,existing); } }
                        if visible.is_empty() { ui.label(crate::i18n::tr("Ingen modeller samsvarer med søket. Installer en pakke eller endre filteret.")); }
                    });
                });
                ui.checkbox(&mut self.grouped,crate::i18n::tr("Grupper etter kategori"));
                let selected = visible.iter().find(|m| Some(m.key()) == self.selected).copied();
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_min_width(ui.available_width()); ui.set_min_height(100.0);
                    if let Some(model) = selected {
                        ui.strong(model.model.name_in(crate::i18n::code())); ui.label(model.model.description_in(crate::i18n::code()));
                        crate::theme::note(ui, crate::i18n::format("{} · {} · pakke {} @ {}", &[&model.model.vendor.to_string(), &model.model.version.to_string(), &model.package.id.to_string(), &model.package.version.to_string()]));
                        crate::theme::note(ui, support(model));
                        if let Err(error) = model.package.executable() { ui.colored_label(ui.visuals().warn_fg_color,crate::i18n::format("Kan legges til offline. {}", &[&error.to_string()])); }
                    } else { ui.label(crate::i18n::tr("Velg en modell fra listen for å se detaljer.")); }
                });
                let validation = valid_name(&self.name, existing);
                if selected.is_some() { if let Err(error) = validation { ui.colored_label(ui.visuals().warn_fg_color,error); } }
                crate::theme::note(ui, crate::i18n::tr("Å legge til en enhet starter ingen adapter eller runtime. Enheten lagres i prosjektfila når du lagrer prosjektet."));
                crate::page::dialog_buttons(ui, |ui| {
                    if crate::page::primary(ui, selected.is_some() && validation.is_ok(), crate::i18n::tr("Legg til enhet")).clicked() {
                        result = Some(DeviceSelection { name:self.name.trim().into(),entry:selected.unwrap().clone() }); close = true;
                    }
                    if ui.button(crate::i18n::tr("Lukk")).clicked() { close = true; }
                });
            });
        self.open = open && !close;
        result
    }
    fn row(&mut self, ui: &mut egui::Ui, model: &AvailableModel, existing: &[String]) {
        ui.horizontal(|ui| {
            cell(ui, ICON_CELL, |ui| icons::icon(ui, Icon::Device));
            let mut clicked = false;
            cell(ui, MODEL_CELL, |ui| {
                clicked = ui
                    .add(egui::Button::selectable(
                        self.selected.as_deref() == Some(&model.key()),
                        model.model.name_in(crate::i18n::code()),
                    ))
                    .clicked();
            });
            if clicked {
                self.selected = Some(model.key());
                if !self.custom_name {
                    self.name = suggested_name(model, existing);
                }
            }
            cell(ui, VENDOR_CELL, |ui| {
                ui.add(egui::Label::new(&model.model.vendor).truncate());
            });
            ui.label(&model.model.version).on_hover_text(support(model));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn device_names_are_unique_case_insensitive_and_valid() {
        let existing = vec!["OpenPLC_1".into()];
        assert!(valid_name("openplc_1", &existing).is_err());
        assert!(valid_name("", &existing).is_err());
        assert!(valid_name("1PLC", &existing).is_err());
        assert!(valid_name("OpenPLC_2", &existing).is_ok());
    }
}

/// The editor languages and IEC objects a profile declares, on one line.
pub fn editor_capability_text(model: &plc_catalog::DeviceModel) -> String {
    let editor = &model.editor;
    let mut parts = Vec::new();
    if editor.languages.is_empty() {
        parts.push(crate::i18n::tr("No editor languages declared by this profile.").to_string());
    } else {
        parts.push(crate::i18n::format("Editor languages: {}", &[&editor.languages.join(", ").to_uppercase()]));
    }
    if !editor.objects.is_empty() {
        parts.push(crate::i18n::format("IEC objects: {}", &[&editor.objects.join(", ").to_uppercase()]));
    }
    parts.join(" · ")
}

pub fn editor_capabilities(ui: &mut eframe::egui::Ui, model: &plc_catalog::DeviceModel) {
    let editor = &model.editor;
    if editor.languages.is_empty() {
        crate::theme::note(ui, crate::i18n::tr("No editor languages declared by this profile."));
    } else {
        crate::theme::note(ui, crate::i18n::format("Editor languages: {}", &[&editor.languages.join(", ").to_uppercase()]));
    }
    if !editor.objects.is_empty() {
        crate::theme::note(ui, crate::i18n::format("IEC objects: {}", &[&editor.objects.join(", ").to_uppercase()]));
    }
    if editor.development_only {
        ui.colored_label(crate::theme::warning(), crate::i18n::tr("Development profile"));
    }
}
