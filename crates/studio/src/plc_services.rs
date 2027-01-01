//! PLC services set up in Studio (Studio 0.999.126, runtime v0.24.0): the Modbus TCP server,
//! the status page and Modbus RTU lines of a Procerion runtime. They go to the PLC with the
//! next upload as `plc-services.json` and replace the runtime configuration's
//! `modbus_server` and `status_page`; the RTU lines are added to the couplers.
use eframe::egui;
use serde::{Deserialize, Serialize};

pub const FILE: &str = "plc-services.json";
/// The first runtime that reads the file.
pub const RUNTIME: [u64; 3] = [0, 24, 0];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modbus_server: Option<ModbusServer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_page: Option<StatusPage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modbus_rtu: Vec<RtuLine>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModbusServer {
    pub port: u16,
    #[serde(default)]
    pub writable: bool,
    /// Client addresses, separated by commas; empty: any.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub allow: String,
}

impl Default for ModbusServer {
    fn default() -> Self {
        Self { port: 502, writable: false, allow: String::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StatusPage {
    pub port: u16,
    #[serde(default = "default_lines")]
    pub log_lines: usize,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub allow: String,
}

fn default_lines() -> usize {
    40
}

impl Default for StatusPage {
    fn default() -> Self {
        Self { port: 8080, log_lines: 40, allow: String::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RtuLine {
    pub port: String,
    pub input_offset: u32,
    pub output_offset: u32,
    pub cycle_ms: u64,
    pub timeout_ms: u64,
    pub baud: u32,
    /// `none`, `even` or `odd`.
    pub parity: String,
    pub stop_bits: u8,
    pub slaves: Vec<Slave>,
}

impl RtuLine {
    fn new(offset: u32) -> Self {
        Self {
            port: "/dev/ttyO0".into(),
            input_offset: offset,
            output_offset: offset,
            cycle_ms: 100,
            timeout_ms: 200,
            baud: 19200,
            parity: "even".into(),
            stop_bits: 1,
            slaves: vec![Slave { unit: 1, read: vec![Block { function: 3, start: 0, count: 1 }], write: Vec::new() }],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slave {
    pub unit: u8,
    #[serde(default)]
    pub read: Vec<Block>,
    #[serde(default)]
    pub write: Vec<Block>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Block {
    pub function: u8,
    pub start: u16,
    pub count: u16,
}

impl Block {
    fn bits(&self) -> bool {
        matches!(self.function, 1 | 2 | 5 | 15)
    }

    fn bytes(&self) -> u32 {
        if self.bits() {
            self.count.div_ceil(8) as u32
        } else {
            self.count as u32 * 2
        }
    }

    fn function_text(function: u8) -> &'static str {
        match function {
            1 => "1 · coils",
            2 => "2 · discrete inputs",
            3 => "3 · holding registers",
            4 => "4 · input registers",
            5 => "5 · one coil",
            6 => "6 · one register",
            15 => "15 · coils",
            16 => "16 · registers",
            _ => "?",
        }
    }
}

/// Where a block lands in the image: `%IW1500–%IW1503`, `%IX3000.0–%IX3001.7`, or bytes when a
/// word block does not start on an even byte.
fn place(area: char, offset: u32, block: &Block) -> String {
    let end = offset + block.bytes() - 1;
    if block.bits() {
        let last_bit = (block.count as u32 - 1) % 8;
        format!("%{area}X{offset}.0–%{area}X{end}.{last_bit}")
    } else if offset.is_multiple_of(2) {
        format!("%{area}W{}–%{area}W{}", offset / 2, (end - 1) / 2)
    } else {
        format!("%{area}B{offset}–%{area}B{end}")
    }
}

/// The image places of a line's blocks, in order: (unit, read?, block, place).
pub fn places(line: &RtuLine) -> Vec<(u8, bool, Block, String)> {
    let (mut input, mut output) = (line.input_offset, line.output_offset);
    let mut result = Vec::new();
    for slave in &line.slaves {
        for block in &slave.read {
            result.push((slave.unit, true, *block, place('I', input, block)));
            input += block.bytes();
        }
        for block in &slave.write {
            result.push((slave.unit, false, *block, place('Q', output, block)));
            output += block.bytes();
        }
    }
    result
}

fn addresses(text: &str, what: &str) -> Result<Vec<String>, String> {
    text.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.parse::<std::net::IpAddr>().map(|ip| ip.to_string()).map_err(|_| format!("{what}: «{s}» is not an IP address")))
        .collect()
}

impl Settings {
    /// What the settings keep from being uploaded.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if let Some(server) = &self.modbus_server {
            if let Err(error) = addresses(&server.allow, "Modbus server") {
                problems.push(error);
            }
        }
        if let Some(page) = &self.status_page {
            if let Err(error) = addresses(&page.allow, "Status page") {
                problems.push(error);
            }
            if self.modbus_server.as_ref().is_some_and(|s| s.port == page.port) {
                problems.push("The Modbus server and the status page need different ports.".into());
            }
        }
        for (index, line) in self.modbus_rtu.iter().enumerate() {
            let name = format!("RTU line {}", index + 1);
            if line.port.trim().is_empty() {
                problems.push(format!("{name}: no serial port."));
            }
            if line.input_offset == 0 || line.output_offset == 0 {
                problems.push(format!("{name}: offset 0 is the runtime's own I/O."));
            }
            if line.slaves.is_empty() {
                problems.push(format!("{name}: no slave."));
            }
            for slave in &line.slaves {
                if !(1..=247).contains(&slave.unit) {
                    problems.push(format!("{name}: unit {} (1–247).", slave.unit));
                }
                for block in slave.read.iter().chain(&slave.write) {
                    let limit = match block.function {
                        1 | 2 => 2000,
                        3 | 4 => 125,
                        5 | 6 => 1,
                        15 => 1968,
                        16 => 123,
                        _ => 0,
                    };
                    if block.count == 0 || block.count > limit {
                        problems.push(format!("{name}, unit {}: function {} takes 1–{limit}.", slave.unit, block.function));
                    }
                }
            }
            if index > 0 && line.input_offset <= self.modbus_rtu[index - 1].input_offset {
                problems.push(format!("{name}: its offsets must be above the line before it."));
            }
        }
        problems
    }

    /// `plc-services.json`.
    pub fn file(&self) -> Result<String, String> {
        if let Some(problem) = self.problems().into_iter().next() {
            return Err(format!("PLC services: {problem}"));
        }
        let mut json = serde_json::json!({"format": 1});
        if let Some(server) = &self.modbus_server {
            json["modbus_server"] = serde_json::json!({
                "listen": format!("0.0.0.0:{}", server.port),
                "writable": server.writable,
                "allow": addresses(&server.allow, "")?,
            });
        }
        if let Some(page) = &self.status_page {
            json["status_page"] = serde_json::json!({
                "listen": format!("0.0.0.0:{}", page.port),
                "log_lines": page.log_lines,
                "allow": addresses(&page.allow, "")?,
            });
        }
        if !self.modbus_rtu.is_empty() {
            json["modbus_rtu"] = serde_json::to_value(&self.modbus_rtu).map_err(|e| e.to_string())?;
        }
        serde_json::to_string_pretty(&json).map_err(|e| e.to_string())
    }
}

/// Whether the runtime (its reported version) reads `plc-services.json`.
pub fn supported(version: &str) -> bool {
    version_at_least(version, &RUNTIME)
}

/// The runtime that serves the status page and the HMI gateway over HTTPS with the control
/// port's certificate.
pub const HTTPS_RUNTIME: [u64; 3] = [0, 72, 0];

/// `https` when the PLC's pages are encrypted: the control port uses TLS (`tls://`) and the
/// runtime (when known) is v0.72.0 or newer; else `http`.
pub fn web_scheme(endpoint: &str, version: Option<&str>) -> &'static str {
    let tls = endpoint.trim().starts_with("tls://");
    match tls && version.is_none_or(|version| version_at_least(version, &HTTPS_RUNTIME)) {
        true => "https",
        false => "http",
    }
}

/// Whether `version` ("procerion-runtime 0.24.0", "v0.24.1") is at least `wanted`.
pub fn version_at_least(version: &str, wanted: &[u64]) -> bool {
    let Some(word) = version
        .split_whitespace()
        .map(|w| w.trim_start_matches('v'))
        .find(|w| w.starts_with(|c: char| c.is_ascii_digit()))
    else {
        return false;
    };
    let numbers: Vec<u64> = word.split(['-', '+']).next().unwrap_or("").split('.').map(|p| p.parse().unwrap_or(0)).collect();
    numbers.as_slice() >= wanted
}

fn caption(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(crate::i18n::tr(text)).color(crate::theme::muted()));
}

/// The settings on the Runtime connection page. `settings` is `None` while the runtime
/// configuration decides; `host` is the PLC's address and `scheme` its [`web_scheme`], for the
/// page's link.
pub fn show(ui: &mut egui::Ui, settings: &mut Option<Settings>, host: &str, scheme: &str) {
    let mut managed = settings.is_some();
    if ui
        .checkbox(&mut managed, crate::i18n::tr("Set up the PLC services here"))
        .on_hover_text(crate::i18n::tr("With the next upload Studio sends these settings; they replace the Modbus server and status page in the PLC's runtime.json, and the RTU lines join the couplers. Runtime v0.24.0 or newer."))
        .changed()
    {
        *settings = managed.then(Settings::default);
    }
    let Some(settings) = settings else {
        ui.label(egui::RichText::new(crate::i18n::tr("Off: the PLC's runtime.json decides.")).small().color(crate::theme::muted()));
        return;
    };
    ui.add_space(6.);
    // Modbus TCP server.
    let mut on = settings.modbus_server.is_some();
    if ui.checkbox(&mut on, egui::RichText::new(crate::i18n::tr("Modbus TCP server")).strong()).changed() {
        settings.modbus_server = on.then(ModbusServer::default);
    }
    if let Some(server) = &mut settings.modbus_server {
        egui::Grid::new("plc-services-modbus").num_columns(2).spacing([16., 6.]).show(ui, |ui| {
            caption(ui, "Port");
            ui.add(egui::DragValue::new(&mut server.port).range(1..=65535));
            ui.end_row();
            caption(ui, "Writes");
            ui.checkbox(&mut server.writable, crate::i18n::tr("Clients may write coils and holding registers"));
            ui.end_row();
            caption(ui, "Allowed clients");
            ui.add(crate::theme::field(&mut server.allow).hint_text(crate::theme::hint(crate::i18n::tr("any; or 192.168.10.20,…"))).desired_width(272.));
            ui.end_row();
        });
        ui.label(egui::RichText::new(crate::i18n::tr("OpenPLC's addresses: coils %QX, discrete inputs %IX, input registers %IW, holding registers 0–1023 %QW and from 1024 %MW. Modbus has no login.")).small().color(crate::theme::muted()));
    }
    ui.add_space(8.);
    // Status page.
    let mut on = settings.status_page.is_some();
    if ui.checkbox(&mut on, egui::RichText::new(crate::i18n::tr("Status page")).strong()).changed() {
        settings.status_page = on.then(StatusPage::default);
    }
    if let Some(page) = &mut settings.status_page {
        egui::Grid::new("plc-services-page").num_columns(2).spacing([16., 6.]).show(ui, |ui| {
            caption(ui, "Port");
            ui.add(egui::DragValue::new(&mut page.port).range(1..=65535));
            ui.end_row();
            caption(ui, "Log lines");
            ui.add(egui::DragValue::new(&mut page.log_lines).range(0..=500));
            ui.end_row();
            caption(ui, "Allowed browsers");
            ui.add(crate::theme::field(&mut page.allow).hint_text(crate::theme::hint(crate::i18n::tr("any; or 192.168.10.20,…"))).desired_width(272.));
            ui.end_row();
        });
        ui.horizontal(|ui| {
            caption(ui, "Opens at");
            ui.monospace(format!("{scheme}://{host}:{}/", page.port));
        });
    }
    ui.add_space(8.);
    // Modbus RTU lines.
    ui.label(egui::RichText::new(crate::i18n::tr("Modbus RTU master")).strong());
    let mut remove_line = None;
    for (index, line) in settings.modbus_rtu.iter_mut().enumerate() {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(crate::i18n::format("Line {}", &[&(index + 1).to_string()])).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::icons::tool(ui, true, "delete", "Remove the RTU line").clicked() {
                        remove_line = Some(index);
                    }
                });
            });
            egui::Grid::new(("plc-services-rtu", index)).num_columns(4).spacing([12., 6.]).show(ui, |ui| {
                caption(ui, "Serial port");
                ui.add(crate::theme::field(&mut line.port).hint_text(crate::theme::hint("/dev/ttyO0, COM3")).desired_width(152.));
                caption(ui, "Baud");
                egui::ComboBox::from_id_salt(("rtu-baud", index)).selected_text(line.baud.to_string()).show_ui(ui, |ui| {
                    for baud in [1200, 2400, 4800, 9600, 19200, 38400, 57600, 115200] {
                        ui.selectable_value(&mut line.baud, baud, baud.to_string());
                    }
                });
                ui.end_row();
                caption(ui, "Parity");
                egui::ComboBox::from_id_salt(("rtu-parity", index)).selected_text(&line.parity).show_ui(ui, |ui| {
                    for parity in ["none", "even", "odd"] {
                        ui.selectable_value(&mut line.parity, parity.to_string(), parity);
                    }
                });
                caption(ui, "Stop bits");
                egui::ComboBox::from_id_salt(("rtu-stop", index)).selected_text(line.stop_bits.to_string()).show_ui(ui, |ui| {
                    ui.selectable_value(&mut line.stop_bits, 1, "1");
                    ui.selectable_value(&mut line.stop_bits, 2, "2");
                });
                ui.end_row();
                caption(ui, "Cycle");
                ui.add(egui::DragValue::new(&mut line.cycle_ms).range(10..=60_000).suffix(" ms"));
                caption(ui, "Time-out");
                ui.add(egui::DragValue::new(&mut line.timeout_ms).range(20..=5000).suffix(" ms"));
                ui.end_row();
                caption(ui, "Input bytes from");
                ui.add(egui::DragValue::new(&mut line.input_offset).range(1..=65000));
                caption(ui, "Output bytes from");
                ui.add(egui::DragValue::new(&mut line.output_offset).range(1..=65000));
                ui.end_row();
            });
            let places = places(line);
            let mut place = places.iter();
            let mut remove_slave = None;
            for (s, slave) in line.slaves.iter_mut().enumerate() {
                ui.add_space(4.);
                ui.horizontal(|ui| {
                    caption(ui, "Slave unit");
                    ui.add(egui::DragValue::new(&mut slave.unit).range(1..=247));
                    if ui.small_button(crate::i18n::tr("+ Read")).clicked() {
                        slave.read.push(Block { function: 3, start: 0, count: 1 });
                    }
                    if ui.small_button(crate::i18n::tr("+ Write")).clicked() {
                        slave.write.push(Block { function: 16, start: 0, count: 1 });
                    }
                    if crate::icons::tool(ui, true, "delete", "Remove the slave").clicked() {
                        remove_slave = Some(s);
                    }
                });
                for (kind, blocks, functions) in [(true, &mut slave.read, &[1u8, 2, 3, 4][..]), (false, &mut slave.write, &[5u8, 6, 15, 16][..])] {
                    let mut remove = None;
                    for (b, block) in blocks.iter_mut().enumerate() {
                        let at = place.next().map(|p| p.3.clone()).unwrap_or_default();
                        ui.horizontal(|ui| {
                            ui.add_space(16.);
                            ui.label(crate::i18n::tr(if kind { "Read" } else { "Write" }));
                            egui::ComboBox::from_id_salt(("rtu-function", index, s, kind, b))
                                .selected_text(Block::function_text(block.function))
                                .width(150.)
                                .show_ui(ui, |ui| {
                                    for &function in functions {
                                        ui.selectable_value(&mut block.function, function, Block::function_text(function));
                                    }
                                });
                            caption(ui, "from");
                            ui.add(egui::DragValue::new(&mut block.start));
                            caption(ui, "count");
                            ui.add(egui::DragValue::new(&mut block.count).range(1..=2000));
                            ui.monospace(at);
                            if crate::icons::tool(ui, true, "delete", "Remove the block").clicked() {
                                remove = Some(b);
                            }
                        });
                    }
                    if let Some(b) = remove {
                        blocks.remove(b);
                    }
                }
            }
            if let Some(s) = remove_slave {
                line.slaves.remove(s);
            }
            if ui.small_button(crate::i18n::tr("+ Slave")).clicked() {
                let unit = line.slaves.iter().map(|s| s.unit).max().unwrap_or(0).saturating_add(1).min(247);
                line.slaves.push(Slave { unit, read: Vec::new(), write: Vec::new() });
            }
        });
    }
    if let Some(index) = remove_line {
        settings.modbus_rtu.remove(index);
    }
    if ui.button(crate::i18n::tr("+ RTU line")).clicked() {
        let offset = settings.modbus_rtu.last().map(|l| l.input_offset + 1000).unwrap_or(3000).min(64000);
        settings.modbus_rtu.push(RtuLine::new(offset));
    }
    for problem in settings.problems() {
        ui.colored_label(crate::theme::warning(), format!("⚠ {problem}"));
    }
    ui.label(egui::RichText::new(crate::i18n::tr("Changes reach the PLC with the next upload.")).small().color(crate::theme::muted()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_carries_what_is_on_and_the_places_follow_the_blocks() {
        let mut settings = Settings { modbus_server: Some(ModbusServer { allow: "192.168.10.20".into(), ..Default::default() }), ..Default::default() };
        let mut line = RtuLine::new(3000);
        line.slaves[0].read = vec![Block { function: 2, start: 0, count: 12 }, Block { function: 3, start: 0, count: 4 }];
        line.slaves[0].write = vec![Block { function: 16, start: 10, count: 2 }];
        settings.modbus_rtu.push(line.clone());
        let file: serde_json::Value = serde_json::from_str(&settings.file().unwrap()).unwrap();
        assert_eq!(file["format"], 1);
        assert_eq!(file["modbus_server"]["listen"], "0.0.0.0:502");
        assert_eq!(file["modbus_server"]["allow"][0], "192.168.10.20");
        assert!(file.get("status_page").is_none());
        assert_eq!(file["modbus_rtu"][0]["slaves"][0]["write"][0]["function"], 16);
        let places = places(&line);
        assert_eq!(places[0].3, "%IX3000.0–%IX3001.3");
        assert_eq!(places[1].3, "%IW1501–%IW1504");
        assert_eq!(places[2].3, "%QW1500–%QW1501");
        settings.modbus_server.as_mut().unwrap().allow = "nonsense".into();
        assert!(settings.file().is_err());
        settings.modbus_server.as_mut().unwrap().allow.clear();
        settings.status_page = Some(StatusPage { port: 502, ..Default::default() });
        assert!(settings.problems().iter().any(|p| p.contains("different ports")));
        // An odd start for words is given in bytes.
        assert_eq!(place('I', 3001, &Block { function: 3, start: 0, count: 2 }), "%IB3001–%IB3004");
    }

    #[test]
    fn the_runtime_must_be_new_enough() {
        assert!(supported("procerion-runtime 0.24.0"));
        assert!(supported("0.25.1"));
        assert!(!supported("procerion-runtime 0.23.0"));
        assert!(!supported("unknown"));
        // The pages are HTTPS with a TLS control port from runtime v0.72.0.
        assert_eq!(web_scheme("tls://plc:7400", Some("procerion-runtime 0.72.0")), "https");
        assert_eq!(web_scheme("tls://plc:7400", None), "https");
        assert_eq!(web_scheme("tls://plc:7400", Some("procerion-runtime 0.71.0")), "http");
        assert_eq!(web_scheme("http://127.0.0.1:7400", Some("0.72.0")), "http");
    }
}

#[cfg(test)]
mod render_tests {
    use super::*;

    #[test]
    fn the_settings_show_each_service_and_the_places_of_the_blocks() {
        let mut settings = Some(Settings {
            modbus_server: Some(ModbusServer::default()),
            status_page: Some(StatusPage::default()),
            modbus_rtu: vec![RtuLine::new(3000)],
        });
        let ctx = egui::Context::default();
        let mut text = String::new();
        fn extract(shape: &egui::Shape, text: &mut String) {
            match shape {
                egui::Shape::Text(t) => {
                    text.push_str(&t.galley.job.text);
                    text.push('\n');
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| extract(s, text)),
                _ => {}
            }
        }
        for _ in 0..2 {
            let output = procerion_ui::preview::run(&ctx, 
                egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200., 1400.))), ..Default::default() },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut settings, "192.168.10.90", "https"));
                },
            );
            text.clear();
            for shape in output.shapes {
                extract(&shape.shape, &mut text);
            }
        }
        for expected in ["https://192.168.10.90:8080/", "%IW1500–%IW1500", "/dev/ttyO0"] {
            assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
        }
        assert!(text.contains(crate::i18n::tr("Modbus TCP server")), "{text}");
    }
}
