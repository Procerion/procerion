//! EtherCAT Slave Information (ESI, ETG.2000) files (Studio 0.999.245): the devices a maker's
//! XML file describes, each with its identity and the process data of its default PDO
//! assignment, written out as device catalog entries. Behind an EK1100 an EL terminal's entries
//! become its channels' addresses ([`crate::io_addresses::ethercat_layout`]), and the EtherCAT
//! driver puts each terminal's data where Studio says (its alignment).
//!
//! What is read: `Vendor/Id` and `Name`; per `Device` its `Type` (article, `ProductCode`,
//! `RevisionNo`), `Name` (English, else the first), `GroupType`, `Physics`, whether it has a
//! CoE mailbox, and the `RxPdo`/`TxPdo` that carry an `Sm` attribute (the default assignment)
//! with their entries in order; an entry with index 0 is padding. Of several revisions of one
//! article the newest is kept (one product code can cover variants). Start-up parameters (`InitCmd`) are not read yet.
use std::collections::BTreeMap;

/// At most this large a file (Beckhoff's largest are about 45 MB).
pub const MAX_BYTES: usize = 96 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Esi {
    pub vendor_id: u32,
    pub vendor_name: String,
    pub devices: Vec<Device>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    /// `Type`: the article, e.g. `EL1008`.
    pub article: String,
    pub name: String,
    pub product_code: u32,
    pub revision: u32,
    pub group: String,
    /// `Physics`: `KK` for a terminal on the E-bus, `YY` for a box on its own cable …
    pub physics: String,
    pub coe: bool,
    /// The default PDOs' entries: outputs (RxPdo, master to device) and inputs (TxPdo).
    pub outputs: Vec<Entry>,
    pub inputs: Vec<Entry>,
}

/// One PDO entry, in the order it lies in the process data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The PDO's name, e.g. `Channel 1`.
    pub pdo: String,
    pub name: String,
    /// 0 for padding.
    pub index: u16,
    pub sub: u8,
    pub bits: u32,
    pub data_type: String,
}

impl Entry {
    pub fn padding(&self) -> bool {
        self.index == 0
    }
}

impl Device {
    /// The bytes of its inputs and outputs (whole bytes, as its sync managers hold them).
    pub fn bytes(&self) -> (usize, usize) {
        (bytes_of(&self.inputs), bytes_of(&self.outputs))
    }

    /// A terminal on Beckhoff's E-bus, behind an EK1100 (`Physics` of two letters, the
    /// E-bus kind `K`), rather than a device on the EtherCAT cable.
    pub fn on_ebus(&self) -> bool {
        self.physics.starts_with('K')
    }
}

/// Whole bytes for these entries.
pub fn bytes_of(entries: &[Entry]) -> usize {
    (entries.iter().map(|e| e.bits as usize).sum::<usize>()).div_ceil(8)
}

/// The text of an ESI file: ISO-8859-1 when its declaration says so (Beckhoff's do), else UTF-8.
pub fn decode(bytes: &[u8]) -> String {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]).to_ascii_lowercase();
    let latin = head.contains("iso-8859-1") || head.contains("latin1");
    match std::str::from_utf8(bytes) {
        Ok(text) if !latin => text.trim_start_matches('\u{feff}').to_owned(),
        _ => bytes.iter().map(|&b| b as char).collect(),
    }
}

/// A number as ESI writes it: decimal, or hexadecimal after `#x` (also `0x`).
pub fn number(text: &str) -> Option<u64> {
    let text = text.trim();
    match text
        .strip_prefix("#x")
        .or_else(|| text.strip_prefix("#X"))
        .or_else(|| text.strip_prefix("0x"))
    {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

impl Esi {
    pub fn parse(text: &str) -> Result<Esi, String> {
        if text.len() > MAX_BYTES {
            return Err(crate::i18n::tr("The ESI file is larger than 96 MiB.").into());
        }
        let root = tree(text.trim_start_matches('\u{feff}'))?;
        let info = root.child("EtherCATInfo").ok_or_else(|| {
            crate::i18n::tr("This is not an ESI file (no EtherCATInfo).").to_string()
        })?;
        let vendor = info
            .child("Vendor")
            .ok_or_else(|| crate::i18n::tr("The ESI file names no vendor.").to_string())?;
        let vendor_id = vendor
            .child("Id")
            .and_then(|n| number(&n.text))
            .ok_or_else(|| crate::i18n::tr("The ESI file's vendor has no Id.").to_string())?
            as u32;
        let vendor_name = vendor
            .child("Name")
            .map(|n| n.text.trim().to_owned())
            .unwrap_or_default();
        let mut newest: BTreeMap<String, Device> = BTreeMap::new();
        let mut order = Vec::new();
        for device in info
            .path(&["Descriptions", "Devices"])
            .into_iter()
            .flat_map(|d| d.all("Device"))
        {
            let Some(found) = read_device(device) else {
                continue;
            };
            // One product code can cover variants (EL3062 and EL3062-0030, the variant in the
            // revision's low word): an article is kept by its name.
            match newest.get(&found.article) {
                Some(kept) if kept.revision >= found.revision => {}
                Some(_) => {
                    newest.insert(found.article.clone(), found);
                }
                None => {
                    order.push(found.article.clone());
                    newest.insert(found.article.clone(), found);
                }
            }
        }
        if order.is_empty() {
            return Err(crate::i18n::tr("The ESI file describes no device.").into());
        }
        let devices = order
            .into_iter()
            .filter_map(|article| newest.remove(&article))
            .collect();
        Ok(Esi {
            vendor_id,
            vendor_name,
            devices,
        })
    }
}

fn read_device(node: &Node) -> Option<Device> {
    let kind = node.child("Type")?;
    let article = kind.text.trim().to_owned();
    if article.is_empty() {
        return None;
    }
    let product_code = number(kind.attr("ProductCode"))? as u32;
    let revision = number(kind.attr("RevisionNo")).unwrap_or(0) as u32;
    let names: Vec<&Node> = node.all("Name").collect();
    let name = names
        .iter()
        .find(|n| n.attr("LcId") == "1033")
        .or(names.first())
        .map(|n| n.text.trim().to_owned())
        .unwrap_or_else(|| article.clone());
    let pdos = |tag: &str| -> Vec<Entry> {
        node.all(tag)
            .filter(|pdo| !pdo.attr("Sm").is_empty())
            .flat_map(|pdo| {
                let pdo_name = pdo
                    .child("Name")
                    .map(|n| n.text.trim().to_owned())
                    .unwrap_or_default();
                pdo.all("Entry")
                    .filter_map(|entry| {
                        let index = number(&entry.child("Index")?.text)? as u16;
                        let bits = number(&entry.child("BitLen")?.text)? as u32;
                        Some(Entry {
                            pdo: pdo_name.clone(),
                            name: entry
                                .child("Name")
                                .map(|n| n.text.trim().to_owned())
                                .unwrap_or_default(),
                            index,
                            sub: entry
                                .child("SubIndex")
                                .and_then(|n| number(&n.text))
                                .unwrap_or(0) as u8,
                            bits,
                            data_type: entry
                                .child("DataType")
                                .map(|n| n.text.trim().to_owned())
                                .unwrap_or_default(),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    Some(Device {
        article,
        name,
        product_code,
        revision,
        group: node
            .child("GroupType")
            .map(|n| n.text.trim().to_owned())
            .unwrap_or_default(),
        physics: node.attr("Physics").to_owned(),
        coe: node.path(&["Mailbox", "CoE"]).is_some(),
        outputs: pdos("RxPdo"),
        inputs: pdos("TxPdo"),
    })
}

/// The IEC type of an ESI data type with this many bits, when it has one.
pub fn iec_type(data_type: &str, bits: u32) -> Option<&'static str> {
    let kind = data_type.trim().to_ascii_uppercase();
    let found = match kind.as_str() {
        "BOOL" | "BIT" if bits == 1 => "BOOL",
        "SINT" | "INT8" => "SINT",
        "USINT" | "UINT8" => "USINT",
        "BYTE" | "BITARR8" => "BYTE",
        "INT" | "INT16" => "INT",
        "UINT" | "UINT16" => "UINT",
        "WORD" | "BITARR16" => "WORD",
        "DINT" | "INT32" => "DINT",
        "UDINT" | "UINT32" => "UDINT",
        "DWORD" | "BITARR32" => "DWORD",
        "REAL" | "FLOAT" => "REAL",
        "LINT" | "INT64" => "LINT",
        "ULINT" | "UINT64" => "ULINT",
        "LWORD" => "LWORD",
        "LREAL" | "DOUBLE" => "LREAL",
        _ => return None,
    };
    let width = match found {
        "BOOL" => 1,
        "SINT" | "USINT" | "BYTE" => 8,
        "INT" | "UINT" | "WORD" => 16,
        "DINT" | "UDINT" | "DWORD" | "REAL" => 32,
        _ => 64,
    };
    (width == bits).then_some(found)
}

/// The catalog entry for `device` (format 3): article, name, port (an E-bus terminal is a
/// module behind an EK1100, another device a slave on the EtherCAT line), the identity, the
/// process image in bytes and the entries under `[communication.ethercat]`. The identity is
/// what a scan reports (vendor and product code, no revision); the revision is in `source`.
pub fn catalog_toml(esi: &Esi, device: &Device, file: &str) -> String {
    let quoted = |text: &str| toml::Value::String(text.to_owned()).to_string();
    let (inputs, outputs) = device.bytes();
    let mut text = String::new();
    text.push_str(&format!("article = {}\n", quoted(&device.article)));
    text.push_str(&format!("name = {}\n", quoted(&device.name)));
    let module = device.on_ebus() && inputs + outputs > 0;
    text.push_str(&format!(
        "category = \"{}\"\n",
        if module { "io-module" } else { "device" }
    ));
    text.push_str(&format!(
        "source = {}\n\n",
        quoted(&format!(
            "ESI file {file} ({}), revision 0x{:08x}",
            esi.vendor_name, device.revision
        ))
    ));
    text.push_str("[[port]]\n");
    if device.on_ebus() {
        text.push_str("bus = \"beckhoff-ebus\"\nrole = \"module\"\n\n");
    } else {
        text.push_str("bus = \"ethercat\"\nrole = \"slave\"\n\n");
    }
    if module {
        text.push_str(&format!(
            "[process]\nkind = \"bytes\"\ninput_bytes = {inputs}\noutput_bytes = {outputs}\n\n"
        ));
    }
    text.push_str(&format!(
        "[identity.ethercat]\nvendor_id = 0x{:08x}\nproduct_code = 0x{:08x}\n\n",
        esi.vendor_id, device.product_code
    ));
    text.push_str("[communication.ethercat]\n");
    for (key, entries) in [("inputs", &device.inputs), ("outputs", &device.outputs)] {
        if entries.is_empty() {
            continue;
        }
        text.push_str(&format!("{key} = [\n"));
        for entry in entries.iter() {
            if entry.padding() {
                text.push_str(&format!("  {{ bits = {} }},\n", entry.bits));
            } else {
                text.push_str(&format!(
                    "  {{ pdo = {}, name = {}, index = 0x{:04x}, sub = {}, bits = {}, type = {} }},\n",
                    quoted(&entry.pdo),
                    quoted(&entry.name),
                    entry.index,
                    entry.sub,
                    entry.bits,
                    quoted(&entry.data_type)
                ));
            }
        }
        text.push_str("]\n");
    }
    text
}

/// The entries of a catalog entry's `[communication.ethercat]` (what [`catalog_toml`] writes):
/// inputs and outputs, none when it has none.
pub fn entries_of(communication: &serde_json::Value) -> Option<(Vec<Entry>, Vec<Entry>)> {
    communication
        .get("inputs")
        .or(communication.get("outputs"))?;
    let read = |key: &str| -> Vec<Entry> {
        communication[key]
            .as_array()
            .into_iter()
            .flatten()
            .map(|e| Entry {
                pdo: e["pdo"].as_str().unwrap_or("").to_owned(),
                name: e["name"].as_str().unwrap_or("").to_owned(),
                index: e["index"].as_u64().unwrap_or(0) as u16,
                sub: e["sub"].as_u64().unwrap_or(0) as u8,
                bits: e["bits"].as_u64().unwrap_or(0) as u32,
                data_type: e["type"].as_str().unwrap_or("").to_owned(),
            })
            .collect()
    };
    Some((read("inputs"), read("outputs")))
}

/// A file name for an article: letters, digits, `.`, `-` and `_` kept, the rest `_`.
pub fn file_name(article: &str) -> String {
    let name: String = article
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{}.toml", name.trim_start_matches('.'))
}

impl crate::Studio {
    /// An EtherCAT station's ESI import: read a maker's file, choose devices, save them as
    /// catalog entries for procerion-devices (`vendors/<maker>/devices/`).
    pub(crate) fn esi_ui(
        &mut self,
        ui: &mut eframe::egui::Ui,
        device: u64,
        coupler: &crate::io_topology::Coupler,
    ) {
        use crate::i18n::tr;
        use eframe::egui;
        let key = (device, coupler.id);
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(tr("Importer ESI-fil …"))
                .on_hover_text(tr("Leser ESI-filen (XML) fra produsenten: klemmene og boksene med identitet og standard-PDO-er. De du velger, lagres som enheter i katalogformatet, så klemmene får adresser per PDO-oppføring bak EK1100."))
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new().add_filter("ESI", &["xml", "XML"]).pick_file() {
                    let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    self.device_view.message = match std::fs::read(&path)
                        .map_err(|e| e.to_string())
                        .and_then(|bytes| Esi::parse(&decode(&bytes)))
                    {
                        Ok(esi) => {
                            let text = crate::i18n::format(
                                "{}: {} enheter i {}. Velg de som skal lagres i katalogen.",
                                &[&esi.vendor_name, &esi.devices.len().to_string(), &file],
                            );
                            self.device_view.esi.insert(key, (file, esi, Default::default()));
                            text
                        }
                        Err(error) => crate::i18n::format("ESI-filen kunne ikke leses: {}", &[&error]),
                    };
                }
            }
            if self.device_view.esi.contains_key(&key) && ui.button(tr("Lukk ESI-filen")).clicked() {
                self.device_view.esi.remove(&key);
            }
        });
        let Some((file, esi, chosen)) = self.device_view.esi.get_mut(&key) else {
            return;
        };
        let catalog = crate::device_catalog::active();
        let mut save = false;
        let mut own = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::i18n::format("{} ({}), produsent-ID {}", &[&esi.vendor_name, file, &esi.vendor_id.to_string()]));
            if ui.small_button(tr("Velg klemmer med data")).clicked() {
                *chosen = esi
                    .devices
                    .iter()
                    .filter(|d| d.on_ebus() && d.bytes() != (0, 0))
                    .map(|d| d.article.clone())
                    .collect();
            }
            if ui.small_button(tr("Velg ingen")).clicked() {
                chosen.clear();
            }
            own = ui
                .add_enabled(!chosen.is_empty(), egui::Button::new(crate::i18n::format("Legg {} til i egne enheter", &[&chosen.len().to_string()])))
                .on_hover_text(tr("Lagrer de valgte enhetene som egne enheter, som legges oppå modulkatalogen."))
                .clicked();
            save = ui
                .add_enabled(
                    !chosen.is_empty(),
                    egui::Button::new(crate::i18n::format("Lagre {} i katalogmappe …", &[&chosen.len().to_string()])),
                )
                .on_hover_text(tr("Skriver én enhetsfil per valgt enhet (artikkel.toml) i mappen du velger, typisk vendors/<produsent>/devices i procerion-devices. Bygg og tagg katalogen der, så kan Studio hente den."))
                .clicked();
        });
        egui::ScrollArea::vertical()
            .max_height(260.0)
            .id_salt(("esi", device, coupler.id))
            .show(ui, |ui| {
                egui::Grid::new(("esi-devices", device, coupler.id))
                    .striped(true)
                    .num_columns(6)
                    .show(ui, |ui| {
                        for heading in [
                            "",
                            tr("Artikkel"),
                            tr("Navn"),
                            tr("Inn"),
                            tr("Ut"),
                            tr("Katalogen"),
                        ] {
                            crate::theme::column(ui, heading);
                        }
                        ui.end_row();
                        for d in &esi.devices {
                            let mut on = chosen.contains(&d.article);
                            if ui.checkbox(&mut on, "").changed() {
                                if on {
                                    chosen.insert(d.article.clone());
                                } else {
                                    chosen.remove(&d.article);
                                }
                            }
                            ui.label(&d.article).on_hover_text(format!(
                                "0x{:08x} · rev 0x{:08x} · {}{}",
                                d.product_code,
                                d.revision,
                                if d.on_ebus() {
                                    tr("E-bus-klemme")
                                } else {
                                    tr("enhet på EtherCAT-kabelen")
                                },
                                if d.coe { " · CoE" } else { "" }
                            ));
                            ui.label(&d.name);
                            let (i, o) = d.bytes();
                            ui.label(format!("{i} B"));
                            ui.label(format!("{o} B"));
                            if catalog
                                .as_ref()
                                .is_some_and(|c| c.find(&d.article).is_some())
                            {
                                ui.label(tr("finnes"));
                            } else {
                                ui.weak("—");
                            }
                            ui.end_row();
                        }
                    });
            });
        if own {
            let base = crate::device_catalog::base();
            let mut written = 0;
            let mut failed = Vec::new();
            for d in esi.devices.iter().filter(|d| chosen.contains(&d.article)) {
                match crate::own_devices::save(&crate::own_devices::from_esi(esi, d, file, base.as_deref())) {
                    Ok(_) => written += 1,
                    Err(error) => failed.push(format!("{}: {error}", d.article)),
                }
            }
            self.device_view.message = if failed.is_empty() {
                crate::i18n::format("{} enheter er lagret som egne enheter.", &[&written.to_string()])
            } else {
                crate::i18n::format("Ikke lagret: {}", &[&failed.join("; ")])
            };
        }
        if save {
            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                let mut written = 0;
                let mut failed = Vec::new();
                for d in esi.devices.iter().filter(|d| chosen.contains(&d.article)) {
                    match std::fs::write(
                        folder.join(file_name(&d.article)),
                        catalog_toml(esi, d, file),
                    ) {
                        Ok(()) => written += 1,
                        Err(error) => failed.push(format!("{}: {error}", d.article)),
                    }
                }
                self.device_view.message = if failed.is_empty() {
                    crate::i18n::format(
                        "{} enhetsfiler lagret i {}",
                        &[&written.to_string(), &folder.display().to_string()],
                    )
                } else {
                    crate::i18n::format("Ikke lagret: {}", &[&failed.join("; ")])
                };
            }
        }
    }
}

/// One XML element: its name, attributes, text (without the large image data) and children.
#[derive(Debug, Default)]
struct Node {
    name: String,
    attrs: BTreeMap<String, String>,
    text: String,
    children: Vec<Node>,
}

impl Node {
    fn attr(&self, name: &str) -> &str {
        self.attrs.get(name).map_or("", String::as_str)
    }
    fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }
    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }
    fn path(&self, names: &[&str]) -> Option<&Node> {
        names.iter().try_fold(self, |node, name| node.child(name))
    }
}

/// Elements whose text is not kept (bitmaps, many kilobytes each).
fn skipped(name: &str) -> bool {
    name.starts_with("ImageData") || name == "Bitmap"
}

fn tree(text: &str) -> Result<Node, String> {
    use quick_xml::{events::Event, Reader};
    let mut reader = Reader::from_str(text);
    let mut stack = vec![Node::default()];
    let open = |node: &quick_xml::events::BytesStart,
                reader: &Reader<&[u8]>|
     -> Result<Node, String> {
        let mut attrs = BTreeMap::new();
        for attr in node.attributes() {
            let attr = attr.map_err(|e| e.to_string())?;
            let key = String::from_utf8_lossy(attr.key.local_name().as_ref()).into_owned();
            let value = attr
                .decoded_and_normalized_value(quick_xml::XmlVersion::Implicit1_0, reader.decoder())
                .map_err(|e| e.to_string())?
                .into_owned();
            attrs.insert(key, value);
        }
        Ok(Node {
            name: String::from_utf8_lossy(node.local_name().as_ref()).into_owned(),
            attrs,
            ..Node::default()
        })
    };
    loop {
        let position = reader.buffer_position();
        match reader
            .read_event()
            .map_err(|e| format!("XML at byte {position}: {e}"))?
        {
            Event::Start(ref node) => {
                if stack.len() > 64 {
                    return Err("The XML is nested too deeply.".into());
                }
                stack.push(open(node, &reader)?);
            }
            Event::Empty(ref node) => {
                let node = open(node, &reader)?;
                stack.last_mut().expect("root").children.push(node);
            }
            Event::Text(ref text) => {
                let top = stack.last_mut().expect("root");
                if !skipped(&top.name) {
                    top.text.push_str(&String::from_utf8_lossy(text.as_ref()));
                }
            }
            Event::GeneralRef(ref reference) => {
                let top = stack.last_mut().expect("root");
                let name = String::from_utf8_lossy(reference.as_ref()).into_owned();
                let resolved = match name.as_str() {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    other => other
                        .strip_prefix('#')
                        .and_then(|code| match code.strip_prefix('x') {
                            Some(hex) => u32::from_str_radix(hex, 16).ok(),
                            None => code.parse().ok(),
                        })
                        .and_then(char::from_u32),
                };
                if let Some(c) = resolved {
                    top.text.push(c);
                }
            }
            Event::CData(ref data) => {
                let top = stack.last_mut().expect("root");
                if !skipped(&top.name) {
                    top.text.push_str(&String::from_utf8_lossy(data.as_ref()));
                }
            }
            Event::End(_) => {
                let node = stack.pop().expect("open element");
                stack
                    .last_mut()
                    .ok_or("An end tag has no start.")?
                    .children
                    .push(node);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if stack.len() != 1 {
        return Err("The XML ends inside an element.".into());
    }
    Ok(stack.pop().expect("root"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A small ESI file written for the tests (vendor 0xFFF0 is made up), in the shape of
    /// Beckhoff's: two revisions of a digital input terminal without a mailbox, an analog input
    /// terminal with a status word and padding and an alternative PDO, an output terminal, and a
    /// box on its own cable.
    pub const SAMPLE: &str = r##"<?xml version="1.0" encoding="ISO-8859-1"?>
<EtherCATInfo Version="1.2">
  <Vendor><Id>#xfff0</Id><Name>Example Automation &amp; Co</Name><ImageData16x14>424D</ImageData16x14></Vendor>
  <Descriptions>
    <Devices>
      <Device Physics="KK">
        <Type ProductCode="#x00010001" RevisionNo="#x00100000">XT1008</Type>
        <Name LcId="1031"><![CDATA[XT1008 8K. Dig. Eingang]]></Name>
        <Name LcId="1033"><![CDATA[XT1008 8Ch. Dig. Input 24V]]></Name>
        <GroupType>DigIn</GroupType>
        <Sm DefaultSize="1" StartAddress="#x1000" ControlByte="0" Enable="1">Inputs</Sm>
        <TxPdo Fixed="1" Sm="0"><Index>#x1a00</Index><Name>Channel 1</Name>
          <Entry><Index>#x6000</Index><SubIndex>1</SubIndex><BitLen>1</BitLen><Name>Input</Name><DataType>BOOL</DataType></Entry></TxPdo>
        <TxPdo Fixed="1" Sm="0"><Index>#x1a01</Index><Name>Channel 2</Name>
          <Entry><Index>#x6010</Index><SubIndex>1</SubIndex><BitLen>1</BitLen><Name>Input</Name><DataType>BOOL</DataType></Entry></TxPdo>
      </Device>
      <Device Physics="KK">
        <Type ProductCode="#x00010001" RevisionNo="#x00110000">XT1008</Type>
        <Name LcId="1033"><![CDATA[XT1008 8Ch. Dig. Input 24V, newer]]></Name>
        <GroupType>DigIn</GroupType>
        <TxPdo Fixed="1" Sm="0"><Index>#x1a00</Index><Name>Channel 1</Name>
          <Entry><Index>#x6000</Index><SubIndex>1</SubIndex><BitLen>1</BitLen><Name>Input</Name><DataType>BOOL</DataType></Entry></TxPdo>
        <TxPdo Fixed="1" Sm="0"><Index>#x1a01</Index><Name>Channel 2</Name>
          <Entry><Index>#x6010</Index><SubIndex>1</SubIndex><BitLen>1</BitLen><Name>Input</Name><DataType>BOOL</DataType></Entry></TxPdo>
        <TxPdo Fixed="1" Sm="0"><Index>#x1a02</Index><Name>Channel 3</Name>
          <Entry><Index>#x6020</Index><SubIndex>1</SubIndex><BitLen>1</BitLen><Name>Input</Name><DataType>BOOL</DataType></Entry></TxPdo>
      </Device>
      <Device Physics="KK">
        <Type ProductCode="#x00020002" RevisionNo="#x00100000">XT3062</Type>
        <Name LcId="1033">XT3062 2Ch. Ana. Input 0-10V</Name>
        <GroupType>AnaIn</GroupType>
        <TxPdo Fixed="1" Sm="3"><Index>#x1a00</Index><Name>AI Standard Channel 1</Name>
          <Entry><Index>#x6000</Index><SubIndex>1</SubIndex><BitLen>1</BitLen><Name>Status__Underrange</Name><DataType>BOOL</DataType></Entry>
          <Entry><Index>#x6000</Index><SubIndex>3</SubIndex><BitLen>2</BitLen><Name>Status__Limit 1</Name><DataType>BIT2</DataType></Entry>
          <Entry><Index>#x0</Index><BitLen>13</BitLen></Entry>
          <Entry><Index>#x6000</Index><SubIndex>17</SubIndex><BitLen>16</BitLen><Name>Value</Name><DataType DScale="0-10">INT</DataType></Entry></TxPdo>
        <TxPdo Fixed="1"><Index>#x1a01</Index><Name>AI Compact Channel 1</Name>
          <Entry><Index>#x6000</Index><SubIndex>17</SubIndex><BitLen>16</BitLen><Name>Value</Name><DataType>INT</DataType></Entry></TxPdo>
        <TxPdo Fixed="1" Sm="3"><Index>#x1a02</Index><Name>AI Standard Channel 2</Name>
          <Entry><Index>#x6010</Index><SubIndex>1</SubIndex><BitLen>1</BitLen><Name>Status__Underrange</Name><DataType>BOOL</DataType></Entry>
          <Entry><Index>#x6010</Index><SubIndex>3</SubIndex><BitLen>2</BitLen><Name>Status__Limit 1</Name><DataType>BIT2</DataType></Entry>
          <Entry><Index>#x0</Index><BitLen>13</BitLen></Entry>
          <Entry><Index>#x6010</Index><SubIndex>17</SubIndex><BitLen>16</BitLen><Name>Value</Name><DataType>INT</DataType></Entry></TxPdo>
        <Mailbox DataLinkLayer="true"><CoE SdoInfo="1" PdoAssign="1"/></Mailbox>
      </Device>
      <Device Physics="KK">
        <Type ProductCode="#x00030003" RevisionNo="#x00100000">XT2004</Type>
        <Name LcId="1033">XT2004 4Ch. Dig. Output 24V</Name>
        <RxPdo Fixed="1" Sm="0"><Index>#x1600</Index><Name>Channel 1</Name>
          <Entry><Index>#x7000</Index><SubIndex>1</SubIndex><BitLen>1</BitLen><Name>Output</Name><DataType>BOOL</DataType></Entry></RxPdo>
        <RxPdo Fixed="1" Sm="0"><Index>#x1601</Index><Name>Channel 2</Name>
          <Entry><Index>#x7010</Index><SubIndex>1</SubIndex><BitLen>1</BitLen><Name>Output</Name><DataType>BOOL</DataType></Entry></RxPdo>
      </Device>
      <Device Physics="YY">
        <Type ProductCode="#x00040004" RevisionNo="#x00100000">XB4002</Type>
        <Name LcId="1033">XB4002 Box with 2 AO</Name>
        <RxPdo Sm="2"><Index>#x1600</Index><Name>AO Outputs</Name>
          <Entry><Index>#x7000</Index><SubIndex>1</SubIndex><BitLen>16</BitLen><Name>Analog output 1</Name><DataType>INT</DataType></Entry>
          <Entry><Index>#x7000</Index><SubIndex>2</SubIndex><BitLen>16</BitLen><Name>Analog output 2</Name><DataType>INT</DataType></Entry></RxPdo>
      </Device>
    </Devices>
  </Descriptions>
</EtherCATInfo>
"##;

    #[test]
    fn devices_are_read_with_their_default_pdos_and_the_newest_revision() {
        let esi = Esi::parse(&decode(SAMPLE.as_bytes())).unwrap();
        assert_eq!(
            (esi.vendor_id, esi.vendor_name.as_str()),
            (0xfff0, "Example Automation & Co")
        );
        let articles: Vec<&str> = esi.devices.iter().map(|d| d.article.as_str()).collect();
        assert_eq!(articles, ["XT1008", "XT3062", "XT2004", "XB4002"]);
        let din = &esi.devices[0];
        assert_eq!(
            (din.revision, din.name.as_str()),
            (0x0011_0000, "XT1008 8Ch. Dig. Input 24V, newer")
        );
        assert_eq!(din.inputs.len(), 3);
        assert_eq!(din.bytes(), (1, 0));
        assert!(din.on_ebus() && !din.coe);
        let ai = &esi.devices[1];
        assert!(ai.coe);
        // The compact PDO has no Sm: not in the default assignment.
        assert_eq!(ai.inputs.len(), 8);
        assert_eq!(ai.bytes(), (8, 0));
        assert!(ai.inputs[2].padding() && ai.inputs[2].bits == 13);
        assert_eq!(
            (
                ai.inputs[3].pdo.as_str(),
                ai.inputs[3].name.as_str(),
                ai.inputs[3].index,
                ai.inputs[3].sub
            ),
            ("AI Standard Channel 1", "Value", 0x6000, 17)
        );
        assert_eq!(esi.devices[2].bytes(), (0, 1));
        assert!(!esi.devices[3].on_ebus());
        assert_eq!(esi.devices[3].bytes(), (0, 4));
        assert!(
            Esi::parse("<EtherCATInfo><Vendor><Id>2</Id></Vendor></EtherCATInfo>")
                .unwrap_err()
                .contains("no device")
        );
        assert!(Esi::parse("<Other/>").is_err());
    }

    #[test]
    fn a_catalog_entry_is_written_that_the_catalog_reads_back() {
        let esi = Esi::parse(SAMPLE).unwrap();
        let text = catalog_toml(&esi, &esi.devices[1], "Example XT3xxx.xml");
        let value: toml::Value = toml::from_str(&text).unwrap();
        assert_eq!(value["article"].as_str(), Some("XT3062"));
        assert_eq!(value["category"].as_str(), Some("io-module"));
        assert_eq!(value["port"][0]["bus"].as_str(), Some("beckhoff-ebus"));
        assert_eq!(value["process"]["input_bytes"].as_integer(), Some(8));
        assert_eq!(
            value["identity"]["ethercat"]["product_code"].as_integer(),
            Some(0x0002_0002)
        );
        let json = serde_json::to_value(&value["communication"]["ethercat"]).unwrap();
        let (inputs, outputs) = entries_of(&json).unwrap();
        assert_eq!(
            inputs,
            esi.devices[1]
                .inputs
                .iter()
                .map(|e| if e.padding() {
                    Entry {
                        pdo: String::new(),
                        name: String::new(),
                        index: 0,
                        sub: 0,
                        bits: e.bits,
                        data_type: String::new(),
                    }
                } else {
                    e.clone()
                })
                .collect::<Vec<_>>()
        );
        assert!(outputs.is_empty());
        // A box on its own cable is a device on the line, without [process].
        let text = catalog_toml(&esi, &esi.devices[3], "x.xml");
        let value: toml::Value = toml::from_str(&text).unwrap();
        assert_eq!(value["category"].as_str(), Some("device"));
        assert_eq!(value["port"][0]["bus"].as_str(), Some("ethercat"));
        assert!(value.get("process").is_none());
    }

    #[test]
    fn data_types_become_iec_types_when_the_width_fits() {
        assert_eq!(iec_type("BOOL", 1), Some("BOOL"));
        assert_eq!(iec_type("INT", 16), Some("INT"));
        assert_eq!(iec_type("UINT32", 32), Some("UDINT"));
        assert_eq!(iec_type("INT", 8), None);
        assert_eq!(iec_type("BIT2", 2), None);
    }

    /// A maker's own file, read whole (not in the repository): `PROCERION_ESI` = an absolute
    /// path to an ESI file.
    #[test]
    #[ignore]
    fn a_makers_file_is_read() {
        let path = std::env::var("PROCERION_ESI").expect("PROCERION_ESI");
        let esi = Esi::parse(&decode(&std::fs::read(&path).unwrap())).unwrap();
        for device in &esi.devices {
            let (i, o) = device.bytes();
            println!(
                "{} 0x{:08x} rev 0x{:08x} {} in {i} out {o} ({} entries)",
                device.article,
                device.product_code,
                device.revision,
                device.physics,
                device.inputs.len() + device.outputs.len()
            );
        }
        assert!(!esi.devices.is_empty());
        // With PROCERION_ESI_OUT (a folder) and PROCERION_ESI_ARTICLES (comma-separated), the
        // chosen devices are written as catalog entries, as "Save in catalog folder" does.
        if let (Ok(folder), Ok(articles)) = (
            std::env::var("PROCERION_ESI_OUT"),
            std::env::var("PROCERION_ESI_ARTICLES"),
        ) {
            let file = std::path::Path::new(&path)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            for article in articles.split(',') {
                if let Some(device) = esi.devices.iter().find(|d| d.article == article.trim()) {
                    std::fs::write(
                        std::path::Path::new(&folder).join(file_name(&device.article)),
                        catalog_toml(&esi, device, &file),
                    )
                    .unwrap();
                    println!("wrote {}", device.article);
                }
            }
        }
    }
}
