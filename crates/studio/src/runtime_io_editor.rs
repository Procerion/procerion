//! Transactional editor for existing located BOOL runtime points. No deployment.
use super::*;
use eframe::egui;
#[derive(Clone)]
struct Row {
    device: usize,
    point: usize,
    bit: u16,
    fc: u8,
    plc: String,
    address: u32,
    removed: bool,
}
#[derive(Clone)]
struct NewConnection {
    fc: u8,
    plc: Option<String>,
    address: Option<u32>,
    interval: u32,
}
#[derive(Clone)]
struct Editor {
    original: Config,
    source: String,
    coupler: crate::io_topology::Coupler,
    rows: Vec<Row>,
    additions: Vec<NewConnection>,
    show_used_channels: bool,
    error: String,
}
fn offset(point: &Point) -> u32 {
    if point.offset.to_ascii_lowercase().starts_with("0x") {
        u32::from_str_radix(&point.offset[2..], 16).unwrap()
    } else {
        point.offset.parse().unwrap()
    }
}
fn plc(area: char, bit: u32) -> String {
    format!("%{area}X{}.{}", bit / 8, bit % 8)
}
fn declarations(source: &str) -> Vec<(String, String)> {
    let mut bytes = source.as_bytes().to_vec();
    for token in st_language::lex(source, st_language::Dialect::Portable) {
        if matches!(
            token.kind,
            st_language::Kind::Comment | st_language::Kind::String
        ) {
            bytes[token.bytes].fill(b' ');
        }
    }
    let clean = String::from_utf8(bytes).unwrap_or_default();
    let re =
        regex::Regex::new(r"(?i)\b([a-z_][a-z_0-9]*)\s+AT\s*(%[IQ]X[0-9]+\.[0-7])\s*:\s*BOOL\b")
            .unwrap();
    re.captures_iter(&clean)
        .filter_map(|c| {
            location(&c[2])
                .ok()
                .map(|(area, bit)| (plc(area, bit), format!("{} · {}", &c[1], plc(area, bit))))
        })
        .collect()
}
impl Editor {
    fn new(
        original: &Config,
        coupler: &crate::io_topology::Coupler,
        source: &str,
    ) -> Result<Self, String> {
        original.validate()?;
        let mut rows = Vec::new();
        for (d, device) in original.devices()?.iter().enumerate() {
            let c = &device.config;
            if !c.matches(coupler) {
                continue;
            }
            for (p, point) in c.io_points.iter().enumerate() {
                let Ok((area, start)) = location(&point.iec_location) else {
                    continue;
                };
                for bit in 0..point.len {
                    rows.push(Row {
                        device: d,
                        point: p,
                        bit,
                        fc: point.fc,
                        plc: plc(area, start + u32::from(bit)),
                        address: offset(point) + u32::from(bit),
                        removed: false,
                    });
                }
            }
        }
        if rows.is_empty() {
            return Err("No runtime points match this coupler".into());
        }
        Ok(Self {
            original: original.clone(),
            source: source.into(),
            coupler: coupler.clone(),
            rows,
            additions: Vec::new(),
            show_used_channels: false,
            error: String::new(),
        })
    }
    fn occupied(&self, skip: usize) -> (BTreeSet<String>, BTreeSet<(u8, u32)>) {
        let mut locations = BTreeSet::new();
        let mut remote = BTreeSet::new();
        if let Ok(devices) = self.original.devices() {
            for device in devices {
                if device.config.matches(&self.coupler) {
                    continue;
                }
                collect_locations(&device.config.io_points, &mut locations);
            }
        }
        for row in self.rows.iter().filter(|row| !row.removed) {
            locations.insert(row.plc.clone());
            remote.insert((exchange(row.fc), row.address));
        }
        for (_, added) in self
            .additions
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != skip)
        {
            if let Some(plc) = &added.plc {
                locations.insert(plc.clone());
            }
            if let Some(address) = added.address {
                remote.insert((exchange(added.fc), address));
            }
        }
        (locations, remote)
    }
    fn candidate(
        &self,
        current: &Config,
        coupler: &crate::io_topology::Coupler,
        source: &str,
    ) -> Result<Config, String> {
        if current != &self.original || coupler != &self.coupler || source != self.source {
            return Err(
                "Source, coupler or runtime configuration changed. Close and reopen the editor."
                    .into(),
            );
        }
        let mut devices = self.original.devices()?;
        let mut changed = false;
        for (d, device) in devices.iter_mut().enumerate() {
            let mut points = Vec::new();
            for (p, point) in device.config.io_points.iter().enumerate() {
                let edits: Vec<_> = self
                    .rows
                    .iter()
                    .filter(|r| r.device == d && r.point == p)
                    .collect();
                if edits.is_empty() {
                    points.push(point.clone());
                    continue;
                }
                let (area, start) = location(&point.iec_location)?;
                let edits: Vec<_> = edits.into_iter().filter(|r| !r.removed).collect();
                if edits.len() == usize::from(point.len)
                    && edits.iter().all(|r| {
                        r.address == offset(point) + u32::from(r.bit)
                            && r.plc == plc(area, start + u32::from(r.bit))
                    })
                {
                    points.push(point.clone());
                    continue;
                }
                changed = true;
                let mut segments: Vec<Point> = Vec::new();
                for row in edits {
                    let (next_area, next_bit) = location(&row.plc)?;
                    if next_area != area {
                        return Err("PLC address direction cannot change".into());
                    }
                    if let Some(last) = segments.last_mut() {
                        let (_, last_bit) = location(&last.iec_location)?;
                        if last_bit + u32::from(last.len) == next_bit
                            && offset(last) + u32::from(last.len) == row.address
                        {
                            last.len += 1;
                            continue;
                        }
                    }
                    let mut next = point.clone();
                    next.len = 1;
                    next.offset = row.address.to_string();
                    next.iec_location = row.plc.clone();
                    segments.push(next);
                }
                points.extend(segments);
            }
            device.config.io_points = points;
        }
        for added in &self.additions {
            let plc = added
                .plc
                .as_ref()
                .ok_or("Select a located ST variable for every new connection")?;
            let address = added
                .address
                .ok_or("Select a channel for every new connection")?;
            let choices = channels(coupler, added.fc);
            if !choices.iter().any(|(candidate, _)| *candidate == address) {
                return Err("The selected channel is unavailable for this exchange".into());
            }
            let device = self
                .rows
                .first()
                .ok_or("No matching runtime device")?
                .device;
            devices[device].config.io_points.push(Point {
                fc: added.fc,
                offset: address.to_string(),
                iec_location: plc.clone(),
                len: 1,
                cycle_time_ms: added.interval,
                error_handling: "keep-last-value".into(),
            });
            changed = true;
        }
        let candidate = if changed {
            Config {
                enabled: self.original.enabled,
                json: serde_json::to_string_pretty(&devices).map_err(|e| e.to_string())?,
            }
        } else {
            self.original.clone()
        };
        // Also validate disabled drafts against the actual located source before applying.
        let mut checked = candidate.clone();
        checked.enabled = true;
        checked.validate_source(source)?;
        Ok(candidate)
    }
}
fn exchange(fc: u8) -> u8 {
    if matches!(fc, 5 | 15) {
        15
    } else {
        fc
    }
}
fn collect_locations(points: &[Point], locations: &mut BTreeSet<String>) {
    for point in points {
        if let Ok((area, start)) = location(&point.iec_location) {
            for bit in start..start + u32::from(point.len) {
                locations.insert(plc(area, bit));
            }
        }
    }
}
fn used_locations(config: Option<&Config>) -> BTreeSet<String> {
    let mut used = BTreeSet::new();
    if let Some(config) = config {
        if let Ok(devices) = config.devices() {
            for device in devices {
                collect_locations(&device.config.io_points, &mut used);
            }
        }
    }
    used
}
fn channels(coupler: &crate::io_topology::Coupler, fc: u8) -> Vec<(u32, String)> {
    coupler
        .modules
        .iter()
        .flat_map(|m| {
            m.channels.iter().filter_map(move |ch| {
                if ch.datatype != crate::io_mapping::DataType::Bool || ch.bit.is_some() {
                    return None;
                }
                let writing = matches!(fc, 5 | 15);
                let address = if writing {
                    if coupler.definition != "org.procerion.wago-750-362"
                        || ch.direction != crate::io_mapping::Direction::Output
                        || ch.function != 1
                        || !(512..1024).contains(&ch.address)
                    {
                        return None;
                    }
                    u32::from(ch.address) - 512
                } else if ch.function == fc {
                    u32::from(ch.address)
                } else {
                    return None;
                };
                Some((
                    address,
                    format!(
                        "Slot {} · {} · {} · {}{}",
                        m.slot,
                        m.model,
                        ch.name,
                        address,
                        if ch.address_confirmed { "" } else { " (draft)" }
                    ),
                ))
            })
        })
        .collect()
}
fn picker<T: Clone + PartialEq>(
    ui: &mut egui::Ui,
    id: impl egui::AsIdSalt,
    value: &mut T,
    items: &[(T, String)],
    fallback: String,
) {
    let id = ui.make_persistent_id(id);
    let label = items
        .iter()
        .find(|(key, _)| key == value)
        .map_or(fallback, |(_, label)| label.clone());
    egui::ComboBox::from_id_salt(id)
        .width(310.)
        .selected_text(label)
        .show_ui(ui, |ui| {
            let mut query = ui.data_mut(|data| {
                data.get_temp::<String>(id.with("query"))
                    .unwrap_or_default()
            });
            ui.add(crate::theme::field(&mut query).hint_text(crate::theme::hint(crate::i18n::tr("Search…"))));
            ui.data_mut(|data| data.insert_temp(id.with("query"), query.clone()));
            for (key, label) in items
                .iter()
                .filter(|(_, label)| label.to_lowercase().contains(&query.to_lowercase()))
            {
                ui.selectable_value(value, key.clone(), label);
            }
        });
}
pub(super) fn show(
    ui: &mut egui::Ui,
    config: &mut Config,
    coupler: &crate::io_topology::Coupler,
    source: &str,
    open: bool,
) {
    let id = ui.make_persistent_id(("runtime-connection-editor", coupler.id));
    if open {
        match Editor::new(config, coupler, source) {
            Ok(editor) => {
                ui.data_mut(|data| data.insert_temp(id, editor));
            }
            Err(_) => return,
        }
    }
    let Some(mut editor) = ui.data_mut(|data| data.get_temp::<Editor>(id)) else {
        return;
    };
    let mut close = false;
    let response=egui::Modal::new(id.with("modal")).show(ui.ctx(),|ui| {
        ui.set_width(900.);
        ui.heading(crate::i18n::tr("Edit PLC / Modbus connections"));
        ui.label(crate::i18n::format("{} · {} · Unit {}", &[&coupler.name.to_string(), &coupler.endpoint.to_string(), &coupler.unit.to_string()]));
        ui.weak(crate::i18n::tr("Choose existing AT-located BOOL variables and configured channels. Read/write functions and communication intervals are preserved."));
        ui.weak(crate::i18n::tr("Changes affect the next build/upload. They do not change the running PLC, ST declarations or channel drafts."));
        ui.weak(crate::i18n::tr("Nonconsecutive connections may split a Modbus group into separate requests. Channel addresses marked draft still require verification."));
        ui.weak(crate::i18n::tr("Removing a write stops future updates after deployment; it does not force the physical output off."));
        let vars=declarations(source);
        egui::ScrollArea::vertical().max_height(240.).show(ui,|ui| {
            egui::Grid::new(id.with("grid")).striped(true).spacing([12.,10.]).show(ui,|ui| {
                crate::theme::column(ui, crate::i18n::tr("Exchange"));crate::theme::column(ui, crate::i18n::tr("ST variable / PLC address"));crate::theme::column(ui, crate::i18n::tr("Configured module / channel"));crate::theme::column(ui, crate::i18n::tr("Action"));ui.end_row();
                for (i,row) in editor.rows.iter_mut().enumerate() {
                    if row.removed {
                        ui.weak(crate::i18n::tr("Removed"));ui.weak(&row.plc);ui.weak(crate::i18n::format("Address {}", &[&row.address.to_string()]));
                        if ui.button(crate::i18n::tr("Restore")).clicked() {row.removed=false;}
                        ui.end_row();continue;
                    }
                    let writing=matches!(row.fc,5|15);
                    ui.label(format!("{} FC{:02}",if writing {crate::i18n::tr("Write")} else {crate::i18n::tr("Read")},row.fc));
                    let area=if writing {'Q'} else {'I'};
                    let choices:Vec<_>=vars.iter().filter(|(key,_)|location(key).is_ok_and(|(a,_)|a==area)).cloned().collect();
                    let fallback=row.plc.clone();picker(ui,(i,"plc"),&mut row.plc,&choices,fallback);
                    let choices=channels(coupler,row.fc);
                    let fallback=format!("Address {} · no matching channel",row.address);picker(ui,(i,"channel"),&mut row.address,&choices,fallback);
                    if ui.button(crate::i18n::tr("Remove")).clicked() {row.removed=true;}
                    ui.end_row();
                }
            });
        });
        if ui.add_enabled(editor.additions.len()<128,egui::Button::new(crate::i18n::tr("+ Add connection"))).clicked() {
            editor.additions.push(NewConnection {fc:15,plc:None,address:None,interval:100});
        }
        if !editor.additions.is_empty() {ui.checkbox(&mut editor.show_used_channels,crate::i18n::tr("Show used channels for new connections")).on_hover_text(crate::i18n::tr("Allows shared readback channels. Overlapping output writes are still rejected."));}
        let occupied:Vec<_>=(0..editor.additions.len()).map(|i|editor.occupied(i)).collect();
        let mut remove_new=None;
        egui::ScrollArea::vertical().id_salt(id.with("new-rows")).max_height(180.).show(ui,|ui| {
        for (i,added) in editor.additions.iter_mut().enumerate() {
            egui::Frame::group(ui.style()).show(ui,|ui| {
                ui.horizontal(|ui| {
                    ui.strong(crate::i18n::format("New connection {}", &[&(i+1).to_string()]));
                    if ui.button(crate::i18n::tr("Discard")).clicked() {remove_new=Some(i);}
                    ui.label(crate::i18n::tr("Interval"));ui.add(egui::DragValue::new(&mut added.interval).range(10..=60000).suffix(" ms"));
                });
                ui.horizontal(|ui| {
                    let before=added.fc;
                    egui::ComboBox::from_id_salt((id,i,"new-function")).selected_text(match added.fc {1=>crate::i18n::tr("Read coils / output feedback · FC01"),2=>"Digital input · FC02",_=>crate::i18n::tr("Write outputs · FC15")}).show_ui(ui,|ui| {
                        ui.selectable_value(&mut added.fc,15,crate::i18n::tr("Write outputs · FC15"));
                        ui.selectable_value(&mut added.fc,1,crate::i18n::tr("Read coils / output feedback · FC01"));
                        ui.selectable_value(&mut added.fc,2,crate::i18n::tr("Read digital inputs · FC02"));
                    });
                    if before!=added.fc {added.plc=None;added.address=None;}
                    let area=if added.fc==15 {'Q'} else {'I'};
                    let choices:Vec<_>=vars.iter().filter(|(key,_)|location(key).is_ok_and(|(a,_)|a==area) && (!occupied[i].0.contains(key) || added.plc.as_ref()==Some(key))).map(|(key,label)|(Some(key.clone()),label.clone())).collect();
                    picker(ui,(i,"new-variable"),&mut added.plc,&choices,"Select ST variable…".into());
                    let choices:Vec<_>=channels(coupler,added.fc).into_iter().filter(|(key,_)|editor.show_used_channels || !occupied[i].1.contains(&(exchange(added.fc),*key)) || added.address==Some(*key)).map(|(key,label)| {
                        let used=occupied[i].1.contains(&(exchange(added.fc),key));
                        (Some(key),if used {format!("{label} · in use")} else {label})
                    }).collect();
                    picker(ui,(i,"new-channel"),&mut added.address,&choices,"Select module / channel…".into());
                });
            });
        }
        });
        if let Some(i)=remove_new {editor.additions.remove(i);}
        crate::theme::note(ui, crate::i18n::format("{} connection(s) to remove · {} to add", &[&(editor.rows.iter().filter(|row|row.removed).count()).to_string(), &(editor.additions.len()).to_string()]));
        ui.separator();
        let candidate=editor.candidate(config,coupler,source);
        if let Err(error)=&candidate {ui.colored_label(crate::theme::error(),error);}
        if !editor.error.is_empty() {ui.colored_label(crate::theme::error(),&editor.error);}
        crate::page::dialog_buttons(ui, |ui| {
            if crate::page::primary(ui, candidate.is_ok(), crate::i18n::tr("Apply to project")).clicked() {
                match candidate {Ok(value)=>{*config=value;close=true;},Err(error)=>editor.error=error}
            }
            if ui.button(crate::i18n::tr("Cancel")).clicked() {close=true;}
        });
    });
    if close || response.should_close() {
        ui.data_mut(|data| data.remove::<Editor>(id));
    } else {
        ui.data_mut(|data| data.insert_temp(id, editor));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Config, crate::io_topology::Coupler, String) {
        let config = super::super::tests::config();
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.endpoint = "192.168.10.225:502".into();
        let source="PROGRAM Main VAR A AT %QX0.0:BOOL; B AT %QX0.1:BOOL; C AT %QX0.2:BOOL; D AT %QX0.3:BOOL; END_VAR END_PROGRAM".into();
        (config, coupler, source)
    }
    fn with_output_channels(
        mut coupler: crate::io_topology::Coupler,
    ) -> crate::io_topology::Coupler {
        let channels = (0..4)
            .map(|index| {
                let mut ch = crate::io_mapping::Channel::new(index + 1);
                ch.direction = crate::io_mapping::Direction::Output;
                ch.function = 1;
                ch.address = 512 + index;
                ch
            })
            .collect();
        coupler.modules.push(crate::io_topology::Module { submodule: String::new(), parameters: Vec::new(),
            slot: 3,
            model: "750-508".into(),
            version: "test".into(),
            source_hash: "a".repeat(64),
            channels,
        });
        coupler
    }
    #[test]
    fn bool_edits_preserve_same_peer_dint_points() {
        let (mut config, coupler, mut source) = fixture();
        let mut devices = config.devices().unwrap();
        let point = Point {
            fc: 3,
            offset: "20".into(),
            iec_location: "%ID100".into(),
            len: 1,
            cycle_time_ms: 200,
            error_handling: "keep-last-value".into(),
        };
        devices[0].config.io_points.push(point.clone());
        config.json = serde_json::to_string(&devices).unwrap();
        source.push_str(" VAR Price AT %ID100:DINT; END_VAR");
        let mut editor = Editor::new(&config, &coupler, &source).unwrap();
        editor.rows[0].removed = true;
        let result = editor.candidate(&config, &coupler, &source).unwrap();
        assert!(result.devices().unwrap()[0]
            .config
            .io_points
            .contains(&point));
        assert!(result.connections(&coupler, &source).is_ok());
    }
    #[test]
    fn removal_splits_group_and_restore_preserves_original() {
        let (config, coupler, source) = fixture();
        let mut editor = Editor::new(&config, &coupler, &source).unwrap();
        editor.rows[0].removed = true;
        let result = editor.candidate(&config, &coupler, &source).unwrap();
        let devices = result.devices().unwrap();
        let point = &devices[0].config.io_points[0];
        assert_eq!(point.len, 1);
        assert_eq!(offset(point), 1);
        assert_eq!(point.iec_location, "%QX0.1");
        editor.rows[1].removed = true;
        assert!(editor.candidate(&config, &coupler, &source).is_err());
        editor.rows.iter_mut().for_each(|r| r.removed = false);
        assert_eq!(
            editor.candidate(&config, &coupler, &source).unwrap(),
            config
        );
    }
    #[test]
    fn addition_requires_explicit_selections_and_rejects_collisions() {
        let (config, coupler, source) = fixture();
        let coupler = with_output_channels(coupler);
        let mut editor = Editor::new(&config, &coupler, &source).unwrap();
        editor.additions.push(NewConnection {
            fc: 15,
            plc: None,
            address: None,
            interval: 100,
        });
        assert!(editor.candidate(&config, &coupler, &source).is_err());
        editor.additions[0].plc = Some("%QX0.2".into());
        editor.additions[0].address = Some(2);
        let result = editor.candidate(&config, &coupler, &source).unwrap();
        let devices = result.devices().unwrap();
        assert_eq!(devices[0].config.io_points.len(), 2);
        assert_eq!(devices[0].config.io_points[0].len, 2);
        assert_eq!(offset(&devices[0].config.io_points[1]), 2);
        editor.additions[0].address = Some(0);
        assert!(editor.candidate(&config, &coupler, &source).is_err());
        editor.additions[0].address = Some(2);
        editor.additions[0].plc = Some("%QX0.0".into());
        assert!(editor.candidate(&config, &coupler, &source).is_err());
        editor.additions[0].plc = Some("%QX0.3".into());
        editor.additions[0].address = Some(500);
        assert!(editor.candidate(&config, &coupler, &source).is_err());
        assert_eq!(config.devices().unwrap()[0].config.io_points.len(), 1);
    }
    #[test]
    fn new_readback_preserves_existing_writes_and_enabled_state() {
        let (mut config, coupler, source) = fixture();
        config.enabled = false;
        let coupler = with_output_channels(coupler);
        let source = format!("{source} VAR Feedback AT %IX0.0:BOOL; END_VAR");
        let mut editor = Editor::new(&config, &coupler, &source).unwrap();
        editor.additions.push(NewConnection {
            fc: 1,
            plc: Some("%IX0.0".into()),
            address: Some(514),
            interval: 250,
        });
        let result = editor.candidate(&config, &coupler, &source).unwrap();
        assert!(!result.enabled);
        let devices = result.devices().unwrap();
        let point = &devices[0].config.io_points[1];
        assert_eq!(point.fc, 1);
        assert_eq!(offset(point), 514);
        assert_eq!(point.cycle_time_ms, 250);
        assert_eq!(devices[0].config.io_points[0].len, 2);
    }
    #[test]
    fn first_connection_is_disabled_and_uses_coupler_endpoint_and_explicit_channel() {
        let (_, coupler, source) = fixture();
        let coupler = with_output_channels(coupler);
        let creation = Creation {
            original: None,
            source: source.clone(),
            coupler: coupler.clone(),
            connection: NewConnection {
                fc: 15,
                plc: Some("%QX0.2".into()),
                address: Some(2),
                interval: 200,
            },
        };
        let config = creation.config(&None, &coupler, &source).unwrap();
        assert!(!config.enabled);
        let devices = config.devices().unwrap();
        let settings = &devices[0].config;
        assert_eq!(settings.host, "192.168.10.225");
        assert_eq!(settings.port, 502);
        assert_eq!(settings.slave_id, 1);
        assert_eq!(settings.timeout_ms, 500);
        assert_eq!(settings.io_points.len(), 1);
        assert_eq!(settings.io_points[0].iec_location, "%QX0.2");
        assert_eq!(settings.io_points[0].cycle_time_ms, 200);
        let mut enabled = config.clone();
        enabled.enabled = true;
        enabled.validate_source(&source).unwrap();
    }
    #[test]
    fn first_connection_rejects_missing_selections_stale_context_and_existing_config() {
        let (existing, coupler, source) = fixture();
        let coupler = with_output_channels(coupler);
        let mut creation = Creation {
            original: None,
            source: source.clone(),
            coupler: coupler.clone(),
            connection: NewConnection {
                fc: 15,
                plc: None,
                address: None,
                interval: 100,
            },
        };
        assert!(creation.config(&None, &coupler, &source).is_err());
        creation.connection.plc = Some("%QX0.2".into());
        creation.connection.address = Some(2);
        assert!(creation.config(&Some(existing), &coupler, &source).is_err());
        assert!(creation
            .config(&None, &coupler, &format!("{source} "))
            .is_err());
        let mut changed = coupler.clone();
        changed.endpoint = "192.168.10.226:502".into();
        assert!(creation.config(&None, &changed, &source).is_err());
        creation.connection.plc = Some("%QX1.0".into());
        assert!(creation.config(&None, &coupler, &source).is_err());
        creation.connection.plc = Some("%QX0.2".into());
        creation.connection.address = Some(300);
        assert!(creation.config(&None, &coupler, &source).is_err());
    }
    #[test]
    fn first_connection_requires_numeric_endpoint_and_preserves_input_direction() {
        let (_, mut coupler, source) = fixture();
        coupler = with_output_channels(coupler);
        coupler.endpoint = "host.invalid:502".into();
        let mut creation = Creation {
            original: None,
            source: source.clone(),
            coupler: coupler.clone(),
            connection: NewConnection {
                fc: 1,
                plc: Some("%IX0.0".into()),
                address: Some(512),
                interval: 100,
            },
        };
        assert!(creation.config(&None, &coupler, &source).is_err());
        coupler.endpoint = "192.168.10.225:502".into();
        let source = format!("{source} VAR Feedback AT %IX0.0:BOOL; END_VAR");
        creation.source = source.clone();
        creation.coupler = coupler.clone();
        let config = creation.config(&None, &coupler, &source).unwrap();
        assert_eq!(config.devices().unwrap()[0].config.io_points[0].fc, 1);
    }
    #[test]
    fn adding_second_peer_preserves_first_and_enabled_state() {
        let (config, mut coupler, source) = fixture();
        coupler.endpoint = "192.168.10.226:502".into();
        coupler.name = "LAB".into();
        let coupler = with_output_channels(coupler);
        let creation = Creation {
            original: Some(config.clone()),
            source: source.clone(),
            coupler: coupler.clone(),
            connection: NewConnection {
                fc: 15,
                plc: Some("%QX0.2".into()),
                address: Some(2),
                interval: 300,
            },
        };
        let result = creation
            .config(&Some(config.clone()), &coupler, &source)
            .unwrap();
        assert!(result.enabled);
        let old: serde_json::Value = serde_json::from_str(&config.json).unwrap();
        let new: serde_json::Value = serde_json::from_str(&result.json).unwrap();
        assert_eq!(new[0], old[0]);
        assert_eq!(new.as_array().unwrap().len(), 2);
        assert_eq!(new[1]["name"], "LAB_2");
        assert_eq!(new[1]["config"]["host"], "192.168.10.226");
        assert!(super::super::needs_connection(
            &Some(config.clone()),
            &coupler
        ));
        assert!(!super::super::needs_connection(&Some(result), &coupler));
    }
    #[test]
    fn adding_peer_rejects_shared_locations_and_duplicate_endpoint_unit() {
        let (config, coupler, source) = fixture();
        let mut coupler = with_output_channels(coupler);
        let mut creation = Creation {
            original: Some(config.clone()),
            source: source.clone(),
            coupler: coupler.clone(),
            connection: NewConnection {
                fc: 15,
                plc: Some("%QX0.2".into()),
                address: Some(2),
                interval: 100,
            },
        };
        assert!(creation
            .config(&Some(config.clone()), &coupler, &source)
            .is_err());
        coupler.endpoint = "192.168.10.226:502".into();
        creation.coupler = coupler.clone();
        creation.connection.plc = Some("%QX0.0".into());
        assert!(creation
            .config(&Some(config.clone()), &coupler, &source)
            .is_err());
        coupler.endpoint = "192.168.10.225:502".into();
        coupler.unit = 2;
        creation.coupler = coupler.clone();
        creation.connection.plc = Some("%QX0.2".into());
        assert!(creation.config(&Some(config), &coupler, &source).is_ok());
    }
    #[test]
    fn second_peer_remains_disabled_and_invalid_existing_setup_is_not_replaced() {
        let (mut config, mut coupler, source) = fixture();
        config.enabled = false;
        coupler.endpoint = "192.168.10.226:502".into();
        let coupler = with_output_channels(coupler);
        let creation = Creation {
            original: Some(config.clone()),
            source: source.clone(),
            coupler: coupler.clone(),
            connection: NewConnection {
                fc: 15,
                plc: Some("%QX0.2".into()),
                address: Some(2),
                interval: 100,
            },
        };
        assert!(
            !creation
                .config(&Some(config.clone()), &coupler, &source)
                .unwrap()
                .enabled
        );
        let invalid = Config {
            enabled: false,
            json: "invalid".into(),
        };
        assert!(!super::super::needs_connection(&Some(invalid), &coupler));
        let mut changed = config.clone();
        changed.enabled = true;
        assert!(creation.config(&Some(changed), &coupler, &source).is_err());
    }
    #[test]
    fn available_choices_follow_removed_rows_and_other_new_connections() {
        let (config, coupler, source) = fixture();
        let mut editor = Editor::new(&config, &coupler, &source).unwrap();
        editor.additions.push(NewConnection {
            fc: 15,
            plc: Some("%QX0.2".into()),
            address: Some(2),
            interval: 100,
        });
        editor.additions.push(NewConnection {
            fc: 1,
            plc: Some("%IX0.0".into()),
            address: Some(512),
            interval: 100,
        });
        let (used, remote) = editor.occupied(1);
        assert!(used.contains("%QX0.0"));
        assert!(used.contains("%QX0.2"));
        assert!(!used.contains("%IX0.0"));
        assert!(remote.contains(&(15, 2)));
        assert!(!remote.contains(&(1, 512)));
        editor.rows[0].removed = true;
        let (used, remote) = editor.occupied(0);
        assert!(!used.contains("%QX0.0"));
        assert!(!used.contains("%QX0.2"));
        assert!(used.contains("%IX0.0"));
        assert!(!remote.contains(&(15, 0)));
    }
    #[test]
    fn locations_are_global_but_channel_occupancy_is_per_modbus_peer() {
        let (config, coupler, source) = fixture();
        let mut value: serde_json::Value = serde_json::from_str(&config.json).unwrap();
        let mut second = value[0].clone();
        second["name"] = "OTHER".into();
        second["config"]["host"] = "192.168.10.226".into();
        second["config"]["io_points"][0]["iec_location"] = "%QX1.0".into();
        second["config"]["io_points"][0]["offset"] = "9".into();
        value.as_array_mut().unwrap().push(second);
        let config = Config {
            enabled: true,
            json: value.to_string(),
        };
        let editor = Editor::new(&config, &coupler, &source).unwrap();
        let (used, remote) = editor.occupied(usize::MAX);
        assert!(used.contains("%QX1.0"));
        assert!(used.contains("%QX1.1"));
        assert!(!remote.contains(&(15, 9)));
        assert_eq!(used_locations(Some(&config)).len(), 4);
    }
    #[test]
    fn occupancy_distinguishes_read_areas_and_combines_single_multiple_coil_writes() {
        assert_eq!(exchange(5), exchange(15));
        assert_ne!(exchange(1), exchange(2));
        let config = Config {
            enabled: false,
            json: super::super::tests::config()
                .json
                .replace("%QX0.0", "%QX1.7"),
        };
        let used = used_locations(Some(&config));
        assert!(used.contains("%QX1.7"));
        assert!(used.contains("%QX2.0"));
        assert_eq!(used.len(), 2);
    }
    #[test]
    fn channel_shortcut_creates_first_peer_with_address_only_preselected() {
        let (_, coupler, source) = fixture();
        let coupler = with_output_channels(coupler);
        let channel = &coupler.modules[0].channels[1];
        let PreparedChannel::Create(creation) =
            prepare_channel(&None, &coupler, &source, 3, channel).unwrap()
        else {
            panic!("expected creation")
        };
        assert_eq!(creation.connection.fc, 15);
        assert_eq!(creation.connection.address, Some(1));
        assert!(creation.connection.plc.is_none());
        assert!(creation.config(&None, &coupler, &source).is_err());
    }
    #[test]
    fn channel_shortcut_edits_existing_or_adds_only_unconnected_channel() {
        let (config, coupler, source) = fixture();
        let coupler = with_output_channels(coupler);
        let PreparedChannel::Edit(editor) = prepare_channel(
            &Some(config.clone()),
            &coupler,
            &source,
            3,
            &coupler.modules[0].channels[0],
        )
        .unwrap() else {
            panic!("expected editor")
        };
        assert!(editor.additions.is_empty());
        let PreparedChannel::Edit(editor) = prepare_channel(
            &Some(config.clone()),
            &coupler,
            &source,
            3,
            &coupler.modules[0].channels[2],
        )
        .unwrap() else {
            panic!("expected editor")
        };
        assert_eq!(editor.additions.len(), 1);
        assert_eq!(editor.additions[0].address, Some(2));
        assert!(editor.additions[0].plc.is_none());
        assert_eq!(config.devices().unwrap()[0].config.io_points.len(), 1);
    }
    #[test]
    fn shortcut_rejects_stale_unsupported_and_unconfigured_output_addresses() {
        let (_, coupler, source) = fixture();
        let mut coupler = with_output_channels(coupler);
        let mut channel = coupler.modules[0].channels[0].clone();
        channel.address = 600;
        assert!(prepare_channel(&None, &coupler, &source, 3, &channel).is_err());
        coupler.modules[0].channels[0].datatype = crate::io_mapping::DataType::Word;
        assert!(
            prepare_channel(&None, &coupler, &source, 3, &coupler.modules[0].channels[0]).is_err()
        );
        coupler.modules[0].channels[0].datatype = crate::io_mapping::DataType::Bool;
        coupler.modules[0].channels[0].address = 0;
        assert!(
            prepare_channel(&None, &coupler, &source, 3, &coupler.modules[0].channels[0]).is_err()
        );
        coupler.modules[0].channels[0].direction = crate::io_mapping::Direction::Input;
        coupler.modules[0].channels[0].function = 2;
        let PreparedChannel::Create(creation) =
            prepare_channel(&None, &coupler, &source, 3, &coupler.modules[0].channels[0]).unwrap()
        else {
            panic!("expected input creation")
        };
        assert_eq!(creation.connection.fc, 2);
        assert_eq!(creation.connection.address, Some(0));
        coupler.modules[0].channels[1].direction = crate::io_mapping::Direction::Input;
        coupler.modules[0].channels[1].function = 2;
        coupler.modules[0].channels[1].address = 0;
        assert!(
            prepare_channel(&None, &coupler, &source, 3, &coupler.modules[0].channels[0]).is_err()
        );
    }
    #[test]
    fn channel_shortcut_opens_same_modal_on_following_frame_without_applying() {
        let (config, coupler, source) = fixture();
        let coupler = with_output_channels(coupler);
        let mut current = config.clone();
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
            let output = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400., 1000.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        current.show_connections(ui, &coupler, &source, "");
                        if frame == 0 {
                            open_channel(
                                ui,
                                &Some(current.clone()),
                                &coupler,
                                &source,
                                3,
                                &coupler.modules[0].channels[0],
                            )
                            .unwrap();
                        }
                    });
                },
            );
            text.clear();
            for shape in output.shapes {
                extract(&shape.shape, &mut text);
            }
        }
        assert!(text.contains("Edit PLC / Modbus connections"));
        assert!(text.contains("Apply to project"));
        assert_eq!(current, config);
    }
    #[test]
    fn unchanged_editor_preserves_exact_configuration_and_grouping() {
        let (config, coupler, source) = fixture();
        let editor = Editor::new(&config, &coupler, &source).unwrap();
        assert_eq!(
            editor.candidate(&config, &coupler, &source).unwrap(),
            config
        );
        assert_eq!(config.devices().unwrap()[0].config.io_points[0].len, 2);
    }
    #[test]
    fn edits_preserve_intervals_merge_consecutive_and_split_nonconsecutive_points() {
        let (config, coupler, source) = fixture();
        let mut editor = Editor::new(&config, &coupler, &source).unwrap();
        editor.rows[0].address = 4;
        editor.rows[1].address = 5;
        editor.rows[0].plc = "%QX0.2".into();
        editor.rows[1].plc = "%QX0.3".into();
        let result = editor.candidate(&config, &coupler, &source).unwrap();
        let devices = result.devices().unwrap();
        let points = &devices[0].config.io_points;
        assert_eq!(points.len(), 1);
        assert_eq!(points[0].len, 2);
        assert_eq!(offset(&points[0]), 4);
        assert_eq!(points[0].cycle_time_ms, 100);
        assert_eq!(points[0].fc, 15);
        assert_eq!(points[0].error_handling, "keep-last-value");
        editor.rows[1].address = 7;
        let result = editor.candidate(&config, &coupler, &source).unwrap();
        assert_eq!(result.devices().unwrap()[0].config.io_points.len(), 2);
        assert_eq!(offset(&config.devices().unwrap()[0].config.io_points[0]), 0);
    }
    #[test]
    fn aliases_missing_bindings_and_stale_context_block_apply() {
        let (config, coupler, source) = fixture();
        let mut editor = Editor::new(&config, &coupler, &source).unwrap();
        editor.rows[1].address = 0;
        assert!(editor.candidate(&config, &coupler, &source).is_err());
        editor.rows[1].address = 1;
        editor.rows[1].plc = "%QX0.0".into();
        assert!(editor.candidate(&config, &coupler, &source).is_err());
        editor.rows[1].plc = "%QX1.0".into();
        assert!(editor.candidate(&config, &coupler, &source).is_err());
        editor.rows[1].plc = "%QX0.1".into();
        assert!(editor
            .candidate(&config, &coupler, &format!("{source} "))
            .is_err());
        let mut changed = coupler.clone();
        changed.unit = 2;
        assert!(editor.candidate(&config, &changed, &source).is_err());
        let mut disabled = config.clone();
        disabled.enabled = false;
        assert!(editor.candidate(&disabled, &coupler, &source).is_err());
    }
    #[test]
    fn channel_choices_respect_functions_and_wago_output_alias_only() {
        let (_, mut coupler, _) = fixture();
        let mut channel = crate::io_mapping::Channel::new(1);
        channel.direction = crate::io_mapping::Direction::Output;
        channel.function = 1;
        channel.address = 513;
        coupler.modules.push(crate::io_topology::Module { submodule: String::new(), parameters: Vec::new(),
            slot: 3,
            model: "750-508".into(),
            version: "test".into(),
            source_hash: "a".repeat(64),
            channels: vec![channel],
        });
        assert_eq!(channels(&coupler, 15)[0].0, 1);
        assert_eq!(channels(&coupler, 1)[0].0, 513);
        assert!(channels(&coupler, 2).is_empty());
        coupler.definition = "generic".into();
        assert!(channels(&coupler, 15).is_empty());
        assert_eq!(
            declarations("(* Fake AT %QX0.0:BOOL; *) VAR Real AT %QX0.1:BOOL; END_VAR").len(),
            1
        );
    }
    #[test]
    fn modal_renders_existing_variables_and_channels_without_applying() {
        let (mut config, coupler, source) = fixture();
        let before = config.clone();
        let ctx = egui::Context::default();
        let mut texts = String::new();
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
            let output = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400., 900.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        show(ui, &mut config, &coupler, &source, frame == 0)
                    });
                },
            );
            texts.clear();
            for shape in output.shapes {
                extract(&shape.shape, &mut texts);
            }
        }
        assert!(texts.contains("Apply to project"));
        assert!(texts.contains("A · %QX0.0"));
        assert!(texts.contains("Write FC15"));
        assert_eq!(config, before);
    }
}
#[derive(Clone)]
struct Creation {
    original: Option<Config>,
    source: String,
    coupler: crate::io_topology::Coupler,
    connection: NewConnection,
}
impl Creation {
    fn config(
        &self,
        current: &Option<Config>,
        coupler: &crate::io_topology::Coupler,
        source: &str,
    ) -> Result<Config, String> {
        if current != &self.original || coupler != &self.coupler || source != self.source {
            return Err(
                "Source, coupler or runtime configuration changed. Close and reopen setup.".into(),
            );
        }
        let endpoint: std::net::SocketAddr = coupler
            .endpoint
            .parse()
            .map_err(|_| "Set a numeric IP address and port in Device setup first")?;
        if endpoint.port() == 0 {
            return Err("A nonzero Modbus port is required".into());
        }
        let connection = &self.connection;
        let location = connection
            .plc
            .clone()
            .ok_or("Select an existing AT-located BOOL variable")?;
        let address = connection.address.ok_or("Select a configured channel")?;
        if !channels(coupler, connection.fc)
            .iter()
            .any(|(key, _)| *key == address)
        {
            return Err("Selected channel is unavailable for this exchange".into());
        }
        let mut devices = match current {
            Some(config) => {
                config.validate()?;
                config.devices()?
            }
            None => Vec::new(),
        };
        if devices.iter().any(|device| device.config.matches(coupler)) {
            return Err("This Modbus peer already exists; use Edit connections instead".into());
        }
        let mut name = coupler.name.clone();
        let mut suffix = 2;
        while devices.iter().any(|device| device.name == name) {
            name = format!("{}_{}", coupler.name, suffix);
            suffix += 1;
        }
        let device = Device {
            name,
            protocol: "MODBUS".into(),
            config: Settings {
                kind: "SLAVE".into(),
                transport: "tcp".into(),
                host: endpoint.ip().to_string(),
                port: endpoint.port(),
                timeout_ms: 500,
                slave_id: coupler.unit,
                io_points: vec![Point {
                    fc: connection.fc,
                    offset: address.to_string(),
                    iec_location: location,
                    len: 1,
                    cycle_time_ms: connection.interval,
                    error_handling: "keep-last-value".into(),
                }],
            },
        };
        devices.push(device);
        let mut config = Config {
            enabled: true,
            json: serde_json::to_string_pretty(&devices).map_err(|e| e.to_string())?,
        };
        config.validate_source(source)?;
        config.enabled = current.as_ref().is_some_and(|config| config.enabled);
        Ok(config)
    }
}
pub(super) fn show_create(
    ui: &mut egui::Ui,
    config: &mut Option<Config>,
    coupler: &crate::io_topology::Coupler,
    source: &str,
) {
    let id = ui.make_persistent_id(("create-runtime-io", coupler.id));
    ui.scope(|ui| {
        ui.strong(crate::i18n::tr("PLC / Modbus connections"));
        ui.weak(crate::i18n::tr("No runtime exchange configured for this coupler. Create a connection for this coupler using an existing AT-located BOOL and a configured channel."));
        if ui.button(crate::i18n::tr("Create Modbus connection…")).clicked() {
            ui.data_mut(|data|data.insert_temp(id,Creation {original:config.clone(),source:source.into(),coupler:coupler.clone(),connection:NewConnection {fc:15,plc:None,address:None,interval:100}}));
        }
    });
    let Some(mut creation) = ui.data_mut(|data| data.get_temp::<Creation>(id)) else {
        return;
    };
    let mut close = false;
    let response=egui::Modal::new(id.with("modal")).show(ui.ctx(),|ui| {
        ui.set_width(670.);ui.heading(crate::i18n::tr("Create Modbus connection"));
        ui.label(crate::i18n::format("{} · {} · Unit {}", &[&coupler.name, &coupler.endpoint, &coupler.unit.to_string()]));
        ui.weak(crate::i18n::tr(if creation.original.as_ref().is_some_and(|config|config.enabled) {"The existing setup is enabled. This connection will join it in the next build/upload; existing devices and connections are retained."} else {"The setup remains disabled. Enable it under Device setup > Runtime I/O in builds when ready to build/upload."}));
        let connection=&mut creation.connection;
        let before=connection.fc;
        egui::ComboBox::from_id_salt(id.with("exchange")).selected_text(match connection.fc {1=>"Read coils / output feedback · FC01",2=>"Read digital inputs · FC02",_=>"Write outputs · FC15"}).show_ui(ui,|ui| {
            ui.selectable_value(&mut connection.fc,15,"Write outputs · FC15");ui.selectable_value(&mut connection.fc,1,crate::i18n::tr("Read coils / output feedback · FC01"));ui.selectable_value(&mut connection.fc,2,crate::i18n::tr("Read digital inputs · FC02"));
        });
        if before!=connection.fc {connection.plc=None;connection.address=None;}
        ui.label(crate::i18n::tr("ST variable / PLC address"));
        let area=if connection.fc==15 {'Q'} else {'I'};
        let used=used_locations(creation.original.as_ref());
        let choices:Vec<_>=declarations(source).into_iter().filter(|(key,_)|location(key).is_ok_and(|(a,_)|a==area) && !used.contains(key)).map(|(key,label)|(Some(key),label)).collect();
        picker(ui,id.with("variable"),&mut connection.plc,&choices,"Select ST variable…".into());
        if choices.is_empty() {ui.weak(crate::i18n::tr("No unused located BOOL in this direction. Declare another BOOL with an unused AT address in ST."));}
        ui.label(crate::i18n::tr("Configured module / channel"));
        let choices:Vec<_>=channels(coupler,connection.fc).into_iter().map(|(key,label)|(Some(key),label)).collect();
        picker(ui,id.with("channel"),&mut connection.address,&choices,"Select module / channel…".into());
        if choices.is_empty() {ui.weak(crate::i18n::tr("No compatible channels. Configure the module's channel read addresses first."));}
        ui.horizontal(|ui| {ui.label(crate::i18n::tr("Interval"));ui.add(egui::DragValue::new(&mut connection.interval).range(10..=60000).suffix(" ms"));ui.weak(crate::i18n::tr("Timeout: 500 ms · Error: keep last value"));});
        ui.weak(crate::i18n::tr("Channel drafts are not physical verification. Creating this setup does not contact the coupler or change the running PLC."));
        let candidate=creation.config(config,coupler,source);
        if let Err(error)=&candidate {ui.label(error);}
        ui.horizontal(|ui| {
            if ui.add_enabled(candidate.is_ok(),egui::Button::new(crate::i18n::tr("Create in project"))).clicked() {if let Ok(value)=candidate {*config=Some(value);close=true;}}
            if ui.button(crate::i18n::tr("Cancel")).clicked() {close=true;}
        });
    });
    if close || response.should_close() {
        ui.data_mut(|data| data.remove::<Creation>(id));
    } else {
        ui.data_mut(|data| data.insert_temp(id, creation));
    }
}
enum PreparedChannel {
    Edit(Editor),
    Create(Creation),
}
fn prepare_channel(
    config: &Option<Config>,
    coupler: &crate::io_topology::Coupler,
    source: &str,
    slot: u16,
    channel: &crate::io_mapping::Channel,
) -> Result<PreparedChannel, String> {
    let current = coupler
        .modules
        .iter()
        .find(|m| m.slot == slot)
        .and_then(|m| m.channels.iter().find(|ch| ch.id == channel.id))
        .ok_or("Channel no longer exists")?;
    let mut current = current.clone();
    current.target = None;
    let mut requested = channel.clone();
    requested.target = None;
    if current != requested {
        return Err("Channel definition changed; try again".into());
    }
    if channel.datatype != crate::io_mapping::DataType::Bool
        || channel.bit.is_some()
        || !matches!(channel.function, 1 | 2)
    {
        return Err("Runtime shortcut supports BOOL coils and digital inputs".into());
    }
    if let Some(config) = config {
        config.validate()?;
        if config.devices()?.iter().any(|d| d.config.matches(coupler)) {
            let mut editor = Editor::new(config, coupler, source)?;
            let connected = config.connections(coupler, source)?.iter().any(|row| {
                row.channels
                    .iter()
                    .any(|(s, id, _)| *s == slot && *id == channel.id)
            });
            if !connected {
                editor.additions.push(channel_preset(coupler, channel)?);
            }
            return Ok(PreparedChannel::Edit(editor));
        }
    }
    Ok(PreparedChannel::Create(Creation {
        original: config.clone(),
        source: source.into(),
        coupler: coupler.clone(),
        connection: channel_preset(coupler, channel)?,
    }))
}
fn channel_preset(
    coupler: &crate::io_topology::Coupler,
    channel: &crate::io_mapping::Channel,
) -> Result<NewConnection, String> {
    let writing = channel.direction == crate::io_mapping::Direction::Output
        && coupler.definition == "org.procerion.wago-750-362";
    if writing && (channel.function != 1 || !(512..1024).contains(&channel.address)) {
        return Err("Set this WAGO output's FC01 feedback address (512..1023) in Details before connecting it to runtime".into());
    }
    let fc = if writing { 15 } else { channel.function };
    let address = if writing {
        u32::from(channel.address) - 512
    } else {
        u32::from(channel.address)
    };
    if channels(coupler, fc)
        .iter()
        .filter(|(candidate, _)| *candidate == address)
        .count()
        > 1
    {
        return Err("This address matches multiple configured channels. Set unique channel addresses in Details before using the shortcut.".into());
    }
    Ok(NewConnection {
        fc,
        plc: None,
        address: Some(if writing {
            u32::from(channel.address) - 512
        } else {
            u32::from(channel.address)
        }),
        interval: 100,
    })
}
pub(super) fn open_channel(
    ui: &mut egui::Ui,
    config: &Option<Config>,
    coupler: &crate::io_topology::Coupler,
    source: &str,
    slot: u16,
    channel: &crate::io_mapping::Channel,
) -> Result<(), String> {
    match prepare_channel(config, coupler, source, slot, channel)? {
        PreparedChannel::Edit(editor) => {
            let id = ui.make_persistent_id(("runtime-connection-editor", coupler.id));
            ui.data_mut(|data| data.insert_temp(id, editor));
        }
        PreparedChannel::Create(creation) => {
            let id = ui.make_persistent_id(("create-runtime-io", coupler.id));
            ui.data_mut(|data| data.insert_temp(id, creation));
        }
    }
    ui.ctx().request_repaint();
    Ok(())
}
