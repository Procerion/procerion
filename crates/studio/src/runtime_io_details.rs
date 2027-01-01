//! Snapshot-guarded read-only details for runtime connections.
use super::{Config, OverviewRow};
use eframe::egui;
use std::sync::Arc;
#[derive(Clone)]
struct Selection {
    config: Config,
    source: Arc<str>,
    address: String,
    open: bool,
}
fn id() -> egui::Id {
    egui::Id::unique("runtime-connection-details")
}
fn current(ui: &egui::Ui, config: &Config, source: &str) -> Option<Selection> {
    let key = id();
    ui.ctx().data_mut(|data| {
        let selection = data.get_temp::<Selection>(key)?;
        if selection.config != *config || selection.source.as_ref() != source {
            data.remove::<Selection>(key);
            return None;
        }
        Some(selection)
    })
}
pub(super) fn selected(ui: &egui::Ui, config: &Config, source: &str) -> Option<String> {
    current(ui, config, source).map(|selection| selection.address)
}
pub(super) fn select(ui: &egui::Ui, config: &Config, source: &str, address: &str, open: bool) {
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            id(),
            Selection {
                config: config.clone(),
                source: Arc::from(source),
                address: address.into(),
                open,
            },
        )
    });
}
pub(super) fn show(
    ui: &mut egui::Ui,
    config: &Config,
    source: &str,
    rows: &[OverviewRow],
) -> Option<crate::runtime_io_source::Request> {
    let mut request = None;
    let selection = current(ui, config, source);
    if ui
        .add_enabled(
            selection.is_some(),
            egui::Button::new(crate::i18n::tr("Connection details…")),
        )
        .on_hover_text(crate::i18n::tr("Select a row to inspect its full configuration."))
        .clicked()
    {
        if let Some(selection) = selection.as_ref() {
            select(ui, config, source, &selection.address, true);
        }
    }
    let mut selection = current(ui, config, source).filter(|selection| selection.open)?;
    let row = rows.iter().find(|row| row.plc == selection.address)?;
    let declarations = crate::runtime_io_source::lookup(ui.ctx(), source);
    let declaration = declarations.get(&row.plc);
    egui::Window::new(crate::i18n::tr("Runtime connection details")).id(id().with("window")).open(&mut selection.open).default_width(560.).collapsible(false).show(ui.ctx(),|ui| {
        ui.heading(&row.variable);
        egui::Grid::new("runtime-connection-detail-fields").num_columns(2).spacing([16.,8.]).show(ui,|ui| {
            for (label,value) in [("Peer",row.peer.as_str()),("Endpoint",&row.endpoint),("PLC address",&row.plc),(crate::i18n::tr("Datatype"),row.datatype),("Modbus (zero-based)",&row.remote),("Poll interval",&row.interval),("Error policy","Keep last value"),("Build inclusion",if config.enabled {"Included in next build"} else {"Excluded from builds"})] {
                ui.strong(label);ui.add(egui::Label::new(value).wrap());ui.end_row();
            }
        });
        ui.separator();
        ui.weak(crate::i18n::tr("Project configuration only. This view performs no network reads and does not confirm the running PLC configuration."));
        if row.datatype=="DINT" {ui.weak(crate::i18n::tr("Each DINT uses two registers in low-word-first order. A heartbeat watchdog must reject frozen keep-last-value input data."));}
        if ui.add_enabled(declaration.is_some(),egui::Button::new(crate::i18n::tr("Go to ST declaration"))).clicked() {
            if let Some(diagnostic)=declaration {request=Some(crate::runtime_io_source::Request {source:declarations.source.clone(),diagnostic:diagnostic.clone()});}
        }
        if declaration.is_none() {ui.colored_label(crate::theme::warning(),crate::i18n::tr("No unique declaration with the matching datatype. Resolve missing, wrong-type or duplicate AT declarations."));}
    });
    ui.ctx().data_mut(|data| data.insert_temp(id(), selection));
    request
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_is_invalidated_by_configuration_or_source_changes() {
        let ctx = egui::Context::default();
        let config = crate::runtime_io::tests::config();
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.scope(|child| select(child, &config, "A", "%QX0.0", true));
                assert_eq!(selected(ui, &config, "A").as_deref(), Some("%QX0.0"));
                assert!(selected(ui, &config, "changed").is_none());
                assert!(selected(ui, &config, "A").is_none());
                select(ui, &config, "A", "%QX0.0", true);
                let changed = Config {
                    enabled: !config.enabled,
                    ..config.clone()
                };
                assert!(selected(ui, &changed, "A").is_none());
                select(ui, &config, "A", "%QX0.0", true);
                let rows = config.overview("VAR A AT %QX0.0:BOOL; END_VAR").unwrap();
                assert!(show(ui, &config, "A", &rows).is_none());
                assert!(current(ui, &config, "A").unwrap().open);
            });
        });
    }
}
