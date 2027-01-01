//! Devices on a bus that are named and addressed over the bus itself (PROFINET with DCP,
//! Studio 0.999.219, plugin API v1.28): the runtime scans the bus through its driver
//! (`bus.scan`), and this window lists what answered and gives a device its name of station,
//! its IP address, or makes it flash its LEDs (`bus.configure`). Opened from the network view
//! for every bus in the runtime's `capabilities.configure`.
use crate::i18n::{format, tr};
use crate::runtime::RuntimePanel;
use eframe::egui;
use plc_runtime_client::bus::{ConfigureAction, ConfigureRequest, ScanRequest, ScannedDevice};
use std::time::{Duration, Instant};

/// What the window waits for from the runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waiting {
    Scan,
    Configure,
}

/// The window of one device's bus.
pub struct BusDevices {
    pub device: u64,
    pub protocol: String,
    pub open: bool,
    /// The PLC's network interface the bus is on (`br0` on a PFC200, X1/X2 bridged).
    pub interface: String,
    devices: Vec<ScannedDevice>,
    /// The chosen device, by its MAC address.
    selected: Option<String>,
    name: String,
    ip: String,
    mask: String,
    gateway: String,
    permanent: bool,
    waiting: Option<(Waiting, Instant)>,
    message: String,
    failed: bool,
    scanned_once: bool,
    /// The names of station the project's couplers on this bus expect, with the coupler's
    /// name: offered for the chosen device, and found or missing on the network.
    pub stations: Vec<(String, String)>,
}

/// The project's couplers whose name of station no device on the bus has.
pub fn missing<'a>(
    devices: &[ScannedDevice],
    stations: &'a [(String, String)],
) -> Vec<&'a (String, String)> {
    stations
        .iter()
        .filter(|(station, _)| {
            !devices
                .iter()
                .any(|d| text(d, "name_of_station").eq_ignore_ascii_case(station))
        })
        .collect()
}

/// A device's text in the identity of its scan (`name_of_station`, `mac` …).
fn text<'a>(device: &'a ScannedDevice, key: &str) -> &'a str {
    device
        .identity
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
}

/// Vendor and device ID as hex, when the device told them.
/// The catalog's name for a device a scan found (its GSDML identity), when the catalog has it.
fn catalog_name(protocol: &str, device: &ScannedDevice) -> Option<String> {
    let catalog = crate::device_catalog::active()?;
    let entry = catalog.by_identity(protocol, &device.identity)?;
    let vendor = catalog
        .vendors
        .get(&entry.vendor)
        .map_or(entry.vendor.clone(), |v| v.name.clone());
    Some(format!("{vendor} {}", entry.article))
}

fn ids(device: &ScannedDevice) -> String {
    let id = |key: &str| device.identity.get(key).and_then(|v| v.as_u64());
    match (id("vendor_id"), id("device_id")) {
        (Some(vendor), Some(id)) => format!("0x{vendor:04X} / 0x{id:04X}"),
        _ => String::new(),
    }
}

/// The address with its prefix length (`192.168.10.61/24`), or none.
fn address(device: &ScannedDevice) -> String {
    let ip = text(device, "ip");
    if ip.is_empty() || ip == "0.0.0.0" {
        return String::new();
    }
    let mask: Option<std::net::Ipv4Addr> = text(device, "mask").parse().ok();
    match mask {
        Some(mask) => format!("{ip}/{}", u32::from(mask).leading_ones()),
        None => ip.to_owned(),
    }
}

/// Another device on the bus that already has `name` (names must be unique on a PROFINET
/// network: the controller finds its devices by them).
pub fn taken_by<'a>(
    devices: &'a [ScannedDevice],
    mac: &str,
    name: &str,
) -> Option<&'a ScannedDevice> {
    let name = name.trim();
    (!name.is_empty()).then_some(())?;
    devices
        .iter()
        .find(|d| text(d, "mac") != mac && text(d, "name_of_station").eq_ignore_ascii_case(name))
}

/// Another device on the bus that already has `ip`.
pub fn address_taken_by<'a>(
    devices: &'a [ScannedDevice],
    mac: &str,
    ip: &str,
) -> Option<&'a ScannedDevice> {
    let ip = ip.trim();
    devices
        .iter()
        .find(|d| text(d, "mac") != mac && !ip.is_empty() && text(d, "ip") == ip)
}

impl BusDevices {
    pub fn new(device: u64, protocol: &str, interface: &str) -> Self {
        BusDevices {
            device,
            protocol: protocol.to_owned(),
            open: true,
            interface: interface.to_owned(),
            devices: Vec::new(),
            selected: None,
            name: String::new(),
            ip: String::new(),
            mask: "255.255.255.0".into(),
            gateway: String::new(),
            permanent: true,
            waiting: None,
            message: String::new(),
            failed: false,
            scanned_once: false,
            stations: Vec::new(),
        }
    }

    fn select(&mut self, mac: &str) {
        self.selected = Some(mac.to_owned());
        if let Some(device) = self.devices.iter().find(|d| text(d, "mac") == mac).cloned() {
            self.name = text(&device, "name_of_station").to_owned();
            let ip = text(&device, "ip");
            self.ip = if ip == "0.0.0.0" {
                String::new()
            } else {
                ip.to_owned()
            };
            let mask = text(&device, "mask");
            if !mask.is_empty() && mask != "0.0.0.0" {
                self.mask = mask.to_owned();
            }
            let gateway = text(&device, "gateway");
            self.gateway = if gateway == "0.0.0.0" {
                String::new()
            } else {
                gateway.to_owned()
            };
        }
    }

    fn scan(&mut self, runtime: &mut RuntimePanel) {
        if runtime.busy() {
            return;
        }
        runtime.scan(ScanRequest {
            protocol: self.protocol.clone(),
            address: None,
            unit: None,
            interface: Some(self.interface.trim().to_owned()),
            communication: serde_json::Value::Null,
        });
        self.waiting = Some((Waiting::Scan, Instant::now()));
        self.message = tr("Skanner …").to_owned();
        self.failed = false;
    }

    fn configure(&mut self, runtime: &mut RuntimePanel, action: ConfigureAction) {
        let Some(mac) = self.selected.clone() else {
            return;
        };
        if runtime.busy() {
            return;
        }
        runtime.configure(ConfigureRequest {
            protocol: self.protocol.clone(),
            interface: Some(self.interface.trim().to_owned()),
            device: mac,
            action,
        });
        self.waiting = Some((Waiting::Configure, Instant::now()));
        self.message = tr("Sender til enheten …").to_owned();
        self.failed = false;
    }

    /// Takes the runtime's answer once it has come.
    fn receive(&mut self, runtime: &mut RuntimePanel) {
        let Some((waiting, since)) = self.waiting else {
            return;
        };
        if runtime.busy() || since.elapsed() < Duration::from_millis(150) {
            return;
        }
        self.waiting = None;
        match waiting {
            Waiting::Scan => match runtime.take_scan() {
                Some(Ok(result)) => {
                    self.devices = result.devices;
                    self.scanned_once = true;
                    self.message = format("{} enheter svarte.", &[&self.devices.len().to_string()]);
                    if let Some(mac) = self.selected.clone() {
                        if self.devices.iter().any(|d| text(d, "mac") == mac) {
                            self.select(&mac);
                        } else {
                            self.selected = None;
                        }
                    }
                }
                Some(Err(error)) => self.fail(error),
                None => self.fail(tr("Runtimen svarte ikke på skanningen.").into()),
            },
            Waiting::Configure => match runtime.take_configured() {
                Some(Ok(result)) => {
                    self.message = result.message;
                    if let Some(device) = result.device {
                        let mac = text(&device, "mac").to_owned();
                        if let Some(old) = self.devices.iter_mut().find(|d| text(d, "mac") == mac) {
                            let position = old.position;
                            *old = ScannedDevice { position, ..device };
                        }
                        self.select(&mac);
                    }
                }
                Some(Err(error)) => self.fail(error),
                None => self.fail(tr("Runtimen svarte ikke.").into()),
            },
        }
    }

    fn fail(&mut self, error: String) {
        self.message = error;
        self.failed = true;
    }

    /// The window; `runtime` is the device's runtime connection.
    pub fn show(&mut self, ctx: &egui::Context, runtime: &mut RuntimePanel) {
        self.receive(runtime);
        let connected = runtime.can_configure(&self.protocol);
        if connected
            && !self.scanned_once
            && self.waiting.is_none()
            && !self.interface.trim().is_empty()
        {
            self.scan(runtime);
        }
        let mut open = self.open;
        let title = format(
            "{} – enheter på nettverket",
            &[&crate::io_topology::bus_name(&self.protocol)],
        );
        egui::Window::new(title)
            .id(egui::Id::unique(("bus-devices", self.device, &self.protocol)))
            .open(&mut open)
            .default_width(720.)
            .resizable(true)
            .show(ctx, |ui| {
                if !connected {
                    ui.colored_label(crate::theme::warning(), tr("Koble til en runtime med driver for dette nettverket (runtime v0.46.0 eller nyere)."));
                    return;
                }
                let busy = self.waiting.is_some() || runtime.busy();
                ui.horizontal(|ui| {
                    ui.label(tr("Nettverkskort på PLS-en"));
                    ui.add(crate::theme::field(&mut self.interface).desired_width(102.))
                        .on_hover_text(tr("På WAGO PFC200 er X1 og X2 i broen br0."));
                    if ui.add_enabled(!busy && !self.interface.trim().is_empty(), egui::Button::new(tr("Skann"))).clicked() {
                        self.scan(runtime);
                    }
                    if busy {
                        ui.spinner();
                    }
                });
                if !self.message.is_empty() {
                    let color = if self.failed { crate::theme::error() } else { ui.visuals().weak_text_color() };
                    ui.colored_label(color, &self.message);
                }
                ui.separator();
                let mut clicked = None;
                egui::ScrollArea::vertical().max_height(260.).id_salt("bus-devices-list").show(ui, |ui| {
                    egui::Grid::new("bus-devices-grid").striped(true).num_columns(5).spacing([14., 4.]).show(ui, |ui| {
                        for heading in [tr("Navn"), tr("IP-adresse"), tr("Enhet"), tr("Leverandør / enhets-ID"), tr("MAC-adresse")] {
                            crate::theme::column(ui, heading);
                        }
                        ui.end_row();
                        for device in &self.devices {
                            let mac = text(device, "mac");
                            let name = text(device, "name_of_station");
                            let chosen = self.selected.as_deref() == Some(mac);
                            let coupler = self.stations.iter().find(|(s, _)| !name.is_empty() && s.eq_ignore_ascii_case(name)).map(|(_, c)| c.clone());
                            let shown = match (name.is_empty(), &coupler) {
                                (true, _) => tr("(uten navn)").to_owned(),
                                (false, Some(coupler)) => format!("{name} · {coupler}"),
                                (false, None) => name.to_owned(),
                            };
                            let label = if name.is_empty() { egui::RichText::new(shown).italics().color(crate::theme::warning()) } else { egui::RichText::new(shown) };
                            if ui.selectable_label(chosen, label).clicked() {
                                clicked = Some(mac.to_owned());
                            }
                            let ip = address(device);
                            if ip.is_empty() {
                                ui.colored_label(crate::theme::warning(), tr("ingen"));
                            } else {
                                ui.label(ip);
                            }
                            ui.label(catalog_name(&self.protocol, device).or_else(|| device.label.clone()).unwrap_or_default());
                            ui.label(ids(device));
                            ui.monospace(mac);
                            ui.end_row();
                        }
                    });
                    if self.devices.is_empty() && self.scanned_once {
                        ui.weak(tr("Ingen enheter svarte. Sjekk kabelen og at nettverkskortet er riktig."));
                    }
                    if self.scanned_once {
                        for (station, coupler) in missing(&self.devices, &self.stations) {
                            ui.colored_label(crate::theme::warning(), format("{} ({}) er ikke funnet på nettverket: velg enheten og gi den dette navnet.", &[coupler, station]));
                        }
                    }
                });
                if let Some(mac) = clicked {
                    self.select(&mac);
                }
                let Some(mac) = self.selected.clone() else {
                    ui.weak(tr("Velg en enhet for å gi den navn eller IP-adresse."));
                    return;
                };
                ui.separator();
                ui.strong(format("Enhet {}", &[&mac]));
                egui::Grid::new("bus-devices-setting").num_columns(3).spacing([10., 6.]).show(ui, |ui| {
                    ui.label(tr("Stasjonsnavn"));
                    ui.horizontal(|ui| {
                        ui.add(crate::theme::field(&mut self.name).desired_width(232.).hint_text(crate::theme::hint("ahu-1")));
                        if !self.stations.is_empty() {
                            procerion_ui::menu::button(ui, tr("Fra prosjektet"), |ui| {
                                for (station, coupler) in &self.stations {
                                    if ui.button(format!("{station} · {coupler}")).clicked() {
                                        self.name = station.clone();
                                        procerion_ui::menu::close(ui);
                                    }
                                }
                            })
                            .response
                            .on_hover_text(tr("Stasjonsnavnet en kobler i prosjektet venter: navnet i enhetsvisningen med små bokstaver."));
                        }
                    });
                    let taken = taken_by(&self.devices, &mac, &self.name).map(|d| text(d, "mac").to_owned());
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!busy && taken.is_none(), egui::Button::new(tr("Sett navn"))).on_hover_text(tr("Små bokstaver, tall og bindestrek; punktum skiller deler. Tomt fjerner navnet.")).clicked() {
                            let name = self.name.trim().to_owned();
                            self.configure(runtime, ConfigureAction::Name { name, permanent: self.permanent });
                        }
                        if let Some(other) = taken {
                            ui.colored_label(crate::theme::warning(), format("{} har allerede dette navnet.", &[&other]));
                        }
                    });
                    ui.end_row();
                    ui.label(tr("IP-adresse"));
                    ui.horizontal(|ui| {
                        ui.add(crate::theme::field(&mut self.ip).desired_width(122.).hint_text(crate::theme::hint("192.168.10.61")));
                        ui.label(tr("maske"));
                        ui.add(crate::theme::field(&mut self.mask).desired_width(122.));
                        ui.label(tr("gateway"));
                        ui.add(crate::theme::field(&mut self.gateway).desired_width(122.).hint_text(crate::theme::hint(tr("ingen"))));
                    });
                    let taken = address_taken_by(&self.devices, &mac, &self.ip).map(|d| text(d, "mac").to_owned());
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!busy && !self.ip.trim().is_empty() && taken.is_none(), egui::Button::new(tr("Sett IP"))).clicked() {
                            let action = ConfigureAction::Ip {
                                ip: self.ip.trim().to_owned(),
                                mask: self.mask.trim().to_owned(),
                                gateway: self.gateway.trim().to_owned(),
                                permanent: self.permanent,
                            };
                            self.configure(runtime, action);
                        }
                        if let Some(other) = taken {
                            ui.colored_label(crate::theme::warning(), format("{} har allerede denne adressen.", &[&other]));
                        }
                    });
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.permanent, tr("Behold etter strømbrudd"))
                        .on_hover_text(tr("Av: navnet eller adressen varer til enheten slås av."));
                    if ui.add_enabled(!busy, egui::Button::new(tr("Blink"))).on_hover_text(tr("Enheten blinker med lysdiodene, så du finner den i skapet.")).clicked() {
                        self.configure(runtime, ConfigureAction::Signal);
                    }
                });
            });
        self.open = open;
        if self.waiting.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(mac: &str, name: &str, ip: &str) -> ScannedDevice {
        ScannedDevice {
            position: 1,
            address: None,
            identity: [
                ("mac".to_owned(), mac.into()),
                ("name_of_station".to_owned(), name.into()),
                ("ip".to_owned(), ip.into()),
                ("mask".to_owned(), "255.255.255.0".into()),
                ("vendor_id".to_owned(), 0x011d.into()),
                ("device_id".to_owned(), 0x0375.into()),
            ]
            .into(),
            label: Some("WAGO 750-375".into()),
            modules: vec![],
        }
    }

    #[test]
    fn the_project_stations_no_device_has_are_missing() {
        let devices = [device("00:30:de:00:00:01", "kobler-1", "192.168.10.61")];
        let stations = vec![
            ("kobler-1".to_owned(), "Kobler 1".to_owned()),
            ("tilluft-ost".to_owned(), "Tilluft Øst".to_owned()),
        ];
        let missing = missing(&devices, &stations);
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0].0, "tilluft-ost");
    }

    #[test]
    fn names_and_addresses_already_on_the_bus_are_found() {
        let devices = [
            device("00:30:de:00:00:01", "ahu-1", "192.168.10.61"),
            device("00:30:de:00:00:02", "", "0.0.0.0"),
        ];
        assert_eq!(
            taken_by(&devices, "00:30:de:00:00:02", "AHU-1").map(|d| text(d, "mac")),
            Some("00:30:de:00:00:01")
        );
        assert!(
            taken_by(&devices, "00:30:de:00:00:01", "ahu-1").is_none(),
            "its own name"
        );
        assert!(taken_by(&devices, "00:30:de:00:00:02", "").is_none());
        assert!(address_taken_by(&devices, "00:30:de:00:00:02", "192.168.10.61").is_some());
        assert!(address_taken_by(&devices, "00:30:de:00:00:02", "192.168.10.62").is_none());
        assert_eq!(address(&devices[0]), "192.168.10.61/24");
        assert_eq!(address(&devices[1]), "");
        assert_eq!(ids(&devices[0]), "0x011D / 0x0375");
    }

    #[test]
    fn choosing_a_device_fills_in_its_setting() {
        let mut window = BusDevices::new(1, "profinet", "br0");
        window.devices = vec![
            device("00:30:de:00:00:01", "ahu-1", "192.168.10.61"),
            device("00:30:de:00:00:02", "", "0.0.0.0"),
        ];
        window.select("00:30:de:00:00:01");
        assert_eq!(
            (
                window.name.as_str(),
                window.ip.as_str(),
                window.mask.as_str()
            ),
            ("ahu-1", "192.168.10.61", "255.255.255.0")
        );
        window.select("00:30:de:00:00:02");
        assert_eq!(
            (window.name.as_str(), window.ip.as_str()),
            ("", ""),
            "no address is shown as empty"
        );
    }
}
