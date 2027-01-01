//! Cached declarations inspector. Values are available only in runtime Watch.
use eframe::egui;
use st_language::{Dialect, LocalInfo};
#[derive(Default)]
pub struct Symbols {
    cache: Option<(String, Dialect, usize, Vec<LocalInfo>)>,
    filter: String,
    pub local_only: bool,
    pub reference_request: Option<crate::semantic::Symbol>,
    /// An extension's command on a variable («Show in Home Assistant»).
    pub offer_request: Option<crate::extension_setup::Chosen>,
}
impl Symbols {
    pub fn semantic(
        &mut self,
        ui: &mut egui::Ui,
        report: &crate::semantic::Report,
        stale: bool,
    ) -> Option<crate::build_diagnostics::Diagnostic> {
        ui.add(
            crate::theme::field(&mut self.filter)
                .hint_text(crate::theme::hint(crate::i18n::tr("Søk i symboler …")))
                .desired_width(f32::INFINITY),
        );
        crate::theme::panel_header(
            ui,
            crate::i18n::tr("Analyzed application"),
            &format!("({})", report.symbol_total),
        );
        crate::theme::note(ui, &report.engine);
        if stale {
            ui.colored_label(
                crate::theme::accent(),
                crate::i18n::tr("Outdated model — run Check ST or enable live checks."),
            );
        } else if report.diagnostics.iter().any(|d| d.severity == "error") {
            ui.colored_label(
                crate::theme::accent(),
                crate::i18n::tr("Partial model — analysis contains errors."),
            );
        }
        if report.symbol_total > 1000 {
            crate::theme::note(ui, crate::i18n::tr("Showing the first 1000 symbols"));
        }
        let filter = self.filter.to_lowercase();
        let mut target = None;
        egui::ScrollArea::both()
            .id_salt("semantic-symbols-scroll")
            .max_height(500.)
            .show(ui, |ui| {
                egui::Grid::new("semantic-symbols-table")
                    .striped(true)
                    .spacing([14., 7.])
                    .show(ui, |ui| {
                        crate::theme::column(ui, crate::i18n::tr("Navn"));
                        crate::theme::column(ui, crate::i18n::tr("Type"));
                        crate::theme::column(ui, crate::i18n::tr("Scope"));
                        ui.end_row();
                        for item in report.symbols.iter().filter(|s| {
                            filter.is_empty()
                                || s.name.to_lowercase().contains(&filter)
                                || s.datatype.to_lowercase().contains(&filter)
                                || s.scope.to_lowercase().contains(&filter)
                        }) {
                            let response = ui
                                .add_enabled(
                                    !stale && !item.external,
                                    egui::Button::new(&item.name).frame(false),
                                )
                                .on_hover_text(format!(
                                    "{} · {}:{}:{}\n{}",
                                    item.kind,
                                    item.location.source,
                                    item.location.line,
                                    item.location.column,
                                    item.signature
                                ))
                                .on_disabled_hover_text(&item.signature);
                            procerion_ui::menu::context(&response, |ui| {
                                if ui
                                    .add_enabled(
                                        !stale
                                            && item.kind == "variable"
                                            && !report
                                                .diagnostics
                                                .iter()
                                                .any(|d| d.severity == "error"),
                                        egui::Button::new(crate::i18n::tr(
                                            "Finn referanser til variabel",
                                        )),
                                    )
                                    .clicked()
                                {
                                    self.reference_request = Some(item.clone());
                                    procerion_ui::menu::close(ui);
                                }
                                if item.kind == "variable" {
                                    let global = item.scope.eq_ignore_ascii_case("GLOBAL");
                                    crate::watch_requests::menu(
                                        ui,
                                        std::slice::from_ref(&item.name),
                                        Some(if global { crate::online_values::GLOBALS } else { &item.scope }),
                                    );
                                    if let Some(id) =
                                        crate::extension_setup::offer_menu(ui, &item.datatype)
                                    {
                                        self.offer_request = Some(crate::extension_setup::Chosen {
                                            id,
                                            name: item.name.clone(),
                                            owner: if global { String::new() } else { item.scope.clone() },
                                            kind: item.datatype.clone(),
                                        });
                                    }
                                }
                            });
                            if response.clicked() {
                                target = Some(item.location.clone());
                            }
                            ui.colored_label(crate::theme::type_color(), &item.datatype);
                            ui.label(&item.scope);
                            ui.end_row();
                        }
                    });
            });
        if report.symbols.is_empty() {
            crate::theme::note(ui, crate::i18n::tr("No source symbols available in this analysis."));
        }
        crate::theme::note(ui, crate::i18n::tr("Semantic declarations, not runtime values."));
        if report.symbols.iter().any(|symbol| symbol.external) {
            crate::theme::note(ui, crate::i18n::tr("External IEC library declarations have no editable project source."));
        }
        target
    }

    /// The declarations of an FBD, Ladder or SFC object, as the same table as an ST program's.
    pub fn diagram(&mut self, ui: &mut egui::Ui, declarations: &str) {
        ui.add(
            crate::theme::field(&mut self.filter)
                .hint_text(crate::theme::hint(crate::i18n::tr("Søk i symboler …")))
                .desired_width(f32::INFINITY),
        );
        ui.add_space(6.);
        let variables = crate::static_analysis::declarations(declarations);
        crate::theme::panel_header(ui, crate::i18n::tr("Lokale variabler"), &format!("({})", variables.len()));
        let filter = self.filter.to_lowercase();
        egui::ScrollArea::vertical()
            .id_salt("diagram-declarations")
            .max_height((ui.available_height() - 60.).max(120.))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                egui::Grid::new("diagram-declarations-table")
                    .striped(true)
                    .spacing([12., 3.])
                    .min_col_width((ui.available_width() - 12.) / 2.)
                    .show(ui, |ui| {
                        crate::theme::column(ui, crate::i18n::tr("Navn"));
                        crate::theme::column(ui, crate::i18n::tr("Type"));
                        ui.end_row();
                        for item in variables.iter().filter(|item| {
                            item.name.to_lowercase().contains(&filter)
                                || item.kind.to_lowercase().contains(&filter)
                        }) {
                            ui.horizontal(|ui| {
                                crate::icons::icon(ui, crate::icons::Icon::Program);
                                ui.label(&item.name).on_hover_text(match &item.address {
                                    Some(address) => format!("{} · {address}", item.block),
                                    None => item.block.clone(),
                                });
                            });
                            ui.colored_label(crate::theme::type_color(), &item.kind);
                            ui.end_row();
                        }
                    });
            });
        if variables.is_empty() {
            crate::theme::note(ui, crate::i18n::tr("Ingen lokale variabler i dette området"));
        }
        ui.add_space(8.);
        crate::theme::note(ui, crate::i18n::tr("Live values appear in the editor once the program is built and «Show online values» is on."));
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        source: &str,
        cursor: usize,
        dialect: Dialect,
    ) -> Option<std::ops::Range<usize>> {
        if self.cache.as_ref().is_none_or(|(text, profile, at, _)| {
            text != source || *profile != dialect || *at != cursor
        }) {
            self.cache = Some((
                source.into(),
                dialect,
                cursor,
                {
                    let here = st_language::local_variable_info(source, cursor, dialect);
                    // Below END_PROGRAM the document's first program is still what one looks at.
                    match here.is_empty().then(|| source.find("END_VAR")).flatten() {
                        Some(end) => st_language::local_variable_info(source, source[..end].chars().count(), dialect),
                        None => here,
                    }
                },
            ));
        }
        ui.add(
            crate::theme::field(&mut self.filter)
                .hint_text(crate::theme::hint(crate::i18n::tr("Søk i symboler …")))
                .desired_width(f32::INFINITY),
        );
        ui.add_space(6.);
        let items = &self.cache.as_ref().unwrap().3;
        crate::theme::panel_header(
            ui,
            crate::i18n::tr("Lokale variabler"),
            &format!("({})", items.len()),
        );
        let filter = self.filter.to_lowercase();
        let mut target = None;
        egui::ScrollArea::both()
            .id_salt("local-symbols-scroll")
            .max_height(380.)
            .show(ui, |ui| {
                egui::Grid::new("local-symbols-table")
                    .striped(true)
                    .spacing([12., 3.])
                    .min_col_width((ui.available_width() - 12.) / 2.)
                    .show(ui, |ui| {
                        crate::theme::column(ui, crate::i18n::tr("Navn"));
                        crate::theme::column(ui, crate::i18n::tr("Type"));
                        ui.end_row();
                        for item in items.iter().filter(|item| {
                            filter.is_empty()
                                || item.name.to_lowercase().contains(&filter)
                                || item.declared_type.to_lowercase().contains(&filter)
                        }) {
                            ui.horizontal(|ui| {
                                crate::icons::icon(ui, crate::icons::Icon::Program);
                                if ui
                                    .selectable_label(false, &item.name)
                                    .on_hover_text(format!(
                                        "{} · {} {}",
                                        item.section,
                                        crate::i18n::tr("Linje"),
                                        item.line
                                    ))
                                    .clicked()
                                {
                                    target = Some(item.declaration.clone());
                                }
                            });
                            ui.label(
                                egui::RichText::new(&item.declared_type)
                                    .color(crate::theme::type_color()),
                            );
                            ui.end_row();
                        }
                    });
            });
        if items.is_empty() {
            crate::theme::note(ui, crate::i18n::tr("Ingen lokale variabler i dette området"));
        }
        ui.add_space(8.);
        crate::theme::note(ui, crate::i18n::tr(
            "Deklarasjoner fra kildekoden. Runtime-verdier vises i Watch.",
        ));
        target
    }
}
