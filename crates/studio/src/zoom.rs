//! Application zoom shares egui's zoom factor with its built-in shortcuts.
use eframe::egui;
#[derive(Default)]
pub struct Zoom {
    text: String,
    focused: bool,
    invalid: bool,
    saved_percent: Option<f32>,
    save_error: Option<String>,
}
fn percent(text: &str) -> Option<f32> {
    let text = text.trim().strip_suffix('%').unwrap_or(text.trim()).trim();
    let value: f32 = text.replace(',', ".").parse().ok()?;
    (value.is_finite() && (25.0..=300.0).contains(&value)).then_some(value)
}
fn file() -> std::path::PathBuf {
    plc_studio::state::path("ui-zoom")
}
impl Zoom {
    /// Called only by native startup, so rendering tests do not load user settings.
    pub fn restore(&mut self, ctx: &egui::Context) {
        let value = std::fs::read_to_string(file())
            .ok()
            .and_then(|text| percent(&text))
            .unwrap_or(100.);
        ctx.set_zoom_factor(value / 100.);
        self.saved_percent = Some(value);
    }
    /// Includes zoom changes made with egui's keyboard shortcuts.
    pub fn persist(&mut self, ctx: &egui::Context) {
        let Some(saved) = self.saved_percent else { return; };
        let value = ctx.zoom_factor() * 100.;
        if (saved - value).abs() < 0.01 { return; }
        // Attempt once per change; a read-only workspace must not trigger frame-by-frame I/O.
        self.saved_percent = Some(value);
        if percent(&value.to_string()).is_none() { return; }
        self.save_error = plc_studio::state::create()
            .and_then(|_| std::fs::write(file(), value.to_string()))
            .err()
            .map(|error| format!("Could not save zoom preference: {error}"));
    }
    pub fn show(&mut self, ui: &mut egui::Ui) {
        let current = ui.ctx().zoom_factor() * 100.;
        if !self.focused {
            self.text = format!("{current:.0}%");
        }
        ui.allocate_ui_with_layout(
            egui::vec2(140., 18.),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(crate::i18n::tr("Zoom"));
                let response = ui.add(
                    crate::theme::field(&mut self.text)
                        .id_salt("application-zoom-value")
                        .desired_width(58.),
                );
                let escape =
                    response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Escape));
                let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
                if escape {
                    self.text = format!("{current:.0}%");
                    self.invalid = false;
                    response.surrender_focus();
                } else if response.lost_focus() || response.has_focus() && enter {
                    if let Some(value) = percent(&self.text) {
                        ui.ctx().set_zoom_factor(value / 100.);
                        self.invalid = false;
                    } else {
                        self.invalid = true;
                        self.text = format!("{current:.0}%");
                    }
                    response.surrender_focus();
                }
                self.focused = response.has_focus() && !escape && !enter;
                response.on_hover_text(crate::i18n::tr(if self.invalid {
                    "Skriv en zoomverdi fra 25% til 300%."
                } else {
                    "Skriv en prosent og trykk Enter. Escape avbryter."
                }));
                egui::ComboBox::from_id_salt("application-zoom-presets")
                    .selected_text("")
                    .width(20.)
                    .show_ui(ui, |ui| {
                        if ui.button(crate::i18n::tr("Reset zoom (100%)")).clicked() {
                            ui.ctx().set_zoom_factor(1.);
                            self.text = "100%".into();
                            self.focused = false;
                            self.invalid = false;
                            procerion_ui::menu::close(ui);
                        }
                        ui.separator();
                        for value in [25, 50, 75, 90, 100, 110, 125, 150, 175, 200, 250, 300] {
                            if ui
                                .selectable_label(
                                    (current - value as f32).abs() < 0.5,
                                    format!("{value}%"),
                                )
                                .clicked()
                            {
                                ui.ctx().set_zoom_factor(value as f32 / 100.);
                                self.text = format!("{value}%");
                                self.focused = false;
                                self.invalid = false;
                            }
                        }
                    });
            },
        );
        if let Some(error) = &self.save_error {
            ui.label(egui::RichText::new("!").color(ui.visuals().warn_fg_color))
                .on_hover_text(error);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_percentages_and_rejects_invalid_or_unusable_zoom() {
        for (text, expected) in [
            ("125%", 125.),
            (" 87,5 % ", 87.5),
            ("100", 100.),
            ("25", 25.),
            ("300%", 300.),
        ] {
            assert_eq!(percent(text), Some(expected));
        }
        for text in [
            "", "NaN", "inf", "0", "-100", "24.9", "300.1", "100%%", "abc",
        ] {
            assert_eq!(percent(text), None);
        }
    }
}
