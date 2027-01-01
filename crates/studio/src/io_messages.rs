//! Cached runtime I/O diagnostics in the shared Messages list.
use crate::{theme, Studio, Tab};
use eframe::egui;
use std::sync::Arc;
type Topology = Vec<(u64, String, String, u8)>;
struct Report {
    errors: usize,
    topology: Option<Topology>,
    owner: Option<u64>,
    config: crate::runtime_io::Config,
    source: Option<String>,
    label: String,
    issues: Vec<String>,
}
#[derive(Clone)]
pub(super) struct IoMessage {
    report: Arc<Report>,
    index: usize,
}
impl IoMessage {
    pub(super) fn is_error(&self) -> bool {
        self.index < self.report.errors
    }
    pub(super) fn key(&self) -> String {
        format!(
            "RUNTIME_IO:{:?}:{}:{}",
            self.report.owner, self.index, self.report.issues[self.index]
        )
    }
    pub(super) fn matches(
        &self,
        filter: &crate::message_filter::Filter,
        active: Option<usize>,
    ) -> bool {
        filter.matches_level(
            &self.report.issues[self.index],
            &self.report.label,
            if self.is_error() {
                crate::message_filter::Level::Errors
            } else {
                crate::message_filter::Level::Warnings
            },
            None,
            active,
        )
    }
}
impl Studio {
    fn runtime_topology_snapshot(&self) -> Option<Topology> {
        self.instances
            .iter()
            .find(|d| Some(d.id) == self.active_device)
            .map(|d| {
                d.remote_io
                    .iter()
                    .map(|c| (c.id, c.name.clone(), c.endpoint.clone(), c.unit))
                    .collect()
            })
    }
    pub(super) fn io_messages(&self, ctx: &egui::Context) -> Vec<IoMessage> {
        let Some(config) = self.current_runtime().runtime_io.as_ref() else {
            return Vec::new();
        };
        let source = if config.enabled {
            self.device_analysis_source().ok()
        } else {
            None
        };
        let label = format!(
            "{} · Runtime I/O",
            self.instances
                .iter()
                .find(|d| Some(d.id) == self.active_device)
                .map_or(crate::i18n::tr("Application"), |d| d.name.as_str())
        );
        let topology = self.runtime_topology_snapshot();
        let id = egui::Id::unique(("runtime-io-messages", self.active_device));
        let report = ctx.data_mut(|data| {
            let cached = data.get_temp::<Arc<Report>>(id);
            if let Some(report) = cached.filter(|r| {
                r.config == *config
                    && r.source == source
                    && r.label == label
                    && r.topology == topology
            }) {
                return report;
            }
            let mut issues = match source.as_deref() {
                Some(source) => config.source_findings(source),
                None => config.validate().err().into_iter().collect(),
            };
            let errors = issues.len();
            if let Some(device) = self
                .instances
                .iter()
                .find(|d| Some(d.id) == self.active_device)
            {
                issues.extend(config.peer_findings(&device.remote_io));
            }
            let report = Arc::new(Report {
                errors,
                topology,
                owner: self.active_device,
                config: config.clone(),
                source,
                label,
                issues,
            });
            data.insert_temp(id, report.clone());
            report
        });
        (0..report.issues.len())
            .map(|index| IoMessage {
                report: report.clone(),
                index,
            })
            .collect()
    }
    pub(super) fn reveal_io_message(&mut self, message: &IoMessage) -> bool {
        let report = &message.report;
        if report.owner != self.active_device
            || self.current_runtime().runtime_io.as_ref() != Some(&report.config)
        {
            return false;
        }
        let source = if report.config.enabled {
            self.device_analysis_source().ok()
        } else {
            None
        };
        if source != report.source || self.runtime_topology_snapshot() != report.topology {
            return false;
        }
        if let Some(owner) = self.active_device {
            if let Some(device) = self.instances.iter().find(|d| d.id == owner) {
                for coupler in &device.remote_io {
                    self.wago_scanners
                        .entry((owner, coupler.id))
                        .or_default()
                        .view = 2;
                }
            }
        }
        self.open(Tab::Io);
        true
    }
    pub(super) fn io_message_rows(
        &mut self,
        ui: &mut egui::Ui,
        messages: &[IoMessage],
        offset: usize,
    ) {
        let mut selected = None;
        for (row, message) in messages.iter().enumerate() {
            let key = message.key();
            let active = crate::message_navigation::selected(ui.ctx(), &key);
            let response=theme::table_row(ui,&[if message.is_error() {crate::i18n::tr("Error")} else {crate::i18n::tr("Warning")},&message.report.issues[message.index],&message.report.label],&[1.,7.,2.],offset+row,active,false).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(crate::i18n::tr("Open runtime I/O setup. This checks project declarations and topology; it does not read or change the running PLC."));
            if crate::message_navigation::scroll_to(ui.ctx(), &key) {
                ui.scroll_to_rect(response.rect, Some(egui::Align::Center));
            }
            if response.clicked() {
                selected = Some(message.clone());
            }
        }
        if let Some(message) = selected {
            if self.reveal_io_message(&message) {
                crate::message_navigation::select(ui.ctx(), message.key());
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn studio() -> Studio {
        let mut studio = Studio::new();
        studio.active_device = None;
        studio.instances.clear();
        studio.objects.clear();
        studio.source = "PROGRAM Main END_PROGRAM".into();
        studio.runtime.runtime_io = Some(crate::runtime_io::tests::config());
        studio
    }
    fn owned_studio() -> Studio {
        let mut s = studio();
        s.runtimes = plc_catalog::RuntimeCatalog::discover(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"),
        );
        let entry = s
            .runtimes
            .models()
            .into_iter()
            .find(|m| m.model.id == "openplc-v4")
            .unwrap();
        s.add_instance(crate::add_device::DeviceSelection {
            name: "TestPLC".into(),
            entry,
        })
        .unwrap();
        s.source =
            "PROGRAM Main VAR A AT %QX0.0:BOOL; B AT %QX0.1:BOOL; END_VAR END_PROGRAM".into();
        s.current_runtime_mut().runtime_io = Some(crate::runtime_io::tests::config());
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.endpoint = "192.168.10.225:502".into();
        s.instances[0].remote_io.push(coupler);
        s
    }
    #[test]
    fn topology_changes_refresh_warnings_and_invalidate_old_navigation() {
        let mut s = owned_studio();
        let ctx = egui::Context::default();
        assert!(s.io_messages(&ctx).is_empty());
        s.instances[0].remote_io[0].endpoint = "192.168.10.226:502".into();
        let messages = s.io_messages(&ctx);
        assert_eq!(messages.len(), 1);
        assert!(!messages[0].is_error());
        let next = s.io_messages(&ctx);
        assert!(Arc::ptr_eq(&messages[0].report, &next[0].report));
        s.instances[0].remote_io[0].endpoint = "192.168.10.227:502".into();
        assert!(!s.reveal_io_message(&messages[0]));
        let current = s.io_messages(&ctx);
        assert!(s.reveal_io_message(&current[0]));
        assert_eq!(s.active, Tab::Io);
    }
    #[test]
    fn runtime_warnings_use_warning_filters_and_stay_distinct_from_binding_errors() {
        let mut s = owned_studio();
        let ctx = egui::Context::default();
        s.instances[0].remote_io[0].unit = 2;
        s.source = "PROGRAM Main VAR A AT %QX0.0:BOOL; END_VAR END_PROGRAM".into();
        let messages = s.io_messages(&ctx);
        assert_eq!(messages.iter().filter(|m| m.is_error()).count(), 1);
        assert_eq!(messages.iter().filter(|m| !m.is_error()).count(), 1);
        let filter = crate::message_filter::Filter {
            level: crate::message_filter::Level::Warnings,
            ..Default::default()
        };
        assert!(!messages[0].matches(&filter, None));
        assert!(messages[1].matches(&filter, None));
        s.current_runtime_mut().runtime_io.as_mut().unwrap().enabled = false;
        assert!(s.io_messages(&ctx).is_empty());
    }
    #[test]
    fn missing_locations_are_cached_reported_together_and_refresh_after_edits() {
        let mut studio = studio();
        let ctx = egui::Context::default();
        let messages = studio.io_messages(&ctx);
        assert_eq!(messages.len(), 2);
        assert!(messages[0].report.issues[0].contains("%QX0.0"));
        assert!(messages[1].report.issues[1].contains("%QX0.1"));
        let next = studio.io_messages(&ctx);
        assert!(Arc::ptr_eq(&messages[0].report, &next[0].report));
        studio.source =
            "PROGRAM Main VAR A AT %QX0.0:BOOL; B AT %QX0.1:BOOL; END_VAR END_PROGRAM".into();
        assert!(studio.io_messages(&ctx).is_empty());
        assert!(!studio.reveal_io_message(&messages[0]));
    }
    #[test]
    fn navigation_opens_io_and_rejects_configuration_changes() {
        let mut studio = studio();
        let ctx = egui::Context::default();
        let messages = studio.io_messages(&ctx);
        assert!(studio.reveal_io_message(&messages[0]));
        assert_eq!(studio.active, Tab::Io);
        studio.runtime.runtime_io.as_mut().unwrap().enabled = false;
        assert!(studio.io_messages(&ctx).is_empty());
        assert!(!studio.reveal_io_message(&messages[0]));
        let filter = crate::message_filter::Filter {
            query: "%QX0.1".into(),
            ..Default::default()
        };
        assert!(!messages[0].matches(&filter, None));
        assert!(messages[1].matches(&filter, None));
    }
    #[test]
    fn large_missing_binding_reports_are_bounded_with_explicit_omitted_count() {
        let mut config = crate::runtime_io::tests::config();
        let mut value: serde_json::Value = serde_json::from_str(&config.json).unwrap();
        value[0]["config"]["io_points"][0]["len"] = 128.into();
        let mut point = value[0]["config"]["io_points"][0].clone();
        point["iec_location"] = "%QX16.0".into();
        point["offset"] = "128".into();
        value[0]["config"]["io_points"]
            .as_array_mut()
            .unwrap()
            .push(point);
        config.json = value.to_string();
        let issues = config.source_findings("PROGRAM Main END_PROGRAM");
        assert_eq!(issues.len(), 129);
        assert!(issues[128].contains("128 additional"));
        assert_eq!(config.validate_source("").unwrap_err(), issues[0]);
    }
    #[test]
    fn messages_panel_includes_runtime_issues_in_its_count_and_rows() {
        let mut studio = studio();
        studio.message_tab = 0;
        let ctx = egui::Context::default();
        let mut text = String::new();
        fn extract(shape: &egui::Shape, text: &mut String) {
            match shape {
                egui::Shape::Text(s) => text.push_str(&s.galley.job.text),
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        extract(shape, text)
                    }
                }
                _ => {}
            }
        }
        for _ in 0..3 {
            let output = procerion_ui::preview::run(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400., 700.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| studio.messages(ui));
                },
            );
            text.clear();
            for shape in output.shapes {
                extract(&shape.shape, &mut text);
            }
        }
        assert!(text.contains("Errors (2)"));
        assert!(text.contains("%QX0.0"));
        assert!(text.contains("%QX0.1"));
        assert!(text.contains("Runtime I/O"));
    }
}
