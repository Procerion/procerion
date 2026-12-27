//! The user's own devices from the makers' description files (D3 in the release review): the
//! public device catalog holds only our own data, so a PROFINET coupler's modules and
//! parameters (GSDML) and an EtherCAT terminal's process data objects (ESI) come from files
//! the user imports. Studio writes them as catalog entries into
//! [`device_catalog::own_folder`], laid over the fetched catalog by `device_catalog::with_own`.
use crate::device_catalog::{self, Catalog, Entry};
use crate::gsdml::{Dap, Gsdml};

/// Where an imported device goes: manufacturer, its name (for a `vendor.toml` when the catalog
/// lacks it), article, and the entry's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnDevice {
    pub vendor: String,
    pub vendor_name: String,
    pub article: String,
    pub text: String,
}

/// A number in an identity table: a number, or a text in decimal or `0x` hex.
fn number(value: &serde_json::Value) -> Option<u64> {
    match value {
        serde_json::Value::Number(n) => n.as_u64(),
        serde_json::Value::String(s) => match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
            Some(hex) => u64::from_str_radix(hex, 16).ok(),
            None => s.parse().ok(),
        },
        _ => None,
    }
}

/// The catalog's devices with this identity number (`vendor_id` of `protocol`).
fn by_vendor_id<'a>(catalog: Option<&'a Catalog>, protocol: &str, vendor_id: u64) -> Vec<&'a Entry> {
    catalog
        .map(|c| {
            c.devices
                .values()
                .filter(|e| {
                    e.identity
                        .get(protocol)
                        .and_then(|i| i.get("vendor_id"))
                        .and_then(number)
                        == Some(vendor_id)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A device entry without the tables a GSDML import writes (`[identity.profinet]`,
/// `[communication.profinet…]` and the comment before them), so they can be written again.
pub fn without_profinet(text: &str) -> String {
    let mut out = String::new();
    let mut skipping = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("# From ") && trimmed.contains("procerion-profinet gsdml") {
            skipping = true;
            continue;
        }
        if let Some(name) = trimmed.strip_prefix('[') {
            let name = name.trim_start_matches('[');
            skipping = name.starts_with("identity.profinet") || name.starts_with("communication.profinet");
        }
        if !skipping {
            out.push_str(line);
            out.push('\n');
        }
    }
    format!("{}\n", out.trim_end())
}

/// The own device for one access point of a GSDML file: the catalog's device it describes
/// (same PROFINET VendorID and the access point's order number) with the file's tables, else a
/// new PROFINET device named after the access point. `fetched` gives a catalog device's text.
pub fn from_gsdml(
    gsdml: &Gsdml,
    dap: &Dap,
    file: &str,
    catalog: Option<&Catalog>,
    fetched: impl Fn(&str, &str) -> Option<String>,
) -> OwnDevice {
    let known = by_vendor_id(catalog, "profinet", u64::from(gsdml.vendor_id));
    let base = known.iter().find(|e| crate::io_addresses::same_order(&dap.order, &e.article));
    let tables = gsdml.catalog(dap, file);
    let (vendor, article, head) = match base.and_then(|e| fetched(&e.vendor, &e.article).map(|t| (e, t))) {
        Some((entry, text)) => (entry.vendor.clone(), entry.article.clone(), without_profinet(&text)),
        None => {
            let vendor = known
                .first()
                .map(|e| e.vendor.clone())
                .unwrap_or_else(|| device_catalog::vendor_id_from(&gsdml.vendor_name));
            let article = device_catalog::article_from(&dap.order);
            let name = if dap.name.trim().is_empty() { article.clone() } else { dap.name.trim().to_owned() };
            let head = format!(
                "article = {}\nname = {}\ncategory = \"coupler\"\nsource = {}\n\n[[port]]\nbus = \"profinet\"\nrole = \"device\"\n\n[[port]]\nbus = \"ethernet\"\nrole = \"node\"\n",
                quoted(&article),
                quoted(&name),
                quoted(&format!("{file}, access point {} (imported)", dap.id)),
            );
            (vendor, article, head)
        }
    };
    OwnDevice {
        vendor,
        vendor_name: gsdml.vendor_name.clone(),
        article,
        text: format!("{}\n{tables}", head.trim_end().to_owned() + "\n"),
    }
}

/// The own device for one EtherCAT device of an ESI file, under the manufacturer the catalog
/// has for its vendor ID, else one named after the file's manufacturer.
pub fn from_esi(esi: &crate::esi::Esi, device: &crate::esi::Device, file: &str, catalog: Option<&Catalog>) -> OwnDevice {
    let vendor = by_vendor_id(catalog, "ethercat", u64::from(esi.vendor_id))
        .first()
        .map(|e| e.vendor.clone())
        .unwrap_or_else(|| device_catalog::vendor_id_from(&esi.vendor_name));
    OwnDevice {
        vendor,
        vendor_name: esi.vendor_name.clone(),
        article: crate::esi::file_name(&device.article).trim_end_matches(".toml").to_owned(),
        text: crate::esi::catalog_toml(esi, device, file),
    }
}

/// A TOML basic string.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Writes the device into the user's own folder.
pub fn save(device: &OwnDevice) -> Result<std::path::PathBuf, String> {
    let folder = device_catalog::own_folder().ok_or("No home folder for the own devices.")?;
    device_catalog::write_own(&folder, &device.vendor, &device.vendor_name, &device.article, &device.text)
}

/// A GSDML file being imported: its name, contents and the access point chosen.
pub struct GsdmlImport {
    pub file: String,
    pub gsdml: Gsdml,
    pub chosen: usize,
}

/// Reads a GSDML file the user chose.
pub fn read_gsdml(path: &std::path::Path) -> Result<GsdmlImport, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > crate::gsdml::MAX_BYTES as u64 {
        return Err(crate::i18n::tr("The GSDML file is larger than 32 MiB.").into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let gsdml = Gsdml::parse(&crate::gsdml::decode(&bytes))?;
    if gsdml.daps.is_empty() {
        return Err(crate::i18n::tr("The GSDML file has no device access point.").into());
    }
    let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // The last access point is usually the newest firmware.
    let chosen = gsdml.daps.len() - 1;
    Ok(GsdmlImport { file, gsdml, chosen })
}

impl crate::Studio {
    /// The own devices under the device catalog: how many, the problems, import and the folder.
    pub(crate) fn own_devices_ui(&mut self, ui: &mut eframe::egui::Ui) {
        use eframe::egui;
        let tr = crate::i18n::tr;
        let catalog = device_catalog::active();
        let folder = device_catalog::own_folder();
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            let own = catalog.as_ref().map_or(0, |c| c.own.len());
            ui.label(crate::i18n::format("Egne enheter: {}", &[&own.to_string()])).on_hover_text(tr(
                "Enheter Studio har laget fra produsentenes beskrivelsesfiler (GSDML, ESI) du har importert. De legges oppå modulkatalogen, som bare har egne data.",
            ));
            if ui
                .add_enabled(catalog.is_some(), egui::Button::new(tr("Importer GSDML-fil …")))
                .on_hover_text(tr("Leser produsentens GSDML-fil for en PROFINET-enhet (moduler, submoduler og parametre) og lagrer den som egen enhet."))
                .on_disabled_hover_text(tr("Hent modulkatalogen først: egne enheter legges oppå den."))
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new().add_filter("GSDML", &["xml"]).pick_file() {
                    match read_gsdml(&path) {
                        Ok(import) => self.device_view.gsdml = Some(import),
                        Err(error) => self.device_view.message = format!("{} {error}", tr("GSDML-filen kunne ikke leses:")),
                    }
                }
            }
            if let Some(folder) = &folder {
                if ui.small_button(tr("Vis mappa")).on_hover_text(folder.display().to_string()).clicked() {
                    if let Err(error) = crate::user_templates::reveal(folder) {
                        self.device_view.message = error;
                    }
                }
                if ui.small_button(tr("Les på nytt")).on_hover_text(tr("Leser egne enheter fra mappa på nytt.")).clicked() {
                    device_catalog::refresh_own();
                }
            }
        });
        if let Some(catalog) = &catalog {
            for problem in catalog.own_problems.iter().take(8) {
                ui.colored_label(crate::theme::warning(), problem);
            }
        }
        let mut close = false;
        let mut save = None;
        if let Some(import) = &mut self.device_view.gsdml {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(crate::i18n::format(
                    "{} ({}): velg tilgangspunktet (kobleren og fastvaren) enheten skal beskrives med.",
                    &[&import.file, &import.gsdml.vendor_name],
                ));
                egui::ScrollArea::vertical().max_height(200.0).id_salt("gsdml-daps").show(ui, |ui| {
                    egui::Grid::new("gsdml-daps-grid").striped(true).num_columns(4).show(ui, |ui| {
                        for heading in ["", tr("Bestillingsnummer"), tr("Navn"), tr("Moduler")] {
                            crate::theme::column(ui, heading);
                        }
                        ui.end_row();
                        for (i, dap) in import.gsdml.daps.iter().enumerate() {
                            ui.radio_value(&mut import.chosen, i, "").on_hover_text(&dap.id);
                            ui.label(&dap.order);
                            ui.label(&dap.name).on_hover_text(&dap.info);
                            ui.label(dap.useable.len().to_string());
                            ui.end_row();
                        }
                    });
                });
                crate::page::dialog_buttons(ui, |ui| {
                    if crate::page::primary(ui, true, tr("Legg til i egne enheter")).clicked() {
                        let dap = &import.gsdml.daps[import.chosen.min(import.gsdml.daps.len() - 1)];
                        save = Some(from_gsdml(&import.gsdml, dap, &import.file, device_catalog::base().as_deref(), device_catalog::fetched_text));
                    }
                    if ui.button(tr("Avbryt")).clicked() {
                        close = true;
                    }
                });
            });
        }
        if let Some(device) = save {
            self.device_view.message = match self::save(&device) {
                Ok(path) => {
                    close = true;
                    crate::i18n::format("{}/{} er lagret som egen enhet: {}", &[&device.vendor, &device.article, &path.display().to_string()])
                }
                Err(error) => format!("{} {error}", tr("Enheten ble ikke lagret:")),
            };
        }
        if close {
            self.device_view.gsdml = None;
        }
    }
}

/// The catalog in `directory` (a checkout of procerion-devices) with the maker's GSDML file in
/// `PROCERION_GSDML` laid over it as an own device, as "Import GSDML file…" does (access point
/// `PROCERION_GSDML_DAP`, else the last). For tests against the real files.
#[cfg(test)]
pub(crate) fn with_makers_gsdml(directory: &std::path::Path) -> Catalog {
    let catalog = device_catalog::load(directory).unwrap();
    let path = std::env::var_os("PROCERION_GSDML").expect("PROCERION_GSDML");
    let import = read_gsdml(std::path::Path::new(&path)).unwrap();
    let dap = match std::env::var("PROCERION_GSDML_DAP") {
        Ok(id) => import.gsdml.daps.iter().find(|d| d.id == id).expect("PROCERION_GSDML_DAP"),
        Err(_) => &import.gsdml.daps[import.chosen],
    };
    let device = from_gsdml(&import.gsdml, dap, &import.file, Some(&catalog), |vendor, article| {
        std::fs::read_to_string(directory.join("vendors").join(vendor).join("devices").join(format!("{article}.toml"))).ok()
    });
    let own = std::env::temp_dir().join(format!("procerion-own-gsdml-{}", std::process::id()));
    let file = own.join("vendors").join(&device.vendor).join("devices").join(format!("{}.toml", device.article));
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, &device.text).unwrap();
    let laid = device_catalog::with_own(catalog, &own);
    let _ = std::fs::remove_dir_all(&own);
    assert!(laid.own_problems.is_empty(), "{:?}", laid.own_problems);
    laid
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "article = \"EX-100\"\nname = \"Example coupler\"\ncategory = \"coupler\"\nmax_modules = 8\n\n[[port]]\nbus = \"profinet\"\nrole = \"device\"\n\n[description]\nen = \"An example.\"\n\n[identity.profinet]\nvendor_id = \"0xfff0\"\ndevice_id = \"0x0042\"\n";

    fn catalog_with(text: &str) -> Catalog {
        let dir = std::env::temp_dir().join(format!("procerion-own-{}-{}", std::process::id(), rand_suffix()));
        for (path, body) in [
            ("buses/profinet.toml", "id = \"profinet\"\nname = \"PROFINET\"\nkind = \"fieldbus\"\n\n[[link]]\nupstream = \"controller\"\ndownstream = \"device\"\n"),
            ("buses/ethernet.toml", "id = \"ethernet\"\nname = \"Ethernet\"\nkind = \"network\"\n\n[[link]]\nupstream = \"node\"\ndownstream = \"node\"\n"),
            ("vendors/example/vendor.toml", "id = \"example\"\nname = \"Example Vendor\"\n"),
            ("vendors/example/devices/EX-100.toml", text),
        ] {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, body).unwrap();
        }
        let mut manifest = String::from("format = 3\nversion = \"9.0.0\"\n");
        for path in ["buses/profinet.toml", "buses/ethernet.toml", "vendors/example/vendor.toml", "vendors/example/devices/EX-100.toml"] {
            use sha2::Digest;
            let sum = sha2::Sha256::digest(std::fs::read(dir.join(path)).unwrap());
            manifest.push_str(&format!("\n[[file]]\npath = \"{path}\"\nsha256 = \"{sum:x}\"\n"));
        }
        std::fs::write(dir.join("catalog.toml"), manifest).unwrap();
        let catalog = device_catalog::load(&dir).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        catalog
    }

    fn rand_suffix() -> u128 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    }

    #[test]
    fn a_gsdml_import_adds_the_files_tables_to_the_catalogs_device() {
        let catalog = catalog_with(BASE);
        assert!(!catalog.devices[&("example".into(), "EX-100".into())].communication.contains_key("profinet"));
        let gsdml = Gsdml::parse(crate::gsdml::tests::SAMPLE).unwrap();
        let device = from_gsdml(&gsdml, &gsdml.daps[0], "example.xml", Some(&catalog), |_, _| Some(BASE.to_owned()));
        assert_eq!((device.vendor.as_str(), device.article.as_str()), ("example", "EX-100"));
        // The catalog's own lines stay, its identity is written again from the file, once.
        assert!(device.text.contains("max_modules = 8") && device.text.contains("An example."));
        assert_eq!(device.text.matches("[identity.profinet]").count(), 1);
        let entry = device_catalog::check_entry(&device.text, &device.vendor, &device.article, &catalog).unwrap();
        assert!(entry.communication["profinet"]["module"].as_array().is_some_and(|m| !m.is_empty()));
        // Imported again: the same text, not the tables twice.
        let again = from_gsdml(&gsdml, &gsdml.daps[0], "example.xml", Some(&catalog), |_, _| Some(device.text.clone()));
        assert_eq!(again.text, device.text);
    }

    #[test]
    fn a_device_the_catalog_lacks_becomes_a_new_profinet_device_of_its_maker() {
        let catalog = catalog_with(&BASE.replace("0xfff0", "0x0001"));
        let gsdml = Gsdml::parse(crate::gsdml::tests::SAMPLE).unwrap();
        let device = from_gsdml(&gsdml, &gsdml.daps[0], "example.xml", Some(&catalog), |_, _| None);
        assert_eq!((device.vendor.as_str(), device.article.as_str()), ("example", "EX-100"));
        assert!(device.text.starts_with("article = \"EX-100\"\nname = \"Example coupler\""));
        device_catalog::check_entry(&device.text, &device.vendor, &device.article, &catalog).unwrap();
    }

    #[test]
    fn own_devices_are_laid_over_the_catalog_and_bad_files_are_named() {
        let catalog = catalog_with(BASE);
        let dir = std::env::temp_dir().join(format!("procerion-own-folder-{}-{}", std::process::id(), rand_suffix()));
        let gsdml = Gsdml::parse(crate::gsdml::tests::SAMPLE).unwrap();
        let device = from_gsdml(&gsdml, &gsdml.daps[0], "example.xml", Some(&catalog), |_, _| Some(BASE.to_owned()));
        for (path, body) in [
            ("vendors/example/devices/EX-100.toml", device.text.as_str()),
            ("vendors/example/devices/BROKEN.toml", "article = 3"),
            ("vendors/other/devices/X.toml", BASE),
        ] {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, body).unwrap();
        }
        let laid = device_catalog::with_own(catalog.clone(), &dir);
        let _ = std::fs::remove_dir_all(&dir);
        let key = ("example".to_owned(), "EX-100".to_owned());
        assert!(laid.own.contains(&key));
        assert!(laid.devices[&key].communication.contains_key("profinet"));
        assert_eq!(laid.own_problems.len(), 2, "{:?}", laid.own_problems);
        assert!(laid.own_problems.iter().any(|p| p.contains("BROKEN")));
        assert!(laid.own_problems.iter().any(|p| p.contains("vendors/other")));
        // A folder that is not there changes nothing.
        assert_eq!(device_catalog::with_own(catalog.clone(), &dir), catalog);
    }

    #[test]
    fn names_from_the_files_become_valid_ids_and_articles() {
        assert_eq!(device_catalog::vendor_id_from("WAGO GmbH & Co. KG"), "wago");
        assert_eq!(device_catalog::vendor_id_from("Beckhoff Automation"), "beckhoff");
        assert_eq!(device_catalog::vendor_id_from("  "), "vendor");
        assert_eq!(device_catalog::article_from("750-375/040-000"), "750-375-040-000");
        assert_eq!(device_catalog::article_from("(x)"), "x");
        assert_eq!(without_profinet("a = 1\n\n# From \"f.xml\" by procerion-profinet gsdml. Do not edit by hand.\n[identity.profinet]\nv = 1\n[[communication.profinet.module]]\nid = 2\n"), "a = 1\n");
    }
}
