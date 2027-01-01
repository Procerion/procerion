//! The log of a helper process on the PLC (Studio 0.999.319, runtime v0.84.0, plugin API
//! v1.46): the last lines the OCPP central system, Home Assistant, the HMI gateway and the other
//! helper processes wrote, read with `runtime.services.log` while the window is open.
use std::time::{Duration, Instant};

/// How often an open log is read again.
pub const EVERY: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct LogView {
    /// The service whose log is open, as in `Snapshot.services`.
    open: Option<String>,
    lines: Vec<plc_runtime_client::LogLine>,
    message: Option<String>,
    asked: Option<Instant>,
    filter: String,
    /// Stays at the newest line while the user has not scrolled up.
    follow: bool,
}

impl LogView {
    /// Opens the log of `name` and reads it at once.
    pub fn open(&mut self, name: &str) {
        if self.open.as_deref() != Some(name) {
            self.lines.clear();
            self.message = None;
            self.filter.clear();
        }
        self.open = Some(name.to_owned());
        self.asked = None;
        self.follow = true;
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The request to send now, if the log is open and due.
    pub fn request(&mut self, now: Instant) -> Option<(&'static str, serde_json::Value)> {
        let name = self.open.as_ref()?;
        if self.asked.is_some_and(|at| now.duration_since(at) < EVERY) {
            return None;
        }
        self.asked = Some(now);
        Some((plc_runtime_client::SERVICE_LOG_METHOD, serde_json::json!({ "name": name })))
    }

    /// The answer to [`Self::request`]; one for another service (the window changed) is dropped.
    pub fn receive(&mut self, result: Result<serde_json::Value, String>) {
        match result.and_then(|value| {
            serde_json::from_value::<plc_runtime_client::ServiceLog>(value).map_err(|e| e.to_string())
        }) {
            Ok(log) if self.open.as_deref() == Some(log.name.as_str()) => {
                self.lines = log.lines;
                self.message = None;
            }
            Ok(_) => {}
            Err(error) => self.message = Some(error),
        }
    }

    /// The lines that match the filter (case does not matter).
    pub fn shown(&self) -> Vec<&plc_runtime_client::LogLine> {
        let filter = self.filter.trim().to_lowercase();
        self.lines
            .iter()
            .filter(|line| filter.is_empty() || line.text.to_lowercase().contains(&filter))
            .collect()
    }

    /// The shown lines as text, each with its local time.
    pub fn text(&self) -> String {
        self.shown()
            .iter()
            .map(|line| format!("{}  {}", plc_studio::visu_alarms::local_text_of(line.time_ms), line.text))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The window; closing it stops the reading.
    pub fn window(&mut self, ctx: &egui::Context) {
        let Some(name) = self.open.clone() else {
            return;
        };
        let tr = crate::i18n::tr;
        let mut open = true;
        egui::Window::new(crate::i18n::format("Logg · {}", &[&name]))
            .id(egui::Id::unique("service-log-window"))
            .open(&mut open)
            .default_size([760.0, 420.0])
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(crate::theme::field(&mut self.filter).hint_text(crate::theme::hint(tr("Søk i loggen …"))).desired_width(252.0));
                    ui.checkbox(&mut self.follow, tr("Følg nyeste linje"));
                    if ui.button(tr("Kopier")).on_hover_text(tr("Kopierer linjene som vises, med tid.")).clicked() {
                        ui.ctx().copy_text(self.text());
                    }
                    ui.weak(crate::i18n::format("{} linjer", &[&self.lines.len().to_string()]));
                });
                ui.weak(tr("Det tjenesten skrev på PLS-en, de siste 300 linjene, også fra før den startet på nytt. Leses på nytt hvert 2. sekund mens vinduet er åpent."));
                if let Some(message) = &self.message {
                    ui.colored_label(crate::theme::error(), message);
                }
                ui.separator();
                let shown = self.shown();
                if shown.is_empty() {
                    ui.weak(if self.lines.is_empty() { tr("Tjenesten har ikke skrevet noe ennå.") } else { tr("Ingen linjer passer søket.") });
                    return;
                }
                let row = ui.text_style_height(&egui::TextStyle::Monospace);
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .stick_to_bottom(self.follow)
                    .show_rows(ui, row, shown.len(), |ui, range| {
                        for line in &shown[range] {
                            ui.horizontal(|ui| {
                                ui.weak(egui::RichText::new(plc_studio::visu_alarms::local_text_of(line.time_ms)).monospace());
                                let color = if line.text.starts_with("procerion-runtime:") { crate::theme::warning() } else { crate::theme::text() };
                                ui.add(egui::Label::new(egui::RichText::new(&line.text).monospace().color(color)).extend());
                            });
                        }
                    });
            });
        if !open {
            self.open = None;
            self.lines.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_log_is_read_every_two_seconds_and_filtered() {
        let mut view = LogView::default();
        let now = Instant::now();
        assert!(view.request(now).is_none(), "nothing is open");
        view.open("extension:org.procerion.ocpp");
        let (method, params) = view.request(now).unwrap();
        assert_eq!(method, "runtime.services.log");
        assert_eq!(params["name"], "extension:org.procerion.ocpp");
        assert!(view.request(now + Duration::from_secs(1)).is_none());
        assert!(view.request(now + Duration::from_secs(2)).is_some());
        view.receive(Ok(serde_json::json!({"name": "extension:org.procerion.ocpp", "lines": [
            {"time_ms": 1_797_000_000_000u64, "text": "CP1 connected"},
            {"time_ms": 1_797_000_001_000u64, "text": "CP1 refused the charging profile"},
        ]})));
        assert_eq!(view.shown().len(), 2);
        view.filter = "REFUSED".into();
        assert_eq!(view.shown().len(), 1);
        assert!(view.text().ends_with("CP1 refused the charging profile"));
        // An answer for another service, from before the window changed, is dropped.
        view.open("hmi-gateway");
        view.receive(Ok(serde_json::json!({"name": "extension:org.procerion.ocpp", "lines": [{"time_ms": 1, "text": "old"}]})));
        assert!(view.shown().is_empty() && view.filter.is_empty());
        view.receive(Err("no helper process hmi-gateway runs here".into()));
        assert!(view.message.is_some());
    }
}
