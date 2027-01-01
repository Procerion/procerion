//! Add one explicitly configured read-only FC03 DINT peer; no network access.
use super::{Config, Device, Point, Settings};
use eframe::egui;
use std::sync::Arc;
fn point_offset(point: &Point) -> Result<u32, String> {
    if let Some(hex) = point
        .offset
        .strip_prefix("0x")
        .or_else(|| point.offset.strip_prefix("0X"))
    {
        u32::from_str_radix(hex, 16).map_err(|_| "Invalid register offset".into())
    } else {
        point
            .offset
            .parse()
            .map_err(|_| "Invalid register offset".into())
    }
}
#[derive(Clone)]
struct Draft {
    name: String,
    host: String,
    port: u16,
    unit: u8,
    timeout: u32,
    offset: u32,
    index: u32,
    count: u16,
    interval: u32,
}
impl Default for Draft {
    fn default() -> Self {
        Self {
            name: "Modbus_Data_Source".into(),
            host: "127.0.0.1".into(),
            port: 502,
            unit: 1,
            timeout: 500,
            offset: 0,
            index: 100,
            count: 1,
            interval: 200,
        }
    }
}
impl Draft {
    /// Loopback source with eleven inputs, shared by the tests.
    #[cfg(test)]
    fn loopback() -> Self {
        Self {
            name: "Loopback_Source".into(),
            port: 15020,
            count: 11,
            ..Default::default()
        }
    }
    fn candidate(&self, original: &Option<Config>) -> Result<Config, String> {
        self.candidate_at(original, None)
    }
    fn candidate_at(
        &self,
        original: &Option<Config>,
        target: Option<(usize, usize)>,
    ) -> Result<Config, String> {
        let mut devices = match original {
            Some(config) => {
                config.validate()?;
                config.devices()?
            }
            None => Vec::new(),
        };
        let replacement = Device {
            name: self.name.trim().into(),
            protocol: "MODBUS".into(),
            config: Settings {
                kind: "SLAVE".into(),
                transport: "tcp".into(),
                host: self.host.trim().into(),
                port: self.port,
                timeout_ms: self.timeout,
                slave_id: self.unit,
                io_points: vec![Point {
                    fc: 3,
                    offset: self.offset.to_string(),
                    iec_location: format!("%ID{}", self.index),
                    len: self.count,
                    cycle_time_ms: self.interval,
                    error_handling: "keep-last-value".into(),
                }],
            },
        };
        if let Some((device_index, point_index)) = target {
            let device = devices
                .get_mut(device_index)
                .ok_or("The selected Modbus device is missing")?;
            let point = device
                .config
                .io_points
                .get_mut(point_index)
                .ok_or("The selected Modbus point is missing")?;
            if point.fc != 3 || !super::point_location(&point.iec_location).is_ok_and(|(_,kind,_)|kind=='D') {
                return Err("Only read-only FC03 DINT points can be edited here".into());
            }
            let mut replacement_point = replacement.config.io_points[0].clone();
            if self.offset == point_offset(point)? {
                replacement_point.offset = point.offset.clone();
            }
            if self.index == super::point_location(&point.iec_location)?.2 {
                replacement_point.iec_location = point.iec_location.clone();
            }
            *point = replacement_point;
            if self.name != device.name {
                device.name = replacement.name;
            }
            device.config.host = replacement.config.host;
            device.config.port = replacement.config.port;
            device.config.slave_id = replacement.config.slave_id;
            device.config.timeout_ms = replacement.config.timeout_ms;
        } else {
            devices.push(replacement);
        }
        if let Some(original) = original {
            if devices == original.devices()? {
                return Ok(original.clone());
            }
        }
        let config = Config {
            enabled: original.as_ref().is_some_and(|config| config.enabled),
            json: serde_json::to_string_pretty(&devices).map_err(|error| error.to_string())?,
        };
        config.validate()?;
        Ok(config)
    }
    fn declarations(&self) -> String {
        (self.index..self.index.saturating_add(u32::from(self.count)).min(1024))
            .map(|index| format!("    Input_ID{index} AT %ID{index} : DINT;\n"))
            .collect()
    }
}
#[derive(Clone)]
struct Editor {
    owner: u64,
    original: Option<Config>,
    source: Arc<str>,
    draft: Draft,
    error: String,
    target: Option<(usize, usize)>,
}
impl Editor {
    fn edit(
        owner: u64,
        current: &Option<Config>,
        source: &str,
        address: &str,
    ) -> Result<Self, String> {
        let original = current.as_ref().ok_or("No runtime configuration to edit")?;
        original.validate()?;
        let (_, kind, index) = super::point_location(address)?;
        if kind != 'D' {
            return Err("Select a DINT input to edit this data source".into());
        }
        for (device_index, device) in original.devices()?.iter().enumerate() {
            for (point_index, point) in device.config.io_points.iter().enumerate() {
                if point.fc != 3 || !super::point_location(&point.iec_location).is_ok_and(|(_,kind,_)|kind=='D') {
                    continue;
                }
                let (_, _, start) = super::point_location(&point.iec_location)?;
                if index < start || index >= start + u32::from(point.len) {
                    continue;
                }
                let offset = point_offset(point)?;
                return Ok(Self {
                    owner,
                    original: current.clone(),
                    source: Arc::from(source),
                    draft: Draft {
                        name: device.name.clone(),
                        host: device.config.host.clone(),
                        port: device.config.port,
                        unit: device.config.slave_id,
                        timeout: device.config.timeout_ms,
                        offset,
                        index: start,
                        count: point.len,
                        interval: point.cycle_time_ms,
                    },
                    error: String::new(),
                    target: Some((device_index, point_index)),
                });
            }
        }
        Err("The selected DINT input is not part of a configured FC03 point".into())
    }
    fn candidate(
        &self,
        owner: u64,
        current: &Option<Config>,
        source: &str,
    ) -> Result<Config, String> {
        if self.owner != owner || self.original != *current || self.source.as_ref() != source {
            return Err(
                "Runtime, configuration or source changed. Close and reopen this dialog.".into(),
            );
        }
        let config = if self.target.is_some() {
            self.draft.candidate_at(current, self.target)?
        } else {
            self.draft.candidate(current)?
        };
        config.validate_source(source)?;
        Ok(config)
    }
}
#[derive(Clone)]
pub struct EditRequest {
    pub config: Config,
    pub source: Arc<str>,
    pub address: String,
}
#[derive(Clone)]
struct PendingEdit {
    owner: u64,
    request: EditRequest,
}
fn pending_id() -> egui::Id {
    egui::Id::unique("runtime-dint-data-source-pending-edit")
}
pub(super) fn queue_edit(ctx: &egui::Context, owner: u64, request: EditRequest) {
    ctx.data_mut(|data| data.insert_temp(pending_id(), PendingEdit { owner, request }));
    ctx.request_repaint();
}
pub(super) fn show(ui: &mut egui::Ui, owner: u64, config: &mut Option<Config>, source: &str) {
    let id = egui::Id::unique("runtime-dint-data-source");
    let mut editor = ui.ctx().data_mut(|data| data.get_temp::<Editor>(id));
    if editor.as_ref().is_some_and(|editor| editor.owner != owner) {
        editor = None;
    }
    if ui.button(crate::i18n::tr("Add Modbus data source…")).on_hover_text(crate::i18n::tr("Configure read-only FC03 DINT inputs. No physical coupler is required.")).clicked() {
        editor=Some(Editor {owner,original:config.clone(),source:Arc::from(source),draft:Default::default(),target:None,error:String::new()});
    }
    let pending = ui.ctx().data_mut(|data| {
        let pending = data.get_temp::<PendingEdit>(pending_id());
        data.remove::<PendingEdit>(pending_id());
        pending
    });
    if let Some(pending) = pending.filter(|pending| pending.owner == owner) {
        if config.as_ref() != Some(&pending.request.config)
            || source != pending.request.source.as_ref()
        {
            ui.colored_label(
                crate::theme::warning(),
                crate::i18n::tr("Configuration or source changed. Select the data source again."),
            );
        } else {
            match Editor::edit(owner, config, source, &pending.request.address) {
                Ok(value) => editor = Some(value),
                Err(error) => {
                    ui.colored_label(crate::theme::warning(), error);
                }
            }
        }
    }
    let Some(mut editor) = editor else {
        ui.ctx().data_mut(|data| data.remove::<Editor>(id));
        return;
    };
    let mut open = true;
    let mut applied = false;
    egui::Window::new(if editor.target.is_some() {crate::i18n::tr("Edit Modbus data source")} else {"Add Modbus data source"}).id(id.with("window")).open(&mut open).default_width(560.).collapsible(false).vscroll(true).show(ui.ctx(),|ui| {
        ui.weak(crate::i18n::tr("Read-only FC03 inputs. This saves project configuration and does not connect, start a service or upload a program."));
        if let Some((device_index,_))=editor.target {
            if let Some(original)=&editor.original {
                if let Ok(devices)=original.devices() {ui.weak(crate::i18n::format("Peer settings (name, IP, port, Unit ID and timeout) apply to all {} I/O point(s) on this peer. Range and polling changes affect the selected FC03 point only.", &[&(devices[device_index].config.io_points.len()).to_string()]));}
            }
        }
        let draft=&mut editor.draft;
        egui::Grid::new("runtime-data-source-fields").num_columns(2).spacing([14.,7.]).show(ui,|ui| {
            ui.label(crate::i18n::tr("Name"));ui.add(crate::theme::field(&mut draft.name));ui.end_row();
            ui.label(crate::i18n::tr("Host (numeric IP)"));ui.add(crate::theme::field(&mut draft.host));ui.end_row();
            ui.label(crate::i18n::tr("Port"));ui.add(egui::DragValue::new(&mut draft.port).range(1..=65535));ui.end_row();
            ui.label("Unit ID");ui.add(egui::DragValue::new(&mut draft.unit).range(0..=255));ui.end_row();
            ui.label(crate::i18n::tr("Timeout (ms)"));ui.add(egui::DragValue::new(&mut draft.timeout).range(100..=5000));ui.end_row();
            ui.label(crate::i18n::tr("First register (zero-based)"));ui.add(egui::DragValue::new(&mut draft.offset).range(0..=65535));ui.end_row();
            ui.label(crate::i18n::tr("First DINT input (%ID)"));ui.add(egui::DragValue::new(&mut draft.index).range(0..=1023));ui.end_row();
            ui.label(crate::i18n::tr("DINT count"));ui.add(egui::DragValue::new(&mut draft.count).range(1..=62));ui.end_row();
            ui.label(crate::i18n::tr("Poll interval (ms)"));ui.add(egui::DragValue::new(&mut draft.interval).range(10..=60000));ui.end_row();
        });
        ui.label(crate::i18n::format("FC03 · {} DINT / {} registers · low word first", &[&draft.count.to_string(), &(u32::from(draft.count)*2).to_string()]));
        ui.weak(crate::i18n::tr("The host must be reachable from the OpenPLC runtime. 127.0.0.1 refers to the runtime's machine."));
        ui.weak(crate::i18n::tr("Keep-last-value needs a PLC heartbeat watchdog."));
        egui::CollapsingHeader::new(crate::i18n::tr("ST declaration helper")).show(ui,|ui| {
            ui.weak(crate::i18n::tr("For undeclared addresses only. Add inside a program VAR block and check names before pasting; existing declarations may use different names."));
            let snippet=draft.declarations();
            if ui.button(crate::i18n::tr("Copy declaration lines")).clicked() {ui.ctx().copy_text(snippet.clone());}
            egui::ScrollArea::vertical().max_height(120.).show(ui,|ui| {ui.monospace(snippet);});
        });
        match draft.candidate_at(&editor.original,editor.target) {
            Err(error)=>{ui.colored_label(crate::theme::warning(),error);}
            Ok(mut candidate)=>{
                candidate.enabled=true;
                let issues=candidate.source_findings(source);
                if !issues.is_empty() {
                    ui.colored_label(crate::theme::warning(),crate::i18n::format("{} source binding issue(s). {}", &[&(issues.len()).to_string(), (if editor.original.as_ref().is_some_and(|config|config.enabled) {"Resolve before adding to enabled configuration."} else {"Saved as an excluded draft; resolve before enabling build inclusion."})]));
                    egui::CollapsingHeader::new(crate::i18n::tr("Binding issues")).show(ui,|ui| {for issue in issues.iter().take(5) {ui.label(issue);} if issues.len()>5 {crate::theme::note(ui, crate::i18n::tr("Further issues are reported in Messages after enabling inclusion."));}});
                }
            }
        }
        if !editor.error.is_empty() {ui.colored_label(crate::theme::error(),&editor.error);}
        if ui.button(if editor.target.is_some() {crate::i18n::tr("Apply changes")} else if config.is_none() {"Add excluded draft"} else {"Add data source"}).clicked() {
            match editor.candidate(owner,config,source) {Ok(candidate)=>{*config=Some(candidate);applied=true;},Err(error)=>editor.error=error}
        }
    });
    ui.ctx().data_mut(|data| {
        if open && !applied {
            data.insert_temp(id, editor);
        } else {
            data.remove::<Editor>(id);
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    fn editable_fixture() -> (Option<Config>, String) {
        let mut devices = crate::runtime_io::tests::config().devices().unwrap();
        let mut bridge = Draft::loopback()
            .candidate(&None)
            .unwrap()
            .devices()
            .unwrap()
            .remove(0);
        let mut point = bridge.config.io_points[0].clone();
        point.len = 3;
        point.offset = "0x28".into();
        devices[0].config.io_points.push(point);
        bridge.config.io_points[0].iec_location = "%ID300".into();
        devices.push(bridge);
        let config = Config {
            enabled: true,
            json: serde_json::to_string(&devices).unwrap(),
        };
        let lines = (100..103)
            .chain(200..203)
            .chain(300..311)
            .map(|index| format!("I{index} AT %ID{index}:DINT; "))
            .collect::<String>();
        (
            Some(config),
            format!("VAR A AT %QX0.0:BOOL; B AT %QX0.1:BOOL; {lines} END_VAR"),
        )
    }
    #[test]
    fn unchanged_edit_preserves_exact_json_and_resolves_selected_point() {
        let (config, source) = editable_fixture();
        let editor = Editor::edit(42, &config, &source, "%ID101").unwrap();
        assert_eq!(editor.target, Some((0, 1)));
        assert_eq!(
            (editor.draft.index, editor.draft.count, editor.draft.offset),
            (100, 3, 40)
        );
        // Unchanged edit retains the original hexadecimal offset and JSON formatting.
        assert_eq!(
            editor.candidate(42, &config, &source).unwrap(),
            config.clone().unwrap()
        );
        assert!(Editor::edit(42, &config, &source, "%QX0.0").is_err());
        assert!(Editor::edit(42, &config, &source, "%ID999").is_err());
    }
    #[test]
    fn edit_preserves_other_points_peers_and_enabled_state() {
        let (config, source) = editable_fixture();
        let mut editor = Editor::edit(42, &config, &source, "%ID101").unwrap();
        editor.draft.index = 200;
        editor.draft.count = 2;
        editor.draft.offset = 70;
        editor.draft.interval = 350;
        editor.draft.port = 15030;
        editor.draft.name = "Renamed_LAB".into();
        let result = editor.candidate(42, &config, &source).unwrap();
        let before = config.as_ref().unwrap().devices().unwrap();
        let after = result.devices().unwrap();
        assert!(result.enabled);
        assert_eq!(after.len(), before.len());
        assert!(after[1] == before[1]);
        assert!(after[0].config.io_points[0] == before[0].config.io_points[0]);
        assert_eq!(after[0].config.port, 15030);
        assert_eq!(after[0].name, "Renamed_LAB");
        let point = &after[0].config.io_points[1];
        assert_eq!(point.iec_location, "%ID200");
        assert_eq!(point.len, 2);
        assert_eq!(point.offset, "70");
        assert_eq!(point.cycle_time_ms, 350);
        assert_eq!(
            config.as_ref().unwrap().devices().unwrap()[0].config.port,
            502
        );
    }
    #[test]
    fn edit_rejects_stale_context_collisions_and_missing_enabled_bindings() {
        let (config, source) = editable_fixture();
        let mut editor = Editor::edit(42, &config, &source, "%ID101").unwrap();
        assert!(editor.candidate(43, &config, &source).is_err());
        assert!(editor.candidate(42, &None, &source).is_err());
        assert!(editor.candidate(42, &config, "changed").is_err());
        editor.draft.index = 300;
        assert!(editor.candidate(42, &config, &source).is_err());
        editor.draft.index = 400;
        assert!(editor.candidate(42, &config, &source).is_err());
        editor.draft.index = 100;
        editor.draft.offset = 65535;
        assert!(editor.candidate(42, &config, &source).is_err());
        editor.draft.offset = 40;
        editor.draft.host = "127.0.0.1".into();
        editor.draft.port = 15020;
        assert!(editor.candidate(42, &config, &source).is_err());
    }
    #[test]
    fn queued_edit_is_passive_and_rejects_a_stale_source() {
        let (mut config, source) = editable_fixture();
        let before = config.clone();
        let ctx = egui::Context::default();
        queue_edit(
            &ctx,
            42,
            EditRequest {
                config: config.clone().unwrap(),
                source: Arc::from(source.as_str()),
                address: "%ID101".into(),
            },
        );
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                show(ui, 42, &mut config, &source);
            });
        });
        assert_eq!(config, before);
        let id = egui::Id::unique("runtime-dint-data-source");
        assert_eq!(
            ctx.data_mut(|data| data.get_temp::<Editor>(id))
                .unwrap()
                .target,
            Some((0, 1))
        );
        ctx.data_mut(|data| data.remove::<Editor>(id));
        queue_edit(
            &ctx,
            42,
            EditRequest {
                config: config.clone().unwrap(),
                source: Arc::from("stale"),
                address: "%ID101".into(),
            },
        );
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                show(ui, 42, &mut config, &source);
            });
        });
        assert_eq!(config, before);
        assert!(ctx.data_mut(|data| data.get_temp::<Editor>(id)).is_none());
    }
    #[test]
    fn opening_dialog_is_passive_and_runtime_changes_clear_it() {
        let ctx = egui::Context::default();
        let mut config = None;
        let editor = Editor {
            owner: 42,
            original: None,
            source: Arc::from(""),
            draft: Draft::loopback(),
            target: None,
            error: String::new(),
        };
        let id = egui::Id::unique("runtime-dint-data-source");
        ctx.data_mut(|data| data.insert_temp(id, editor));
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                show(ui, 42, &mut config, "");
            });
        });
        assert!(config.is_none());
        assert!(ctx.data_mut(|data| data.get_temp::<Editor>(id)).is_some());
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                show(ui, 43, &mut config, "");
            });
        });
        assert!(config.is_none());
        assert!(ctx.data_mut(|data| data.get_temp::<Editor>(id)).is_none());
    }
    #[test]
    fn adding_to_enabled_setup_preserves_existing_points_and_requires_bindings() {
        let existing = Some(crate::runtime_io::tests::config());
        let source = format!(
            "VAR A AT %QX0.0:BOOL; B AT %QX0.1:BOOL; {} END_VAR",
            Draft::loopback().declarations()
        );
        let editor = Editor {
            owner: 1,
            original: existing.clone(),
            source: Arc::from(source.as_str()),
            draft: Draft::loopback(),
            target: None,
            error: String::new(),
        };
        let result = editor.candidate(1, &existing, &source).unwrap();
        assert!(result.enabled);
        assert!(result.devices().unwrap()[0] == existing.as_ref().unwrap().devices().unwrap()[0]);
        assert_eq!(result.devices().unwrap().len(), 2);
        assert!(editor.candidate(2, &existing, &source).is_err());
        assert!(editor.candidate(1, &None, &source).is_err());
        assert!(editor.candidate(1, &existing, "changed").is_err());
        let missing = "VAR A AT %QX0.0:BOOL; B AT %QX0.1:BOOL; END_VAR";
        let editor = Editor {
            source: Arc::from(missing),
            ..editor
        };
        assert!(editor.candidate(1, &existing, missing).is_err());
    }
    #[test]
    fn draft_rejects_duplicate_peers_overlaps_and_register_overruns() {
        let draft = Draft::loopback();
        let existing = Some(draft.candidate(&None).unwrap());
        assert!(draft.candidate(&existing).is_err());
        let overlap = Draft {
            name: "Other".into(),
            port: 15021,
            ..draft.clone()
        };
        assert!(overlap.candidate(&existing).is_err());
        assert!(Draft {
            offset: 65515,
            ..draft.clone()
        }
        .candidate(&None)
        .is_err());
        assert!(Draft {
            index: 1023,
            ..draft.clone()
        }
        .candidate(&None)
        .is_err());
        assert!(Draft {
            host: "host.example".into(),
            ..draft
        }
        .candidate(&None)
        .is_err());
    }
}
