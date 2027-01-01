//! Transactional network settings for runtime-owned Modbus devices.
use super::*;
use eframe::egui;
#[derive(Clone)]
struct Editor {
    original: Config,
    coupler: crate::io_topology::Coupler,
    devices: Vec<Device>,
    selected: usize,
    removed: BTreeSet<usize>,
    error: String,
}
impl Editor {
    fn new(config: &Config, coupler: &crate::io_topology::Coupler) -> Result<Self, String> {
        config.validate()?;
        let devices = config.devices()?;
        let selected = devices
            .iter()
            .position(|d| d.config.matches(coupler))
            .unwrap_or(0);
        Ok(Self {
            original: config.clone(),
            coupler: coupler.clone(),
            devices,
            selected,
            removed: BTreeSet::new(),
            error: String::new(),
        })
    }
    fn use_coupler(&mut self) -> Result<(), String> {
        let endpoint: std::net::SocketAddr = self
            .coupler
            .endpoint
            .parse()
            .map_err(|_| "Set a numeric coupler IP address and port first")?;
        if endpoint.port() == 0 {
            return Err("A nonzero port is required".into());
        }
        let c = &mut self.devices[self.selected].config;
        c.host = endpoint.ip().to_string();
        c.port = endpoint.port();
        c.slave_id = self.coupler.unit;
        Ok(())
    }
    fn candidate(
        &self,
        current: &Config,
        coupler: &crate::io_topology::Coupler,
    ) -> Result<Option<Config>, String> {
        if current != &self.original || coupler != &self.coupler {
            return Err(
                "Runtime configuration or coupler changed. Close and reopen the dialog.".into(),
            );
        }
        if self.removed.is_empty() && self.devices == self.original.devices()? {
            return Ok(Some(self.original.clone()));
        }
        let retained = self
            .devices
            .iter()
            .enumerate()
            .filter(|(index, _)| !self.removed.contains(index))
            .map(|(_, device)| device.clone())
            .collect::<Vec<_>>();
        if retained.is_empty() {
            return Ok(None);
        }
        let result = Config {
            enabled: self.original.enabled,
            json: serde_json::to_string_pretty(&retained).map_err(|e| e.to_string())?,
        };
        result.validate()?;
        Ok(Some(result))
    }
}
pub(super) fn show(
    ui: &mut egui::Ui,
    config: &mut Config,
    coupler: &crate::io_topology::Coupler,
) -> bool {
    let id = ui.make_persistent_id(("runtime-modbus-device-settings", coupler.id));
    if ui.button(crate::i18n::tr("Modbus runtime devices…")).on_hover_text(crate::i18n::tr("Edit the addresses used by the PLC runtime. Project coupler addresses are edited separately.")).clicked() {
        match Editor::new(config,coupler) {Ok(editor)=>{ui.data_mut(|data|data.insert_temp(id,editor));},Err(error)=>{ui.colored_label(crate::theme::error(),error);}}
    }
    let Some(mut editor) = ui.data_mut(|data| data.get_temp::<Editor>(id)) else {
        return false;
    };
    let mut close = false;
    let mut clear = false;
    let response=egui::Modal::new(id.with("modal")).show(ui.ctx(),|ui| {
        ui.set_width(650.);ui.heading(crate::i18n::tr("Modbus runtime devices"));
        ui.weak(crate::i18n::tr("These addresses are used by the PLC after the next build/upload. Editing does not contact devices or change the running program."));
        egui::ComboBox::from_id_salt(id.with("device")).width(450.).selected_text(format!("{}{}",editor.devices[editor.selected].name,if editor.removed.contains(&editor.selected) {" (remove)"} else {""})).show_ui(ui,|ui| {
            for (index,device) in editor.devices.iter().enumerate() {ui.selectable_value(&mut editor.selected,index,crate::i18n::format("{} · {}:{} · Unit {}{}", &[&device.name.to_string(), &device.config.host.to_string(), &device.config.port.to_string(), &device.config.slave_id.to_string(), (if editor.removed.contains(&index) {" (remove)"} else {""})]));}
        });
        let selected=editor.selected;
        let before=&editor.original.devices().expect("Validated original")[selected];
        crate::theme::note(ui, crate::i18n::format("Original: {}:{} · Unit {}", &[&before.config.host.to_string(), &before.config.port.to_string(), &before.config.slave_id.to_string()]));
        let removed=editor.removed.contains(&selected);
        let device=&mut editor.devices[selected];
        ui.add_enabled_ui(!removed,|ui| {egui::Grid::new(id.with("fields")).num_columns(2).spacing([18.,10.]).show(ui,|ui| {
            ui.label(crate::i18n::tr("Device name"));ui.add(crate::theme::field(&mut device.name));ui.end_row();
            ui.label(crate::i18n::tr("IP address"));ui.add(crate::theme::field(&mut device.config.host));ui.end_row();
            ui.label(crate::i18n::tr("Port"));ui.add(egui::DragValue::new(&mut device.config.port).range(1..=65535));ui.end_row();
            ui.label("Unit ID");ui.add(egui::DragValue::new(&mut device.config.slave_id).range(0..=255));ui.end_row();
            ui.label(crate::i18n::tr("Timeout"));ui.add(egui::DragValue::new(&mut device.config.timeout_ms).range(100..=5000).suffix(" ms"));ui.end_row();
        });
        });
        ui.separator();
        ui.label(crate::i18n::format("Selected project coupler: {} · {} · Unit {}", &[&coupler.name.to_string(), &coupler.endpoint.to_string(), &coupler.unit.to_string()]));
        if ui.add_enabled(!removed,egui::Button::new(crate::i18n::tr("Use selected coupler address / Unit ID"))).clicked() {editor.error=editor.use_coupler().err().unwrap_or_default();}
        if ui.button(if removed {crate::i18n::tr("Restore selected runtime device")} else {"Remove selected runtime device"}).clicked() {
            if removed {editor.removed.remove(&selected);} else {editor.removed.insert(selected);}
        }
        ui.weak(crate::i18n::tr("Remaining devices keep their connections and settings. Project couplers and channel drafts are retained."));
        if !editor.removed.is_empty() {
            ui.label(crate::i18n::format("{} / {} runtime device(s) will be removed after Apply", &[&(editor.removed.len()).to_string(), &(editor.devices.len()).to_string()]));
            ui.weak(crate::i18n::tr("Removal takes effect after build/upload. It does not force physical outputs off."));
        }
        if !editor.error.is_empty() {ui.colored_label(crate::theme::error(),&editor.error);}
        let candidate=editor.candidate(config,coupler);
        if let Err(error)=&candidate {ui.colored_label(crate::theme::error(),error);}
        crate::page::dialog_buttons(ui, |ui| {
            if crate::page::primary(ui, candidate.is_ok(), crate::i18n::tr("Apply to project")).clicked() {if let Ok(value)=candidate {if let Some(value)=value {*config=value;} else {clear=true;}close=true;}}
            if ui.button(crate::i18n::tr("Cancel")).clicked() {close=true;}
        });
    });
    if close || response.should_close() {
        ui.data_mut(|data| data.remove::<Editor>(id));
    } else {
        ui.data_mut(|data| data.insert_temp(id, editor));
    }
    clear
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Config, crate::io_topology::Coupler) {
        let mut config = super::super::tests::config();
        let mut value: serde_json::Value = serde_json::from_str(&config.json).unwrap();
        let mut second = value[0].clone();
        second["name"] = "SECOND".into();
        second["config"]["host"] = "192.168.10.226".into();
        second["config"]["io_points"][0]["iec_location"] = "%QX1.0".into();
        value.as_array_mut().unwrap().push(second);
        config.json = value.to_string();
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.endpoint = "192.168.10.226:502".into();
        (config, coupler)
    }
    #[test]
    fn removing_one_peer_keeps_other_peers_and_restore_is_exact_no_op() {
        let (config, coupler) = fixture();
        let mut editor = Editor::new(&config, &coupler).unwrap();
        editor.removed.insert(1);
        let result = editor.candidate(&config, &coupler).unwrap().unwrap();
        let retained = result.devices().unwrap();
        let original = config.devices().unwrap();
        assert_eq!(retained.len(), 1);
        assert!(retained[0] == original[0]);
        assert_eq!(result.enabled, config.enabled);
        editor.removed.clear();
        assert!(editor.candidate(&config, &coupler).unwrap() == Some(config.clone()));
        assert_eq!(config.devices().unwrap().len(), 2);
    }
    #[test]
    fn removing_last_peer_clears_configuration_instead_of_serializing_empty_devices() {
        let (config, coupler) = fixture();
        let mut editor = Editor::new(&config, &coupler).unwrap();
        editor.removed.extend([0, 1]);
        assert!(editor.candidate(&config, &coupler).unwrap().is_none());
        let mut changed = config.clone();
        changed.enabled = false;
        assert!(editor.candidate(&changed, &coupler).is_err());
    }
    #[test]
    fn removed_peer_draft_is_excluded_from_validation_until_restored() {
        let (config, coupler) = fixture();
        let mut editor = Editor::new(&config, &coupler).unwrap();
        editor.devices[1].config.host = "invalid".into();
        assert!(editor.candidate(&config, &coupler).is_err());
        editor.removed.insert(1);
        assert!(editor.candidate(&config, &coupler).is_ok());
        editor.removed.clear();
        assert!(editor.candidate(&config, &coupler).is_err());
    }
    #[test]
    fn applying_all_peer_removals_clears_project_option_through_ui_wrapper() {
        let (original, coupler) = fixture();
        let mut current = Some(original.clone());
        let ctx = egui::Context::default();
        let mut target = None;
        fn find(shape: &egui::Shape) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.job.text == "Apply to project" => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(find),
                _ => None,
            }
        }
        for frame in 0..3 {
            let events = if frame == 2 {
                let pos = target.expect("Apply button");
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]
            } else {
                Vec::new()
            };
            let output = procerion_ui::preview::run(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400., 1100.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if frame == 0 {
                            let id = ui
                                .make_persistent_id(("runtime-modbus-device-settings", coupler.id));
                            let mut editor = Editor::new(&original, &coupler).unwrap();
                            editor.removed.extend([0, 1]);
                            ui.data_mut(|data| data.insert_temp(id, editor));
                        }
                        crate::runtime_io::peer_settings(ui, &mut current, &coupler);
                    });
                },
            );
            if frame < 2 {
                target = output.shapes.iter().find_map(|shape| find(&shape.shape));
                assert!(current == Some(original.clone()));
            }
        }
        assert!(current.is_none());
    }
    #[test]
    fn endpoint_edit_preserves_all_points_groups_other_peers_and_enabled_state() {
        let (mut config, mut coupler) = fixture();
        config.enabled = false;
        let mut editor = Editor::new(&config, &coupler).unwrap();
        assert_eq!(editor.selected, 1);
        assert!(editor.candidate(&config, &coupler).unwrap() == Some(config.clone()));
        coupler.endpoint = "192.168.10.227:1502".into();
        coupler.unit = 2;
        editor = Editor::new(&config, &coupler).unwrap();
        editor.selected = 1;
        editor.use_coupler().unwrap();
        let result = editor.candidate(&config, &coupler).unwrap().unwrap();
        assert!(!result.enabled);
        let original = config.devices().unwrap();
        let devices = result.devices().unwrap();
        assert!(devices[0] == original[0]);
        assert!(devices[1].config.io_points == original[1].config.io_points);
        assert_eq!(devices[1].config.host, "192.168.10.227");
        assert_eq!(devices[1].config.port, 1502);
        assert_eq!(devices[1].config.slave_id, 2);
    }
    #[test]
    fn duplicate_peers_and_changed_context_block_apply() {
        let (config, coupler) = fixture();
        let mut editor = Editor::new(&config, &coupler).unwrap();
        editor.devices[1].config.host = "192.168.10.225".into();
        assert!(editor.candidate(&config, &coupler).is_err());
        editor.devices[1].config.host = "192.168.10.226".into();
        let mut changed = config.clone();
        changed.enabled = false;
        assert!(editor.candidate(&changed, &coupler).is_err());
        let mut changed = coupler.clone();
        changed.unit = 2;
        assert!(editor.candidate(&config, &changed).is_err());
    }
    #[test]
    fn invalid_network_values_do_not_produce_configuration() {
        let (config, coupler) = fixture();
        let mut editor = Editor::new(&config, &coupler).unwrap();
        editor.devices[1].config.host = "not-an-ip".into();
        assert!(editor.candidate(&config, &coupler).is_err());
        editor.devices[1].config.host = "192.168.10.226".into();
        editor.devices[1].config.port = 0;
        assert!(editor.candidate(&config, &coupler).is_err());
        editor.devices[1].config.port = 502;
        editor.devices[1].config.timeout_ms = 1;
        assert!(editor.candidate(&config, &coupler).is_err());
    }
    #[test]
    fn settings_modal_shows_original_and_coupler_addresses_without_mutating_project() {
        let (mut config, coupler) = fixture();
        let original = config.clone();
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
        for frame in 0..3 {
            let output = procerion_ui::preview::run(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400., 1000.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if frame == 0 {
                            let id = ui
                                .make_persistent_id(("runtime-modbus-device-settings", coupler.id));
                            ui.data_mut(|data| {
                                data.insert_temp(id, Editor::new(&config, &coupler).unwrap())
                            });
                        }
                        show(ui, &mut config, &coupler);
                    });
                },
            );
            text.clear();
            for shape in output.shapes {
                extract(&shape.shape, &mut text);
            }
        }
        assert!(text.contains("Original: 192.168.10.226:502"));
        assert!(text.contains("Use selected coupler address / Unit ID"));
        assert!(text.contains("Apply to project"));
        assert!(config == original);
    }
}
