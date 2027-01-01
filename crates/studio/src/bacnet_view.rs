//! A BACnet/IP device in the device view (F4, Studio 0.999.232): its address, its object list
//! (EDE import and export), how the runtime writes it, and a Who-Is through the runtime that
//! finds it on the network.
use crate::device_view::Station;
use crate::i18n::tr;
use crate::io_topology::{BacnetPoint, BacnetSettings, Coupler};
use eframe::egui;

impl crate::Studio {
    fn bacnet_change(&mut self, index: usize, id: u64, change: impl FnOnce(&mut Coupler)) {
        if let Some(c) = self.instances[index]
            .remote_io
            .iter_mut()
            .find(|c| c.id == id)
        {
            change(c);
        }
    }

    /// The device's IP address (with :port when not 47808).
    pub(crate) fn bacnet_address_ui(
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
            .add(crate::theme::field(text).hint_text(crate::theme::hint("192.168.1.30")).desired_width(162.0))
            .on_hover_text(tr("Enhetens IP-adresse, med :port når den ikke bruker 47808. For en enhet bak en BACnet-ruter (MS/TP): ruterens adresse, og nettverk og MAC under BACnet-enhet."));
        let value = text.trim().to_owned();
        let valid = value.is_empty() || crate::io_topology::valid_bacnet_address(&value);
        if response.changed() && valid {
            self.bacnet_change(index, id, |c| c.endpoint = value);
        }
        if !valid {
            ui.colored_label(
                crate::theme::warning(),
                tr("En IP-adresse med tall, for eksempel 192.168.1.30 eller 192.168.1.30:47809"),
            );
        }
        ui.weak(format!(
            "{} · {}",
            coupler.product(),
            coupler.network_name()
        ));
    }

    /// The object list, its import and export, the device's settings and the Who-Is.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn bacnet_device_ui(
        &mut self,
        ui: &mut egui::Ui,
        index: usize,
        device: u64,
        coupler: &Coupler,
        product: &str,
        points: &[crate::device_catalog::Channel],
        skipped: &[String],
    ) {
        let id = coupler.id;
        let key = (device, id);
        let own =
            !coupler.objects.is_empty() || coupler.definition == crate::io_topology::GENERIC_BACNET;
        let settings = coupler.bacnet.clone().unwrap_or_default();
        ui.label(crate::i18n::format(
            "{}: {} punkter. Runtimen leser og skriver dem over BACnet/IP (runtime v0.55.0 eller nyere).",
            &[product, &points.len().to_string()],
        ));
        if !skipped.is_empty() {
            ui.colored_label(
                crate::theme::warning(),
                crate::i18n::format(
                    "Punkter med typer runtimen ikke kan holde, er utelatt: {}",
                    &[&skipped.join(", ")],
                ),
            );
        }
        let mut new_points: Option<Vec<BacnetPoint>> = None;
        let mut new_instance: Option<u32> = None;
        let mut undoing = false;
        let mut message: Option<String> = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(tr("Importer objektliste (EDE) …"))
                .on_hover_text(tr("Leser EDE-filen (CSV-malen fra BACnet Interest Group) fra produsenten eller integratoren: objektnavn, type, instans, beskrivelse, skrivbar og enhet. Har filen flere enheter, tas enheten med instansen under BACnet-enhet. Erstatter punktene; Angre importen tar dem tilbake."))
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new().add_filter("EDE", &["csv", "txt"]).pick_file() {
                    let text = std::fs::read(&path).map(|bytes| {
                        String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().iter().map(|&b| b as char).collect())
                    });
                    message = Some(
                        match text.map_err(|e| e.to_string()).and_then(|text| crate::bacnet_list::from_ede(&text, settings.device_instance)) {
                            Ok(import) => {
                                let mut text = crate::i18n::format("Importerte {} punkter.", &[&import.points.len().to_string()]);
                                for note in &import.notes {
                                    text.push('\n');
                                    text.push_str(note);
                                }
                                new_instance = import.device_instance;
                                new_points = Some(import.points);
                                text
                            }
                            Err(error) => error,
                        },
                    );
                }
            }
            if !coupler.objects.is_empty() {
                if ui.button(tr("Eksporter EDE …")).clicked() {
                    if let Some(path) = rfd::FileDialog::new().add_filter("EDE", &["csv"]).set_file_name(format!("{}.csv", coupler.name)).save_file() {
                        let text = crate::bacnet_list::ede(&coupler.objects, settings.device_instance, &coupler.name);
                        message = Some(match std::fs::write(&path, text) {
                            Ok(()) => crate::i18n::format("Lagret {}", &[&path.display().to_string()]),
                            Err(error) => error.to_string(),
                        });
                    }
                }
                if ui
                    .button(tr("Eksporter til enhetskatalogen …"))
                    .on_hover_text(tr("Skriver punktene som tabellene [[point]] med [point.bacnet] i en enhetsfil for procerion-devices (se FORMAT.md)."))
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new().add_filter("TOML", &["toml"]).set_file_name(format!("{}.toml", coupler.name)).save_file() {
                        message = Some(match std::fs::write(&path, crate::bacnet_list::catalog_toml(&coupler.objects)) {
                            Ok(()) => crate::i18n::format("Lagret {}", &[&path.display().to_string()]),
                            Err(error) => error.to_string(),
                        });
                    }
                }
                if let Some(with_flags) = crate::bacnet_list::with_status_flags(&coupler.objects) {
                    if ui
                        .button(tr("Legg til statusflagg"))
                        .on_hover_text(tr("Et BYTE-punkt «…_Status» med egenskapen status-flags for hvert objekt: i alarm %X0, feil %X1, overstyrt %X2, ute av drift %X3. Med COV kommer flaggene sammen med verdien. Et objekt med feil eller ute av drift gjør enheten rød i statusen."))
                        .clicked()
                    {
                        new_points = Some(with_flags);
                    }
                }
                if ui.button(tr("Fjern objektlisten")).clicked() {
                    new_points = Some(Vec::new());
                }
            } else if !own
                && ui
                    .button(tr("Lag egen objektliste"))
                    .on_hover_text(tr("Kopierer punktene fra enhetsbeskrivelsen til enheten i prosjektet, så de kan eksporteres og importeres igjen."))
                    .clicked()
            {
                new_points = Some(crate::bacnet_list::from_channels(points));
            }
            if self.device_view.object_undo.contains_key(&key) && ui.button(tr("Angre importen")).clicked() {
                new_points = self.device_view.object_undo.remove(&key);
                undoing = true;
            }
        });
        if let Some(message) = message {
            self.device_view.point_messages.insert(key, message);
        }
        if let Some(message) = self.device_view.point_messages.get(&key) {
            ui.label(message);
        }
        if let Some(points) = new_points {
            let mut old = Vec::new();
            self.bacnet_change(index, id, |c| {
                old = std::mem::replace(&mut c.objects, points);
                if let Some(instance) = new_instance {
                    c.bacnet
                        .get_or_insert_with(BacnetSettings::default)
                        .device_instance = Some(instance);
                }
            });
            if !undoing {
                self.device_view.object_undo.insert(key, old);
            }
        }
        egui::CollapsingHeader::new(tr("BACnet-enhet"))
            .id_salt(("bacnet-settings", device, id))
            .default_open(settings.device_instance.is_none())
            .show(ui, |ui| {
                self.bacnet_settings_ui(ui, index, device, coupler, settings.clone())
            });
    }

    fn bacnet_settings_ui(
        &mut self,
        ui: &mut egui::Ui,
        index: usize,
        device: u64,
        coupler: &Coupler,
        settings: BacnetSettings,
    ) {
        let id = coupler.id;
        let mut edited = settings.clone();
        egui::Grid::new(("bacnet-settings-grid", device, id)).num_columns(2).show(ui, |ui| {
            ui.label(tr("Enhetens instans"));
            let mut known = edited.device_instance.is_some();
            ui.horizontal(|ui| {
                ui.checkbox(&mut known, "");
                let mut instance = edited.device_instance.unwrap_or(0);
                ui.add_enabled(known, egui::DragValue::new(&mut instance).range(0..=4_194_302))
                    .on_hover_text(tr("Instansen til enhetens device-objekt. Den skiller enhetene i en EDE-fil med flere, og Who-Is spør bare etter den."));
                edited.device_instance = known.then_some(instance);
            });
            ui.end_row();
            ui.label(tr("Skriveprioritet"));
            ui.add(egui::DragValue::new(&mut edited.priority).range(1..=16))
                .on_hover_text(tr("Prioriteten utgangene skrives med (1 høyest, 16 lavest). 16 lar en operatør eller en sikkerhetsfunksjon på enheten overstyre programmet; 8 er manuell operatør."));
            ui.end_row();
            ui.label(tr("Når programmet stopper"));
            ui.horizontal(|ui| {
                ui.radio_value(&mut edited.relinquish, false, tr("Hold siste verdi"));
                ui.radio_value(&mut edited.relinquish, true, tr("Gi fra seg prioriteten"))
                    .on_hover_text(tr("Skriver NULL på prioriteten, så enheten går til sin relinquish-default eller en lavere prioritet."));
            });
            ui.end_row();
            ui.label(tr("Verdier ved endring (COV)"));
            ui.horizontal(|ui| {
                ui.checkbox(&mut edited.cov, "")
                    .on_hover_text(tr("Runtimen abonnerer på inngangsobjektene (SubscribeCOV), og enheten sender nåverdi og statusflagg når de endres, i stedet for at de leses hver syklus. Objekter enheten ikke tar abonnement på, leses som før. Alle leses likevel hvert 10. sekund. Krever runtime v0.56.0."));
                ui.label(tr("levetid"));
                ui.add_enabled(edited.cov, egui::DragValue::new(&mut edited.cov_lifetime).range(30..=86_400).suffix(" s"))
                    .on_hover_text(tr("Hvor lenge et abonnement varer. Runtimen fornyer det ved halv tid, og enheten glemmer det av seg selv om PLS-en forsvinner."));
            });
            ui.end_row();
            ui.label(tr("Største lesing (egenskaper)"));
            ui.add(egui::DragValue::new(&mut edited.max_objects).range(1..=64))
                .on_hover_text(tr("Egenskaper i én ReadPropertyMultiple. Runtimen halverer selv når enheten svarer at svaret blir for langt."));
            ui.end_row();
            ui.label(tr("Bak en ruter"));
            ui.horizontal(|ui| {
                let mut routed = edited.network.is_some();
                ui.checkbox(&mut routed, "")
                    .on_hover_text(tr("For en enhet på MS/TP eller et annet BACnet-nettverk bak en ruter: IP-adressen over er ruterens."));
                let mut network = edited.network.unwrap_or(1);
                ui.label(tr("nettverk"));
                ui.add_enabled(routed, egui::DragValue::new(&mut network).range(1..=65534));
                ui.label("MAC");
                ui.add_enabled(routed, crate::theme::field(&mut edited.mac).hint_text(crate::theme::hint("05")).desired_width(82.0));
                edited.network = routed.then_some(network);
                if !routed {
                    edited.mac.clear();
                }
            });
            ui.end_row();
        });
        if let Err(problem) = crate::bacnet_list::check_settings(&edited) {
            ui.colored_label(crate::theme::warning(), problem);
        }
        if edited != settings {
            self.bacnet_change(index, id, |c| c.bacnet = Some(edited));
        }
        // Who-Is through the runtime: it is on the PLC's network.
        if self.instances[index].entry.package.id != "org.procerion.runtime" {
            return;
        }
        let station = Station::Coupler(id);
        let connected = self.instances[index].runtime.connected();
        let scans = self.instances[index].runtime.can_scan("bacnet");
        let pending = self
            .device_view
            .coupler_pending
            .is_some_and(|(k, _)| k == (device, station));
        ui.horizontal_wrapped(|ui| {
            let label = if coupler.endpoint.is_empty() { tr("Søk på nettverket (Who-Is)") } else { tr("Spør enheten (Who-Is)") };
            if ui
                .add_enabled(connected && scans && !pending, egui::Button::new(label))
                .on_hover_text(tr("Runtimen sender Who-Is fra PLS-en: til adressen over, eller til hele nettverket uten adresse, og leser navn, produsent og modell fra enhetene som svarer."))
                .on_disabled_hover_text(tr("Koble til en Procerion-runtime v0.55.0 eller nyere først."))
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
        let Some(found) = self.device_view.bacnet_found.get(&(device, id)).cloned() else {
            return;
        };
        let mut chosen: Option<plc_runtime_client::bus::ScannedDevice> = None;
        let mut catalog_points: Option<Vec<BacnetPoint>> = None;
        let catalog = crate::device_catalog::active();
        // The identity the project's device has in the catalog, to compare with what answered.
        let wanted = catalog.as_ref().and_then(|c| {
            let (vendor, article) = coupler.description()?;
            c.device(vendor, article)?.identity.get("bacnet").cloned()
        });
        let own = coupler.definition == crate::io_topology::GENERIC_BACNET;
        egui::Grid::new(("bacnet-found", device, id))
            .striped(true)
            .num_columns(6)
            .show(ui, |ui| {
                for heading in [
                    tr("Instans"),
                    tr("Navn"),
                    tr("Produsent og modell"),
                    tr("Adresse"),
                    tr("Enhetskatalogen"),
                    "",
                ] {
                    crate::theme::column(ui, heading);
                }
                ui.end_row();
                for found in &found {
                    let text = |key: &str| {
                        found
                            .identity
                            .get(key)
                            .map(|v| {
                                v.as_str()
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| v.to_string())
                            })
                            .unwrap_or_default()
                    };
                    ui.label(text("device_instance"));
                    ui.label(found.label.clone().unwrap_or_default());
                    ui.label(
                        format!("{} {}", text("vendor_name"), text("model_name"))
                            .trim()
                            .to_owned(),
                    );
                    let mut address = found.address.clone().unwrap_or_default();
                    if found.identity.contains_key("network") {
                        address = format!(
                            "{address} · {} {} · MAC {}",
                            tr("nettverk"),
                            text("network"),
                            text("mac")
                        );
                    }
                    ui.label(address);
                    match (&wanted, &catalog) {
                        (Some(wanted), _) => match crate::bacnet_list::identity_differs(wanted, &found.identity) {
                            Some(differs) => {
                                ui.colored_label(crate::theme::warning(), crate::i18n::format("Ikke prosjektets enhet: {}", &[&differs]))
                                    .on_hover_text(tr("Enhetskatalogen beskriver enheten i prosjektet med produsent-ID og modellnavn ([identity.bacnet]). Denne enheten svarte noe annet, så objektlisten passer kanskje ikke."));
                            }
                            None => {
                                ui.label(tr("Som prosjektets enhet"));
                            }
                        },
                        (None, Some(c)) => match c.by_identity("bacnet", &found.identity) {
                            Some(entry) => {
                                let vendor = c.vendors.get(&entry.vendor).map_or(entry.vendor.clone(), |v| v.name.clone());
                                ui.horizontal(|ui| {
                                    ui.label(format!("{vendor} {}", entry.article));
                                    let points: Vec<crate::device_catalog::Channel> =
                                        entry.channels.iter().filter(|c| c.point).cloned().collect();
                                    let from_catalog = crate::bacnet_list::from_channels(&points);
                                    if own
                                        && !from_catalog.is_empty()
                                        && ui
                                            .small_button(tr("Ta punktene"))
                                            .on_hover_text(tr("Erstatter objektlisten med punktene enhetskatalogen har for denne modellen (kan angres)."))
                                            .clicked()
                                    {
                                        catalog_points = Some(from_catalog);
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
                    if ui
                        .button(tr("Bruk"))
                        .on_hover_text(tr("Tar adressen og instansen til denne enheten."))
                        .clicked()
                    {
                        chosen = Some(found.clone());
                    }
                    ui.end_row();
                }
            });
        if let Some(points) = catalog_points {
            let mut old = Vec::new();
            self.bacnet_change(index, id, |c| {
                old = std::mem::replace(&mut c.objects, points)
            });
            self.device_view.object_undo.insert((device, id), old);
        }
        if let Some(found) = chosen {
            let address = found
                .address
                .as_deref()
                .map(|a| a.strip_suffix(":47808").unwrap_or(a).to_owned())
                .unwrap_or_default();
            let instance = found
                .identity
                .get("device_instance")
                .and_then(|v| v.as_u64())
                .and_then(|v| u32::try_from(v).ok());
            let network = found
                .identity
                .get("network")
                .and_then(|v| v.as_u64())
                .and_then(|v| u16::try_from(v).ok());
            let mac = found
                .identity
                .get("mac")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_owned();
            self.device_view.endpoints.insert(id, address.clone());
            self.bacnet_change(index, id, |c| {
                c.endpoint = address;
                let settings = c.bacnet.get_or_insert_with(BacnetSettings::default);
                settings.device_instance = instance;
                settings.network = network;
                settings.mac = mac;
            });
        }
    }
}
