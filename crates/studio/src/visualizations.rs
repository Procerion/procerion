//! Named HMI visualizations of a project (schema 11): for example a technician panel in the
//! plant room, a central panel in the reception and one panel per climate zone. Each has its
//! own Visu design and a stable id that the HMI gateway will use to serve it.
use crate::icons::Icon;
use crate::{Studio, Tab};
use eframe::egui;
use plc_studio::visu_design::{Canvas, Design};
pub use plc_studio::visu_project::*;
use plc_studio::visu_template;
use std::collections::{BTreeMap, BTreeSet};

/// Moves the single design of a schema 10 project into the list of visualizations.
pub fn migrate(info: &mut crate::project_info::Information) {
    if let Some(design) = info.visu.take() {
        info.visualizations.insert(
            0,
            Visualization {
                id: LEGACY_ID.into(),
                name: LEGACY_NAME.into(),
                instances: Vec::new(),
                design,
            },
        );
    }
}

/// Open visualization dialogs.
#[derive(Default)]
pub struct Dialogs {
    create: Option<Create>,
    rename: Option<(usize, String)>,
    remove: Option<usize>,
    instances: Option<usize>,
    parameter_draft: String,
    instance_message: String,
}

struct Create {
    name: String,
    canvas: Canvas,
    /// The visualization that is duplicated, if any.
    copy_of: Option<usize>,
}

impl Studio {
    pub(super) fn visualization_list(&self) -> &[Visualization] {
        self.project_info
            .as_ref()
            .map_or(&[], |info| info.visualizations.as_slice())
    }

    fn visualizations_changed(&mut self) {
        self.project_dirty = true;
        self.dirty_checked = None;
    }

    /// Adds a visualization, opens it and returns its index.
    pub(super) fn add_visualization(&mut self, name: &str, design: Design) -> usize {
        if self.project_info.is_none() {
            self.project_info = Some(crate::project_info::Information::new(self.project_name()));
        }
        let info = self.project_info.as_mut().unwrap();
        let id = unique_id(&info.visualizations, name);
        info.visualizations.push(Visualization {
            id,
            name: name.trim().to_owned(),
            instances: Vec::new(),
            design,
        });
        let index = info.visualizations.len() - 1;
        self.visualizations_changed();
        self.open(Tab::Visu(index));
        index
    }

    pub(super) fn remove_visualization(&mut self, index: usize) {
        let Some(info) = self.project_info.as_mut() else {
            return;
        };
        if index >= info.visualizations.len() {
            return;
        }
        let removed = info.visualizations.remove(index);
        self.visu_designers.remove(&removed.id);
        let remap = |tab| match tab {
            Tab::Visu(i) if i == index => None,
            Tab::Visu(i) if i > index => Some(Tab::Visu(i - 1)),
            tab => Some(tab),
        };
        self.active = remap(self.active).unwrap_or(Tab::Main);
        self.tabs = self.tabs.iter().copied().filter_map(remap).collect();
        if !self.tabs.contains(&self.active) {
            self.tabs.push(self.active);
        }
        self.visualizations_changed();
    }

    /// The «Visualiseringer» node of the project tree.
    pub(super) fn visualization_tree(&mut self, ui: &mut egui::Ui) {
        let tr = crate::i18n::tr;
        let count = self.visualization_list().len();
        let title = format!("{} ({count})", tr("Visualiseringer"));
        crate::tree_view::branch(
            ui,
            "visualizations",
            true,
            true,
            crate::tree_view::Row::new(Icon::Catalog, &title),
            |ui| {
                for index in 0..count {
                    let (id, name, instances) = {
                        let visualization = &self.visualization_list()[index];
                        (
                            visualization.id.clone(),
                            visualization.name.clone(),
                            visualization.instances.len(),
                        )
                    };
                    let selected = self.active == Tab::Visu(index);
                    let label = if instances > 0 {
                        format!("{name} ({} · {instances})", tr("mal"))
                    } else {
                        name.clone()
                    };
                    let response = crate::icon_tree_row(ui, Icon::Catalog, &label, selected)
                        .on_hover_text(format!("{}: {id}", tr("HMI-id")));
                    if response.clicked() {
                        self.open(Tab::Visu(index));
                    }
                    procerion_ui::menu::context(&response, |ui| {
                        if ui.button(tr("Gi nytt navn …")).clicked() {
                            self.visu_dialogs.rename = Some((index, name.clone()));
                            procerion_ui::menu::close(ui);
                        }
                        if ui.button(tr("Instanser …")).clicked() {
                            self.visu_dialogs.instances = Some(index);
                            procerion_ui::menu::close(ui);
                        }
                        if ui
                            .add_enabled(
                                count < MAX_VISUALIZATIONS,
                                egui::Button::new(tr("Dupliser …")),
                            )
                            .clicked()
                        {
                            self.visu_dialogs.create = Some(Create {
                                name: format!("{name} {}", tr("kopi")),
                                canvas: Canvas::default(),
                                copy_of: Some(index),
                            });
                            procerion_ui::menu::close(ui);
                        }
                        ui.separator();
                        if ui.button(tr("Slett …")).clicked() {
                            self.visu_dialogs.remove = Some(index);
                            procerion_ui::menu::close(ui);
                        }
                    });
                }
                ui.add_enabled_ui(count < MAX_VISUALIZATIONS, |ui| {
                    if crate::tree_view::action(ui, tr("Ny visualisering …")).clicked() {
                        self.begin_new_visualization();
                    }
                });
            },
        );
    }

    pub(super) fn begin_new_visualization(&mut self) {
        let number = self.visualization_list().len() + 1;
        self.visu_dialogs.create = Some(Create {
            name: format!("HMI {number}"),
            canvas: Canvas::default(),
            copy_of: None,
        });
    }

    pub(super) fn visualization_dialogs(&mut self, ctx: &egui::Context) {
        let tr = crate::i18n::tr;
        if let Some(mut create) = self.visu_dialogs.create.take() {
            let mut keep = true;
            let mut confirmed = false;
            let title = if create.copy_of.is_some() {
                tr("Dupliser visualisering")
            } else {
                tr("Ny visualisering")
            };
            let id = unique_id(self.visualization_list(), &create.name);
            let mut cancel = false;
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .default_width(380.)
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(ctx.content_rect().center())
                .open(&mut keep)
                .show(ctx, |ui| {
                    ui.label(tr("Navn"));
                    let response = ui.add(
                        crate::theme::field(&mut create.name)
                            .char_limit(MAX_NAME_CHARS)
                            .hint_text(crate::theme::hint(tr("f.eks. Resepsjon eller Sone 1"))),
                    );
                    ui.weak(format!("{}: {id}", tr("HMI-id")));
                    if create.copy_of.is_none() {
                        ui.add_space(4.);
                        ui.label(tr("Skjermformat"));
                        for canvas in Canvas::ALL {
                            ui.radio_value(&mut create.canvas, canvas, tr(canvas.label()));
                        }
                    }
                    let error = name_error(&create.name);
                    if let Some(error) = error {
                        ui.colored_label(crate::theme::error(), tr(error));
                    }
                    let enter = response.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    crate::page::dialog_buttons(ui, |ui| {
                        let create =
                            crate::page::primary(ui, error.is_none(), tr("Opprett")).clicked();
                        confirmed = error.is_none() && (create || enter);
                        cancel = ui.button(tr("Avbryt")).clicked();
                    });
                });
            if confirmed {
                let design = match create.copy_of {
                    Some(index) => self
                        .visualization_list()
                        .get(index)
                        .map(|v| v.design.clone())
                        .unwrap_or_default(),
                    None => {
                        let mut design = Design::default();
                        design.set_canvas(create.canvas);
                        design
                    }
                };
                self.add_visualization(&create.name, design);
            } else if keep && !cancel {
                self.visu_dialogs.create = Some(create);
            }
        }
        if let Some((index, mut name)) = self.visu_dialogs.rename.take() {
            let mut keep = index < self.visualization_list().len();
            let mut confirmed = false;
            let mut cancel = false;
            egui::Window::new(tr("Gi nytt navn"))
                .collapsible(false)
                .resizable(false)
                .default_width(380.)
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(ctx.content_rect().center())
                .open(&mut keep)
                .show(ctx, |ui| {
                    let response =
                        ui.add(crate::theme::field(&mut name).char_limit(MAX_NAME_CHARS));
                    ui.weak(tr(
                        "HMI-id-en endres ikke, så HMI-adressene virker fortsatt.",
                    ));
                    let error = name_error(&name);
                    if let Some(error) = error {
                        ui.colored_label(crate::theme::error(), tr(error));
                    }
                    let enter = response.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    crate::page::dialog_buttons(ui, |ui| {
                        let rename =
                            crate::page::primary(ui, error.is_none(), tr("Gi nytt navn")).clicked();
                        confirmed = error.is_none() && (rename || enter);
                        cancel = ui.button(tr("Avbryt")).clicked();
                    });
                });
            if confirmed {
                if let Some(visualization) = self
                    .project_info
                    .as_mut()
                    .and_then(|info| info.visualizations.get_mut(index))
                {
                    if visualization.name != name.trim() {
                        visualization.name = name.trim().to_owned();
                        self.visualizations_changed();
                    }
                }
            } else if keep && !cancel {
                self.visu_dialogs.rename = Some((index, name));
            }
        }
        if let Some(index) = self.visu_dialogs.remove.take() {
            let Some(name) = self.visualization_list().get(index).map(|v| v.name.clone()) else {
                return;
            };
            let mut keep = true;
            let mut cancelled = false;
            let mut confirmed = false;
            egui::Window::new(tr("Slett visualisering"))
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(ctx.content_rect().center())
                .collapsible(false)
                .resizable(false)
                .open(&mut keep)
                .show(ctx, |ui| {
                    ui.label(format!(
                        "{} «{name}»? {}",
                        tr("Slette"),
                        tr("Designet fjernes fra prosjektet når det lagres.")
                    ));
                    crate::page::dialog_buttons(ui, |ui| {
                        confirmed = crate::page::danger(ui, true, tr("Slett")).clicked();
                        cancelled = ui.button(tr("Avbryt")).clicked();
                    });
                });
            if confirmed {
                self.remove_visualization(index);
            } else if keep && !cancelled {
                self.visu_dialogs.remove = Some(index);
            }
        }
    }

    /// Adds an instance to visualization `index`, continuing the numbering of the last one.
    pub(super) fn add_visualization_instance(&mut self, index: usize) -> Option<usize> {
        let info = self.project_info.as_mut()?;
        let visualization = info.visualizations.get(index)?;
        if visualization.instances.len() >= MAX_INSTANCES {
            return None;
        }
        let (name, values) = match visualization.instances.last() {
            Some(last) => (
                visu_template::next_value(&last.name),
                last.values
                    .iter()
                    .map(|(name, value)| (name.clone(), visu_template::next_value(value)))
                    .collect(),
            ),
            None => (format!("{} 1", visualization.name), BTreeMap::new()),
        };
        let id = unique_id(&info.visualizations, &name);
        let instances = &mut info.visualizations[index].instances;
        instances.push(Instance { id, name, values });
        let added = instances.len() - 1;
        self.visualizations_changed();
        Some(added)
    }

    /// The parameters of a template: those its design uses and those its instances have
    /// values for.
    fn template_parameters(visualization: &Visualization) -> BTreeSet<String> {
        let mut parameters = visu_template::parameters(&visualization.design);
        for instance in &visualization.instances {
            parameters.extend(instance.values.keys().cloned());
        }
        parameters
    }

    /// Instances that cannot be made yet, with the reason.
    pub(super) fn instance_problems(visualization: &Visualization) -> Vec<(String, String)> {
        visualization
            .instances
            .iter()
            .filter_map(|instance| {
                instance
                    .design(&visualization.design)
                    .err()
                    .map(|error| (instance.name.clone(), error))
            })
            .collect()
    }

    /// The bar above the designer of a template: its parameters, instances and problems.
    pub(super) fn template_bar(&mut self, ui: &mut egui::Ui, index: usize) {
        let tr = crate::i18n::tr;
        let Some(visualization) = self.visualization_list().get(index) else {
            return;
        };
        let template = visu_template::is_template(&visualization.design);
        if !template && visualization.instances.is_empty() {
            return;
        }
        let parameters: Vec<String> = Self::template_parameters(visualization)
            .into_iter()
            .map(|name| format!("{{{name}}}"))
            .collect();
        let count = visualization.instances.len();
        let problems = Self::instance_problems(visualization);
        let mut open = false;
        ui.horizontal_wrapped(|ui| {
            ui.strong(tr("Mal"));
            ui.label(parameters.join(", "));
            ui.label(format!("· {count} {}", tr("instanser")));
            open = ui.button(tr("Instanser …")).clicked();
            if count == 0 {
                ui.colored_label(
                    crate::theme::warning(),
                    tr("Legg til instanser for å lage HMI-er av malen."),
                );
            } else if let Some((name, error)) = problems.first() {
                ui.colored_label(crate::theme::error(), format!("{name}: {error}"))
                    .on_hover_text(
                        problems
                            .iter()
                            .map(|(name, error)| format!("{name}: {error}"))
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
            }
        });
        if open {
            self.visu_dialogs.instances = Some(index);
        }
    }

    /// The window that lists the instances of a template and their parameter values.
    pub(super) fn visualization_instances(&mut self, ctx: &egui::Context) {
        let tr = crate::i18n::tr;
        let Some(index) = self.visu_dialogs.instances else {
            return;
        };
        let Some(visualization) = self
            .project_info
            .as_mut()
            .and_then(|info| info.visualizations.get_mut(index))
        else {
            self.visu_dialogs.instances = None;
            return;
        };
        let parameters = Self::template_parameters(visualization);
        let problems = Self::instance_problems(visualization);
        let draft = &mut self.visu_dialogs.parameter_draft;
        let message = &mut self.visu_dialogs.instance_message;
        let mut open = true;
        let mut changed = false;
        let mut add = false;
        let mut remove = None;
        let mut export = None;
        egui::Window::new(format!("{} – {}", tr("Instanser"), visualization.name))
            .id(egui::Id::unique("visu-instances"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(620.)
            .show(ctx, |ui| {
                ui.label(tr(
                    "Skriv {parameter} i signalstier, titler eller radtekster, f.eks. MAININSTANCE.{zone}.TEMP. Hver instans blir et eget HMI med egne verdier og egen HMI-id.",
                ));
                ui.horizontal(|ui| {
                    ui.label(tr("Ny parameter"));
                    ui.add(
                        crate::theme::field(draft)
                            .hint_text(crate::theme::hint("zone"))
                            .desired_width(132.)
                            .char_limit(32),
                    );
                    let name = draft.trim().to_owned();
                    let valid = visu_template::valid_name(&name)
                        && !parameters.contains(&name)
                        && parameters.len() < visu_template::MAX_PARAMETERS
                        && !visualization.instances.is_empty();
                    if ui
                        .add_enabled(valid, egui::Button::new(tr("Legg til parameter")))
                        .on_disabled_hover_text(tr(
                            "Parameteren må starte med en bokstav og bare ha bokstaver, sifre og _. Legg til en instans først.",
                        ))
                        .clicked()
                    {
                        for instance in &mut visualization.instances {
                            instance.values.insert(name.clone(), String::new());
                        }
                        draft.clear();
                        changed = true;
                    }
                });
                ui.separator();
                egui::ScrollArea::both().max_height(360.).show(ui, |ui| {
                    egui::Grid::new("visu-instance-grid")
                        .striped(true)
                        .spacing([8., 4.])
                        .show(ui, |ui| {
                            crate::theme::column(ui, tr("Navn"));
                            crate::theme::column(ui, tr("HMI-id"));
                            for parameter in &parameters {
                                ui.strong(format!("{{{parameter}}}"));
                            }
                            ui.label("");
                            ui.end_row();
                            for (row, instance) in visualization.instances.iter_mut().enumerate() {
                                changed |= ui
                                    .add(
                                        crate::theme::field(&mut instance.name)
                                            .desired_width(152.)
                                            .char_limit(MAX_NAME_CHARS),
                                    )
                                    .changed();
                                ui.weak(&instance.id);
                                for parameter in &parameters {
                                    let mut value =
                                        instance.values.get(parameter).cloned().unwrap_or_default();
                                    let bad = !value.is_empty() && !visu_template::valid_value(&value);
                                    let response = ui.add(
                                        crate::theme::field(&mut value)
                                            .desired_width(122.)
                                            .char_limit(64)
                                            .text_color_opt(
                                                bad.then(crate::theme::error),
                                            ),
                                    );
                                    if response.changed() {
                                        instance.values.insert(parameter.clone(), value);
                                        changed = true;
                                    }
                                }
                                ui.horizontal(|ui| {
                                    if ui
                                        .small_button(tr("Eksporter …"))
                                        .on_hover_text(tr(
                                            "Lagre designet til denne instansen for procerion-hmi-gateway --design.",
                                        ))
                                        .clicked()
                                    {
                                        export = Some(row);
                                    }
                                    if ui.small_button("x").on_hover_text(tr("Fjern")).clicked() {
                                        remove = Some(row);
                                    }
                                });
                                ui.end_row();
                            }
                        });
                });
                add = ui
                    .add_enabled(
                        visualization.instances.len() < MAX_INSTANCES,
                        egui::Button::new(tr("Legg til instans")),
                    )
                    .clicked();
                for (name, error) in &problems {
                    ui.colored_label(crate::theme::error(), format!("{name}: {error}"));
                }
                if !message.is_empty() {
                    ui.label(message.as_str());
                }
            });
        if let Some(row) = remove {
            visualization.instances.remove(row);
            changed = true;
        }
        if let Some(row) = export {
            let instance = &visualization.instances[row];
            match instance.design(&visualization.design) {
                Ok(design) => {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Visu design", &["json"])
                        .set_file_name(format!("{}.visu.json", instance.id))
                        .save_file()
                    {
                        *message = match design
                            .export_json()
                            .and_then(|text| crate::project_backup::write(&path, &text))
                        {
                            Ok(()) => format!("{} {}", tr("Lagret"), path.display()),
                            Err(error) => error,
                        };
                    }
                }
                Err(error) => *message = format!("{}: {error}", instance.name),
            }
        }
        if changed {
            self.visualizations_changed();
        }
        if add {
            self.add_visualization_instance(index);
        }
        if !open {
            self.visu_dialogs.instances = None;
            self.visu_dialogs.instance_message.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(id: &str) -> Visualization {
        Visualization {
            id: id.into(),
            name: id.to_uppercase(),
            instances: Vec::new(),
            design: Design::default(),
        }
    }

    #[test]
    fn a_legacy_design_becomes_the_first_visualization() {
        let mut info = crate::project_info::Information::new("P".into());
        info.visu = Some(Design {
            canvas: Canvas::Wide,
            ..Default::default()
        });
        info.visualizations.push(named("sone-1"));
        migrate(&mut info);
        assert!(info.visu.is_none());
        assert_eq!(info.visualizations[0].id, "visu");
        assert_eq!(info.visualizations[0].design.canvas, Canvas::Wide);
        assert_eq!(info.visualizations[1].id, "sone-1");
    }

    #[test]
    fn template_instances_get_numbered_names_values_and_project_unique_ids() {
        use plc_studio::visu_design::{Kind, Preset, Widget};
        let mut studio = Studio::new();
        let mut zone = Design::default();
        let mut gauge = Preset::builtin(Kind::Gauge);
        gauge.binding = "MAININSTANCE.{zone}.TEMP".into();
        zone.widgets.push(Widget::new(gauge, 0, zone.canvas));
        studio.add_visualization("Sone 1", Design::default());
        let template = studio.add_visualization("Sone", zone);
        assert_eq!(studio.add_visualization_instance(template), Some(0));
        let info = studio.project_info.as_mut().unwrap();
        let first = &mut info.visualizations[template].instances[0];
        assert_eq!(first.id, "sone-1-2", "sone-1 is taken by a visualization");
        first.values.insert("zone".into(), "ZONE1".into());
        studio.add_visualization_instance(template);
        let visualization = &studio.visualization_list()[template];
        let second = &visualization.instances[1];
        assert_eq!(
            (second.name.as_str(), second.id.as_str()),
            ("Sone 2", "sone-2")
        );
        assert_eq!(second.values["zone"], "ZONE2");
        assert_eq!(
            second.design(&visualization.design).unwrap().widgets[0]
                .preset
                .binding,
            "MAININSTANCE.ZONE2.TEMP"
        );
        assert!(Studio::instance_problems(visualization).is_empty());
        assert!(validate(studio.visualization_list()).is_ok());

        let text = studio.project_text().unwrap();
        let path =
            std::env::temp_dir().join(format!("procerion-zones-{}.procerion", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let loaded = studio.prepare_project(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            loaded.unwrap().6.unwrap().visualizations,
            studio.visualization_list()
        );

        let info = studio.project_info.as_mut().unwrap();
        info.visualizations[template].instances[1].values.clear();
        assert_eq!(
            Studio::instance_problems(&info.visualizations[template]).len(),
            1
        );
        info.visualizations[template].instances[1].id = "sone-1".into();
        assert!(
            validate(&info.visualizations).is_err(),
            "ids are unique across visualizations"
        );
    }
}
