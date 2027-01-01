//! An EtherNet/IP adapter in the device view (F3, Studio 0.999.235): its address, the class 1
//! connection the runtime opens to it (assembly instances and sizes, packet interval, timeout,
//! run/idle headers, electronic key) and a ListIdentity through the runtime that finds the
//! adapters on the PLC's network. The input assembly becomes the row `In`, the output assembly
//! the row `Out` (ARRAY OF BYTE at the device's offsets), as the runtime puts them in the image
//! (runtime v0.57.0).
use crate::device_view::{Item, MapType, Station};
use crate::i18n::tr;
use crate::io_addresses::Direction;
use crate::io_topology::{Coupler, EipKey, EipSettings};
use eframe::egui;

/// The largest assembly a Forward_Open carries (the runtime makes no Large_Forward_Open yet).
pub const MAX_ASSEMBLY: u16 = 505;
/// The connection priorities, as `fieldbus.json` names them.
pub const PRIORITIES: [&str; 4] = ["low", "high", "scheduled", "urgent"];

/// The runtime's own checks (`eip::Communication::parse`), so a build stops in Studio.
pub fn check_settings(settings: &EipSettings) -> Result<(), String> {
    if !(1..=10_000).contains(&settings.rpi_ms) {
        return Err(tr("RPI må være 1–10000 ms").to_owned());
    }
    if settings.multiplier > 7 {
        return Err(tr("Tidsavbruddsfaktoren må være 0–7").to_owned());
    }
    if settings.input_size > MAX_ASSEMBLY || settings.output_size > MAX_ASSEMBLY {
        return Err(crate::i18n::format(
            "En assembly kan ha høyst {} byte (runtimen lager ikke Large_Forward_Open ennå)",
            &[&MAX_ASSEMBLY.to_string()],
        ));
    }
    if settings.input_size == 0 {
        return Err(tr("Inngangsassemblyen har ingen byte. Skriv størrelsen fra enhetens manual eller EDS-fil.").to_owned());
    }
    for instance in [
        settings.input_instance,
        settings.output_instance,
        settings.config_instance,
    ] {
        if instance > 0xFFFF {
            return Err(tr("En assembly-instans er 0–65535").to_owned());
        }
    }
    let data = settings.config_data.trim();
    if !data.len().is_multiple_of(2)
        || data.len() > 800
        || !data.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(tr("Konfigurasjonsdata er hele byte i heksadesimal, høyst 400").to_owned());
    }
    if !PRIORITIES.contains(&settings.priority.as_str()) {
        return Err(tr("Ukjent prioritet").to_owned());
    }
    Ok(())
}

/// `communication` for `fieldbus.json` (runtime v0.57.0 `eip::Communication`).
pub fn communication(settings: &EipSettings) -> serde_json::Value {
    let mut value = serde_json::json!({
        "rpi_ms": settings.rpi_ms,
        "input": {"instance": settings.input_instance, "size": settings.input_size},
        "output": {"instance": settings.output_instance, "size": settings.output_size},
        "config": {"instance": settings.config_instance, "data": settings.config_data.trim()},
        "run_idle_output": settings.run_idle_output,
        "run_idle_input": settings.run_idle_input,
        "multiplier": settings.multiplier,
        "priority": settings.priority,
    });
    if let Some(key) = settings.key {
        value["key"] = serde_json::json!({
            "vendor_id": key.vendor_id,
            "device_type": key.device_type,
            "product_code": key.product_code,
            "major": key.major,
            "minor": key.minor,
            "compatible": key.compatible,
        });
    }
    value
}

/// Whether a catalog entry is an EtherNet/IP adapter Studio can add: a port on `ethernet-ip`
/// as adapter and `[communication.ethernetip]` (F3 step 3).
pub fn is_catalog_adapter(entry: &crate::device_catalog::Entry) -> bool {
    entry
        .ports
        .iter()
        .any(|p| p.bus == "ethernet-ip" && p.role == "adapter")
        && entry.communication.contains_key("ethernetip")
}

/// A number in a catalog table: an integer or a text "0x…"/decimal.
fn catalog_number(value: &serde_json::Value) -> Option<u64> {
    match value {
        serde_json::Value::Number(n) => n.as_u64(),
        serde_json::Value::String(s) => match s
            .trim()
            .strip_prefix("0x")
            .or_else(|| s.trim().strip_prefix("0X"))
        {
            Some(hex) => u64::from_str_radix(hex, 16).ok(),
            None => s.trim().parse().ok(),
        },
        _ => None,
    }
}

/// The connection a catalog device describes: `[communication.ethernetip]` (missing keys as in
/// the runtime) and `[identity.ethernetip]` as the electronic key, any revision.
pub fn from_catalog(entry: &crate::device_catalog::Entry) -> EipSettings {
    let mut settings = EipSettings::default();
    if let Some(table) = entry.communication.get("ethernetip") {
        let number = |value: &serde_json::Value| catalog_number(value);
        if let Some(v) = number(&table["rpi_ms"]).and_then(|v| u32::try_from(v).ok()) {
            settings.rpi_ms = v;
        }
        for (key, instance, size) in [
            (
                "input",
                &mut settings.input_instance,
                &mut settings.input_size,
            ),
            (
                "output",
                &mut settings.output_instance,
                &mut settings.output_size,
            ),
        ] {
            if let Some(v) = number(&table[key]["instance"]).and_then(|v| u32::try_from(v).ok()) {
                *instance = v;
            }
            if let Some(v) = number(&table[key]["size"]).and_then(|v| u16::try_from(v).ok()) {
                *size = v;
            }
        }
        if let Some(v) = number(&table["config"]["instance"]).and_then(|v| u32::try_from(v).ok()) {
            settings.config_instance = v;
        }
        if let Some(data) = table["config"]["data"].as_str() {
            settings.config_data = data.trim().to_owned();
        }
        if let Some(v) = table["run_idle_output"].as_bool() {
            settings.run_idle_output = v;
        }
        if let Some(v) = table["run_idle_input"].as_bool() {
            settings.run_idle_input = v;
        }
        if let Some(v) = number(&table["multiplier"]).and_then(|v| u8::try_from(v).ok()) {
            settings.multiplier = v;
        }
        if let Some(v) = table["priority"].as_str() {
            settings.priority = v.to_owned();
        }
    }
    settings.key = entry.identity.get("ethernetip").and_then(|identity| {
        let number = |key: &str| {
            identity
                .get(key)
                .and_then(catalog_number)
                .and_then(|v| u16::try_from(v).ok())
        };
        // Revision 0: the adapter does not check it (the catalog describes the product).
        Some(EipKey {
            vendor_id: number("vendor_id")?,
            device_type: number("device_type").unwrap_or(0),
            product_code: number("product_code")?,
            major: 0,
            minor: 0,
            compatible: false,
        })
    });
    settings
}

/// The device's connection: the project's settings, else the catalog's, else the defaults.
pub fn settings(coupler: &Coupler) -> EipSettings {
    if let Some(settings) = &coupler.eip {
        return settings.clone();
    }
    coupler
        .description()
        .and_then(|(vendor, article)| {
            crate::device_catalog::active()?
                .device(vendor, article)
                .map(from_catalog)
        })
        .unwrap_or_default()
}

/// Bytes the adapter takes in the input and output area.
pub fn sizes(settings: &EipSettings) -> (usize, usize) {
    (settings.input_size as usize, settings.output_size as usize)
}

/// The rows of the device view: the input assembly as `In`, the output assembly as `Out`.
pub fn items(coupler: &Coupler, input_offset: u32, output_offset: u32) -> Vec<Item> {
    let settings = settings(coupler);
    let model = coupler.product();
    let mut items = Vec::new();
    for (channel, direction, size, offset, area) in [
        (
            "In",
            Direction::Input,
            settings.input_size,
            input_offset,
            'I',
        ),
        (
            "Out",
            Direction::Output,
            settings.output_size,
            output_offset,
            'Q',
        ),
    ] {
        if size == 0 {
            continue;
        }
        items.push(Item {
            slot: 0,
            model: model.clone(),
            channel: channel.into(),
            direction,
            // Without an address area the runtime cannot exchange with the adapter.
            address: (offset != 0).then(|| format!("%{area}B{offset}")),
            types: vec![MapType::Bytes],
            bytes: size as usize,
            note: None,
        });
    }
    items
}

/// The electronic key of an adapter ListIdentity found (`eip::describe` in the runtime).
pub fn key_from(
    identity: &std::collections::BTreeMap<String, serde_json::Value>,
) -> Option<EipKey> {
    let number = |key: &str| {
        identity
            .get(key)?
            .as_u64()
            .and_then(|v| u16::try_from(v).ok())
    };
    let (major, minor) = identity
        .get("revision")
        .and_then(|r| r.as_str())
        .and_then(|r| r.split_once('.'))
        .map(|(a, b)| (a.parse().unwrap_or(0), b.parse().unwrap_or(0)))
        .unwrap_or((0, 0));
    Some(EipKey {
        vendor_id: number("vendor_id")?,
        device_type: number("device_type")?,
        product_code: number("product_code")?,
        major,
        minor,
        compatible: true,
    })
}

/// The device's connection as a device file for the catalog (procerion-devices, FORMAT.md):
/// `[identity.ethernetip]` from the key and `[communication.ethernetip]`.
pub fn catalog_toml(settings: &EipSettings) -> String {
    let mut text = String::new();
    if !settings.product.is_empty() {
        text.push_str(&format!("# {}\n", settings.product));
    }
    if let Some(key) = settings.key {
        text.push_str(&format!(
            "[identity.ethernetip]\nvendor_id = {}\ndevice_type = {}\nproduct_code = {}\n\n",
            key.vendor_id, key.device_type, key.product_code
        ));
    }
    text.push_str(&format!(
        "[communication.ethernetip]\nrpi_ms = {}\ninput = {{ instance = {}, size = {} }}\noutput = {{ instance = {}, size = {} }}\nconfig = {{ instance = {}, data = \"{}\" }}\nrun_idle_output = {}\nrun_idle_input = {}\nmultiplier = {}\npriority = \"{}\"\n",
        settings.rpi_ms,
        settings.input_instance,
        settings.input_size,
        settings.output_instance,
        settings.output_size,
        settings.config_instance,
        settings.config_data.trim(),
        settings.run_idle_output,
        settings.run_idle_input,
        settings.multiplier,
        settings.priority,
    ));
    text
}

/// Whether a `fieldbus.json` text has an EtherNet/IP connection without a configuration
/// instance (an input-only connection from an EDS file, runtime v0.58.0).
pub fn has_eip_without_config(fieldbus: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(fieldbus).is_ok_and(|value| {
        value["buses"].as_array().is_some_and(|buses| {
            buses
                .iter()
                .filter(|bus| bus["protocol"] == "ethernetip")
                .flat_map(|bus| bus["devices"].as_array().into_iter().flatten())
                .any(|device| device["communication"]["config"]["instance"] == 0)
        })
    })
}

/// Whether a `fieldbus.json` text has an EtherNet/IP adapter (runtime v0.57.0).
pub fn has_eip(fieldbus: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(fieldbus).is_ok_and(|value| {
        value["buses"]
            .as_array()
            .is_some_and(|buses| buses.iter().any(|bus| bus["protocol"] == "ethernetip"))
    })
}

impl crate::Studio {
    /// The EDS import: the file's connections to choose from, and the export to the catalog.
    fn eip_eds_ui(
        &mut self,
        ui: &mut egui::Ui,
        index: usize,
        device: u64,
        coupler: &Coupler,
        settings: &EipSettings,
    ) {
        let id = coupler.id;
        let key = (device, id);
        let mut message: Option<String> = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(tr("Importer EDS-fil …"))
                .on_hover_text(tr("Leser EDS-filen fra produsenten: identiteten og I/O-forbindelsene (Exclusive Owner, Input Only …) med assemblyer, størrelser og konfigurasjon. Du velger forbindelsen, og innstillingene under fylles inn."))
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new().add_filter("EDS", &["eds", "EDS"]).pick_file() {
                    let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    message = Some(
                        match std::fs::read(&path)
                            .map_err(|e| e.to_string())
                            .and_then(|bytes| crate::eds::parse(&crate::eds::decode(bytes)))
                        {
                            Ok(eds) => {
                                let text = crate::i18n::format(
                                    "{}: {} forbindelser i {}. Velg den som skal brukes.",
                                    &[&eds.label(), &eds.connections.len().to_string(), &file],
                                );
                                self.device_view.eip_eds.insert(key, (file, eds));
                                text
                            }
                            Err(error) => crate::i18n::format("EDS-filen kunne ikke leses: {}", &[&error]),
                        },
                    );
                }
            }
            if ui
                .button(tr("Eksporter til enhetskatalogen …"))
                .on_hover_text(tr("Skriver identiteten og forbindelsen som [identity.ethernetip] og [communication.ethernetip] i en enhetsfil for procerion-devices (se FORMAT.md)."))
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("TOML", &["toml"])
                    .set_file_name(format!("{}.toml", coupler.name))
                    .save_file()
                {
                    message = Some(match std::fs::write(&path, catalog_toml(settings)) {
                        Ok(()) => crate::i18n::format("Lagret {}", &[&path.display().to_string()]),
                        Err(error) => error.to_string(),
                    });
                }
            }
        });
        let mut chosen: Option<EipSettings> = None;
        if let Some((file, eds)) = self.device_view.eip_eds.get(&key).cloned() {
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::i18n::format("{} ({})", &[&eds.label(), &file]));
                ui.weak(format!(
                    "{} {} · {} {} · {} {} · {} {}.{}",
                    tr("produsent"),
                    eds.vendor_id,
                    tr("type"),
                    eds.device_type,
                    tr("produkt"),
                    eds.product_code,
                    tr("revisjon"),
                    eds.major,
                    eds.minor
                ));
                ui.checkbox(&mut self.device_view.eip_unkeyed, tr("uten elektronisk nøkkel"))
                    .on_hover_text(tr("Uten nøkkel godtar runtimen enhver adapter på adressen. Med nøkkel (standard) avviser adapteren forbindelsen når den ikke er produktet i filen."));
            });
            let keyed = !self.device_view.eip_unkeyed;
            let size =
                |size: Option<u16>| size.map_or_else(|| "?".to_owned(), |s| format!("{s} B"));
            egui::Grid::new(("eip-eds", device, id)).striped(true).num_columns(6).show(ui, |ui| {
                for heading in [tr("Forbindelse"), tr("Inn"), tr("Ut"), tr("Konfigurasjon"), tr("RPI"), ""] {
                    crate::theme::column(ui, heading);
                }
                ui.end_row();
                for connection in &eds.connections {
                    ui.label(&connection.name);
                    ui.label(format!("{} · {}", connection.input_instance, size(connection.input_size)));
                    ui.label(if connection.output_size == Some(0) {
                        format!("{} · {}", connection.output_instance, tr("heartbeat"))
                    } else {
                        format!("{} · {}", connection.output_instance, size(connection.output_size))
                    });
                    ui.label(if connection.config_instance == 0 {
                        "—".to_owned()
                    } else {
                        format!("{} · {} B", connection.config_instance, connection.config_data.len())
                    });
                    ui.label(connection.rpi_ms.map_or_else(|| "—".to_owned(), |ms| format!("{ms} ms")));
                    if connection.problems.is_empty() {
                        let mut button = ui.button(tr("Bruk"));
                        if connection.input_size.is_none() || connection.output_size.is_none() {
                            button = button.on_hover_text(tr("Filen sier ikke størrelsen (en modulær enhet); skriv den inn etterpå."));
                        }
                        if button.clicked() {
                            chosen = Some(eds.settings(connection, keyed));
                            message = Some(crate::i18n::format("Innstillingene er tatt fra «{}».", &[&connection.name]));
                        }
                    } else {
                        ui.colored_label(crate::theme::warning(), connection.problems.join("; "))
                            .on_hover_text(tr("Runtimen kan ikke åpne denne forbindelsen."));
                    }
                    ui.end_row();
                }
            });
        }
        if let Some(settings) = chosen {
            self.eip_change(index, id, |c| c.eip = Some(settings));
        }
        if let Some(message) = message {
            self.device_view.message = message;
        }
    }

    fn eip_change(&mut self, index: usize, id: u64, change: impl FnOnce(&mut Coupler)) {
        if let Some(c) = self.instances[index]
            .remote_io
            .iter_mut()
            .find(|c| c.id == id)
        {
            change(c);
        }
    }

    /// The adapter's IP address (with :port when not 44818).
    pub(crate) fn eip_address_ui(
        &mut self,
        ui: &mut egui::Ui,
        index: usize,
        id: u64,
        coupler: &Coupler,
    ) {
        ui.label(tr("IP-adresse"));
        let text = self
            .device_view
            .endpoints
            .entry(id)
            .or_insert_with(|| coupler.endpoint.clone());
        let response = ui
            .add(
                crate::theme::field(text)
                    .hint_text(crate::theme::hint("192.168.1.40"))
                    .desired_width(162.0),
            )
            .on_hover_text(tr(
                "Adapterens IP-adresse, med :port når den ikke bruker 44818.",
            ));
        let value = text.trim().to_owned();
        let valid = value.is_empty() || crate::io_topology::valid_bacnet_address(&value);
        if response.changed() && valid {
            self.eip_change(index, id, |c| c.endpoint = value);
        }
        if !valid {
            ui.colored_label(
                crate::theme::warning(),
                tr("En IP-adresse med tall, for eksempel 192.168.1.40"),
            );
        }
        ui.weak(format!(
            "{} · {}",
            coupler.product(),
            coupler.network_name()
        ));
    }

    /// The connection's settings and the ListIdentity through the runtime.
    pub(crate) fn eip_device_ui(
        &mut self,
        ui: &mut egui::Ui,
        index: usize,
        device: u64,
        coupler: &Coupler,
    ) {
        let id = coupler.id;
        let settings = settings(coupler);
        ui.label(crate::i18n::format(
            "{}: én klasse 1-forbindelse. Runtimen åpner den med Forward_Open og utveksler inngangs- og utgangsassemblyen hvert RPI (runtime v0.57.0 eller nyere).",
            &[&coupler.product()],
        ));
        self.eip_eds_ui(ui, index, device, coupler, &settings);
        let mut edited = settings.clone();
        egui::Grid::new(("eip-settings-grid", device, id)).num_columns(2).show(ui, |ui| {
            ui.label(tr("Inngangsassembly"));
            ui.horizontal(|ui| {
                ui.label(tr("instans"));
                ui.add(egui::DragValue::new(&mut edited.input_instance).range(1..=65_535));
                ui.label(tr("størrelse"));
                ui.add(egui::DragValue::new(&mut edited.input_size).range(0..=MAX_ASSEMBLY).suffix(" B"))
                    .on_hover_text(tr("Bytene adapteren sender (T→O), uten run/idle-hodet. Står i enhetens manual eller EDS-fil."));
            });
            ui.end_row();
            ui.label(tr("Utgangsassembly"));
            ui.horizontal(|ui| {
                ui.label(tr("instans"));
                ui.add(egui::DragValue::new(&mut edited.output_instance).range(1..=65_535));
                ui.label(tr("størrelse"));
                ui.add(egui::DragValue::new(&mut edited.output_size).range(0..=MAX_ASSEMBLY).suffix(" B"))
                    .on_hover_text(tr("Bytene runtimen sender (O→T). 0 gir en forbindelse med bare innganger; instansen er da adapterens heartbeat-instans."));
            });
            ui.end_row();
            ui.label(tr("Konfigurasjonsassembly"));
            ui.horizontal(|ui| {
                ui.label(tr("instans"));
                ui.add(egui::DragValue::new(&mut edited.config_instance).range(0..=65_535))
                    .on_hover_text(tr("0: ingen konfigurasjon i forbindelsen (som Input Only i mange EDS-filer)."));
                ui.label(tr("data"));
                ui.add(crate::theme::field(&mut edited.config_data).hint_text(crate::theme::hint("hex")).desired_width(172.0))
                    .on_hover_text(tr("Konfigurasjonsdata som sendes med Forward_Open, i heksadesimal. Tomt for ingen."));
            });
            ui.end_row();
            ui.label(tr("RPI"));
            ui.add(egui::DragValue::new(&mut edited.rpi_ms).range(1..=10_000).suffix(" ms"))
                .on_hover_text(tr("Hvor ofte dataene sendes begge veier. Velg ikke kortere enn adapteren tåler."));
            ui.end_row();
            ui.label(tr("Tidsavbrudd"));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut edited.multiplier).range(0..=7));
                let ms = u64::from(edited.rpi_ms) * (4u64 << edited.multiplier.min(7));
                ui.weak(crate::i18n::format("= {} ms uten data", &[&ms.to_string()]))
                    .on_hover_text(tr("Forbindelsen regnes som tapt etter RPI × (4 << faktor) uten data. Adapteren setter da utgangene i sin feiltilstand."));
            });
            ui.end_row();
            ui.label(tr("Run/idle-hode"));
            ui.horizontal(|ui| {
                ui.checkbox(&mut edited.run_idle_output, tr("på utgangene"))
                    .on_hover_text(tr("Utgangene bærer RUN mens programmet kjører og IDLE ellers, så adapteren går i idle-tilstand når programmet stopper. De fleste adaptere vil ha det."));
                ui.checkbox(&mut edited.run_idle_input, tr("på inngangene"));
            });
            ui.end_row();
            ui.label(tr("Prioritet"));
            egui::ComboBox::from_id_salt(("eip-priority", device, id))
                .selected_text(edited.priority.clone())
                .show_ui(ui, |ui| {
                    for priority in PRIORITIES {
                        ui.selectable_value(&mut edited.priority, priority.to_owned(), priority);
                    }
                });
            ui.end_row();
            ui.label(tr("Elektronisk nøkkel"));
            ui.vertical(|ui| {
                let mut keyed = edited.key.is_some();
                ui.checkbox(&mut keyed, tr("adapteren må ha denne identiteten"))
                    .on_hover_text(tr("Adapteren avviser forbindelsen når produsent-ID, enhetstype, produktkode eller revisjon ikke stemmer. «Nøkkel» i søkeresultatet fyller den inn."));
                if keyed {
                    let key = edited.key.get_or_insert(EipKey {
                        vendor_id: 0,
                        device_type: 0,
                        product_code: 0,
                        major: 0,
                        minor: 0,
                        compatible: true,
                    });
                    ui.horizontal(|ui| {
                        ui.label(tr("produsent"));
                        ui.add(egui::DragValue::new(&mut key.vendor_id));
                        ui.label(tr("type"));
                        ui.add(egui::DragValue::new(&mut key.device_type));
                        ui.label(tr("produkt"));
                        ui.add(egui::DragValue::new(&mut key.product_code));
                        ui.label(tr("revisjon"));
                        ui.add(egui::DragValue::new(&mut key.major));
                        ui.label(".");
                        ui.add(egui::DragValue::new(&mut key.minor));
                        ui.checkbox(&mut key.compatible, tr("kompatibel holder"));
                    });
                } else {
                    edited.key = None;
                }
            });
            ui.end_row();
        });
        if let Err(problem) = check_settings(&edited) {
            ui.colored_label(crate::theme::warning(), problem);
        }
        if edited != settings {
            self.eip_change(index, id, |c| c.eip = Some(edited));
        }
        // ListIdentity through the runtime: it is on the PLC's network.
        if self.instances[index].entry.package.id != "org.procerion.runtime" {
            return;
        }
        let station = Station::Coupler(id);
        let connected = self.instances[index].runtime.connected();
        let scans = self.instances[index].runtime.can_scan("ethernetip");
        let pending = self
            .device_view
            .coupler_pending
            .is_some_and(|(k, _)| k == (device, station));
        ui.horizontal_wrapped(|ui| {
            let label = if coupler.endpoint.is_empty() {
                tr("Søk på nettverket (ListIdentity)")
            } else {
                tr("Spør adapteren (ListIdentity)")
            };
            if ui
                .add_enabled(connected && scans && !pending, egui::Button::new(label))
                .on_hover_text(tr("Runtimen sender ListIdentity fra PLS-en: til adressen over, eller til hele nettverket uten adresse, og viser navn, produsent-ID, produktkode og revisjon fra adapterne som svarer."))
                .on_disabled_hover_text(tr("Koble til en Procerion-runtime v0.57.0 eller nyere først."))
                .clicked()
            {
                if let Some(request) = crate::device_view::scan_request(coupler) {
                    self.instances[index].runtime.scan(request);
                    self.device_view.coupler_pending = Some(((device, station), std::time::Instant::now()));
                }
            }
            if pending {
                ui.spinner();
            }
        });
        if let Some((definition, settings)) = self.device_view.eip_undo.get(&(device, id)).cloned()
        {
            if ui
                .button(tr("Angre katalogenheten"))
                .on_hover_text(tr(
                    "Gjør enheten til den den var før «Bruk katalogenheten».",
                ))
                .clicked()
            {
                self.device_view.eip_undo.remove(&(device, id));
                self.eip_change(index, id, |c| {
                    c.definition = definition;
                    c.eip = settings;
                });
            }
        }
        let Some(found) = self.device_view.bacnet_found.get(&(device, id)).cloned() else {
            return;
        };
        let mut address: Option<String> = None;
        let mut key: Option<EipKey> = None;
        let mut take: Option<(String, EipSettings)> = None;
        let catalog = crate::device_catalog::active();
        // The identity the project's device has in the catalog, to compare with what answered.
        let wanted = catalog.as_ref().and_then(|c| {
            let (vendor, article) = coupler.description()?;
            c.device(vendor, article)?
                .identity
                .get("ethernetip")
                .cloned()
        });
        let generic = coupler.definition == crate::io_topology::GENERIC_EIP;
        egui::Grid::new(("eip-found", device, id)).striped(true).num_columns(7).show(ui, |ui| {
            for heading in [tr("Navn"), tr("Produsent-ID"), tr("Type · produkt"), tr("Revisjon"), tr("Adresse"), tr("Enhetskatalogen"), ""] {
                crate::theme::column(ui, heading);
            }
            ui.end_row();
            for found in &found {
                let text = |key: &str| {
                    found
                        .identity
                        .get(key)
                        .map(|v| v.as_str().map(str::to_owned).unwrap_or_else(|| v.to_string()))
                        .unwrap_or_default()
                };
                ui.label(found.label.clone().unwrap_or_default());
                ui.label(text("vendor_id"));
                ui.label(format!("{} · {}", text("device_type"), text("product_code")));
                ui.label(text("revision"));
                ui.label(found.address.clone().unwrap_or_default());
                match (&wanted, &catalog) {
                    (Some(wanted), _) => match crate::bacnet_list::identity_differs(wanted, &found.identity) {
                        Some(differs) => {
                            ui.colored_label(crate::theme::warning(), crate::i18n::format("Ikke prosjektets enhet: {}", &[&differs]))
                                .on_hover_text(tr("Enhetskatalogen beskriver enheten i prosjektet med produsent-ID, enhetstype og produktkode ([identity.ethernetip]). Denne adapteren svarte noe annet, så forbindelsen passer kanskje ikke."));
                        }
                        None => {
                            ui.label(tr("Som prosjektets enhet"));
                        }
                    },
                    (None, Some(c)) => match c.by_identity("ethernetip", &found.identity) {
                        Some(entry) => {
                            let vendor = c.vendors.get(&entry.vendor).map_or(entry.vendor.clone(), |v| v.name.clone());
                            ui.horizontal(|ui| {
                                ui.label(format!("{vendor} {}", entry.article));
                                if generic
                                    && is_catalog_adapter(entry)
                                    && ui
                                        .small_button(tr("Bruk katalogenheten"))
                                        .on_hover_text(tr("Gjør enheten til katalogenheten: forbindelsen (assemblyer, størrelser, konfigurasjon) og nøkkelen kommer fra enhetskatalogen. Adressen og adresseområdet beholdes (kan angres)."))
                                        .clicked()
                                {
                                    take = Some((
                                        crate::io_topology::definition_for(&entry.vendor, &entry.article),
                                        from_catalog(entry),
                                    ));
                                }
                            });
                        }
                        None => {
                            ui.weak(tr("ikke i katalogen"));
                        }
                    },
                    (None, None) => {
                        ui.weak("—");
                    }
                }
                ui.horizontal(|ui| {
                    if ui.button(tr("Bruk")).on_hover_text(tr("Tar adressen til denne adapteren.")).clicked() {
                        address = found.address.clone();
                    }
                    if ui
                        .button(tr("Nøkkel"))
                        .on_hover_text(tr("Tar adressen og gjør identiteten til elektronisk nøkkel (kompatibel revisjon holder)."))
                        .clicked()
                    {
                        address = found.address.clone();
                        key = key_from(&found.identity);
                    }
                });
                ui.end_row();
            }
        });
        if let Some((definition, settings)) = take {
            let mut old = None;
            self.eip_change(index, id, |c| {
                old = Some((
                    std::mem::replace(&mut c.definition, definition),
                    c.eip.replace(settings),
                ));
            });
            if let Some(old) = old {
                self.device_view.eip_undo.insert((device, id), old);
                self.device_view.message = tr("Enheten er nå katalogenheten.").to_owned();
            }
        }
        if let Some(address) = address {
            let address = address
                .strip_suffix(":44818")
                .unwrap_or(&address)
                .to_owned();
            self.device_view.endpoints.insert(id, address.clone());
            self.eip_change(index, id, |c| {
                c.endpoint = address;
                if key.is_some() {
                    c.eip.get_or_insert_with(EipSettings::default).key = key;
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter() -> Coupler {
        let mut coupler = Coupler::generic_eip(3);
        coupler.endpoint = "192.168.1.40".into();
        coupler.input_offset = 200;
        coupler.output_offset = 200;
        let settings = coupler.eip.as_mut().unwrap();
        settings.input_size = 12;
        settings.output_size = 4;
        coupler
    }

    #[test]
    fn the_assemblies_are_rows_at_the_devices_offsets() {
        let items = items(&adapter(), 200, 208);
        assert_eq!(items.len(), 2);
        assert_eq!(
            (
                items[0].channel.as_str(),
                items[0].address.as_deref(),
                items[0].bytes
            ),
            ("In", Some("%IB200"), 12)
        );
        assert_eq!(
            (
                items[1].channel.as_str(),
                items[1].address.as_deref(),
                items[1].bytes
            ),
            ("Out", Some("%QB208"), 4)
        );
        assert_eq!(items[0].types, vec![MapType::Bytes]);
        // An input-only connection has no Out row; no area, no address.
        let mut only = adapter();
        only.eip.as_mut().unwrap().output_size = 0;
        let rows = super::items(&only, 0, 0);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].address, None);
    }

    #[test]
    fn the_settings_are_checked_as_the_runtime_does() {
        let good = adapter().eip.unwrap();
        assert!(check_settings(&good).is_ok());
        for broken in [
            EipSettings {
                input_size: 0,
                ..good.clone()
            },
            EipSettings {
                output_size: 506,
                ..good.clone()
            },
            EipSettings {
                rpi_ms: 0,
                ..good.clone()
            },
            EipSettings {
                multiplier: 8,
                ..good.clone()
            },
            EipSettings {
                config_data: "0".into(),
                ..good.clone()
            },
            EipSettings {
                config_data: "zz".into(),
                ..good.clone()
            },
            EipSettings {
                priority: "fast".into(),
                ..good.clone()
            },
        ] {
            assert!(check_settings(&broken).is_err(), "{broken:?}");
        }
    }

    #[test]
    fn a_found_adapter_gives_its_key() {
        let mut identity = std::collections::BTreeMap::new();
        identity.insert("vendor_id".to_string(), serde_json::json!(40));
        identity.insert("device_type".to_string(), serde_json::json!(12));
        identity.insert("product_code".to_string(), serde_json::json!(363));
        identity.insert("revision".to_string(), serde_json::json!("3.7"));
        let key = key_from(&identity).unwrap();
        assert_eq!(
            (
                key.vendor_id,
                key.device_type,
                key.product_code,
                key.major,
                key.minor
            ),
            (40, 12, 363, 3, 7)
        );
        assert!(key.compatible);
        identity.remove("product_code");
        assert_eq!(key_from(&identity), None);
    }

    #[test]
    fn the_adapter_goes_to_fieldbus_json_as_the_runtime_reads_it() {
        let mut coupler = adapter();
        coupler.eip.as_mut().unwrap().key = Some(EipKey {
            vendor_id: 40,
            device_type: 12,
            product_code: 363,
            major: 1,
            minor: 0,
            compatible: true,
        });
        let text = crate::device_view::fieldbus_sources(&[coupler], None)
            .unwrap()
            .unwrap();
        assert!(has_eip(&text));
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        let bus = &value["buses"][0];
        assert_eq!(bus["protocol"], "ethernetip");
        assert!(bus.get("interface").is_none());
        let device = &bus["devices"][0];
        assert_eq!(device["address"], "192.168.1.40");
        assert_eq!(
            device["communication"]["input"],
            serde_json::json!({"instance": 100, "size": 12})
        );
        assert_eq!(
            device["communication"]["output"],
            serde_json::json!({"instance": 150, "size": 4})
        );
        assert_eq!(device["communication"]["key"]["product_code"], 363);
        // A device without an address or without input bytes stops the build.
        let mut lost = adapter();
        lost.endpoint.clear();
        assert!(crate::device_view::fieldbus_sources(&[lost], None)
            .unwrap()
            .is_err());
        let mut empty = adapter();
        empty.eip.as_mut().unwrap().input_size = 0;
        assert!(crate::device_view::fieldbus_sources(&[empty], None)
            .unwrap()
            .is_err());
    }

    #[test]
    fn an_eds_connection_goes_to_the_catalog_and_to_the_runtime() {
        let eds = crate::eds::parse(crate::eds::tests::SAMPLE).unwrap();
        let settings = eds.settings(&eds.connections[0], true);
        let text = catalog_toml(&settings);
        let value: toml::Value = toml::from_str(&text).unwrap();
        assert_eq!(
            value["identity"]["ethernetip"]["product_code"].as_integer(),
            Some(0x16B)
        );
        let table = &value["communication"]["ethernetip"];
        assert_eq!(table["input"]["size"].as_integer(), Some(8));
        assert_eq!(table["config"]["data"].as_str(), Some("0A0002"));
        // An input-only connection has no configuration instance: runtime v0.58.0.
        let mut coupler = adapter();
        coupler.eip = Some(eds.settings(&eds.connections[1], false));
        let fieldbus = crate::device_view::fieldbus_sources(&[coupler.clone()], None)
            .unwrap()
            .unwrap();
        assert!(has_eip_without_config(&fieldbus));
        assert_eq!(coupler.product(), "Test Maker IO-16");
        let owner = crate::device_view::fieldbus_sources(&[adapter()], None)
            .unwrap()
            .unwrap();
        assert!(!has_eip_without_config(&owner));
    }

    #[test]
    fn the_project_file_keeps_the_settings() {
        let coupler = adapter();
        let text = toml::to_string(&coupler).unwrap();
        let back: Coupler = toml::from_str(&text).unwrap();
        assert_eq!(back, coupler);
        assert!(back.validate().is_ok());
    }
}
