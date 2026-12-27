//! Resource selection and creation preview for data-only project templates.
use crate::{
    icons::{self, Icon},
    project_templates::{Choices, Template},
    theme,
};
use eframe::egui::{self, Color32, RichText, Stroke};
use plc_catalog::AvailableModel;

pub fn target_issues(
    template: &Template,
    choices: &Choices,
    models: &[AvailableModel],
) -> Vec<String> {
    template
        .manifest
        .hardware
        .iter()
        .filter(|hardware| choices.hardware.contains(&hardware.id))
        .filter_map(|hardware| {
            match models.iter().find(|model| {
                model.package.id == hardware.package && model.model.id == hardware.model
            }) {
                Some(model) => template.target_error(choices, &hardware.name, &model.model),
                None => Some(format!(
                    "{} requires {} / {}",
                    hardware.name, hardware.package, hardware.model
                )),
            }
        })
        .collect()
}

fn badge(ui: &mut egui::Ui, label: &str, color: Color32) {
    egui::Frame::new()
        .fill(theme::toolbar())
        .corner_radius(3)
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr(label)).small().color(color));
        });
}

fn section(ui: &mut egui::Ui, icon: Icon, label: &str) {
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        icons::icon(ui, icon);
        ui.strong(crate::i18n::tr(label));
    });
    ui.add_space(3.0);
}

pub fn selection(
    ui: &mut egui::Ui,
    template: &Template,
    choices: &mut Choices,
    step: usize,
    models: &[AvailableModel],
) {
    let Some(step) = template.manifest.steps.get(step) else {
        return;
    };
    ui.push_id(&template.manifest.id, |ui| {
        device_selection(ui, template, choices, models, |id| {
            step.hardware.iter().any(|value| value == id)
        });
        if !step.libraries.is_empty() {
            section(ui, Icon::Library, "Software libraries");
        }
        for library in template
            .manifest
            .libraries
            .iter()
            .filter(|library| step.libraries.contains(&library.id))
        {
            let mut selected = choices.libraries.contains(&library.id);
            let language = crate::i18n::code();
            let name = template.manifest.library_name(library, language);
            ui.push_id(&library.id, |ui| {
                resource_frame(selected).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        if library.required {
                            ui.add_enabled(false, egui::Checkbox::without_text(&mut selected));
                            ui.strong(name);
                        } else {
                            ui.checkbox(&mut selected, RichText::new(name).strong());
                        }
                        badge(ui, &library.version, theme::muted());
                        badge(
                            ui,
                            if library.required {
                                "Required"
                            } else {
                                "Optional"
                            },
                            theme::muted(),
                        );
                    });
                    ui.label(template.manifest.library_description(library, language));
                    ui.horizontal_wrapped(|ui| {
                        for source in &library.sources {
                            badge(ui, &source.name, crate::theme::muted());
                        }
                    });
                });
            });
            if selected {
                choices.libraries.insert(library.id.clone());
            } else {
                choices.libraries.remove(&library.id);
            }
            ui.add_space(5.0);
        }
    });
}

pub fn device_selection(
    ui: &mut egui::Ui,
    template: &Template,
    choices: &mut Choices,
    models: &[AvailableModel],
    includes: impl Fn(&str) -> bool,
) {
    if template
        .manifest
        .hardware
        .iter()
        .any(|hardware| includes(&hardware.id))
    {
        section(ui, Icon::Device, "Device profiles");
    }
    for hardware in template
        .manifest
        .hardware
        .iter()
        .filter(|hardware| includes(&hardware.id))
    {
        let installed = models
            .iter()
            .find(|model| model.package.id == hardware.package && model.model.id == hardware.model);
        let mut selected = choices.hardware.contains(&hardware.id);
        let language = crate::i18n::code();
        let name = template.manifest.hardware_name(hardware, language);
        let approach = template.manifest.hardware_approach(hardware, language);
        let limitations = template.manifest.hardware_limitations(hardware, language);
        ui.push_id(&hardware.id, |ui| {
            resource_frame(selected).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    if hardware.required {
                        ui.add_enabled(false, egui::Checkbox::without_text(&mut selected));
                        ui.strong(name);
                    } else {
                        ui.checkbox(&mut selected, RichText::new(name).strong());
                    }
                    if hardware.required {
                        badge(ui, "Required", theme::muted());
                    }
                    badge(
                        ui,
                        if installed.is_some() {
                            "Installed"
                        } else {
                            "Not installed"
                        },
                        if installed.is_some() {
                            crate::theme::accent()
                        } else {
                            crate::theme::warning()
                        },
                    );
                });
                if let Some(model) = installed {
                    ui.label(&model.model.name);
                    crate::add_device::editor_capabilities(ui, &model.model);
                }
                if !approach.is_empty() {
                    ui.label(approach);
                }
                if !limitations.is_empty() {
                    ui.colored_label(theme::warning(), limitations);
                }
                crate::theme::note(ui, format!("{} / {}", hardware.package, hardware.model));
                if selected && installed.is_none() {
                    ui.colored_label(
                        crate::theme::warning(),
                        if hardware.required {
                            crate::i18n::tr("Install the required package before creating this project.")
                        } else {
                            crate::i18n::tr("Install this profile, or deselect it to continue without this device.")
                        },
                    );
                }
            });
        });
        if selected {
            choices.hardware.insert(hardware.id.clone());
        } else {
            choices.hardware.remove(&hardware.id);
        }
        ui.add_space(5.0);
    }
}

fn resource_frame(selected: bool) -> egui::Frame {
    egui::Frame::new()
        .fill(theme::editor())
        .stroke(Stroke::new(
            1.0_f32,
            if selected {
                theme::accent()
            } else {
                theme::border()
            },
        ))
        .corner_radius(5)
        .inner_margin(10)
}

pub fn summary(ui: &mut egui::Ui, template: &Template, choices: &Choices) {
    if template.manifest.project.is_some() {
        section(ui, Icon::Project, "Project overview");
        ui.horizontal_wrapped(|ui| badge(ui, crate::i18n::tr("Complete project"), theme::muted()));
        for line in template.manifest.highlights_in(crate::i18n::code()) {
            ui.label(format!("• {line}"));
        }
        return;
    }
    let hardware: Vec<_> = template
        .manifest
        .hardware
        .iter()
        .filter(|hardware| choices.hardware.contains(&hardware.id))
        .collect();
    let libraries: Vec<_> = template
        .manifest
        .libraries
        .iter()
        .filter(|library| choices.libraries.contains(&library.id))
        .collect();
    let sources: Vec<_> = libraries
        .iter()
        .flat_map(|library| &library.sources)
        .collect();
    let copies = hardware.len().max(1);
    section(ui, Icon::Project, "Project overview");
    ui.horizontal_wrapped(|ui| {
        badge(
            ui,
            if hardware.is_empty() {
                "Offline workspace"
            } else {
                "Device project"
            },
            theme::muted(),
        );
        badge(
            ui,
            &format!(
                "{} {}",
                hardware.len(),
                if hardware.len() == 1 {
                    "device profile"
                } else {
                    "device profiles"
                }
            ),
            theme::muted(),
        );
        badge(
            ui,
            &format!(
                "{} {}",
                libraries.len(),
                if libraries.len() == 1 {
                    "library"
                } else {
                    "libraries"
                }
            ),
            theme::muted(),
        );
        badge(
            ui,
            &format!(
                "{} source objects",
                (sources.len() + usize::from(template.manifest.main.is_some())) * copies
            ),
            theme::muted(),
        );
    });
    resource_frame(false).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.push_id(("project-preview", &template.manifest.id), |ui| {
            let application = |ui: &mut egui::Ui| {
                ui.horizontal(|ui| {
                    icons::icon(ui, Icon::Program);
                    ui.label(if template.manifest.main.is_some() {
                        crate::i18n::tr("Main · ST program")
                    } else {
                        "Main · empty source"
                    });
                });
                for source in &sources {
                    ui.horizontal(|ui| {
                        icons::icon(ui, Icon::Program);
                        ui.label(&source.name);
                        ui.weak(source.kind.label());
                    });
                }
            };
            if hardware.is_empty() {
                egui::CollapsingHeader::new(crate::i18n::tr("Application · offline"))
                    .default_open(true)
                    .show(ui, application);
            } else {
                for (index, device) in hardware.iter().enumerate() {
                    egui::CollapsingHeader::new(template.manifest.hardware_name(device, crate::i18n::code()))
                        .id_salt(&device.id)
                        .default_open(index == 0)
                        .show(ui, |ui| {
                            ui.weak(format!("{} / {}", device.package, device.model));
                            if device.modbus_config.is_some() {
                                ui.label(crate::i18n::tr("Modbus I/O recipe · excluded from builds until reviewed"));
                                match template.modbus_recipe(device) {
                                    Ok(Some(config)) => config.show_recipe_preview(ui),
                                    Err(error) => {
                                        ui.colored_label(crate::theme::error(), error);
                                    }
                                    Ok(None) => {}
                                }
                                ui.weak(
                                    crate::i18n::tr("No connection, service startup or PLC upload during creation."),
                                );
                            }
                            ui.strong(crate::i18n::tr("Application"));
                            ui.indent("application", application);
                        });
                }
            }
        });
    });
    if !libraries.is_empty() {
        section(ui, Icon::Library, "Included libraries");
        for library in libraries {
            let language = crate::i18n::code();
            ui.horizontal_wrapped(|ui| {
                ui.strong(template.manifest.library_name(library, language));
                badge(ui, &library.version, theme::muted());
            });
            ui.label(template.manifest.library_description(library, language));
            ui.add_space(4.0);
        }
    }
    ui.add_space(8.0);
    ui.weak(crate::i18n::tr("The new project is created in memory. Use Save As to choose its name and location."));
}

pub fn readiness(ui: &mut egui::Ui, missing: &[String]) -> bool {
    if !missing.is_empty() {
        ui.add_space(10.0);
        ui.colored_label(
            crate::theme::warning(),
            crate::i18n::tr("Resolve the selected target requirements"),
        );
        for profile in missing {
            ui.label(profile);
        }
        ui.weak(
            crate::i18n::tr("Return to the device step to change the selection, or install the required package."),
        );
    }
    missing.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_preflight_agrees_with_creation_for_optional_and_missing_models() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut template = Template::load(&root.join("templates/04-hvac/template.toml")).unwrap();
        let mut choices = Choices::defaults(&template.manifest);
        assert!(target_issues(&template, &choices, &[]).is_empty());
        assert!(template.prepare(&choices, &[]).is_ok());
        choices.hardware.insert("controller".into());
        assert_eq!(target_issues(&template, &choices, &[]).len(), 1);
        assert!(template.prepare(&choices, &[]).is_err());
        let models = plc_catalog::RuntimeCatalog::discover(&root.join("packages")).models();
        assert!(target_issues(&template, &choices, &models).is_empty());
        assert!(template.prepare(&choices, &models).is_ok());
        template.manifest.hardware[0].model = "missing-model".into();
        assert_eq!(target_issues(&template, &choices, &models).len(), 1);
        assert!(template.prepare(&choices, &models).is_err());
    }
}
