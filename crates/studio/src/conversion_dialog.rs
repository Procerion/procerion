//! Explicit source and destination selection for supported FBD conversions.
use crate::{fbd::BlockKind, fbd_types::SignalType, i18n};
use eframe::egui;
use std::collections::BTreeMap;

pub struct ConversionDialog {
    pub open: bool,
    pub source: SignalType,
    pub target: SignalType,
    source_search: String,
    target_search: String,
}
impl Default for ConversionDialog {
    fn default() -> Self {
        Self {
            open: false,
            source: SignalType::Bool,
            target: SignalType::Int,
            source_search: String::new(),
            target_search: String::new(),
        }
    }
}
impl ConversionDialog {
    fn kind(&self) -> Option<BlockKind> {
        match (self.source, self.target) {
            (SignalType::Bool, SignalType::Int) => Some(BlockKind::BoolToInt),
            (SignalType::Int, SignalType::Bool) => Some(BlockKind::IntToBool),
            (SignalType::Int, SignalType::Real) => Some(BlockKind::IntToReal),
            (SignalType::Real, SignalType::Int) => Some(BlockKind::RealToInt),
            (SignalType::Int, SignalType::Dint) => Some(BlockKind::IntToDint),
            (SignalType::Dint, SignalType::Int) => Some(BlockKind::DintToInt),
            (SignalType::Dint, SignalType::Real) => Some(BlockKind::DintToReal),
            (SignalType::Real, SignalType::Dint) => Some(BlockKind::RealToDint),
            _ => None,
        }
    }
    fn type_picker(
        ui: &mut egui::Ui,
        id: &str,
        selected: &mut SignalType,
        search: &mut String,
        targets: &mut BTreeMap<String, egui::Rect>,
    ) {
        let response = egui::ComboBox::from_id_salt(id)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(190.)
            .selected_text(selected.name())
            .show_ui(ui, |ui| {
                let field = ui.add(
                    egui::TextEdit::singleline(search)
                        .hint_text(i18n::tr("Søk etter type …"))
                        .desired_width(180.),
                );
                targets.insert(format!("{id}-search"), field.rect);
                for kind in [
                    SignalType::Bool,
                    SignalType::Int,
                    SignalType::Dint,
                    SignalType::Real,
                ]
                .into_iter()
                .filter(|kind| kind.name().to_lowercase().contains(&search.to_lowercase()))
                {
                    let response = ui.selectable_value(selected, kind, kind.name());
                    targets.insert(format!("{id}-{}", kind.name()), response.rect);
                    if response.clicked() {
                        ui.close_menu();
                    }
                }
            });
        targets.insert(id.into(), response.response.rect);
    }
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        scope: egui::Id,
        editable: bool,
        supported: &[String],
        targets: &mut BTreeMap<String, egui::Rect>,
    ) -> Option<BlockKind> {
        if !self.open {
            return None;
        }
        let mut result = None;
        let mut cancel = false;
        let response = egui::Modal::new(scope.with("conversion-dialog")).show(ctx, |ui| {
            ui.set_width(440.);
            ui.heading(i18n::tr("Konvertering …"));
            ui.separator();
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(i18n::tr("Fra-type"));
                    Self::type_picker(
                        ui,
                        "conversion-source",
                        &mut self.source,
                        &mut self.source_search,
                        targets,
                    );
                });
                ui.vertical(|ui| {
                    ui.label(i18n::tr("Til-type"));
                    Self::type_picker(
                        ui,
                        "conversion-target",
                        &mut self.target,
                        &mut self.target_search,
                        targets,
                    );
                });
            });
            ui.add_space(8.);
            let kind = self.kind();
            ui.label(i18n::tr(match kind {
                Some(BlockKind::BoolToInt) => "BOOL til INT: FALSE blir 0, TRUE blir 1.",
                Some(BlockKind::IntToBool) => {
                    "INT til BOOL: 0 blir FALSE, alle andre verdier blir TRUE."
                }
                Some(BlockKind::IntToReal) => "INT to REAL: exact conversion.",
                Some(BlockKind::IntToDint) => "INT to DINT: exact conversion to a 32-bit integer.",
                Some(BlockKind::DintToInt) => "DINT to INT: values from -32768 to 32767 are retained. Values outside this range return 0.",
                Some(BlockKind::DintToReal) => "DINT to REAL: large integers may lose precision. All integers from -16777216 to 16777216 are exact.",
                Some(BlockKind::RealToDint) => "REAL to DINT: nearest integer, halves away from zero. Values outside DINT range, NaN and infinity return 0.",
                Some(BlockKind::RealToInt) => "REAL to INT: nearest integer, halves away from zero. Values rounding outside INT range, NaN and infinity return 0.",
                _ if self.source==self.target => "Velg to forskjellige typer for å konvertere.",
                _ => "This conversion pair is not available yet.",
            }));
            let supported = kind.is_some_and(|kind| supported.iter().any(|id| id == kind.id()));
            if kind.is_some() && !supported {
                ui.colored_label(
                    egui::Color32::YELLOW,
                    i18n::tr("Konverteringen støttes ikke av målprofilen."),
                );
            }
            ui.weak(i18n::tr(
                "Supported pairs: BOOL ↔ INT, INT ↔ REAL, INT ↔ DINT and DINT ↔ REAL.",
            ));
            ui.separator();
            ui.horizontal(|ui| {
                let place = ui.add_enabled(
                    editable && supported,
                    egui::Button::new(i18n::tr("Velg og plasser")),
                );
                targets.insert("conversion-place".into(), place.rect);
                if place.clicked() {
                    result = kind;
                }
                let close = ui.button(i18n::tr("Avbryt"));
                targets.insert("conversion-cancel".into(), close.rect);
                cancel = close.clicked();
            });
        });
        if result.is_some() || cancel || response.should_close() {
            self.open = false;
        }
        result
    }
}
