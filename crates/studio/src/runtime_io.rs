//! Explicit project-owned, runtime-side Modbus configuration. Import never deploys.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub enabled: bool,
    pub json: String,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Device {
    name: String,
    protocol: String,
    config: Settings,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    #[serde(rename = "type")]
    kind: String,
    transport: String,
    host: String,
    port: u16,
    timeout_ms: u32,
    slave_id: u8,
    io_points: Vec<Point>,
}
impl Settings {
    fn matches(&self, coupler: &crate::io_topology::Coupler) -> bool {
        coupler
            .endpoint
            .parse::<std::net::SocketAddr>()
            .is_ok_and(|peer| {
                self.host
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|host| peer.ip() == host)
                    && peer.port() == self.port
                    && coupler.unit == self.slave_id
            })
    }
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Point {
    fc: u8,
    offset: String,
    iec_location: String,
    len: u16,
    cycle_time_ms: u32,
    error_handling: String,
}
pub(crate) fn location(text: &str) -> Result<(char, u32), String> {
    static PATTERN: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = PATTERN.get_or_init(|| regex::Regex::new(r"(?i)^%([IQ])X([0-9]+)\.([0-7])$").unwrap());
    let c = re
        .captures(text)
        .ok_or("Only explicit %IXbyte.bit / %QXbyte.bit BOOL locations are supported")?;
    let byte: u32 = c[2].parse().map_err(|_| "Invalid IEC byte")?;
    if byte > 1023 {
        return Err("IEC byte exceeds supported I/O buffer".into());
    }
    Ok((
        c[1].chars().next().unwrap().to_ascii_uppercase(),
        byte * 8 + c[3].parse::<u32>().unwrap(),
    ))
}
// W and D inputs have separate 1024-element runtime buffers.
pub(crate) fn point_location(text: &str) -> Result<(char, char, u32), String> {
    if let Ok((area,index))=location(text){return Ok((area,'X',index));}
    let upper=text.to_ascii_uppercase();
    let (kind,index)=if let Some(index)=upper.strip_prefix("%IW"){('W',index)}else if let Some(index)=upper.strip_prefix("%ID"){('D',index)}else{return Err("Expected BOOL %IXbyte.bit / %QXbyte.bit, INT %IWindex or DINT %IDindex".into());};
    if index.is_empty()||!index.bytes().all(|b|b.is_ascii_digit()){return Err("Invalid register input index".into());}
    let index:u32=index.parse().map_err(|_|"Invalid register input index")?;
    if index>=1024{return Err("Register input index exceeds runtime buffer".into());}
    Ok(('I',kind,index))
}
pub(crate) fn point_datatype(kind:char)->&'static str {match kind {'D'=>"DINT",'W'=>"INT",_=>"BOOL"}}
pub(crate) fn point_address(area: char, kind: char, index: u32) -> String {
    if kind == 'X' {
        format!("%{area}X{}.{}", index / 8, index % 8)
    } else {
        format!("%{area}{kind}{index}")
    }
}
impl Config {
    pub fn import(json: String) -> Result<Self, String> {
        let result = Self {
            enabled: false,
            json,
        };
        result.validate()?;
        Ok(result)
    }
    fn devices(&self) -> Result<Vec<Device>, String> {
        if self.json.len() > 256 * 1024 {
            return Err("Runtime I/O configuration exceeds 256 KiB".into());
        }
        serde_json::from_str(&self.json).map_err(|e| format!("Invalid Modbus configuration: {e}"))
    }
    pub fn validate(&self) -> Result<(), String> {
        let devices = self.devices()?;
        if devices.is_empty() || devices.len() > 16 {
            return Err("Runtime I/O needs 1..=16 devices".into());
        }
        let mut peers = BTreeSet::new();
        let mut names = BTreeSet::new();
        let mut locations = BTreeSet::new();
        for device in devices {
            let c = device.config;
            if device.name.trim().is_empty()
                || !names.insert(device.name)
                || device.protocol != "MODBUS"
                || c.kind != "SLAVE"
                || c.transport != "tcp"
            {
                return Err("Only uniquely named Modbus TCP slave devices are supported".into());
            }
            let host: std::net::IpAddr = c
                .host
                .parse()
                .map_err(|_| "Runtime I/O host must be a numeric IP address")?;
            if c.port == 0
                || !(100..=5000).contains(&c.timeout_ms)
                || !peers.insert((host, c.port, c.slave_id))
                || c.io_points.is_empty()
                || c.io_points.len() > 128
            {
                return Err("Invalid or duplicate Modbus peer, timeout or point count".into());
            }
            let mut writes = BTreeSet::new();
            for point in c.io_points {
                let (area, kind, start) = point_location(&point.iec_location)?;
                let writing = matches!(point.fc, 5 | 15);
                if (kind == 'X' && !matches!(point.fc, 1 | 2 | 5 | 15))
                    || (kind == 'D' && (point.fc != 3 || point.len > 62))
                    || (kind == 'W' && (!matches!(point.fc,3|4)||point.len>125))
                    || (writing && area != 'Q')
                    || (!writing && area != 'I')
                    || point.len == 0
                    || point.len > 128
                    || (point.fc == 5 && point.len != 1)
                    || !(10..=60000).contains(&point.cycle_time_ms)
                    || point.error_handling != "keep-last-value"
                {
                    return Err(
                        "Unsupported point, direction, length, interval or error policy".into(),
                    );
                }
                let offset = if let Some(hex) = point
                    .offset
                    .strip_prefix("0x")
                    .or_else(|| point.offset.strip_prefix("0X"))
                {
                    u32::from_str_radix(hex, 16)
                } else {
                    point.offset.parse::<u32>()
                }
                .map_err(|_| "Invalid Modbus offset")?;
                if offset > 65535
                    || offset + u32::from(point.len) * if kind == 'D' { 2 } else { 1 } > 65536
                    || start + u32::from(point.len) > if kind != 'X' { 1024 } else { 8192 }
                {
                    return Err("Modbus or IEC point range exceeds buffer".into());
                }
                for i in 0..u32::from(point.len) {
                    if !locations.insert((area, kind, start + i)) {
                        return Err("Overlapping IEC runtime I/O locations".into());
                    }
                    if writing && !writes.insert(offset + i) {
                        return Err("Overlapping remote output writes".into());
                    }
                }
            }
        }
        Ok(())
    }
    pub fn validate_source(&self, source: &str) -> Result<(), String> {
        self.source_findings(source)
            .into_iter()
            .next()
            .map_or(Ok(()), Err)
    }
    pub fn source_findings(&self, source: &str) -> Vec<String> {
        if let Err(error) = self.validate() {
            return vec![error];
        }
        if !self.enabled {
            return Vec::new();
        }
        let mut bytes = source.as_bytes().to_vec();
        for token in st_language::lex(source, st_language::Dialect::Portable) {
            if matches!(
                token.kind,
                st_language::Kind::Comment | st_language::Kind::String
            ) {
                bytes[token.bytes].fill(b' ');
            }
        }
        let clean = String::from_utf8(bytes).expect("Blanked token spans preserve UTF-8");
        let re = regex::Regex::new(
            r"(?i)\bAT\s*(%[IQ]X[0-9]+\.[0-7]|%I[WD][0-9]+)\s*:\s*([a-z_][a-z_0-9]*)\b",
        )
        .unwrap();
        let mut declared = std::collections::BTreeMap::new();
        for capture in re.captures_iter(&clean) {
            let key = match point_location(&capture[1]) {
                Ok(value) => value,
                Err(error) => return vec![error],
            };
            if declared
                .insert(key, capture[2].to_ascii_uppercase())
                .is_some()
            {
                return vec!["Duplicate located declaration in build source".into()];
            }
        }
        let mut issues = Vec::new();
        for device in self.devices().expect("Validated configuration") {
            for point in device.config.io_points {
                let (area, kind, start) =
                    point_location(&point.iec_location).expect("Validated location");
                let datatype = point_datatype(kind);
                for index in start..start + u32::from(point.len) {
                    if declared.get(&(area, kind, index)).map(String::as_str) != Some(datatype) {
                        issues.push(format!("Runtime I/O requires a {datatype} declaration AT {} in the build source", point_address(area, kind, index)));
                    }
                }
            }
        }
        if issues.len() > 128 {
            let omitted = issues.len() - 128;
            issues.truncate(128);
            issues.push(format!("{omitted} additional runtime I/O declaration issues are hidden. Fix the listed addresses to reveal more."));
        }
        issues
    }
    pub fn summary(&self) -> String {
        match self.devices() {
            Ok(devices) => crate::i18n::format(
                "{} enhet(er), {} punkt(er)",
                &[
                    &devices.len().to_string(),
                    &devices
                        .iter()
                        .map(|d| d.config.io_points.len())
                        .sum::<usize>()
                        .to_string(),
                ],
            ),
            Err(_) => crate::i18n::tr("Ugyldig konfigurasjon").into(),
        }
    }
}
/// The button that takes a finished configuration from a file.
pub fn import_button(ui: &mut eframe::egui::Ui, config: &mut Option<Config>) -> Option<String> {
    if !ui
        .button(crate::i18n::tr("Import Modbus configuration…"))
        .on_hover_text(crate::i18n::tr("Explicit runtime-owned Modbus TCP BOOL and read-only FC03/FC04 INT and FC03 DINT configuration. Import and editing do not contact devices; upload and start activate it."))
        .clicked()
    {
        return None;
    }
    let path = rfd::FileDialog::new()
        .add_filter("JSON", &["json"])
        .pick_file()?;
    let result = std::fs::metadata(&path)
        .map_err(|e| e.to_string())
        .and_then(|m| {
            if m.len() > 256 * 1024 {
                Err(crate::i18n::tr("Configuration is too large").into())
            } else {
                std::fs::read_to_string(&path).map_err(|e| e.to_string())
            }
        })
        .and_then(Config::import);
    Some(match result {
        Ok(value) => {
            *config = Some(value);
            crate::i18n::tr("Runtime I/O imported; enable inclusion and rebuild to use it").into()
        }
        Err(error) => error,
    })
}

/// Whether the configuration goes with the program, what is in it, and removing it.
pub fn show(ui: &mut eframe::egui::Ui, config: &mut Option<Config>) {
    let mut remove = false;
    if let Some(value) = config {
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(
                &mut value.enabled,
                crate::i18n::tr("Include Modbus configuration in program uploads"),
            )
            .on_hover_text(crate::i18n::tr("This runtime setup includes all Modbus peers on this PLC, including external data services."));
            crate::theme::note(ui, value.summary());
            procerion_ui::menu::button(ui, crate::i18n::tr("Details"), |ui| {
                ui.monospace(&value.json);
            });
            remove = crate::page::danger(
                ui,
                true,
                crate::i18n::tr("Remove all runtime I/O configuration"),
            )
            .clicked();
        });
        if let Ok(devices) = value.devices() {
            for device in devices {
                for point in device
                    .config
                    .io_points
                    .iter()
                    .filter(|point| matches!(point.fc, 3 | 4))
                {
                    let kind = point_location(&point.iec_location)
                        .expect("Validated location")
                        .1;
                    crate::theme::note(ui, crate::i18n::format("{} · FC{} · {} · {} {} / {} registers · {} ms", &[&device.name.to_string(), &format!("{:02}", point.fc), &point.iec_location.to_string(), &point.len.to_string(), (point_datatype(kind)), &(u32::from(point.len) * if kind=='D'{2}else{1}).to_string(), &point.cycle_time_ms.to_string()]));
                }
            }
        }
    }
    if remove {
        *config = None;
    }
}
#[path = "runtime_io_details.rs"]
mod details;
pub struct DintDeclarationRequest {
    pub config: Config,
    pub source: std::sync::Arc<str>,
    pub first: u32,
    pub count: u16,
}
pub enum OverviewAction {
    Source(crate::runtime_io_source::Request),
    Declare(DintDeclarationRequest),
    Edit(datasource::EditRequest),
    Remove(datasource::EditRequest),
    Probe(datasource::EditRequest),
}
impl Config {
    fn declaration_request(
        &self,
        source: &str,
        address: &str,
        whole_block: bool,
    ) -> Option<DintDeclarationRequest> {
        self.validate().ok()?;
        let (_, kind, index) = point_location(address).ok()?;
        if kind != 'D' {
            return None;
        }
        for device in self.devices().ok()? {
            for point in device.config.io_points {
                if point.fc != 3 || !point_location(&point.iec_location).is_ok_and(|(_,kind,_)|kind=='D') {
                    continue;
                }
                let (_, _, start) = point_location(&point.iec_location).ok()?;
                if index >= start && index < start + u32::from(point.len) {
                    return Some(DintDeclarationRequest {
                        config: self.clone(),
                        source: std::sync::Arc::from(source),
                        first: if whole_block { start } else { index },
                        count: if whole_block { point.len } else { 1 },
                    });
                }
            }
        }
        None
    }
}
// Runtime-wide view, including software peers without a physical coupler.
struct OverviewRow {
    peer: String,
    endpoint: String,
    variable: String,
    plc: String,
    datatype: &'static str,
    remote: String,
    interval: String,
}
impl Config {
    fn overview(&self, source: &str) -> Result<Vec<OverviewRow>, String> {
        self.validate()?;
        let mut bytes = source.as_bytes().to_vec();
        for token in st_language::lex(source, st_language::Dialect::Portable) {
            if matches!(
                token.kind,
                st_language::Kind::Comment | st_language::Kind::String
            ) {
                bytes[token.bytes].fill(b' ');
            }
        }
        let clean = String::from_utf8(bytes).map_err(|_| "Invalid source encoding")?;
        let re=regex::Regex::new(r"(?i)\b([a-z_][a-z_0-9]*)\s+AT\s*(%[IQ]X[0-9]+\.[0-7]|%I[WD][0-9]+)\s*:\s*([a-z_][a-z_0-9]*)\b").unwrap();
        let names: Vec<_> = re
            .captures_iter(&clean)
            .filter_map(|capture| {
                let key = point_location(&capture[2]).ok()?;
                let expected = point_datatype(key.1);
                capture[3]
                    .eq_ignore_ascii_case(expected)
                    .then(|| (key, capture[1].to_owned()))
            })
            .collect();
        let mut rows = Vec::new();
        for device in self.devices()? {
            let settings = device.config;
            let endpoint = format!(
                "{}:{} · Unit {}",
                settings.host, settings.port, settings.slave_id
            );
            for point in settings.io_points {
                let (area, kind, start) = point_location(&point.iec_location)?;
                let offset = if let Some(hex) = point
                    .offset
                    .strip_prefix("0x")
                    .or_else(|| point.offset.strip_prefix("0X"))
                {
                    u32::from_str_radix(hex, 16).unwrap()
                } else {
                    point.offset.parse::<u32>().unwrap()
                };
                for i in 0..u32::from(point.len) {
                    let index = start + i;
                    let address = offset + i * if kind == 'D' { 2 } else { 1 };
                    let variables = names
                        .iter()
                        .filter(|(key, _)| *key == (area, kind, index))
                        .map(|(_, name)| name.as_str())
                        .collect::<Vec<_>>();
                    rows.push(OverviewRow {
                        peer: device.name.clone(),
                        endpoint: endpoint.clone(),
                        variable: if variables.is_empty() {
                            "Missing matching declaration".into()
                        } else {
                            variables.join(" / ")
                        },
                        plc: point_address(area, kind, index),
                        datatype: point_datatype(kind),
                        remote: format!(
                            "{} FC{:02} · {}{}",
                            if matches!(point.fc, 5 | 15) {
                                crate::i18n::tr("Write")
                            } else {
                                crate::i18n::tr("Read")
                            },
                            point.fc,
                            address,
                            if kind == 'D' {
                                format!("–{} · low word first", address + 1)
                            } else {
                                String::new()
                            }
                        ),
                        interval: format!("{} ms", point.cycle_time_ms),
                    });
                }
            }
        }
        Ok(rows)
    }
    pub fn show_overview(&self, ui: &mut eframe::egui::Ui, source: &str) -> Option<OverviewAction> {
        use eframe::egui;
        let mut request = None;
        let mut declare_request = None;
        let mut edit_request = None;
        let mut remove_request = None;
        let mut probe_request = None;
        let declarations = crate::runtime_io_source::lookup(ui.ctx(), source);
        let search_id = ui.scope_id().with("runtime-overview-search");
        let mut query = ui
            .ctx()
            .data_mut(|data| data.get_temp::<String>(search_id).unwrap_or_default());
        ui.horizontal(|ui| {
            ui.add(
                crate::theme::field(&mut query)
                    .hint_text(crate::theme::hint(crate::i18n::tr("Search peers, variables, PLC or Modbus addresses…")))
                    .desired_width(432.),
            );
            if !query.is_empty() && ui.button(crate::i18n::tr("Clear")).clicked() {
                query.clear();
            }
        });
        ui.ctx()
            .data_mut(|data| data.insert_temp(search_id, query.clone()));
        match self.overview(source) {
            Err(error) => {
                ui.colored_label(crate::theme::error(), error);
            }
            Ok(rows) => {
                let query = query.to_lowercase();
                let visible = rows
                    .iter()
                    .filter(|row| {
                        let text = format!(
                            "{} {} {} {} {} {}",
                            row.peer, row.endpoint, row.variable, row.plc, row.datatype, row.remote
                        )
                        .to_lowercase();
                        query.split_whitespace().all(|word| text.contains(word))
                    })
                    .collect::<Vec<_>>();
                crate::theme::note(ui, crate::i18n::format("{} / {} connections · {}", &[&(visible.len()).to_string(), &(rows.len()).to_string(), (if self.enabled {
                        crate::i18n::tr("Included in next build")
                    } else {
                        crate::i18n::tr("Excluded from builds")
                    })]));
                crate::theme::note(ui, crate::i18n::tr("Project configuration only; this does not confirm live values or deployment. Double-click a row to open its ST declaration."));
                let widths = [0.16, 0.18, 0.19, 0.10, 0.07, 0.23, 0.07];
                crate::theme::table_row(
                    ui,
                    &[
                        crate::i18n::tr("Peer"),
                        crate::i18n::tr("Endpoint"),
                        crate::i18n::tr("ST variable"),
                        crate::i18n::tr("PLC address"),
                        crate::i18n::tr("Type"),
                        crate::i18n::tr("Modbus (zero-based)"),
                        crate::i18n::tr("Poll"),
                    ],
                    &widths,
                    0,
                    false,
                    true,
                );
                let selected = details::selected(ui, self, source);
                egui::ScrollArea::vertical().id_salt("runtime-overview-rows").max_height(240.).show(ui,|ui| {
                    for (i,row) in visible.iter().enumerate() {
                        let declaration=declarations.get(&row.plc);
                        let response=crate::theme::table_row(ui,&[&row.peer,&row.endpoint,&row.variable,&row.plc,row.datatype,&row.remote,&row.interval],&widths,i,selected.as_deref()==Some(row.plc.as_str()),false);
                        if response.clicked() {details::select(ui,self,source,&row.plc,false);}
                        let response=response.on_hover_text(format!("{}\n{}\n{} · {} · {}\n{} · {}\n{}",row.peer,row.endpoint,row.variable,row.plc,row.datatype,row.remote,row.interval,if declaration.is_some() {crate::i18n::tr("Double-click or right-click to open the ST declaration.")} else {crate::i18n::tr("No unique declaration with the matching datatype. Resolve missing, wrong-type or duplicate AT declarations first.")}));
                        let mut reveal=response.double_clicked() && declaration.is_some();
                        procerion_ui::menu::context(&response, |ui| {
                            if row.datatype=="DINT" {
                                if ui.button(crate::i18n::tr("Read DINT block…")).clicked() {probe_request=Some(datasource::EditRequest {config:self.clone(),source:std::sync::Arc::from(source),address:row.plc.clone()});procerion_ui::menu::close(ui);}
                                if ui.button(crate::i18n::tr("Remove DINT block…")).clicked() {remove_request=Some(datasource::EditRequest {config:self.clone(),source:std::sync::Arc::from(source),address:row.plc.clone()});procerion_ui::menu::close(ui);}
                                if ui.button(crate::i18n::tr("Edit data source…")).clicked() {edit_request=Some(datasource::EditRequest {config:self.clone(),source:std::sync::Arc::from(source),address:row.plc.clone()});procerion_ui::menu::close(ui);}
                                if ui.button(crate::i18n::tr("Declare this DINT…")).clicked() {declare_request=self.declaration_request(source,&row.plc,false);procerion_ui::menu::close(ui);}
                                if ui.button(crate::i18n::tr("Declare DINT block…")).clicked() {declare_request=self.declaration_request(source,&row.plc,true);procerion_ui::menu::close(ui);}
                            }
                            if ui.button(crate::i18n::tr("Connection details…")).clicked() {details::select(ui,self,source,&row.plc,true);procerion_ui::menu::close(ui);}
                            if ui.add_enabled(declaration.is_some(),egui::Button::new(crate::i18n::tr("Go to ST declaration"))).clicked() {reveal=true;procerion_ui::menu::close(ui);}
                        });
                        if reveal {if let Some(diagnostic)=declaration {request=Some(crate::runtime_io_source::Request {source:declarations.source.clone(),diagnostic:diagnostic.clone()});}}
                    }
                });
                if visible.is_empty() {
                    ui.weak(crate::i18n::tr("No connections match this search."));
                }
                ui.horizontal_wrapped(|ui| {
                    if let Some(detail_request)=details::show(ui,self,source,&rows) {request=Some(detail_request);}
                    let selected=details::selected(ui,self,source);
                    let editable=selected.as_deref().and_then(|address|self.declaration_request(source,address,false));
                    if ui.add_enabled(editable.is_some(),egui::Button::new(crate::i18n::tr("Read DINT block…"))).on_hover_text(crate::i18n::tr("Open a read-only test; no network request until Read once is clicked.")).clicked() {
                        if let Some(address)=selected.as_ref() {probe_request=Some(datasource::EditRequest {config:self.clone(),source:std::sync::Arc::from(source),address:address.clone()});}
                    }
                    if ui.add_enabled(editable.is_some(),egui::Button::new(crate::i18n::tr("Edit data source…"))).clicked() {
                        if let Some(address)=selected.as_ref() {edit_request=Some(datasource::EditRequest {config:self.clone(),source:std::sync::Arc::from(source),address:address.clone()});}
                    }

                    let single=selected.as_deref().and_then(|address|self.declaration_request(source,address,false));
                    let block=selected.as_deref().and_then(|address|self.declaration_request(source,address,true));
                    ui.add_enabled_ui(single.is_some(),|ui| {
                        procerion_ui::menu::button(ui, crate::i18n::tr("Declarations…"),|ui| {
                            if ui.button(crate::i18n::tr("Declare this DINT…")).clicked() {declare_request=single;procerion_ui::menu::close(ui);}
                            if ui.button(crate::i18n::tr("Declare DINT block…")).clicked() {declare_request=block;procerion_ui::menu::close(ui);}
                        });
                    });
                    if ui.add_enabled(editable.is_some(),egui::Button::new(crate::i18n::tr("Remove DINT block…"))).on_hover_text(crate::i18n::tr("Review removal of the selected FC03 point. Other points and ST declarations are preserved.")).clicked() {
                        if let Some(address)=selected.as_ref() {remove_request=Some(datasource::EditRequest {config:self.clone(),source:std::sync::Arc::from(source),address:address.clone()});}
                    }
                });
            }
        }
        if let Some(probe) = probe_request {
            return Some(OverviewAction::Probe(probe));
        }
        if let Some(remove) = remove_request {
            return Some(OverviewAction::Remove(remove));
        }
        if let Some(edit) = edit_request {
            return Some(OverviewAction::Edit(edit));
        }
        if let Some(declare) = declare_request {
            Some(OverviewAction::Declare(declare))
        } else {
            request.map(OverviewAction::Source)
        }
    }
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub fn config() -> Config {
        Config {enabled:true,json:r#"[{"name":"LAB","protocol":"MODBUS","config":{"type":"SLAVE","transport":"tcp","host":"192.168.10.225","port":502,"timeout_ms":500,"slave_id":1,"io_points":[{"fc":15,"offset":"0","iec_location":"%QX0.0","len":2,"cycle_time_ms":100,"error_handling":"keep-last-value"}]}}]"#.into()}
    }
    #[test]
    fn declaration_actions_target_the_selected_peer_and_point() {
        let config = Config::import(
            include_str!("../tests/fixtures/modbus-source/modbus_master.json").into(),
        )
        .unwrap();
        let mut devices = config.devices().unwrap();
        let mut second = devices[0].clone();
        second.name = "Other".into();
        second.config.port = 15021;
        second.config.io_points[0].iec_location = "%ID300".into();
        second.config.io_points[0].len = 3;
        devices.push(second);
        let config = Config::import(serde_json::to_string(&devices).unwrap()).unwrap();
        let single = config
            .declaration_request("source", "%id00301", false)
            .unwrap();
        assert_eq!((single.first, single.count), (301, 1));
        assert_eq!(single.source.as_ref(), "source");
        assert_eq!(single.config, config);
        let block = config
            .declaration_request("source", "%ID301", true)
            .unwrap();
        assert_eq!((block.first, block.count), (300, 3));
        let first = config
            .declaration_request("source", "%ID105", true)
            .unwrap();
        assert_eq!((first.first, first.count), (100, 11));
        assert!(config
            .declaration_request("source", "%ID303", true)
            .is_none());
        assert!(config
            .declaration_request("source", "%QX0.0", true)
            .is_none());
        let invalid = Config {
            json: "[]".into(),
            ..config
        };
        assert!(invalid
            .declaration_request("source", "%ID100", true)
            .is_none());
    }
    #[test]
    fn runtime_overview_includes_software_and_hardware_peers_without_a_coupler() {
        let mut devices = config().devices().unwrap();
        let bridge = Config::import(
            include_str!("../tests/fixtures/modbus-source/modbus_master.json").into(),
        )
        .unwrap();
        devices.extend(bridge.devices().unwrap());
        let cfg = Config::import(serde_json::to_string(&devices).unwrap()).unwrap();
        let source =
            "VAR Output AT %QX0.0:BOOL; Price AT %ID104:DINT; Wrong AT %ID105:REAL; END_VAR";
        let rows = cfg.overview(source).unwrap();
        assert_eq!(rows.len(), 13);
        assert_eq!(rows[0].peer, "LAB");
        assert_eq!(rows[0].variable, "Output");
        assert_eq!(rows[0].remote, "Write FC15 · 0");
        let price = rows.iter().find(|row| row.plc == "%ID104").unwrap();
        assert_eq!(price.endpoint, "127.0.0.1:15020 · Unit 1");
        assert_eq!(price.variable, "Price");
        assert_eq!(price.remote, "Read FC03 · 8–9 · low word first");
        assert_eq!(price.interval, "200 ms");
        let wrong = rows.iter().find(|row| row.plc == "%ID105").unwrap();
        assert_eq!(wrong.variable, "Missing matching declaration");
        assert!(!cfg.enabled);
        let bad = Config {
            json: cfg.json.replace("%ID100", "%ID1023"),
            ..cfg.clone()
        };
        assert!(bad.overview(source).is_err());
        let ctx = eframe::egui::Context::default();
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                assert!(cfg.show_overview(ui, source).is_none());
            });
        });
        assert_eq!(cfg.json, serde_json::to_string(&devices).unwrap());
    }
    #[test]
    fn dint_bridge_import_ranges_types_and_overlap() {
        let json = include_str!("../tests/fixtures/modbus-source/modbus_master.json");
        let mut cfg = Config::import(json.into()).unwrap();
        assert!(!cfg.enabled);
        cfg.enabled = true;
        let source = (100..111)
            .map(|i| format!("P{i} AT %ID{i}:DINT; "))
            .collect::<String>();
        assert!(cfg.validate_source(&source).is_ok());
        assert!(cfg
            .validate_source(&source.replace("%ID105:DINT", "%ID105:REAL"))
            .is_err());
        assert!(cfg.validate_source(&format!("(* {source} *)")).is_err());
        assert!(cfg
            .validate_source(&format!("{source} Other AT %ID100:REAL;"))
            .is_err());
        let mut devices = cfg.devices().unwrap();
        for (index, len, offset, fc) in [
            (1023, 2, "0", 3),
            (100, 63, "0", 3),
            (100, 11, "65515", 3),
            (100, 11, "0", 16),
        ] {
            let p = &mut devices[0].config.io_points[0];
            p.iec_location = format!("%ID{index}");
            p.len = len;
            p.offset = offset.into();
            p.fc = fc;
            assert!(Config::import(serde_json::to_string(&devices).unwrap()).is_err());
        }
        let mut devices = cfg.devices().unwrap();
        devices[0].config.io_points[0].offset = "65514".into();
        assert!(Config::import(serde_json::to_string(&devices).unwrap()).is_ok());
        let duplicate = devices[0].config.io_points[0].clone();
        devices[0].config.io_points.push(duplicate);
        assert!(Config::import(serde_json::to_string(&devices).unwrap()).is_err());
    }
    #[test]
    fn explicit_source_binding_is_required_and_comments_do_not_count() {
        let cfg = config();
        let source = "PROGRAM Main VAR A AT %QX0.0:BOOL; B AT %QX0.1:BOOL; END_VAR END_PROGRAM";
        assert!(cfg.validate_source(source).is_ok());
        assert!(cfg
            .validate_source("(* AT %QX0.0:BOOL; AT %QX0.1:BOOL; *) PROGRAM Main END_PROGRAM")
            .is_err());
        assert!(cfg
            .validate_source("PROGRAM Main VAR A AT %QX0.0:BOOL; END_VAR END_PROGRAM")
            .is_err());
        assert!(Config::import(cfg.json).is_ok_and(|c| !c.enabled));
    }
    #[test]
    fn disabled_configuration_does_not_require_bindings_but_still_validates_json() {
        let mut cfg = config();
        cfg.enabled = false;
        assert!(cfg.validate_source("PROGRAM Main END_PROGRAM").is_ok());
        cfg.json = cfg
            .json
            .replace("\"offset\":\"0\"", "\"offset\":\"4294967295\"");
        assert!(cfg.validate_source("").is_err());
        let cfg = config();
        assert!(Config::import(
            cfg.json
                .replace("\"fc\":15", "\"unexpected\":true,\"fc\":15")
        )
        .is_err());
    }
    #[test]
    fn invalid_writes_aliases_and_unknown_fields_are_rejected() {
        let cfg = config();
        for (old, new) in [
            ("%QX0.0", "%IX0.0"),
            ("\"len\":2", "\"len\":0"),
            ("\"offset\":\"0\"", "\"offset\":\"65535\""),
            ("\"fc\":15", "\"fc\":6"),
            ("\"port\":502", "\"port\":0"),
        ] {
            assert!(Config {
                json: cfg.json.replace(old, new),
                ..cfg.clone()
            }
            .validate()
            .is_err());
        }
        let mut value: serde_json::Value = serde_json::from_str(&cfg.json).unwrap();
        let point = value[0]["config"]["io_points"][0].clone();
        value[0]["config"]["io_points"]
            .as_array_mut()
            .unwrap()
            .push(point);
        assert!(Config {
            json: value.to_string(),
            ..cfg
        }
        .validate()
        .is_err());
    }
}

#[derive(Debug, PartialEq)]
struct Connection {
    variable: String,
    plc: String,
    remote: String,
    channels: Vec<(u16, u16, String)>,
}
impl Connection {
    fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return true;
        }
        let explicit = query
            .strip_prefix("slot ")
            .or_else(|| query.strip_prefix('#'));
        if let Ok(slot) = explicit.unwrap_or(&query).trim().parse::<u16>() {
            if explicit.is_some() || slot <= 250 {
                return self.channels.iter().any(|(number, _, _)| *number == slot);
            }
        }
        let text = format!(
            "{} {} {} {}",
            self.variable,
            self.plc,
            self.remote,
            self.channels
                .iter()
                .map(|(_, _, label)| label.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        )
        .to_lowercase();
        query.split_whitespace().all(|term| text.contains(term))
    }
}
pub enum ConnectionAction {
    Module(u16),
    Source(crate::runtime_io_source::Request),
}
impl Config {
    fn connections(
        &self,
        coupler: &crate::io_topology::Coupler,
        source: &str,
    ) -> Result<Vec<Connection>, String> {
        self.validate()?;
        let mut bytes = source.as_bytes().to_vec();
        for token in st_language::lex(source, st_language::Dialect::Portable) {
            if matches!(
                token.kind,
                st_language::Kind::Comment | st_language::Kind::String
            ) {
                bytes[token.bytes].fill(b' ');
            }
        }
        let clean = String::from_utf8(bytes).map_err(|_| "Invalid source encoding")?;
        let re = regex::Regex::new(
            r"(?i)\b([a-z_][a-z_0-9]*)\s+AT\s*(%[IQ]X[0-9]+\.[0-7]|%I[WD][0-9]+)\s*:\s*([a-z_][a-z_0-9]*)\b",
        )
        .unwrap();
        let declarations: Vec<_> = re
            .captures_iter(&clean)
            .filter_map(|c| {
                let key = point_location(&c[2]).ok()?;
                let expected = point_datatype(key.1);
                c[3].eq_ignore_ascii_case(expected)
                    .then(|| (key, c[1].to_owned()))
            })
            .collect();
        let mut rows = Vec::new();
        for device in self.devices()? {
            let c = device.config;
            if !c.matches(coupler) {
                continue;
            }
            for point in c.io_points {
                let (area, kind, start) = point_location(&point.iec_location)?;
                let offset = if point.offset.to_ascii_lowercase().starts_with("0x") {
                    u32::from_str_radix(&point.offset[2..], 16).unwrap()
                } else {
                    point.offset.parse::<u32>().unwrap()
                };
                for i in 0..u32::from(point.len) {
                    let address = offset + i * if kind == 'D' { 2 } else { 1 };
                    let writing = matches!(point.fc, 5 | 15);
                    // This alias belongs specifically to the verified 750-362 process image.
                    let read_address = if writing
                        && coupler.definition == "org.procerion.wago-750-362"
                        && address < 512
                    {
                        Some(512 + address)
                    } else if writing {
                        None
                    } else {
                        Some(address)
                    };
                    let channels = coupler
                        .modules
                        .iter()
                        .flat_map(|m| {
                            m.channels.iter().filter_map(move |ch| {
                                let direction_ok = if writing {
                                    ch.direction == crate::io_mapping::Direction::Output
                                } else {
                                    true
                                };
                                let function = if writing { 1 } else { point.fc };
                                (kind == 'X'
                                    && direction_ok
                                    && ch.function == function
                                    && ch.datatype == crate::io_mapping::DataType::Bool
                                    && ch.bit.is_none()
                                    && read_address == Some(u32::from(ch.address)))
                                .then(|| {
                                    (
                                        m.slot,
                                        ch.id,
                                        crate::i18n::format("Slot {} · {} · {}", &[&m.slot.to_string(), &m.model, &ch.name]),
                                    )
                                })
                            })
                        })
                        .collect();
                    let names: Vec<_> = declarations
                        .iter()
                        .filter(|(key, _)| *key == (area, kind, start + i))
                        .map(|(_, name)| name.as_str())
                        .collect();
                    rows.push(Connection {
                        variable: if names.is_empty() {
                            format!(
                                "No located {} declaration",
                                point_datatype(kind)
                            )
                        } else {
                            names.join(" / ")
                        },
                        plc: point_address(area, kind, start + i),
                        remote: format!(
                            "{} FC{:02} · {}{}",
                            if writing { crate::i18n::tr("Write") } else { crate::i18n::tr("Read") },
                            point.fc,
                            address,
                            if kind == 'D' {
                                format!("–{} · DINT · low word first", address + 1)
                            } else {
                                String::new()
                            }
                        ),
                        channels,
                    });
                }
            }
        }
        Ok(rows)
    }
    pub fn show_connections(
        &mut self,
        ui: &mut eframe::egui::Ui,
        coupler: &crate::io_topology::Coupler,
        source: &str,
        query: &str,
    ) -> Option<ConnectionAction> {
        let declarations = crate::runtime_io_source::lookup(ui.ctx(), source);
        let mut selected = None;
        let mut edit = false;
        eframe::egui::CollapsingHeader::new(crate::i18n::tr("PLC / Modbus connections")).id_salt(("runtime-connections",coupler.id)).default_open(true).show(ui,|ui| {
            ui.weak(if self.enabled {crate::i18n::tr("Included in next build/upload. This does not confirm the configuration currently running.")} else {crate::i18n::tr("Excluded from builds. Turn it on under Runtime connections above.")});
            match self.connections(coupler,source) {
                Err(error)=>{ui.colored_label(crate::theme::error(),error);}
                Ok(rows)=>{
                    if rows.is_empty() {ui.weak(crate::i18n::tr("No runtime points match this coupler address and Unit ID."));}
                    else {
                        ui.horizontal(|ui| {edit=ui.button(crate::i18n::tr("Edit connections…")).clicked();ui.weak(crate::i18n::tr("Double-click a row to open its ST declaration."));});
                        let visible=rows.iter().filter(|row|row.matches(query)).collect::<Vec<_>>();
                        if !query.trim().is_empty() {crate::theme::note(ui, crate::i18n::format("{} / {} connections shown", &[&(visible.len()).to_string(), &(rows.len()).to_string()]));}
                        if visible.is_empty() {ui.weak(crate::i18n::tr("No connections match this search."));}
                        let widths=[0.25,0.17,0.22,0.36];
                        crate::theme::table_row(ui,&[crate::i18n::tr("ST variable"),crate::i18n::tr("PLC address"),crate::i18n::tr("Modbus (zero-based)"),crate::i18n::tr("Configured module / channel")],&widths,0,false,true);
                        eframe::egui::ScrollArea::vertical().id_salt(("runtime-connection-rows",coupler.id)).max_height(160.).show(ui,|ui| {
                            for (i,row) in visible.iter().enumerate() {
                                let channel=if row.plc.starts_with("%ID"){crate::i18n::tr("DINT input · no physical channel association").into()} else if row.channels.is_empty(){crate::i18n::tr("No matching configured channel").into()} else {row.channels.iter().map(|(_,_,label)|label.as_str()).collect::<Vec<_>>().join(" / ")};
                                let response=crate::theme::table_row(ui,&[&row.variable,&row.plc,&row.remote,&channel],&widths,i,false,false);
                                let response=response.on_hover_text(crate::i18n::tr("PLC addresses are declared with AT in ST. Modbus addresses come from the project runtime configuration. Module matches use configured channel read addresses; they do not verify physical terminals. Click a unique module match to select it. Double-click or right-click to open a unique AT declaration."));
                                if response.clicked() && row.channels.len()==1 {selected=Some(ConnectionAction::Module(row.channels[0].0));}
                                let declaration=declarations.get(&row.plc);
                                let mut reveal=response.double_clicked() && declaration.is_some();
                                procerion_ui::menu::context(&response, |ui| {
                                    if ui.add_enabled(declaration.is_some(),eframe::egui::Button::new(crate::i18n::tr("Go to ST declaration"))).on_disabled_hover_text(crate::i18n::tr("Requires one unique AT declaration of the matching BOOL, INT or DINT type in the current device source.")).clicked() {reveal=true;procerion_ui::menu::close(ui);}
                                });
                                if reveal {if let Some(diagnostic)=declaration {selected=Some(ConnectionAction::Source(crate::runtime_io_source::Request {source:declarations.source.clone(),diagnostic:diagnostic.clone()}));}}
                            }
                        });
                        if coupler.definition=="org.procerion.wago-750-362" {crate::theme::note(ui, crate::i18n::tr("Read FC01 at 512/513 is output feedback on WAGO 750-362; %IX does not imply a physical input."));}
                    }
                }
            }
        });
        editor::show(ui, self, coupler, source, edit);
        selected
    }
}

#[cfg(test)]
mod connection_tests {
    use super::*;
    #[test]
    fn dint_rows_show_register_pairs_and_do_not_infer_hardware_channels() {
        let cfg = Config::import(
            include_str!("../tests/fixtures/modbus-source/modbus_master.json").into(),
        )
        .unwrap();
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.endpoint = "127.0.0.1:15020".into();
        let source = "VAR Price AT %ID104:DINT; Wrong AT %ID105:REAL; END_VAR";
        let rows = cfg.connections(&coupler, source).unwrap();
        assert_eq!(rows.len(), 11);
        assert_eq!(rows[4].variable, "Price");
        assert_eq!(rows[4].plc, "%ID104");
        assert_eq!(rows[4].remote, "Read FC03 · 8–9 · DINT · low word first");
        assert_eq!(rows[10].remote, "Read FC03 · 20–21 · DINT · low word first");
        assert!(rows.iter().all(|row| row.channels.is_empty()));
        assert_eq!(rows[5].variable, "No located DINT declaration");
        coupler.unit = 2;
        assert!(cfg.connections(&coupler, source).unwrap().is_empty());
    }
    #[test]
    fn expands_locations_matches_configured_outputs_and_does_not_guess_other_peers() {
        let config = tests::config();
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.endpoint = "192.168.10.225:502".into();
        let mut channel = crate::io_mapping::Channel::new(3);
        channel.name = "DO3".into();
        channel.direction = crate::io_mapping::Direction::Output;
        channel.function = 1;
        channel.address = 512;
        coupler.modules.push(crate::io_topology::Module { submodule: String::new(), parameters: Vec::new(),
            slot: 3,
            model: "750-508".into(),
            version: "test".into(),
            source_hash: "a".repeat(64),
            channels: vec![channel],
        });
        let source="(* Fake AT %QX0.0:BOOL; *) PROGRAM Main VAR A AT %QX0.0:BOOL; B AT %QX0.1:BOOL; Bad AT %QX999999999999.0:BOOL; END_VAR END_PROGRAM";
        let rows = config.connections(&coupler, source).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].variable, "A");
        assert_eq!(rows[1].plc, "%QX0.1");
        assert_eq!(rows[0].remote, "Write FC15 · 0");
        assert_eq!(rows[0].channels[0].0, 3);
        assert!(rows[1].channels.is_empty());
        coupler.unit = 2;
        assert!(config.connections(&coupler, source).unwrap().is_empty());
        coupler.unit = 1;
        coupler.definition = "other-device".into();
        assert!(config.connections(&coupler, source).unwrap()[0]
            .channels
            .is_empty());
        let read = Config {
            json: config
                .json
                .replace("\"fc\":15", "\"fc\":1")
                .replace("%QX0.0", "%IX0.0")
                .replace("\"offset\":\"0\"", "\"offset\":\"512\""),
            enabled: true,
        };
        let rows = read
            .connections(&coupler, "VAR Feedback AT %IX0.0:BOOL; END_VAR")
            .unwrap();
        assert_eq!(rows[0].variable, "Feedback");
        assert_eq!(rows[0].channels[0].0, 3);
    }
}

#[path = "runtime_io_editor.rs"]
mod editor;

pub fn show_create(
    ui: &mut eframe::egui::Ui,
    config: &mut Option<Config>,
    coupler: &crate::io_topology::Coupler,
    source: &str,
) {
    editor::show_create(ui, config, coupler, source);
}

pub fn needs_connection(config: &Option<Config>, coupler: &crate::io_topology::Coupler) -> bool {
    match config {
        None => true,
        Some(config) => {
            config.validate().is_ok()
                && config.devices().is_ok_and(|devices| {
                    !devices.iter().any(|device| device.config.matches(coupler))
                })
        }
    }
}

#[derive(Default)]
pub struct ChannelLabels {
    entries: std::collections::BTreeMap<(u16, u16), (crate::io_mapping::Channel, String)>,
}
impl ChannelLabels {
    pub fn search_text(&self, slot: u16) -> String {
        self.entries
            .iter()
            .filter(|((number, _), _)| *number == slot)
            .flat_map(|(_, (_, text))| text.lines().skip(1))
            .collect::<Vec<_>>()
            .join(" ")
    }
    pub fn label(&self, slot: u16, channel: &crate::io_mapping::Channel) -> Option<String> {
        let mut current = channel.clone();
        current.target = None;
        self.entries
            .get(&(slot, channel.id))
            .filter(|(original, _)| original == &current)
            .map(|(_, text)| text.clone())
    }
}
impl Config {
    pub fn channel_labels(
        &self,
        coupler: &crate::io_topology::Coupler,
        source: &str,
    ) -> Result<ChannelLabels, String> {
        let rows = self.connections(coupler, source)?;
        let mut labels = ChannelLabels::default();
        for module in &coupler.modules {
            for channel in &module.channels {
                let mut lines = Vec::new();
                for row in &rows {
                    if row
                        .channels
                        .iter()
                        .any(|(slot, id, _)| *slot == module.slot && *id == channel.id)
                    {
                        lines.push(format!(
                            "{} · {} · {}{}",
                            row.variable,
                            row.plc,
                            row.remote,
                            if row.channels.len() > 1 {
                                " · ambiguous channel match"
                            } else {
                                ""
                            }
                        ));
                    }
                }
                let state = if self.enabled {
                    crate::i18n::tr("included in builds")
                } else {
                    crate::i18n::tr("excluded from builds")
                };
                let text = if lines.is_empty() {
                    crate::i18n::tr("Runtime build: no connection for this channel").into()
                } else {
                    format!("Runtime · {state}\n{}", lines.join("\n"))
                };
                let mut original = channel.clone();
                original.target = None;
                labels
                    .entries
                    .insert((module.slot, channel.id), (original, text));
            }
        }
        Ok(labels)
    }
}
#[cfg(test)]
mod channel_label_tests {
    use super::*;
    fn fixture() -> (Config, crate::io_topology::Coupler, String) {
        let config = tests::config();
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.endpoint = "192.168.10.225:502".into();
        let mut channel = crate::io_mapping::Channel::new(3);
        channel.name = "DO3".into();
        channel.direction = crate::io_mapping::Direction::Output;
        channel.function = 1;
        channel.address = 512;
        coupler.modules.push(crate::io_topology::Module { submodule: String::new(), parameters: Vec::new(),
            slot: 3,
            model: "750-508".into(),
            version: "test".into(),
            source_hash: "a".repeat(64),
            channels: vec![channel.clone()],
        });
        channel.address = 514;
        coupler.modules.push(crate::io_topology::Module { submodule: String::new(), parameters: Vec::new(),
            slot: 4,
            model: "750-508".into(),
            version: "test".into(),
            source_hash: "a".repeat(64),
            channels: vec![channel],
        });
        (
            config,
            coupler,
            "PROGRAM Main VAR A AT %QX0.0:BOOL; B AT %QX0.1:BOOL; END_VAR END_PROGRAM".into(),
        )
    }
    #[test]
    fn channel_projection_uses_slot_and_channel_id_and_checks_current_definition() {
        let (config, coupler, source) = fixture();
        let labels = config.channel_labels(&coupler, &source).unwrap();
        let channel = &coupler.modules[0].channels[0];
        let text = labels.label(3, channel).unwrap();
        assert!(text.contains("A · %QX0.0 · Write FC15 · 0"));
        assert!(text.contains("included in builds"));
        assert!(labels
            .label(4, &coupler.modules[1].channels[0])
            .unwrap()
            .contains(crate::i18n::tr("no connection")));
        let mut changed = channel.clone();
        changed.address = 514;
        assert!(labels.label(3, &changed).is_none());
        changed = channel.clone();
        changed.name = "Renamed".into();
        assert!(labels.label(3, &changed).is_none());
    }
    #[test]
    fn channel_projection_does_not_depend_on_separate_draft_variable_mapping() {
        let (config, coupler, source) = fixture();
        let labels = config.channel_labels(&coupler, &source).unwrap();
        let mut channel = coupler.modules[0].channels[0].clone();
        let before = labels.label(3, &channel);
        channel.target = Some(crate::io_mapping::Target {
            source: "GVL".into(),
            scope: "GLOBAL".into(),
            instance: String::new(),
            path: "Other".into(),
            datatype: crate::io_mapping::DataType::Bool,
            writable: true,
        });
        assert_eq!(labels.label(3, &channel), before);
        channel.bit = Some(0);
        assert!(labels.label(3, &channel).is_none());
    }
    #[test]
    fn labels_show_disabled_feedback_and_ambiguous_channel_matches() {
        let (mut config, mut coupler, source) = fixture();
        let mut value: serde_json::Value = serde_json::from_str(&config.json).unwrap();
        let mut read = value[0]["config"]["io_points"][0].clone();
        read["fc"] = 1.into();
        read["iec_location"] = "%IX0.0".into();
        read["offset"] = "512".into();
        value[0]["config"]["io_points"]
            .as_array_mut()
            .unwrap()
            .push(read);
        config.json = value.to_string();
        config.enabled = false;
        coupler.modules[1].channels[0].address = 512;
        let source =
            format!("{source} VAR Feedback1 AT %IX0.0:BOOL; Feedback2 AT %IX0.1:BOOL; END_VAR");
        let labels = config.channel_labels(&coupler, &source).unwrap();
        let text = labels.label(3, &coupler.modules[0].channels[0]).unwrap();
        assert!(text.contains("excluded from builds"));
        assert!(text.contains("Feedback1 · %IX0.0 · Read FC01 · 512"));
        assert!(text.contains("ambiguous channel match"));
        assert!(text.contains("A · %QX0.0"));
        coupler.unit = 2;
        assert!(config
            .channel_labels(&coupler, &source)
            .unwrap()
            .label(3, &coupler.modules[0].channels[0])
            .unwrap()
            .contains(crate::i18n::tr("no connection")));
    }
}

pub fn open_channel(
    ui: &mut eframe::egui::Ui,
    config: &Option<Config>,
    coupler: &crate::io_topology::Coupler,
    source: &str,
    slot: u16,
    channel: &crate::io_mapping::Channel,
) -> Result<(), String> {
    editor::open_channel(ui, config, coupler, source, slot, channel)
}

#[path = "runtime_io_history.rs"]
mod history;
pub use history::History;
#[cfg(test)]
mod connection_search_tests {
    use super::*;
    fn connection() -> Connection {
        Connection {
            variable: "WAGO_Blink1".into(),
            plc: "%QX0.0".into(),
            remote: "Write FC15 · 0".into(),
            channels: vec![(3, 1, "Slot 3 · 750-508 · DO1".into())],
        }
    }
    #[test]
    fn shared_query_matches_runtime_addresses_functions_and_module_metadata() {
        let row = connection();
        for query in [
            "",
            "%qx0.0",
            "WAGO_blink1",
            "fc15",
            "750-508 %QX0.0",
            "write do1",
        ] {
            assert!(row.matches(query), "{query}");
        }
        for query in ["%IX0.0", "read", "750-400", "blink2"] {
            assert!(!row.matches(query), "{query}");
        }
    }
    #[test]
    fn exact_slot_queries_do_not_match_address_or_variable_digits() {
        let row = connection();
        for query in ["3", "#3", "slot 3"] {
            assert!(row.matches(query));
        }
        for query in ["1", "#1", "slot 1", "0"] {
            assert!(!row.matches(query));
        }
        let row = Connection {
            channels: Vec::new(),
            ..row
        };
        assert!(!row.matches("slot 3"));
        assert!(row.matches("%QX0.0"));
    }
}

#[path = "runtime_io_peer.rs"]
mod peer;
pub fn peer_settings(
    ui: &mut eframe::egui::Ui,
    config: &mut Option<Config>,
    coupler: &crate::io_topology::Coupler,
) {
    let clear = config
        .as_mut()
        .is_some_and(|value| peer::show(ui, value, coupler));
    if clear {
        *config = None;
    }
}

impl Config {
    pub fn peer_findings(&self, couplers: &[crate::io_topology::Coupler]) -> Vec<String> {
        if !self.enabled || self.validate().is_err() {
            return Vec::new();
        }
        self.devices().expect("Validated config").into_iter().filter_map(|device| {
            let count=couplers.iter().filter(|coupler|device.config.matches(coupler)).count();
            match count {
                0 if device.config.io_points.iter().all(|point| point.fc==3)=>None,
                0=>Some(format!("Runtime Modbus device '{}' targets {}:{} · Unit {}, with no matching project coupler. Check runtime device settings and the project coupler address.",device.name,device.config.host,device.config.port,device.config.slave_id)),
                1=>None,
                _=>Some(format!("Runtime Modbus device '{}' matches {count} project couplers at {}:{} · Unit {}. Check duplicate coupler addresses.",device.name,device.config.host,device.config.port,device.config.slave_id))
            }
        }).collect()
    }
}
#[cfg(test)]
mod peer_consistency_tests {
    use super::*;
    #[test]
    fn standalone_dint_source_does_not_require_a_physical_coupler() {
        let mut config = Config::import(
            include_str!("../tests/fixtures/modbus-source/modbus_master.json").into(),
        )
        .unwrap();
        config.enabled = true;
        assert!(config.peer_findings(&[]).is_empty());
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.endpoint = "127.0.0.1:15020".into();
        assert!(config.peer_findings(&[coupler.clone()]).is_empty());
        assert_eq!(config.peer_findings(&[coupler.clone(), coupler]).len(), 1);
        assert_eq!(tests::config().peer_findings(&[]).len(), 1);
    }
    #[test]
    fn peer_consistency_checks_endpoint_unit_duplicates_and_enabled_state() {
        let mut config = tests::config();
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.endpoint = "192.168.10.225:502".into();
        assert!(config.peer_findings(&[coupler.clone()]).is_empty());
        coupler.unit = 2;
        let issues = config.peer_findings(&[coupler.clone()]);
        assert_eq!(issues.len(), 1);
        assert!(issues[0].contains("no matching project coupler"));
        assert!(issues[0].contains("192.168.10.225:502"));
        coupler.unit = 1;
        let mut duplicate = coupler.clone();
        duplicate.id = 2;
        let issues = config.peer_findings(&[coupler, duplicate]);
        assert_eq!(issues.len(), 1);
        assert!(issues[0].contains("matches 2 project couplers"));
        config.enabled = false;
        assert!(config.peer_findings(&[]).is_empty());
    }
}

#[path = "runtime_io_datasource.rs"]
mod datasource;
pub fn show_datasource(
    ui: &mut eframe::egui::Ui,
    owner: u64,
    config: &mut Option<Config>,
    source: &str,
) -> Option<probe::Action> {
    analog::show(ui,owner,config);
    datasource::show(ui, owner, config, source);
    removal::show(ui, owner, config, source);
    probe::show(ui, owner, config, source)
}

impl Config {
    pub fn first_dint_range(&self) -> Option<(u32, u16)> {
        self.validate().ok()?;
        for device in self.devices().ok()? {
            for point in device.config.io_points {
                if point.fc == 3 {
                    let (_, _, index) = point_location(&point.iec_location).ok()?;
                    return Some((index, point.len));
                }
            }
        }
        None
    }
}

pub fn queue_datasource_edit(
    ctx: &eframe::egui::Context,
    owner: u64,
    request: datasource::EditRequest,
) {
    datasource::queue_edit(ctx, owner, request);
}

#[path = "runtime_io_remove.rs"]
mod removal;
pub fn queue_datasource_removal(
    ctx: &eframe::egui::Context,
    owner: u64,
    request: datasource::EditRequest,
) {
    removal::queue(ctx, owner, request);
}

#[path = "runtime_io_probe.rs"]
pub mod probe;
pub fn queue_datasource_probe(
    ctx: &eframe::egui::Context,
    owner: u64,
    request: datasource::EditRequest,
) {
    probe::queue(ctx, owner, request);
}

#[path = "runtime_io_recipe.rs"]
mod recipe;

#[path = "runtime_io_analog.rs"]
mod analog;
