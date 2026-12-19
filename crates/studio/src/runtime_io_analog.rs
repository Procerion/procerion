//! Explicit raw 16-bit input blocks. Configuration only: no polling or deployment.
use super::{Config, Device, Point, Settings};
use eframe::egui;

#[derive(Clone)]
struct Editor {
    original: Option<Config>,
    target: Option<(usize, usize)>,
    host: String,
    port: u16,
    unit: u8,
    fc: u8,
    offset: u32,
    index: u32,
    count: u16,
    interval: u32,
    error: String,
    confirm_remove: bool,
}
impl Editor {
    fn new(original: &Option<Config>) -> Self {
        Self {
            original: original.clone(),
            target: None,
            host: String::new(),
            port: 502,
            unit: 1,
            fc: 4,
            offset: 0,
            index: 0,
            count: 1,
            interval: 100,
            error: String::new(),
            confirm_remove: false,
        }
    }
    fn select(&mut self, target: (usize, usize)) -> Result<(), String> {
        let devices = self
            .original
            .as_ref()
            .ok_or("Configuration is missing")?
            .devices()?;
        let device = devices.get(target.0).ok_or("Peer is missing")?;
        let point = device
            .config
            .io_points
            .get(target.1)
            .ok_or("Block is missing")?;
        if super::point_location(&point.iec_location)?.1 != 'W' {
            return Err("Select a 16-bit input block".into());
        }
        self.target = Some(target);
        self.host = device.config.host.clone();
        self.port = device.config.port;
        self.unit = device.config.slave_id;
        self.fc = point.fc;
        self.offset = if let Some(hex) = point
            .offset
            .strip_prefix("0x")
            .or_else(|| point.offset.strip_prefix("0X"))
        {
            u32::from_str_radix(hex, 16).map_err(|e| e.to_string())?
        } else {
            point.offset.parse::<u32>().map_err(|e| e.to_string())?
        };
        self.index = super::point_location(&point.iec_location)?.2;
        self.count = point.len;
        self.interval = point.cycle_time_ms;
        self.confirm_remove = false;
        Ok(())
    }
    fn candidate(&self, remove: bool) -> Result<Option<Config>, String> {
        let mut devices = if let Some(config) = &self.original {
            config.validate()?;
            config.devices()?
        } else {
            Vec::new()
        };
        let point = Point {
            fc: self.fc,
            offset: self.offset.to_string(),
            iec_location: format!("%IW{}", self.index),
            len: self.count,
            cycle_time_ms: self.interval,
            error_handling: "keep-last-value".into(),
        };
        if let Some((d, p)) = self.target {
            let peer = devices.get_mut(d).ok_or("Peer is missing")?;
            let previous = peer.config.io_points.get(p).ok_or("Block is missing")?;
            if super::point_location(&previous.iec_location)?.1 != 'W' {
                return Err("Only 16-bit inputs can be changed here".into());
            }
            if (self.host.as_str(), self.port, self.unit)
                != (
                    peer.config.host.as_str(),
                    peer.config.port,
                    peer.config.slave_id,
                )
            {
                return Err("Edit shared peer settings separately".into());
            }
            if remove {
                peer.config.io_points.remove(p);
                if peer.config.io_points.is_empty() {
                    devices.remove(d);
                }
            } else {
                peer.config.io_points[p] = point;
            }
        } else {
            if remove {
                return Err("Select an existing block".into());
            }
            if let Some(peer) = devices.iter_mut().find(|d| {
                d.config.host == self.host.trim()
                    && d.config.port == self.port
                    && d.config.slave_id == self.unit
            }) {
                peer.config.io_points.push(point);
            } else {
                let name = (1..=17)
                    .map(|i| format!("Modbus_Registers_{i}"))
                    .find(|name| !devices.iter().any(|d| d.name == *name))
                    .ok_or("Too many peers")?;
                devices.push(Device {
                    name,
                    protocol: "MODBUS".into(),
                    config: Settings {
                        kind: "SLAVE".into(),
                        transport: "tcp".into(),
                        host: self.host.trim().into(),
                        port: self.port,
                        timeout_ms: 500,
                        slave_id: self.unit,
                        io_points: vec![point],
                    },
                });
            }
        }
        if devices.is_empty() {
            return Ok(None);
        }
        let result = Config {
            enabled: self.original.as_ref().is_some_and(|c| c.enabled),
            json: serde_json::to_string_pretty(&devices).map_err(|e| e.to_string())?,
        };
        result.validate()?;
        Ok(Some(result))
    }
    fn declarations(&self) -> String {
        let mut text = "VAR\n".to_owned();
        for index in self.index..self.index.saturating_add(u32::from(self.count)).min(1024) {
            text.push_str(&format!("    AnalogRaw_{index} AT %IW{index} : INT;\n"));
        }
        text.push_str("END_VAR\n");
        text
    }
}
pub(super) fn show(ui: &mut egui::Ui, owner: u64, current: &mut Option<Config>) {
    let key = egui::Id::new(("modbus-16bit-inputs", owner));
    if ui
        .button(crate::i18n::tr("16-bit inputs…"))
        .on_hover_text(crate::i18n::tr("Add or edit raw INT register blocks. No device connection or deployment."))
        .clicked()
    {
        ui.ctx()
            .data_mut(|d| d.insert_temp(key, Editor::new(current)));
    }
    let Some(mut editor) = ui.ctx().data(|d| d.get_temp::<Editor>(key)) else {
        return;
    };
    if editor.original != *current {
        ui.ctx().data_mut(|d| d.remove::<Editor>(key));
        return;
    }
    let mut open = true;
    let mut apply = None;
    egui::Window::new(crate::i18n::tr("16-bit Modbus inputs")).id(key.with("window")).open(&mut open).resizable(true).default_width(540.).show(ui.ctx(),|ui|{
        let old=editor.target;let label=old.map_or(crate::i18n::tr("New block").into(),|(d,p)|format!("Peer {} · block {}",d+1,p+1));
        egui::ComboBox::from_id_salt(key.with("block")).selected_text(label).show_ui(ui,|ui|{
            ui.selectable_value(&mut editor.target,None,crate::i18n::tr("New block"));
            if let Some(config)=&editor.original {if let Ok(devices)=config.devices(){for (d,device) in devices.iter().enumerate(){for (p,point) in device.config.io_points.iter().enumerate(){if super::point_location(&point.iec_location).is_ok_and(|(_,kind,_)|kind=='W'){ui.selectable_value(&mut editor.target,Some((d,p)),format!("{} · {} · FC{:02}",device.name,point.iec_location,point.fc));}}}}}
        });
        if old!=editor.target {if let Some(target)=editor.target {if let Err(error)=editor.select(target){editor.error=error;}}else{editor=Editor::new(current);}}
        egui::Grid::new(key.with("fields")).num_columns(2).spacing([14.,8.]).show(ui,|ui|{
            ui.label(crate::i18n::tr("Host IP"));ui.add_enabled(editor.target.is_none(),egui::TextEdit::singleline(&mut editor.host));ui.end_row();
            ui.label(crate::i18n::tr("Port / Unit ID"));ui.horizontal(|ui|{ui.add_enabled(editor.target.is_none(),egui::DragValue::new(&mut editor.port).range(1..=65535));ui.add_enabled(editor.target.is_none(),egui::DragValue::new(&mut editor.unit).range(0..=255));});ui.end_row();
            ui.label(crate::i18n::tr("Register area"));egui::ComboBox::from_id_salt(key.with("fc")).selected_text(if editor.fc==4{crate::i18n::tr("FC04 · Input registers")}else{crate::i18n::tr("FC03 · Holding registers")}).show_ui(ui,|ui|{ui.selectable_value(&mut editor.fc,4,crate::i18n::tr("FC04 · Input registers"));ui.selectable_value(&mut editor.fc,3,crate::i18n::tr("FC03 · Holding registers"));});ui.end_row();
            ui.label(crate::i18n::tr("First register (zero-based)"));ui.add(egui::DragValue::new(&mut editor.offset).range(0..=65535));ui.end_row();
            ui.label(crate::i18n::tr("First PLC index · %IW"));ui.add(egui::DragValue::new(&mut editor.index).range(0..=1023));ui.end_row();
            ui.label(crate::i18n::tr("Channel count"));ui.add(egui::DragValue::new(&mut editor.count).range(1..=125));ui.end_row();
            ui.label(crate::i18n::tr("Poll interval (ms)"));ui.add(egui::DragValue::new(&mut editor.interval).range(10..=60000));ui.end_row();
        });
        ui.label(crate::i18n::tr("One 16-bit register per INT. Values 32768–65535 represent negative signed values."));
        ui.weak(crate::i18n::tr("Raw values only. No scaling or sensor-quality inference. On communication failure the last value is retained; implement a separate validity/watchdog strategy."));
        if editor.target.is_some(){ui.weak(crate::i18n::tr("Peer endpoint is shared and preserved when editing this block."));}
        egui::CollapsingHeader::new(crate::i18n::tr("ST declarations")).show(ui,|ui|{let snippet=editor.declarations();if ui.button(crate::i18n::tr("Copy declarations")).clicked(){ui.ctx().copy_text(snippet.clone());}ui.monospace(snippet);});
        if !editor.error.is_empty(){ui.colored_label(crate::theme::error(),&editor.error);}
        if ui.button(crate::i18n::tr("Save configuration")).clicked(){match editor.candidate(false){Ok(value)=>apply=Some(value),Err(e)=>editor.error=e}}
        if editor.target.is_some(){ui.separator();ui.checkbox(&mut editor.confirm_remove,crate::i18n::tr("Remove this register block; keep ST declarations"));if ui.add_enabled(editor.confirm_remove,egui::Button::new(crate::i18n::tr("Remove block"))).clicked(){match editor.candidate(true){Ok(value)=>apply=Some(value),Err(e)=>editor.error=e}}}
        ui.weak(crate::i18n::tr("Saving affects the project only. Rebuild and upload explicitly to change the runtime."));
    });
    if let Some(value) = apply {
        *current = value;
        open = false;
    }
    ui.ctx().data_mut(|d| {
        if open {
            d.insert_temp(key, editor);
        } else {
            d.remove::<Editor>(key);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn draft() -> Editor {
        let mut d = Editor::new(&None);
        d.host = "192.168.10.225".into();
        d.count = 6;
        d
    }
    #[test]
    fn register_inputs_validate_types_boundaries_and_source_navigation() {
        let d = draft();
        let config = d.candidate(false).unwrap().unwrap();
        assert!(!config.enabled);
        assert!(config.validate_source("").is_ok());
        let mut enabled = config.clone();
        enabled.enabled = true;
        let source = d.declarations();
        assert!(enabled.validate_source(&source).is_ok());
        assert!(enabled
            .validate_source(&source.replace(": INT", ": DINT"))
            .is_err());
        let rows = config.overview(&source).unwrap();
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[5].plc, "%IW5");
        assert_eq!(rows[5].datatype, "INT");
        assert_eq!(rows[5].remote, "Read FC04 · 5");
        let parsed = crate::runtime_io_source::parse(&source);
        assert_eq!(parsed.name("%IW5"), Some("AnalogRaw_5"));
        assert!(parsed.get("%IW5").is_some());
        let mut bad = d.clone();
        bad.index = 1023;
        assert!(bad.candidate(false).is_err());
        bad = d.clone();
        bad.offset = 65535;
        assert!(bad.candidate(false).is_err());
        bad = d.clone();
        bad.fc = 15;
        assert!(bad.candidate(false).is_err());
        let mut holding = d.clone();
        holding.fc = 3;
        assert!(holding.candidate(false).is_ok());
    }
    #[test]
    fn edit_and_remove_preserve_other_points_and_inclusion() {
        let d = draft();
        let mut config = d.candidate(false).unwrap().unwrap();
        config.enabled = true;
        let mut add = Editor::new(&Some(config.clone()));
        add.host = d.host.clone();
        add.index = 20;
        add.offset = 20;
        let combined = add.candidate(false).unwrap().unwrap();
        assert_eq!(combined.devices().unwrap().len(), 1);
        assert_eq!(combined.devices().unwrap()[0].config.io_points.len(), 2);
        let mut edit = Editor::new(&Some(combined.clone()));
        edit.select((0, 0)).unwrap();
        edit.offset = 40;
        let edited = edit.candidate(false).unwrap().unwrap();
        assert!(edited.enabled);
        assert!(
            edited.devices().unwrap()[0].config.io_points[1]
                == combined.devices().unwrap()[0].config.io_points[1]
        );
        let removed = edit.candidate(true).unwrap().unwrap();
        assert_eq!(removed.devices().unwrap()[0].config.io_points.len(), 1);
        let mut last = Editor::new(&Some(config));
        last.select((0, 0)).unwrap();
        assert!(last.candidate(true).unwrap().is_none());
        let mut overlap = Editor::new(&Some(combined));
        overlap.host = d.host;
        assert!(overlap.candidate(false).is_err());
    }
    #[test]
    fn dint_actions_skip_same_index_int_blocks() {
        let mut d = draft();
        d.fc = 3;
        let int = d.candidate(false).unwrap().unwrap();
        let mut devices = int.devices().unwrap();
        devices[0].config.io_points.push(Point {
            fc: 3,
            offset: "100".into(),
            iec_location: "%ID0".into(),
            len: 1,
            cycle_time_ms: 100,
            error_handling: "keep-last-value".into(),
        });
        let config = Config {
            enabled: true,
            json: serde_json::to_string(&devices).unwrap(),
        };
        config.validate().unwrap();
        let request = config.declaration_request("", "%ID0", true).unwrap();
        assert_eq!(request.count, 1);
        let removed = super::super::removal::propose(&config, "%ID0")
            .unwrap()
            .after
            .unwrap();
        assert_eq!(
            removed.devices().unwrap()[0].config.io_points[0].iec_location,
            "%IW0"
        );
        assert_eq!(removed.devices().unwrap()[0].config.io_points.len(), 1);
    }
}
