//! The I/O addresses of the report (schema 8): every channel of every station in the device
//! view, with the fixed address Studio computes for it and the program variable declared on
//! that address, the same way the device view shows them.
use super::*;
use crate::device_view::{self, Item};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(super) struct IoRow {
    pub controller_id: u64,
    pub controller: String,
    /// "PLC" for the controller's own modules, else the coupler's or field device's name.
    pub station: String,
    pub product: String,
    pub endpoint: String,
    /// 0 for rows of a digital area or a field device's points.
    pub slot: u16,
    pub module: String,
    pub channel: String,
    pub direction: &'static str,
    pub address: String,
    pub iec_type: String,
    pub variable: String,
    pub variable_type: String,
    /// The object that declares the variable: Main or a GVL or program of the controller.
    pub declared_in: String,
}

/// Every variable on a fixed address in the controller's Main and its objects:
/// ADDRESS → (name, type, object).
fn declared(studio: &Studio, device: u64) -> HashMap<String, (String, String, String)> {
    let mut found: HashMap<String, (String, String, String)> = HashMap::new();
    for object in studio.objects.iter().filter(|o| o.owner == Some(device)) {
        let text = match object.language {
            objects::Language::St => object.source.as_str(),
            _ => object.declarations.as_str(),
        };
        for (address, (name, iec_type)) in device_view::declared_addresses(text) {
            found
                .entry(address)
                .or_insert((name, iec_type, object.name.clone()));
        }
    }
    // Main last, so a variable in Main wins as it does in the device view.
    for (address, (name, iec_type)) in
        device_view::declared_addresses(studio.main_source(Some(device)))
    {
        found.insert(address, (name, iec_type, "Main".into()));
    }
    found
}

/// The rows of one station.
#[allow(clippy::too_many_arguments)]
fn push(
    rows: &mut Vec<IoRow>,
    device: &crate::add_device::ProjectDevice,
    station: &str,
    product: &str,
    endpoint: &str,
    items: Vec<Item>,
    declared: &HashMap<String, (String, String, String)>,
) {
    for item in items {
        let address = item.address.clone().unwrap_or_default();
        let (variable, variable_type, declared_in) = declared
            .get(&address.to_ascii_uppercase())
            .cloned()
            .unwrap_or_default();
        rows.push(IoRow {
            controller_id: device.id,
            controller: device.name.clone(),
            station: station.into(),
            product: product.into(),
            endpoint: endpoint.into(),
            slot: item.slot,
            module: item.model.clone(),
            channel: item.channel.clone(),
            direction: match item.direction {
                crate::io_addresses::Direction::Input => "input",
                crate::io_addresses::Direction::Output => "output",
            },
            address,
            iec_type: item
                .types
                .first()
                .map(|t| t.label().to_owned())
                .unwrap_or_default(),
            variable,
            variable_type,
            declared_in,
        });
    }
}

/// The I/O rows of every controller, station by station: the controller's own modules first,
/// then its couplers and field devices in the order of the project.
pub(super) fn rows(studio: &Studio) -> Vec<IoRow> {
    let mut rows = Vec::new();
    for device in &studio.instances {
        let declared = declared(studio, device.id);
        if let Some(rack) = &device.local_io {
            let (_, items) =
                device_view::items_at_packed(None, &rack.modules, &rack.overrides(), 0, 0);
            push(&mut rows, device, "PLC", &rack.head, "", items, &declared);
        }
        for coupler in &device.remote_io {
            let (input, output) = (coupler.input_offset, coupler.output_offset);
            let items = if coupler.is_eip() {
                crate::eip_view::items(coupler, input, output)
            } else if let Some(points) = crate::field_points::points(coupler) {
                let (laid, _) = crate::field_points::layout(&points);
                crate::field_points::items(&laid, &coupler.product(), input, output)
            } else {
                let overrides = studio
                    .device_view
                    .overrides
                    .get(&(device.id, coupler.id))
                    .cloned()
                    .unwrap_or_default();
                let packing = device_view::packing(Some(coupler));
                device_view::items_at_packed(
                    packing.as_deref(),
                    &coupler.modules,
                    &overrides,
                    input,
                    output,
                )
                .1
            };
            push(
                &mut rows,
                device,
                &coupler.name,
                &coupler.product(),
                &coupler.endpoint,
                items,
                &declared,
            );
        }
    }
    rows
}

/// One CSV row per channel, semicolon-separated UTF-8 with a BOM, as the mapping CSV.
pub(super) fn csv(rows: &[IoRow], header: &[(&str, String)]) -> String {
    let mut csv = String::from("\u{feff}");
    let mut names: Vec<String> = header.iter().map(|(name, _)| (*name).to_owned()).collect();
    names.extend(
        [
            "controller_id",
            "controller",
            "station",
            "product",
            "endpoint",
            "slot",
            "module",
            "channel",
            "direction",
            "address",
            "iec_type",
            "variable",
            "variable_type",
            "declared_in",
        ]
        .map(str::to_owned),
    );
    super::csv_row(&mut csv, &names);
    for row in rows {
        let mut values: Vec<String> = header.iter().map(|(_, value)| value.clone()).collect();
        values.extend([
            row.controller_id.to_string(),
            row.controller.clone(),
            row.station.clone(),
            row.product.clone(),
            row.endpoint.clone(),
            row.slot.to_string(),
            row.module.clone(),
            row.channel.clone(),
            row.direction.to_owned(),
            row.address.clone(),
            row.iec_type.clone(),
            row.variable.clone(),
            row.variable_type.clone(),
            row.declared_in.clone(),
        ]);
        super::csv_row(&mut csv, &values);
    }
    csv
}

/// The HTML section: one table per station.
pub(super) fn html(rows: &[IoRow], html: &mut String) {
    html.push_str("<h2 id=\"io-addresses\">I/O addresses</h2><p>Every channel of the device view with the fixed address Studio computes from the module list and the station's address area, and the program variable declared on that address in Main or an object of the controller. Configured project data; the modules on site are not read for this report.</p>");
    if rows.is_empty() {
        html.push_str("<p>No I/O stations configured.</p>");
        return;
    }
    let mut start = 0;
    while start < rows.len() {
        let first = &rows[start];
        let end = rows[start..]
            .iter()
            .position(|r| r.controller_id != first.controller_id || r.station != first.station)
            .map_or(rows.len(), |n| start + n);
        html.push_str("<h3>");
        let mut title = format!(
            "{} · {} · {}",
            first.controller, first.station, first.product
        );
        if !first.endpoint.is_empty() {
            title.push_str(" · ");
            title.push_str(&first.endpoint);
        }
        html.push_str(&super::escape(&title));
        html.push_str("</h3>");
        let mapped = rows[start..end]
            .iter()
            .filter(|r| !r.variable.is_empty())
            .count();
        html.push_str(&format!(
            "<p>{} rows, {} with a program variable.</p>",
            end - start,
            mapped
        ));
        super::table_start(
            html,
            &[
                "Slot / module",
                "Channel",
                "Address / type",
                "Variable / declared in",
            ],
        );
        for row in &rows[start..end] {
            super::cells(
                html,
                &[
                    if row.slot == 0 {
                        row.module.clone()
                    } else {
                        format!("{} · {}", row.slot, row.module)
                    },
                    format!("{} ({})", row.channel, row.direction),
                    format!("{} · {}", row.address, row.iec_type),
                    if row.variable.is_empty() {
                        "—".into()
                    } else {
                        format!(
                            "{} : {} · {}",
                            row.variable, row.variable_type, row.declared_in
                        )
                    },
                ],
            );
        }
        html.push_str("</tbody></table>");
        start = end;
    }
}

/// What a controller's program takes with it to the PLC besides its code: alarms, recipes,
/// the symbol configuration, PLC services, the HMI on the PLC, traces and the black box.
/// Summaries only; the HMI token, passwords and connection settings are never in a report.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub(super) struct PlcSetup {
    pub controller_id: u64,
    pub controller: String,
    pub alarms: Vec<String>,
    pub recipes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbols: Option<String>,
    pub services: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hmi_on_plc: Option<String>,
    pub traces: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub black_box: Option<String>,
}

impl PlcSetup {
    fn is_empty(&self) -> bool {
        self.alarms.is_empty()
            && self.recipes.is_empty()
            && self.symbols.is_none()
            && self.services.is_empty()
            && self.hmi_on_plc.is_none()
            && self.traces.is_empty()
            && self.black_box.is_none()
    }
}

/// The setups of the controllers that have any.
pub(super) fn plc_setups(studio: &Studio) -> Vec<PlcSetup> {
    studio
        .instances
        .iter()
        .map(|device| {
            let runtime = &device.runtime;
            let mut setup = PlcSetup {
                controller_id: device.id,
                controller: device.name.clone(),
                ..Default::default()
            };
            if let Some(alarms) = &runtime.alarms {
                setup.alarms = alarms
                    .alarms
                    .iter()
                    .map(|a| {
                        let mut text = format!("{} · {:?}", a.name, a.severity);
                        if !a.message.is_empty() {
                            text.push_str(" · ");
                            text.push_str(&a.message);
                        }
                        text
                    })
                    .collect();
            }
            setup.recipes = runtime
                .recipes
                .iter()
                .map(|r| {
                    format!(
                        "{} · {} variables, {} recipes{}",
                        r.name,
                        r.variables.len(),
                        r.recipes.len(),
                        if r.on_plc { " · on the PLC" } else { "" }
                    )
                })
                .collect();
            if let Some(symbols) = &runtime.symbols {
                let writable = symbols
                    .symbols
                    .iter()
                    .filter(|s| s.access == crate::symbol_config::Access::ReadWrite)
                    .count();
                setup.symbols = Some(format!(
                    "{} paths, {} of them also writing",
                    symbols.symbols.len(),
                    writable
                ));
            }
            if let Some(services) = &runtime.plc_services {
                if let Some(server) = &services.modbus_server {
                    setup.services.push(format!(
                        "Modbus TCP server on port {}{}",
                        server.port,
                        if server.writable {
                            ", writable"
                        } else {
                            ", read only"
                        }
                    ));
                }
                if let Some(page) = &services.status_page {
                    setup
                        .services
                        .push(format!("Status page on port {}", page.port));
                }
                for line in &services.modbus_rtu {
                    setup.services.push(format!(
                        "Modbus RTU master on {} · {} baud · {} slaves",
                        line.port,
                        line.baud,
                        line.slaves.len()
                    ));
                }
            }
            if let Some(hmi) = &runtime.plc_hmi {
                setup.hmi_on_plc = Some(format!(
                    "Port {}{}",
                    hmi.port,
                    if hmi.writes {
                        ", the HMIs may write"
                    } else {
                        ", read only"
                    }
                ));
            }
            if let Some(opcua) = &runtime.plc_opcua {
                setup.services.push(format!(
                    "OPC UA server on port {}{}{}{}",
                    opcua.port,
                    if opcua.writes {
                        ", operators may write"
                    } else {
                        ", read only"
                    },
                    if opcua.anonymous {
                        ", anonymous readers"
                    } else {
                        ""
                    },
                    if opcua.security_none {
                        ", also without encryption"
                    } else {
                        ""
                    }
                ));
            }
            setup.traces = runtime
                .scope
                .traces
                .iter()
                .map(|t| format!("{} · {} channels", t.name, t.channels.len()))
                .collect();
            if let Some(black_box) = &runtime.scope.black_box {
                setup.black_box = Some(format!(
                    "{} channels{}",
                    black_box.channels.len(),
                    if black_box.on_alarm {
                        ", saved also when an alarm comes"
                    } else {
                        ""
                    }
                ));
            }
            setup
        })
        .filter(|setup| !setup.is_empty())
        .collect()
}

/// The HTML section for the PLC setups.
pub(super) fn plc_html(setups: &[PlcSetup], html: &mut String) {
    html.push_str("<h2 id=\"plc-setup\">Configuration on the PLC</h2><p>What each controller's program package takes with it besides its code. Summaries of the project; the HMI token, passwords and connection settings are not part of a report.</p>");
    if setups.is_empty() {
        html.push_str("<p>No alarms, recipes, symbol configuration, PLC services, HMI on the PLC, traces or black box configured.</p>");
        return;
    }
    for setup in setups {
        html.push_str("<h3>");
        html.push_str(&super::escape(&setup.controller));
        html.push_str("</h3><table><tbody>");
        let list = |items: &[String]| {
            if items.is_empty() {
                "—".to_owned()
            } else {
                items.join("\n")
            }
        };
        super::row(html, "Alarms", &list(&setup.alarms));
        super::row(html, "Recipes", &list(&setup.recipes));
        super::row(
            html,
            "Symbol configuration",
            setup.symbols.as_deref().unwrap_or("—"),
        );
        super::row(html, "PLC services", &list(&setup.services));
        super::row(
            html,
            "HMI on the PLC",
            setup.hmi_on_plc.as_deref().unwrap_or("—"),
        );
        super::row(html, "Traces", &list(&setup.traces));
        super::row(html, "Black box", setup.black_box.as_deref().unwrap_or("—"));
        html.push_str("</tbody></table>");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn studio_with_a_device() -> Studio {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut studio = Studio::new();
        studio.runtimes = RuntimeCatalog::discover(&root.join("packages"));
        let template = crate::project_templates::Template::load(
            &root.join("crates/studio/tests/fixtures/modbus-source/template.toml"),
        )
        .unwrap();
        let prepared = template
            .prepare(
                &crate::project_templates::Choices::defaults(&template.manifest),
                &studio.runtimes.models(),
            )
            .unwrap();
        studio.apply_project_template(prepared);
        studio
    }

    #[test]
    fn the_report_lists_every_channel_with_its_address_and_variable() {
        let mut studio = studio_with_a_device();
        let id = studio.instances[0].id;
        studio.instances[0].local_io = Some(crate::device_view::LocalRack {
            head: "750-8212".into(),
            modules: vec![
                device_view::module(1, "750-430"),
                device_view::module(2, "750-530"),
            ],
            sizes: Vec::new(),
        });
        let mut coupler = crate::io_topology::Coupler::wago(1);
        coupler.name = "Hall".into();
        coupler.endpoint = "192.168.10.225:502".into();
        coupler.modules = vec![device_view::module(1, "750-430")];
        coupler.input_offset = 1000;
        coupler.output_offset = 1000;
        studio.instances[0].remote_io = vec![coupler];
        let mut gvl = objects::Object::new(
            Some(id),
            "Io".into(),
            objects::Kind::Gvl,
            objects::Language::St,
            "BOOL",
        );
        gvl.source = "VAR_GLOBAL\n    Start AT %IX0.0 : BOOL; (* button *)\n    Lamp AT %QX0.1 : BOOL;\n    Far AT %IX1000.2 : BOOL;\nEND_VAR\n".into();
        studio.objects.push(gvl);
        let mut alarms = crate::alarm_config::Settings::default();
        let mut alarm = crate::alarm_config::Alarm::new("Hot");
        alarm.message = "Too hot".into();
        alarms.alarms.push(alarm);
        studio.instances[0].runtime.alarms = Some(alarms);
        studio.instances[0].runtime.plc_hmi = Some(crate::plc_hmi::Settings {
            port: 8790,
            writes: true,
        });

        let rows = rows(&studio);
        let plc: Vec<_> = rows.iter().filter(|r| r.station == "PLC").collect();
        // Eight channels per module and the digital areas byte by byte.
        assert_eq!(plc.len(), 18, "{rows:#?}");
        assert_eq!(
            plc.iter()
                .find(|r| r.channel == "DI byte 0")
                .unwrap()
                .address,
            "%IB0"
        );
        let start = plc.iter().find(|r| r.address == "%IX0.0").unwrap();
        assert_eq!(
            (start.slot, start.module.as_str(), start.direction),
            (1, "750-430", "input")
        );
        assert_eq!(
            (
                start.variable.as_str(),
                start.variable_type.as_str(),
                start.declared_in.as_str()
            ),
            ("Start", "BOOL", "Io")
        );
        let lamp = plc.iter().find(|r| r.address == "%QX0.1").unwrap();
        assert_eq!((lamp.variable.as_str(), lamp.direction), ("Lamp", "output"));
        let hall: Vec<_> = rows.iter().filter(|r| r.station == "Hall").collect();
        assert_eq!(hall.len(), 9);
        assert!(hall.iter().all(|r| r.endpoint == "192.168.10.225:502"
            && (r.address.starts_with("%IX1000.") || r.address == "%IB1000")));
        assert_eq!(
            hall.iter()
                .find(|r| r.address == "%IX1000.2")
                .unwrap()
                .variable,
            "Far"
        );

        let snapshot = Snapshot::capture(&studio).unwrap();
        let html = snapshot.html();
        assert!(html.contains("<h2 id=\"io-addresses\">I/O addresses</h2>"));
        assert!(html.contains("href=\"#io-addresses\"") && html.contains("href=\"#plc-setup\""));
        assert!(html.contains("%IX0.0 · BOOL") && html.contains("Start : BOOL · Io"));
        assert!(html.contains("18 rows, 2 with a program variable."));
        assert!(html.contains("Hot · High · Too hot"));
        assert!(html.contains("Port 8790, the HMIs may write"));
        let csv = snapshot.io_csv();
        assert!(csv.starts_with("\u{feff}\"report_schema\";\"generated_utc\";\"snapshot_sha256\";"));
        assert_eq!(csv.lines().count(), 1 + 18 + 9);
        assert!(
            csv.contains("\"PLC\";\"750-8212\";\"\";\"1\";\"750-430\";"),
            "{csv}"
        );
        let json = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(json["report_schema"], 8);
        assert_eq!(json["io_addresses"].as_array().unwrap().len(), 27);
        assert_eq!(json["plc_setup"][0]["alarms"][0], "Hot · High · Too hot");
        assert!(json.get("git").is_none());
    }

    #[test]
    fn a_project_without_io_says_so() {
        let snapshot = Snapshot::capture(&Studio::new()).unwrap();
        let html = snapshot.html();
        assert!(html.contains("No I/O stations configured."));
        assert!(html.contains("No alarms, recipes, symbol configuration"));
        assert!(html.contains("Not in a Git working tree"));
    }

    #[test]
    fn the_git_commit_of_the_project_file_is_named() {
        let folder =
            std::env::temp_dir().join(format!("procerion-report-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("plant.procerion");
        std::fs::write(&file, "a").unwrap();
        let git = |args: &[&str]| {
            let mut command = std::process::Command::new("git");
            command
                .arg("-C")
                .arg(&folder)
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args);
            assert!(command.output().unwrap().status.success(), "{args:?}");
        };
        git(&["init", "-q", "-b", "main"]);
        assert_eq!(crate::project_git::report_head(&file), None);
        git(&["add", "plant.procerion"]);
        git(&["commit", "-q", "-m", "first"]);
        let head = crate::project_git::report_head(&file).unwrap();
        assert_eq!(head.commit.len(), 40);
        assert_eq!((head.branch.as_str(), head.file_changed), ("main", false));
        std::fs::write(&file, "b").unwrap();
        assert!(crate::project_git::report_head(&file).unwrap().file_changed);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
