//! Passive template transport review, using the same decoder as project I/O.
use super::{Config, OverviewRow};
use eframe::egui;
fn copy_text(rows: &[OverviewRow]) -> String {
    let mut text=String::from("Project Modbus recipe; excluded from builds on creation; not live data\nPeer\tEndpoint\tPLC address\tDatatype\tModbus (zero-based)\tPoll interval\n");
    for row in rows {
        text.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\n",
            row.peer, row.endpoint, row.plc, row.datatype, row.remote, row.interval
        ));
    }
    text
}
impl Config {
    pub fn show_recipe_preview(&self, ui: &mut egui::Ui) {
        match self.overview("") {
            Err(error) => {
                ui.colored_label(crate::theme::error(), error);
            }
            Ok(rows) => {
                if let Some(first) = rows.first() {
                    ui.label(crate::i18n::format("{} · {} mapped elements", &[&first.endpoint.to_string(), &(rows.len()).to_string()]));
                }
                egui::CollapsingHeader::new(crate::i18n::tr("Review Modbus addresses")).id_salt("template-modbus-recipe").show(ui,|ui| {
                    ui.weak(crate::i18n::tr("Project settings only. Addresses are zero-based. Keep-last-value inputs require a heartbeat watchdog."));
                    if ui.button(crate::i18n::tr("Copy connection table")).clicked() {ui.ctx().copy_text(copy_text(&rows));}
                    let widths=[0.26,0.15,0.10,0.36,0.13];
                    crate::theme::table_row(ui,&[crate::i18n::tr("Endpoint"),crate::i18n::tr("PLC address"),crate::i18n::tr("Type"),"Modbus (zero-based)",crate::i18n::tr("Poll")],&widths,0,false,true);
                    egui::ScrollArea::vertical().id_salt("recipe-rows").max_height(220.).show(ui,|ui| {
                        for (i,row) in rows.iter().enumerate() {
                            crate::theme::table_row(ui,&[&row.endpoint,&row.plc,row.datatype,&row.remote,&row.interval],&widths,i,false,false);
                        }
                    });
                    ui.weak(crate::i18n::tr("127.0.0.1 refers to the PLC computer during runtime polling. Direct GUI reads use the Procerion computer."));
                });
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recipe_review_uses_exact_transport_ranges_without_mutating_configuration() {
        let config = Config::import(
            include_str!("../tests/fixtures/modbus-source/modbus_master.json").into(),
        )
        .unwrap();
        let before = config.clone();
        let rows = config.overview("").unwrap();
        let text = copy_text(&rows);
        assert_eq!(rows.len(), 11);
        assert!(text.contains("%ID100\tDINT\tRead FC03 · 0–1 · low word first\t200 ms"));
        assert!(text.contains("%ID110\tDINT\tRead FC03 · 20–21 · low word first\t200 ms"));
        let ctx = egui::Context::default();
        for _ in 0..3 {
            let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| config.show_recipe_preview(ui));
            });
        }
        assert_eq!(config, before);
        assert!(!config.enabled);
    }
}
