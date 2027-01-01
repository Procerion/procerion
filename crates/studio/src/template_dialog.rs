//! File → Save as template … (Studio 0.999.208): the open project becomes a template in the
//! user's template folder, with a name, description, category, highlights and a cover
//! picture. Connections never come along; the customer and plant information only when the
//! user ticks it.
use crate::user_templates::{self, Details};
use crate::{theme, Studio};
use eframe::egui;

/// The open Save as template window.
pub struct Dialog {
    details: Details,
    /// The highlights as typed, one per line.
    highlights: String,
    keep_information: bool,
    error: String,
}

impl Studio {
    /// Saves the open project as a template in the folder `root`.
    pub(super) fn save_as_template_in(
        &self,
        root: &std::path::Path,
        details: &Details,
        keep_information: bool,
    ) -> Result<crate::project_templates::Template, String> {
        let text = self.project_text()?;
        let text = user_templates::for_template(&text, keep_information)?;
        user_templates::save(root, details, &text)
    }

    pub(super) fn begin_save_as_template(&mut self) {
        let info = self.project_info.as_ref();
        self.template_dialog = Some(Dialog {
            details: Details {
                name: info
                    .map(|info| info.name.trim().to_owned())
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| self.project_name()),
                description: info
                    .map(|info| info.description.trim().to_owned())
                    .unwrap_or_default(),
                category: String::new(),
                highlights: Vec::new(),
                cover: None,
            },
            highlights: String::new(),
            keep_information: false,
            error: String::new(),
        });
    }

    pub(super) fn template_dialog_window(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.template_dialog.take() else {
            return;
        };
        let folder = user_templates::folder();
        let categories = self.start.categories();
        let mut open = true;
        let mut save = false;
        let mut cancel = false;
        egui::Window::new(crate::i18n::tr("Save as template"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_width(480.0);
                ui.label(crate::i18n::tr(
                    "The project becomes a template on the start page. Export it from there as one file to send to other Procerion users.",
                ));
                ui.add_space(8.0);
                egui::Grid::new("save-as-template").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label(crate::i18n::tr("Name"));
                    ui.add(
                        crate::theme::field(&mut dialog.details.name)
                            .char_limit(user_templates::MAX_NAME)
                            .desired_width(f32::INFINITY),
                    );
                    ui.end_row();
                    ui.label(crate::i18n::tr("Description"));
                    ui.add(
                        egui::TextEdit::multiline(&mut dialog.details.description)
                            .char_limit(user_templates::MAX_DESCRIPTION)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY),
                    );
                    ui.end_row();
                    ui.label(crate::i18n::tr("Category"));
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("save-as-template-category")
                            .selected_text("")
                            .width(26.0)
                            .show_ui(ui, |ui| {
                                for category in &categories {
                                    if ui.selectable_label(dialog.details.category == *category, category).clicked() {
                                        dialog.details.category = category.clone();
                                    }
                                }
                            });
                        ui.add(
                            crate::theme::field(&mut dialog.details.category)
                                .char_limit(user_templates::MAX_CATEGORY)
                                .hint_text(crate::theme::hint(crate::i18n::tr("e.g. Application example")))
                                .desired_width(f32::INFINITY),
                        );
                    });
                    ui.end_row();
                    ui.label(crate::i18n::tr("Highlights"));
                    ui.add(
                        egui::TextEdit::multiline(&mut dialog.highlights)
                            .hint_text(crate::theme::hint(crate::i18n::tr("One line each, at most 12")))
                            .desired_rows(4)
                            .desired_width(f32::INFINITY),
                    );
                    ui.end_row();
                    ui.label(crate::i18n::tr("Picture"));
                    ui.horizontal(|ui| {
                        let shown = dialog
                            .details
                            .cover
                            .as_ref()
                            .and_then(|path| path.file_name())
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_else(|| crate::i18n::tr("None (the built-in illustration)").to_owned());
                        ui.label(shown);
                        if ui.button(crate::i18n::tr("Choose PNG…")).clicked() {
                            if let Some(path) = rfd::FileDialog::new().add_filter("PNG", &["png"]).pick_file() {
                                dialog.details.cover = Some(path);
                            }
                        }
                        if dialog.details.cover.is_some() && ui.button("×").on_hover_text(crate::i18n::tr("No picture")).clicked() {
                            dialog.details.cover = None;
                        }
                    });
                    ui.end_row();
                });
                ui.add_space(6.0);
                ui.checkbox(
                    &mut dialog.keep_information,
                    crate::i18n::tr("Include the project information (customer, site, responsible, contact, notes and documents)"),
                );
                crate::theme::note(ui, crate::i18n::tr(
                    "Connections (address, user and certificate) are never included, and passwords are never saved in a project.",
                ));
                if let Some(folder) = &folder {
                    crate::theme::note(ui, crate::i18n::format("Saved in {}", &[&folder.display().to_string()]));
                }
                dialog.details.highlights = dialog.highlights.lines().map(str::to_owned).collect();
                let problem = dialog.details.problem();
                if let Some(problem) = problem.as_ref().or((!dialog.error.is_empty()).then_some(&dialog.error)) {
                    ui.colored_label(theme::error(), problem);
                }
                ui.add_space(8.0);
                crate::page::dialog_buttons(ui, |ui| {
                    if crate::page::primary(ui, problem.is_none() && folder.is_some(), crate::i18n::tr("Save template")).clicked() {
                        save = true;
                    }
                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                        cancel = true;
                    }
                });
            });
        if !open || cancel {
            return;
        }
        if save {
            let saved = folder
                .ok_or_else(|| {
                    crate::i18n::tr("Studio does not know where your template folder is.")
                        .to_owned()
                })
                .and_then(|root| {
                    self.save_as_template_in(&root, &dialog.details, dialog.keep_information)
                });
            match saved {
                Ok(template) => {
                    self.project_message = crate::i18n::format(
                        "Saved as the template {}. It is under My templates on the start page.",
                        &[&template.manifest.name],
                    );
                    self.start.templates_changed(Some(template.manifest.id));
                }
                Err(error) => {
                    dialog.error = error;
                    self.template_dialog = Some(dialog);
                }
            }
            return;
        }
        self.template_dialog = Some(dialog);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dialog_starts_with_the_projects_name_and_shows() {
        let mut studio = crate::template_brewing::studio();
        studio.begin_save_as_template();
        assert_eq!(
            studio.template_dialog.as_ref().unwrap().details.name,
            "Home brewery"
        );
        let ctx = egui::Context::default();
        for _ in 0..2 {
            let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
                studio.template_dialog_window(ctx)
            });
        }
        assert!(
            studio.template_dialog.is_some(),
            "the window stays open until saved or cancelled"
        );
    }

    /// A project saved as a template has no connection, and creating a project from the
    /// template gives the same programs.
    #[test]
    fn a_project_saved_as_a_template_starts_a_new_project() {
        let root =
            std::env::temp_dir().join(format!("procerion-save-as-template-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut studio = crate::template_brewing::studio();
        let mut connection = studio.instances[0].runtime.project_settings();
        connection.endpoint = "tls://192.168.10.90:4840".into();
        connection.username = "admin".into();
        studio.instances[0].runtime.restore_settings(&connection);
        let details = Details {
            name: "Mitt bryggeri".into(),
            ..Default::default()
        };
        let template = studio.save_as_template_in(&root, &details, false).unwrap();
        let file = template
            .prepare(
                &crate::project_templates::Choices::defaults(&template.manifest),
                &[],
            )
            .unwrap()
            .project
            .unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains("192.168.10.90") && !text.contains("admin"));
        let mut opened = crate::template_brewing::studio();
        assert!(opened.load_template_project(&file, "Mitt bryggeri"));
        assert!(opened.project_path.is_none() && opened.project_dirty);
        assert_eq!(opened.objects.len(), studio.objects.len());
        assert!(opened.instances[0]
            .runtime
            .project_settings()
            .endpoint
            .is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    /// A picture of the window, as SVG in PROCERION_UI_PREVIEW.
    #[test]
    #[ignore]
    fn write_a_preview_of_the_dialog() {
        let Some(folder) = crate::ui_preview::folder() else {
            return;
        };
        let mut studio = crate::template_brewing::studio();
        studio.begin_save_as_template();
        if let Some(dialog) = studio.template_dialog.as_mut() {
            dialog.details.description = "Brew day and fermentation with a ready HMI.".into();
            dialog.details.category = "Application example".into();
            dialog.highlights = "HMI with four pages
Four recipes"
                .into();
        }
        let ctx = egui::Context::default();
        let svg = crate::ui_preview::render(&ctx, egui::vec2(900., 640.), |ctx| {
            studio.template_dialog_window(ctx)
        });
        std::fs::write(folder.join("save-as-template.svg"), svg).unwrap();
    }
}
