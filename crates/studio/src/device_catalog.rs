//! The device catalog (the `procerion-devices` repository): manufacturers, the buses devices
//! connect through, and the devices themselves – controllers, couplers and I/O modules with
//! their ports, process images, descriptions, Procerion blocks and drawings.
//!
//! A device hangs below another when one of its ports and one of the other's ports are on the
//! same bus, with the roles the bus links (head → module on a backplane, client → server on
//! Modbus TCP, master → slave on EtherCAT). So a 750-400 fits every WAGO controller and coupler
//! with a K-bus, and an EtherCAT coupler only below an EtherCAT master.
//!
//! Studio fetches a tagged version with Git, checks every file against the SHA-256 in
//! `catalog.toml` and uses it before the built-in table in `io_addresses`. The catalog is data
//! only: nothing in it is executed, the drawings are an SVG subset Studio draws itself (`device_drawing`),
//! and block calls are checked before use.
pub use crate::device_drawing::{parse_drawing, Drawing};
use crate::io_addresses::ModuleKind;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex, Once, RwLock},
};

/// Where the catalog is fetched from until it is published on GitHub.
pub const DEFAULT_URL: &str = "https://github.com/Procerion/procerion-devices.git";
/// The catalog version this Studio uses unless another is set.
pub const DEFAULT_VERSION: &str = "v3.7.0";
/// The manufacturer whose article numbers Studio's projects use today (`750-466`).
pub const WAGO: &str = "wago";
/// The catalog formats Studio reads. Format 3 adds how to talk to a device (identity,
/// communication, channels and points; see docs/FELTBUSS-OG-ENHETSPAKKER.md) to format 2.
const FORMATS: [u32; 2] = [2, 3];
fn cache() -> PathBuf {
    plc_studio::state::path("device-catalog")
}
const MAX_FILES: usize = 4000;
/// A PROFINET coupler with every module its GSDML allows, their records and the settings in
/// them is over a MiB (the WAGO 750-375: 1.2 MiB).
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// A Procerion block for a complex module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub fb: &'static str,
    pub library: &'static str,
    pub inputs: &'static str,
}

/// A manufacturer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vendor {
    pub id: String,
    pub name: String,
}

/// A bus devices connect through: a backplane, a fieldbus or a network protocol.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bus {
    pub id: String,
    pub name: String,
    /// `backplane`, `fieldbus` or `network`.
    pub kind: String,
    /// The manufacturer of a proprietary bus.
    pub vendor: Option<String>,
    /// How the modules' data lie in the process image; Studio knows `wago-750`.
    pub layout: Option<String>,
    /// The roles that connect: (upstream, downstream), for example (head, module).
    pub links: Vec<(String, String)>,
    pub description: BTreeMap<String, String>,
}

/// What a device is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Controller,
    Coupler,
    IoModule,
    Gateway,
    Device,
}

impl Category {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "controller" => Self::Controller,
            "coupler" => Self::Coupler,
            "io-module" => Self::IoModule,
            "gateway" => Self::Gateway,
            "device" => Self::Device,
            _ => return None,
        })
    }
}

/// A device's place on a bus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    pub bus: String,
    pub role: String,
}

/// Which way a channel's data goes, seen from the controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Input,
    Output,
    InOut,
}

/// One channel of a module, or one point of a field device, in the model every protocol shares
/// (format 3). Studio makes addresses, variables, Watch and HMI from it without knowing the
/// protocol; `protocol` holds what only the bus driver reads, passed on as it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    /// The name, `{n}` numbered 1..=count (`DI{n}` → DI1, DI2 …).
    pub name: String,
    pub count: u16,
    pub direction: Direction,
    /// The IEC type the program sees.
    pub kind: String,
    pub unit: Option<String>,
    /// Raw value × scale + offset is the value the program sees.
    pub scale: Option<f64>,
    pub offset: Option<f64>,
    /// A point of a field device (a register, an object) rather than a module's channel.
    pub point: bool,
    pub description: BTreeMap<String, String>,
    /// Per protocol (`modbus`, `ethercat`, `bacnet` …): the driver's own fields.
    pub protocol: BTreeMap<String, serde_json::Value>,
}

impl Channel {
    /// The channel names, with `{n}` numbered.
    #[allow(dead_code)] // The device view lists them (F0, generic "+ Device").
    pub fn names(&self) -> Vec<String> {
        if self.name.contains("{n}") {
            (1..=self.count).map(|n| self.name.replace("{n}", &n.to_string())).collect()
        } else {
            vec![self.name.clone()]
        }
    }
}

/// One device of the catalog.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub vendor: String,
    pub article: String,
    pub name: String,
    pub category: Category,
    pub ports: Vec<Port>,
    /// The process image of an I/O module.
    pub kind: Option<ModuleKind>,
    /// The most modules a controller or coupler takes on its backplane.
    pub max_modules: Option<u16>,
    pub block: Option<Block>,
    pub description: BTreeMap<String, String>,
    pub source: Option<String>,
    pub drawing: Option<Drawing>,
    /// Format 3, per protocol: what a scan recognises the device by (EtherCAT vendor_id and
    /// product_code, EtherNet/IP vendor_id/device_type/product_code, BACnet vendor_id …).
    pub identity: BTreeMap<String, BTreeMap<String, serde_json::Value>>,
    /// Format 3, per protocol: how the bus driver talks to the device (a coupler's register
    /// map, watchdog, module list …), passed on as it is.
    pub communication: BTreeMap<String, serde_json::Value>,
    /// Format 3: the device's channels or points.
    pub channels: Vec<Channel>,
    /// Format 3, per protocol: how the device's state becomes quality and status.
    pub diagnostics: BTreeMap<String, serde_json::Value>,
}

/// A text in the current language, else Norwegian or English.
fn localised(texts: &BTreeMap<String, String>) -> Option<&str> {
    [crate::i18n::code(), "nb", "en"]
        .iter()
        .find_map(|code| texts.get(*code))
        .map(String::as_str)
}

impl Entry {
    pub fn description(&self) -> Option<&str> {
        localised(&self.description)
    }
}

impl Bus {
    pub fn description(&self) -> Option<&str> {
        localised(&self.description)
    }
}

/// A checked catalog.
#[derive(Clone, Debug, PartialEq)]
pub struct Catalog {
    pub version: String,
    pub vendors: BTreeMap<String, Vendor>,
    pub buses: BTreeMap<String, Bus>,
    /// By (manufacturer, article).
    pub devices: BTreeMap<(String, String), Entry>,
    /// The devices that come from the user's own folder ([`with_own`]), not the fetched catalog.
    pub own: std::collections::BTreeSet<(String, String)>,
    /// Own device files that could not be used, with the reason.
    pub own_problems: Vec<String>,
}

impl Catalog {
    /// A WAGO device by article number ("750-466").
    pub fn wago(&self, article: &str) -> Option<&Entry> {
        self.device(WAGO, article)
    }

    /// A device of any manufacturer.
    pub fn device(&self, vendor: &str, article: &str) -> Option<&Entry> {
        self.devices.get(&(vendor.to_owned(), article.to_owned()))
    }

    /// The device for a module text in a project ("750-466", "WAGO 750-466/000-000"), else
    /// the device of any manufacturer with that article ("EK1100").
    pub fn find(&self, model: &str) -> Option<&Entry> {
        if let Some(entry) = crate::io_addresses::article(model).and_then(|a| self.wago(&a)) {
            return Some(entry);
        }
        let model = model.trim();
        self.devices
            .values()
            .find(|e| e.vendor != WAGO && e.article.eq_ignore_ascii_case(model))
    }

    /// The device a scan found, by its identity for `protocol`: every key the catalog's
    /// `[identity.<protocol>]` has must match (EtherCAT `vendor_id` and `product_code`,
    /// PROFINET `vendor_id` and `device_id`, BACnet `vendor_id` and `model_name`).
    /// Numbers match whether written as numbers or texts ("0x2"); texts without regard to
    /// case and spaces at the ends.
    pub fn by_identity(
        &self,
        protocol: &str,
        found: &BTreeMap<String, serde_json::Value>,
    ) -> Option<&Entry> {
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
        let same = |a: &serde_json::Value, b: &serde_json::Value| match (number(a), number(b)) {
            (Some(x), Some(y)) => x == y,
            _ => match (a.as_str(), b.as_str()) {
                (Some(x), Some(y)) => x.trim().eq_ignore_ascii_case(y.trim()),
                _ => a == b,
            },
        };
        self.devices.values().find(|entry| {
            entry.identity.get(protocol).is_some_and(|wanted| {
                // A module ident alone names a terminal, not a device on the line: EtherCAT
                // needs the product code, PROFINET the device ID (from its GSDML), BACnet the
                // model name (its vendor ID names only the maker).
                (wanted.contains_key("product_code")
                    || wanted.contains_key("device_id")
                    || wanted.contains_key("model_name"))
                    && wanted
                        .iter()
                        .all(|(key, value)| found.get(key).is_some_and(|f| same(f, value)))
            })
        })
    }

    /// The couplers, by manufacturer name.
    pub fn couplers(&self) -> Vec<(String, Vec<&Entry>)> {
        let mut by_vendor: BTreeMap<String, Vec<&Entry>> = BTreeMap::new();
        // Field devices with points over Modbus (F1) are added the same way.
        for entry in self.devices.values().filter(|e| {
            e.category == Category::Coupler
                || crate::field_points::is_field_device(e)
                || crate::eip_view::is_catalog_adapter(e)
        }) {
            let name = self.vendors.get(&entry.vendor).map_or(entry.vendor.clone(), |v| v.name.clone());
            by_vendor.entry(name).or_default().push(entry);
        }
        by_vendor.into_iter().collect()
    }

    /// The I/O modules of a manufacturer.
    #[cfg(test)]
    pub fn modules<'a>(&'a self, vendor: &'a str) -> impl Iterator<Item = &'a Entry> + 'a {
        self.devices
            .values()
            .filter(move |e| e.vendor == vendor && e.category == Category::IoModule)
    }

    /// The bus `child` hangs below `parent` through, if it can: a port of each on the same bus
    /// with roles the bus links (parent upstream, child downstream).
    pub fn link<'a>(&'a self, child: &Entry, parent: &Entry) -> Option<&'a Bus> {
        child.ports.iter().find_map(|down| {
            let bus = self.buses.get(&down.bus)?;
            parent
                .ports
                .iter()
                .any(|up| {
                    up.bus == down.bus
                        && bus
                            .links
                            .iter()
                            .any(|(u, d)| *u == up.role && *d == down.role)
                })
                .then_some(bus)
        })
    }

    /// The I/O modules that fit on the backplane of a controller or coupler.
    pub fn modules_for<'a>(&'a self, head: &'a Entry) -> Vec<&'a Entry> {
        self.devices
            .values()
            .filter(|e| e.category == Category::IoModule)
            .filter(|e| {
                self.link(e, head)
                    .is_some_and(|bus| bus.kind == "backplane")
            })
            .collect()
    }

    /// The buses a device is on, as "name (role)".
    pub fn port_names(&self, entry: &Entry) -> Vec<String> {
        entry
            .ports
            .iter()
            .map(|p| {
                let name = self.buses.get(&p.bus).map_or(p.bus.as_str(), |b| &b.name);
                format!("{name} ({})", p.role)
            })
            .collect()
    }
}

#[derive(Deserialize)]
struct Manifest {
    format: u32,
    version: String,
    #[serde(default)]
    file: Vec<ManifestFile>,
}

#[derive(Deserialize)]
struct ManifestFile {
    path: String,
    sha256: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VendorFile {
    id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LinkFile {
    upstream: String,
    downstream: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BusFile {
    id: String,
    name: String,
    kind: String,
    vendor: Option<String>,
    layout: Option<String>,
    #[serde(default)]
    link: Vec<LinkFile>,
    #[serde(default)]
    description: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PortFile {
    bus: String,
    role: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProcessFile {
    kind: String,
    #[serde(default)]
    inputs: u8,
    #[serde(default)]
    outputs: u8,
    #[serde(default)]
    diagnostics: bool,
    #[serde(default)]
    input_bytes: u16,
    #[serde(default)]
    output_bytes: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeviceFile {
    article: String,
    name: String,
    category: String,
    note: Option<String>,
    source: Option<String>,
    max_modules: Option<u16>,
    #[serde(default)]
    port: Vec<PortFile>,
    process: Option<ProcessFile>,
    block: Option<BlockFile>,
    #[serde(default)]
    description: BTreeMap<String, String>,
    // Format 3.
    #[serde(default)]
    identity: BTreeMap<String, toml::value::Table>,
    #[serde(default)]
    communication: BTreeMap<String, toml::Value>,
    #[serde(default)]
    channel: Vec<ChannelFile>,
    #[serde(default)]
    point: Vec<ChannelFile>,
    #[serde(default)]
    diagnostics: BTreeMap<String, toml::Value>,
}

/// A channel or point: the shared fields, and a table per protocol for the rest.
#[derive(Deserialize)]
struct ChannelFile {
    name: String,
    #[serde(default = "one")]
    count: u16,
    direction: String,
    #[serde(rename = "type")]
    kind: String,
    unit: Option<String>,
    scale: Option<f64>,
    offset: Option<f64>,
    #[serde(default)]
    description: BTreeMap<String, String>,
    #[serde(flatten)]
    protocol: BTreeMap<String, toml::Value>,
}

fn one() -> u16 {
    1
}

/// TOML as JSON, for the bus drivers (TOML dates become text).
fn json(value: toml::Value) -> serde_json::Value {
    match value {
        toml::Value::String(s) => s.into(),
        toml::Value::Integer(i) => i.into(),
        toml::Value::Float(f) => serde_json::Number::from_f64(f).map_or(serde_json::Value::Null, Into::into),
        toml::Value::Boolean(b) => b.into(),
        toml::Value::Datetime(d) => d.to_string().into(),
        toml::Value::Array(items) => items.into_iter().map(json).collect(),
        toml::Value::Table(table) => table.into_iter().map(|(k, v)| (k, json(v))).collect(),
    }
}

/// The IEC types a channel or point can have.
const CHANNEL_TYPES: [&str; 18] = [
    "BOOL", "SINT", "INT", "DINT", "LINT", "USINT", "UINT", "UDINT", "ULINT", "BYTE", "WORD",
    "DWORD", "LWORD", "REAL", "LREAL", "TIME", "STRING", "ARRAY OF BYTE",
];

/// The format 3 parts of a device, checked.
struct Communication {
    identity: BTreeMap<String, BTreeMap<String, serde_json::Value>>,
    communication: BTreeMap<String, serde_json::Value>,
    channels: Vec<Channel>,
    diagnostics: BTreeMap<String, serde_json::Value>,
}

/// Checks and converts the format 3 parts of a device file.
fn communication_parts(at: &str, file: &mut DeviceFile) -> Result<Communication, String> {
    let mut identity = BTreeMap::new();
    for (protocol, table) in std::mem::take(&mut file.identity) {
        if !valid_id(&protocol) || table.is_empty() || table.len() > 16 {
            return Err(format!("{at}: identity.{protocol} is not valid"));
        }
        let mut keys = BTreeMap::new();
        for (key, value) in table {
            if !matches!(value, toml::Value::String(_) | toml::Value::Integer(_)) {
                return Err(format!("{at}: identity.{protocol}.{key} must be text or a number"));
            }
            keys.insert(key, json(value));
        }
        identity.insert(protocol, keys);
    }
    let tables = |what: &str, map: BTreeMap<String, toml::Value>| -> Result<BTreeMap<String, serde_json::Value>, String> {
        map.into_iter()
            .map(|(protocol, value)| {
                if !valid_id(&protocol) || !value.is_table() {
                    return Err(format!("{at}: {what}.{protocol} must be a table named after a protocol"));
                }
                Ok((protocol, json(value)))
            })
            .collect()
    };
    let communication = tables("communication", std::mem::take(&mut file.communication))?;
    let diagnostics = tables("diagnostics", std::mem::take(&mut file.diagnostics))?;
    let mut channels = Vec::new();
    let lists = [(std::mem::take(&mut file.channel), false), (std::mem::take(&mut file.point), true)];
    for (list, point) in lists {
        for channel in list {
            let label = if point { "point" } else { "channel" };
            let plain = channel.name.replace("{n}", "1");
            if !identifier(&plain) || channel.name.matches("{n}").count() > 1 {
                return Err(format!("{at}: {label} name {} is not valid", channel.name));
            }
            if !(1..=256).contains(&channel.count) || (point && channel.count != 1) {
                return Err(format!("{at}: {label} {}: count must be 1–256 (1 for a point)", channel.name));
            }
            let direction = match channel.direction.as_str() {
                "input" => Direction::Input,
                "output" => Direction::Output,
                "inout" => Direction::InOut,
                other => return Err(format!("{at}: {label} {}: direction {other} is not valid", channel.name)),
            };
            if !CHANNEL_TYPES.contains(&channel.kind.as_str()) {
                return Err(format!("{at}: {label} {}: type {} is not valid", channel.name, channel.kind));
            }
            if channel.scale.is_some_and(|s| !s.is_finite() || s == 0.) || channel.offset.is_some_and(|o| !o.is_finite()) {
                return Err(format!("{at}: {label} {}: scale and offset must be finite (scale not 0)", channel.name));
            }
            if channel.unit.as_ref().is_some_and(|u| u.chars().count() > 16) {
                return Err(format!("{at}: {label} {}: the unit is too long", channel.name));
            }
            let protocol = tables(label, channel.protocol)?;
            channels.push(Channel {
                name: channel.name,
                count: channel.count,
                direction,
                kind: channel.kind,
                unit: channel.unit,
                scale: channel.scale,
                offset: channel.offset,
                point,
                description: descriptions(channel.description),
                protocol,
            });
        }
    }
    if channels.len() > 1024 {
        return Err(format!("{at}: more than 1024 channels and points"));
    }
    Ok(Communication { identity, communication, channels, diagnostics })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BlockFile {
    fb: String,
    library: String,
    #[serde(default)]
    inputs: String,
}

/// A manufacturer, bus or role name: lowercase letters, digits and `-`.
fn valid_id(id: &str) -> bool {
    (1..=40).contains(&id.len())
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// An article or order number: letters, digits, `-` and `.`, not starting with a dot.
fn valid_article(article: &str) -> bool {
    (1..=40).contains(&article.len())
        && !article.starts_with(['.', '-'])
        && article
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
}

fn identifier(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && text.len() <= 64
}

/// The extra inputs of a block call: empty, or `, Name := VALUE` repeated, where VALUE is
/// TRUE, FALSE or a whole number.
fn valid_inputs(text: &str) -> bool {
    if text.is_empty() {
        return true;
    }
    let Some(rest) = text.strip_prefix(", ") else {
        return false;
    };
    rest.split(", ").all(|pair| {
        pair.split_once(" := ").is_some_and(|(name, value)| {
            identifier(name)
                && (value == "TRUE"
                    || value == "FALSE"
                    || (!value.is_empty()
                        && value.len() <= 10
                        && value.chars().all(|c| c.is_ascii_digit())))
        })
    })
}

fn descriptions(texts: BTreeMap<String, String>) -> BTreeMap<String, String> {
    texts
        .into_iter()
        .filter(|(code, text)| {
            matches!(code.as_str(), "nb" | "en" | "de" | "fr") && text.len() <= 1000
        })
        .collect()
}

/// Keeps one copy of each text for the process (the module kinds use `&'static str`).
fn intern(text: &str) -> &'static str {
    static TEXTS: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut texts = TEXTS.lock().unwrap_or_else(|e| e.into_inner());
    let set = texts.get_or_insert_with(HashSet::new);
    if let Some(existing) = set.get(text) {
        return existing;
    }
    let leaked: &'static str = Box::leak(text.to_owned().into_boxed_str());
    set.insert(leaked);
    leaked
}

fn read_limited(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(format!("{}: larger than 1 MiB", path.display()));
    }
    Ok(bytes)
}

fn bus(text: &str, id: &str) -> Result<Bus, String> {
    let file: BusFile = toml::from_str(text).map_err(|e| format!("bus {id}: {e}"))?;
    if file.id != id {
        return Err(format!("bus {id}: the file says {}", file.id));
    }
    if !matches!(file.kind.as_str(), "backplane" | "fieldbus" | "network") {
        return Err(format!("bus {id}: kind {} is not valid", file.kind));
    }
    if file.name.trim().is_empty() || file.name.len() > 120 {
        return Err(format!("bus {id}: the name must be 1–120 characters"));
    }
    if file.link.is_empty()
        || file
            .link
            .iter()
            .any(|l| !valid_id(&l.upstream) || !valid_id(&l.downstream))
    {
        return Err(format!("bus {id}: the links are not valid"));
    }
    Ok(Bus {
        id: file.id,
        name: file.name,
        kind: file.kind,
        vendor: file.vendor,
        layout: file.layout,
        links: file
            .link
            .into_iter()
            .map(|l| (l.upstream, l.downstream))
            .collect(),
        description: descriptions(file.description),
    })
}

fn process(file: ProcessFile, note: Option<&'static str>) -> Option<ModuleKind> {
    Some(match file.kind.as_str() {
        "digital" | "analog" if file.inputs > 64 || file.outputs > 64 => return None,
        "digital" if file.inputs + file.outputs > 0 => ModuleKind::Digital {
            inputs: file.inputs,
            outputs: file.outputs,
            diagnostics: file.diagnostics,
        },
        "analog" if file.inputs + file.outputs > 0 => ModuleKind::Analog {
            inputs: file.inputs,
            outputs: file.outputs,
        },
        "bytes"
            if file.input_bytes <= 256
                && file.output_bytes <= 256
                && file.input_bytes + file.output_bytes > 0 =>
        {
            ModuleKind::Bytes {
                input_bytes: file.input_bytes,
                output_bytes: file.output_bytes,
                block: note,
            }
        }
        _ => return None,
    })
}

fn device(
    text: &str,
    vendor: &str,
    article: &str,
    buses: &BTreeMap<String, Bus>,
    format: u32,
) -> Result<Entry, String> {
    let at = format!("{vendor}/{article}");
    let mut file: DeviceFile = toml::from_str(text).map_err(|e| format!("{at}: {e}"))?;
    let format_three = !file.identity.is_empty()
        || !file.communication.is_empty()
        || !file.channel.is_empty()
        || !file.point.is_empty()
        || !file.diagnostics.is_empty();
    if format_three && format < 3 {
        return Err(format!("{at}: identity, communication, channels and points need catalog format 3"));
    }
    let Communication { identity, communication, channels, diagnostics } = communication_parts(&at, &mut file)?;
    if file.article != article {
        return Err(format!("{at}: the file says {}", file.article));
    }
    if file.name.trim().is_empty() || file.name.len() > 120 {
        return Err(format!("{at}: the name must be 1–120 characters"));
    }
    let category = Category::parse(&file.category)
        .ok_or_else(|| format!("{at}: category {} is not valid", file.category))?;
    let mut ports = Vec::new();
    for port in file.port {
        let known = buses.get(&port.bus).is_some_and(|bus| {
            bus.links
                .iter()
                .any(|(u, d)| *u == port.role || *d == port.role)
        });
        if !known {
            return Err(format!(
                "{at}: port {} {} is not a role of a bus in the catalog",
                port.bus, port.role
            ));
        }
        ports.push(Port {
            bus: port.bus,
            role: port.role,
        });
    }
    let note = file.note.as_deref().map(intern);
    let kind = match (category, file.process) {
        (Category::IoModule, Some(p)) => Some(process(p, note).ok_or_else(|| {
            format!(
                "{at}: the process image is not valid (at most 64 channels or 256 bytes each way)"
            )
        })?),
        (Category::IoModule, None) => return Err(format!("{at}: an I/O module needs [process]")),
        (_, Some(_)) => return Err(format!("{at}: only I/O modules have [process]")),
        (_, None) => None,
    };
    let block = match file.block {
        Some(block) => {
            if !identifier(&block.fb)
                || !valid_id(&block.library)
                || !valid_inputs(&block.inputs)
                || !matches!(kind, Some(ModuleKind::Bytes { .. }))
            {
                return Err(format!("{at}: the block is not valid"));
            }
            Some(Block {
                fb: intern(&block.fb),
                library: intern(&block.library),
                inputs: intern(&block.inputs),
            })
        }
        None => None,
    };
    Ok(Entry {
        vendor: vendor.to_owned(),
        article: article.to_owned(),
        name: file.name,
        category,
        ports,
        kind,
        max_modules: file.max_modules,
        block,
        description: descriptions(file.description),
        source: file.source,
        drawing: None,
        identity,
        communication,
        channels,
        diagnostics,
    })
}

/// What a manifest path is.
enum CatalogPath<'a> {
    Bus(&'a str),
    Vendor(&'a str),
    Device(&'a str, &'a str),
    Drawing(&'a str, &'a str),
}

fn catalog_path(path: &str) -> Option<CatalogPath<'_>> {
    let parts: Vec<&str> = path.split('/').collect();
    Some(match parts[..] {
        ["buses", name] => CatalogPath::Bus(name.strip_suffix(".toml").filter(|n| valid_id(n))?),
        ["vendors", vendor, "vendor.toml"] if valid_id(vendor) => CatalogPath::Vendor(vendor),
        ["vendors", vendor, "devices", name] if valid_id(vendor) => CatalogPath::Device(
            vendor,
            name.strip_suffix(".toml").filter(|n| valid_article(n))?,
        ),
        ["vendors", vendor, "drawings", name] if valid_id(vendor) => CatalogPath::Drawing(
            vendor,
            name.strip_suffix(".svg").filter(|n| valid_article(n))?,
        ),
        _ => return None,
    })
}

/// Reads and checks a catalog directory: every file listed in `catalog.toml` must be there
/// with the same SHA-256, and every device's manufacturer and buses must be in the catalog.
pub fn load(directory: &Path) -> Result<Catalog, String> {
    use sha2::Digest;
    let manifest = read_limited(&directory.join("catalog.toml"))?;
    let manifest: Manifest = toml::from_str(
        std::str::from_utf8(&manifest).map_err(|_| "catalog.toml is not UTF-8".to_owned())?,
    )
    .map_err(|e| format!("catalog.toml: {e}"))?;
    if !FORMATS.contains(&manifest.format) {
        return Err(format!(
            "catalog format {} is not supported (Studio reads formats {} and {})",
            manifest.format, FORMATS[0], FORMATS[1]
        ));
    }
    if manifest.file.len() > MAX_FILES {
        return Err(format!("more than {MAX_FILES} files"));
    }
    // Every path is checked before anything is read; then buses and manufacturers first,
    // because the devices refer to them.
    let mut texts = Vec::new();
    for file in &manifest.file {
        let kind =
            catalog_path(&file.path).ok_or_else(|| format!("{}: not a catalog path", file.path))?;
        let bytes = read_limited(&directory.join(&file.path))?;
        if format!("{:x}", sha2::Sha256::digest(&bytes)) != file.sha256.to_ascii_lowercase() {
            return Err(format!(
                "{}: the SHA-256 does not match catalog.toml",
                file.path
            ));
        }
        let text = String::from_utf8(bytes).map_err(|_| format!("{}: not UTF-8", file.path))?;
        texts.push((kind, text));
    }
    let mut buses = BTreeMap::new();
    let mut vendors = BTreeMap::new();
    for (kind, text) in &texts {
        match kind {
            CatalogPath::Bus(id) => {
                buses.insert((*id).to_owned(), bus(text, id)?);
            }
            CatalogPath::Vendor(id) => {
                let file: VendorFile =
                    toml::from_str(text).map_err(|e| format!("vendor {id}: {e}"))?;
                if file.id != *id || file.name.trim().is_empty() {
                    return Err(format!("vendor {id}: id and name must be set"));
                }
                vendors.insert(
                    file.id.clone(),
                    Vendor {
                        id: file.id,
                        name: file.name,
                    },
                );
            }
            _ => {}
        }
    }
    for bus in buses.values() {
        if let Some(vendor) = bus.vendor.as_ref().filter(|v| !vendors.contains_key(*v)) {
            return Err(format!(
                "bus {}: manufacturer {vendor} is not in the catalog",
                bus.id
            ));
        }
    }
    let mut devices = BTreeMap::new();
    let mut drawings = Vec::new();
    for (kind, text) in &texts {
        match kind {
            CatalogPath::Device(vendor, article) => {
                if !vendors.contains_key(*vendor) {
                    return Err(format!(
                        "{vendor}/{article}: the manufacturer has no vendor.toml"
                    ));
                }
                let entry = device(text, vendor, article, &buses, manifest.format)?;
                devices.insert(((*vendor).to_owned(), (*article).to_owned()), entry);
            }
            CatalogPath::Drawing(vendor, article) => {
                drawings.push((
                    (*vendor).to_owned(),
                    (*article).to_owned(),
                    parse_drawing(text),
                ));
            }
            _ => {}
        }
    }
    for (vendor, article, drawing) in drawings {
        if let Some(entry) = devices.get_mut(&(vendor, article)) {
            entry.drawing = drawing;
        }
    }
    Ok(Catalog {
        version: manifest.version,
        vendors,
        buses,
        devices,
        own: Default::default(),
        own_problems: Vec::new(),
    })
}

/// The user's own devices: `PROCERION_DEVICES`, else Documents/Procerion/Devices in the home
/// folder. Studio writes catalog entries there from the makers' description files the user
/// imports (GSDML, ESI); the public catalog holds no extracts of those files. The folder has
/// the catalog's layout (`vendors/<vendor>/devices/<article>.toml`, `vendor.toml` for a
/// manufacturer the catalog does not have) without a `catalog.toml`.
pub fn own_folder() -> Option<PathBuf> {
    if let Some(folder) = std::env::var_os("PROCERION_DEVICES").filter(|f| !f.is_empty()) {
        return Some(folder.into());
    }
    if cfg!(test) {
        return None;
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    Some(PathBuf::from(home).join("Documents").join("Procerion").join("Devices"))
}

/// The catalog with the devices in `dir` laid over it: an own device replaces the catalog's
/// device of the same manufacturer and article (and keeps its drawing). Files that cannot be
/// read or checked are left out and listed in `own_problems`.
pub fn with_own(mut catalog: Catalog, dir: &Path) -> Catalog {
    let vendors = dir.join("vendors");
    let Ok(read) = std::fs::read_dir(&vendors) else {
        return catalog;
    };
    let mut names: Vec<String> = read
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let text = |path: &Path| {
        read_limited(path)
            .and_then(|bytes| String::from_utf8(bytes).map_err(|_| "not UTF-8".to_owned()))
    };
    let mut files = 0;
    for vendor in names {
        if !valid_id(&vendor) {
            catalog.own_problems.push(format!("vendors/{vendor}: not a manufacturer id (a-z, 0-9, -)"));
            continue;
        }
        let folder = vendors.join(&vendor);
        let vendor_file = folder.join("vendor.toml");
        if vendor_file.is_file() {
            match text(&vendor_file).and_then(|t| toml::from_str::<VendorFile>(&t).map_err(|e| e.to_string())) {
                Ok(file) if file.id == vendor && !file.name.trim().is_empty() => {
                    catalog.vendors.entry(vendor.clone()).or_insert(Vendor { id: file.id, name: file.name });
                }
                Ok(_) => catalog.own_problems.push(format!("vendors/{vendor}/vendor.toml: id and name must be set")),
                Err(error) => catalog.own_problems.push(format!("vendors/{vendor}/vendor.toml: {error}")),
            }
        }
        if !catalog.vendors.contains_key(&vendor) {
            catalog.own_problems.push(format!("vendors/{vendor}: the manufacturer is not in the catalog and has no vendor.toml"));
            continue;
        }
        let Ok(read) = std::fs::read_dir(folder.join("devices")) else {
            continue;
        };
        let mut devices: Vec<String> = read
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".toml"))
            .collect();
        devices.sort();
        for name in devices {
            let Some(article) = name.strip_suffix(".toml").filter(|a| valid_article(a)) else {
                catalog.own_problems.push(format!("vendors/{vendor}/devices/{name}: not an article number"));
                continue;
            };
            files += 1;
            if files > MAX_FILES {
                catalog.own_problems.push(format!("more than {MAX_FILES} own devices"));
                return catalog;
            }
            let path = folder.join("devices").join(&name);
            match text(&path).and_then(|t| device(&t, &vendor, article, &catalog.buses, 3)) {
                Ok(mut entry) => {
                    let key = (vendor.clone(), article.to_owned());
                    if entry.drawing.is_none() {
                        entry.drawing = catalog.devices.get(&key).and_then(|old| old.drawing.clone());
                    }
                    catalog.devices.insert(key.clone(), entry);
                    catalog.own.insert(key);
                }
                Err(error) => catalog.own_problems.push(format!("vendors/{vendor}/devices/{name}: {error}")),
            }
        }
    }
    catalog
}

/// Checks the text of one own device against the catalog's buses, as [`with_own`] will.
pub fn check_entry(text: &str, vendor: &str, article: &str, catalog: &Catalog) -> Result<Entry, String> {
    if !valid_id(vendor) || !valid_article(article) {
        return Err(format!("{vendor}/{article}: not a manufacturer id and article number"));
    }
    device(text, vendor, article, &catalog.buses, 3)
}

/// The text of a device in the fetched catalog (before own devices), if Studio has it.
pub fn fetched_text(vendor: &str, article: &str) -> Option<String> {
    if !valid_id(vendor) || !valid_article(article) {
        return None;
    }
    let path = Settings::read().folder().join("vendors").join(vendor).join("devices").join(format!("{article}.toml"));
    read_limited(&path).ok().and_then(|bytes| String::from_utf8(bytes).ok())
}

/// A manufacturer id from a name: its first word in small letters ("WAGO GmbH & Co. KG" → wago).
pub fn vendor_id_from(name: &str) -> String {
    let id: String = name
        .split_whitespace()
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .map(|c| c.to_ascii_lowercase())
        .take(40)
        .collect();
    if valid_id(&id) { id } else { "vendor".into() }
}

/// An article number from an order number: characters a file name cannot hold become `-`.
pub fn article_from(order: &str) -> String {
    let article: String = order
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c } else { '-' })
        .take(40)
        .collect();
    let article = article.trim_matches(['-', '.']).to_owned();
    if valid_article(&article) { article } else { "device".into() }
}

/// Writes one own device (and `vendor.toml` for a manufacturer the catalog lacks), checked
/// first, through a temporary file; then lays the own devices over the catalog again.
pub fn write_own(dir: &Path, vendor: &str, vendor_name: &str, article: &str, text: &str) -> Result<PathBuf, String> {
    let catalog = base().ok_or("Fetch the device catalog first: own devices are laid over it.")?;
    check_entry(text, vendor, article, &catalog)?;
    let devices = dir.join("vendors").join(vendor).join("devices");
    std::fs::create_dir_all(&devices).map_err(|e| e.to_string())?;
    let vendor_file = dir.join("vendors").join(vendor).join("vendor.toml");
    if !catalog.vendors.contains_key(vendor) && !vendor_file.is_file() {
        let name = vendor_name.trim().replace(['"', '\\', '\n', '\r'], " ");
        std::fs::write(&vendor_file, format!("id = \"{vendor}\"\nname = \"{name}\"\n")).map_err(|e| e.to_string())?;
    }
    let path = devices.join(format!("{article}.toml"));
    let temporary = devices.join(format!(".{article}.toml.tmp"));
    std::fs::write(&temporary, text).map_err(|e| e.to_string())?;
    std::fs::rename(&temporary, &path).map_err(|e| {
        let _ = std::fs::remove_file(&temporary);
        e.to_string()
    })?;
    refresh_own();
    Ok(path)
}

/// Where Studio fetches the catalog from, and which version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub url: String,
    pub version: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            url: DEFAULT_URL.into(),
            version: DEFAULT_VERSION.into(),
        }
    }
}

impl Settings {
    pub fn read() -> Self {
        std::fs::read_to_string(cache().join("settings.toml"))
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn write(&self) -> Result<(), String> {
        std::fs::create_dir_all(cache()).map_err(|e| e.to_string())?;
        let text = toml::to_string(self).map_err(|e| e.to_string())?;
        std::fs::write(cache().join("settings.toml"), text).map_err(|e| e.to_string())
    }

    /// Checks the address and the version before Git sees them.
    pub fn check(&self) -> Result<(), String> {
        let url = self.url.trim();
        if url.is_empty() || url.starts_with('-') || url.chars().any(char::is_whitespace) {
            return Err("The catalog address is not valid".into());
        }
        let digits = self.version.strip_prefix('v').unwrap_or(&self.version);
        let parts: Vec<&str> = digits.split('.').collect();
        if parts.len() != 3
            || parts
                .iter()
                .any(|p| p.is_empty() || p.len() > 6 || !p.chars().all(|c| c.is_ascii_digit()))
        {
            return Err("The catalog version must look like v2.0.0".into());
        }
        Ok(())
    }

    pub(crate) fn folder(&self) -> PathBuf {
        cache().join(&self.version)
    }
}

/// Fetches a catalog version into `cache` with Git and checks it; the previous copy of that
/// version is replaced only when the new one is valid.
pub fn fetch_into(settings: &Settings, cache: &Path) -> Result<Catalog, String> {
    settings.check()?;
    std::fs::create_dir_all(cache).map_err(|e| e.to_string())?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let temporary = cache.join(format!(".fetch-{}-{nonce}", std::process::id()));
    let output = Command::new("git")
        .args([
            "-c",
            "core.autocrlf=false",
            "-c",
            "core.eol=lf",
            "-c",
            "advice.detachedHead=false",
            "clone",
            "--quiet",
            "--depth",
            "1",
            "--single-branch",
            "--no-tags",
            "--branch",
            &settings.version,
            "--",
            settings.url.trim(),
        ])
        .arg(&temporary)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Git could not be started: {e}"))?;
    let result = if output.status.success() {
        load(&temporary)
    } else {
        Err(format!(
            "Git could not fetch {} {}: {}",
            settings.url.trim(),
            settings.version,
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    };
    let result = result.and_then(|catalog| {
        let _ = std::fs::remove_dir_all(temporary.join(".git"));
        let target = cache.join(&settings.version);
        let _ = std::fs::remove_dir_all(&target);
        std::fs::rename(&temporary, &target).map_err(|e| e.to_string())?;
        Ok(catalog)
    });
    let _ = std::fs::remove_dir_all(&temporary);
    result
}

/// Fetches the catalog set in `settings` into Studio's cache.
pub fn fetch(settings: &Settings) -> Result<Catalog, String> {
    fetch_into(settings, &cache())
}

/// The catalog already fetched for `settings`, if any.
pub fn cached(settings: &Settings) -> Option<Result<Catalog, String>> {
    let folder = settings.folder();
    folder.join("catalog.toml").is_file().then(|| load(&folder))
}

static ACTIVE: RwLock<Option<Arc<Catalog>>> = RwLock::new(None);
/// The fetched catalog, before the own devices are laid over it.
static BASE: RwLock<Option<Arc<Catalog>>> = RwLock::new(None);
static STARTUP: Once = Once::new();
static STARTUP_ERROR: Mutex<Option<String>> = Mutex::new(None);

/// The catalog in use. On first use Studio loads the one it fetched before (no network).
pub fn active() -> Option<Arc<Catalog>> {
    STARTUP.call_once(|| {
        if cfg!(test) {
            return;
        }
        match cached(&Settings::read()) {
            Some(Ok(catalog)) => set_active(Some(catalog)),
            Some(Err(error)) => {
                *STARTUP_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = Some(error)
            }
            None => {}
        }
    });
    ACTIVE.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Why the fetched catalog could not be used at startup, once.
pub fn startup_error() -> Option<String> {
    active();
    STARTUP_ERROR
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
}

pub fn set_active(catalog: Option<Catalog>) {
    *BASE.write().unwrap_or_else(|e| e.into_inner()) = catalog.map(Arc::new);
    refresh_own();
}

/// The fetched catalog without the own devices.
pub fn base() -> Option<Arc<Catalog>> {
    active();
    BASE.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Lays the own devices over the fetched catalog again (after an import, or a change in the folder).
pub fn refresh_own() {
    let base = BASE.read().unwrap_or_else(|e| e.into_inner()).clone();
    let active = base.map(|base| match own_folder() {
        Some(dir) => Arc::new(with_own((*base).clone(), &dir)),
        None => base,
    });
    *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = active;
}

/// The process image the catalog gives a WAGO module.
pub fn kind(article: &str) -> Option<ModuleKind> {
    active()?.wago(article)?.kind
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io_addresses;

    struct Temp(PathBuf);
    impl Temp {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "procerion-catalog-{name}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        /// Writes the files and a catalog.toml listing them.
        fn catalog(&self, files: &[(&str, &str)]) {
            self.catalog_format(2, files);
        }
        fn catalog_format(&self, format: u32, files: &[(&str, &str)]) {
            use sha2::Digest;
            let mut manifest = format!("format = {format}\nversion = \"{format}.0.0\"\n");
            for (path, text) in files {
                let target = self.0.join(path);
                std::fs::create_dir_all(target.parent().unwrap()).unwrap();
                std::fs::write(target, text).unwrap();
                manifest.push_str(&format!(
                    "[[file]]\npath = \"{path}\"\nsha256 = \"{:x}\"\n",
                    sha2::Sha256::digest(text.as_bytes())
                ));
            }
            std::fs::write(self.0.join("catalog.toml"), manifest).unwrap();
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const WAGO_VENDOR: &str = "id = \"wago\"\nname = \"WAGO\"\n";
    const KBUS: &str = "id = \"wago-kbus\"\nname = \"K-bus\"\nkind = \"backplane\"\nvendor = \"wago\"\nlayout = \"wago-750\"\n[[link]]\nupstream = \"head\"\ndownstream = \"module\"\n";
    const MODBUS: &str = "id = \"modbus-tcp\"\nname = \"Modbus TCP\"\nkind = \"network\"\n[[link]]\nupstream = \"client\"\ndownstream = \"server\"\n";
    const ETHERCAT: &str = "id = \"ethercat\"\nname = \"EtherCAT\"\nkind = \"fieldbus\"\n[[link]]\nupstream = \"master\"\ndownstream = \"slave\"\n";
    const PFC: &str = "article = \"750-8212\"\nname = \"PFC200\"\ncategory = \"controller\"\n[[port]]\nbus = \"wago-kbus\"\nrole = \"head\"\n[[port]]\nbus = \"modbus-tcp\"\nrole = \"client\"\n";
    const COUPLER: &str = "article = \"750-362\"\nname = \"Coupler\"\ncategory = \"coupler\"\nmax_modules = 64\n[[port]]\nbus = \"wago-kbus\"\nrole = \"head\"\n[[port]]\nbus = \"modbus-tcp\"\nrole = \"server\"\n";
    const ECAT_COUPLER: &str = "article = \"750-354\"\nname = \"EtherCAT coupler\"\ncategory = \"coupler\"\n[[port]]\nbus = \"wago-kbus\"\nrole = \"head\"\n[[port]]\nbus = \"ethercat\"\nrole = \"slave\"\n";
    const MPBUS: &str = "article = \"750-643\"\nname = \"MP-Bus Master Module\"\ncategory = \"io-module\"\nnote = \"FB_MPBUS (libraries/wago-mpbus)\"\n[[port]]\nbus = \"wago-kbus\"\nrole = \"module\"\n[process]\nkind = \"bytes\"\ninput_bytes = 8\noutput_bytes = 8\n\n[block]\nfb = \"FB_MPBUS\"\nlibrary = \"wago-mpbus\"\ninputs = \", Enable := TRUE\"\n\n[description]\nnb = \"MP-Bus-master.\"\nen = \"MP-Bus master.\"\n";
    const AI: &str = "article = \"750-466\"\nname = \"2 AI\"\ncategory = \"io-module\"\n[[port]]\nbus = \"wago-kbus\"\nrole = \"module\"\n[process]\nkind = \"analog\"\ninputs = 2\noutputs = 0\n";
    const DRAWING: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 30 144\" width=\"30\" height=\"144\">\n<rect x=\"0.5\" y=\"0.5\" width=\"29\" height=\"143\" rx=\"2\" fill=\"#d6d6d6\" stroke=\"#6e6e6e\" stroke-width=\"1\"/>\n<circle cx=\"8\" cy=\"23\" r=\"2\" fill=\"#4ca05c\" stroke=\"none\"/>\n<line x1=\"2\" y1=\"132\" x2=\"28\" y2=\"132\" stroke=\"#9a9a9a\"/>\n</svg>\n";

    fn base() -> Vec<(&'static str, &'static str)> {
        vec![
            ("buses/wago-kbus.toml", KBUS),
            ("buses/modbus-tcp.toml", MODBUS),
            ("buses/ethercat.toml", ETHERCAT),
            ("vendors/wago/vendor.toml", WAGO_VENDOR),
            ("vendors/wago/devices/750-8212.toml", PFC),
            ("vendors/wago/devices/750-362.toml", COUPLER),
            ("vendors/wago/devices/750-354.toml", ECAT_COUPLER),
            ("vendors/wago/devices/750-643.toml", MPBUS),
            ("vendors/wago/devices/750-466.toml", AI),
            ("vendors/wago/drawings/750-466.svg", DRAWING),
        ]
    }

    const BECKHOFF: &str = "id = \"beckhoff\"\nname = \"Beckhoff\"\n";
    const EBUS: &str = "id = \"beckhoff-ebus\"\nname = \"E-bus\"\nkind = \"backplane\"\nvendor = \"beckhoff\"\n[[link]]\nupstream = \"head\"\ndownstream = \"module\"\n";
    const EK1100: &str = r#"article = "EK1100"
name = "EtherCAT Coupler"
category = "coupler"
[[port]]
bus = "ethercat"
role = "slave"
[[port]]
bus = "beckhoff-ebus"
role = "head"
[identity.ethercat]
vendor_id = 0x00000002
product_code = 0x044c2c52
[diagnostics.ethercat]
state = "al"
"#;
    const EL1008: &str = r#"article = "EL1008"
name = "8 DI 24 V"
category = "io-module"
[[port]]
bus = "beckhoff-ebus"
role = "module"
[process]
kind = "digital"
inputs = 8
[identity.ethercat]
vendor_id = 2
product_code = 0x03f03052
[[channel]]
name = "DI{n}"
count = 8
direction = "input"
type = "BOOL"
[channel.ethercat]
pdo = 0x1a00
entry = "0x6000:{n}"
"#;
    const HEAT_PUMP: &str = r#"article = "HP-1"
name = "Heat pump"
category = "device"
[[port]]
bus = "modbus-tcp"
role = "server"
[communication.modbus]
unit = 1
byte_order = "big"
[[point]]
name = "SupplyTemp"
direction = "input"
type = "REAL"
unit = "°C"
scale = 0.1
[point.modbus]
function = "input"
address = 5
format = "int16"
[[point]]
name = "Setpoint"
direction = "inout"
type = "REAL"
unit = "°C"
scale = 0.1
[point.modbus]
function = "holding"
address = 40
format = "int16"
"#;

    #[test]
    fn format_three_describes_identity_communication_channels_and_points() {
        let dir = Temp::new("format3");
        let mut files = base();
        files.extend([
            ("vendors/beckhoff/vendor.toml", BECKHOFF),
            ("buses/beckhoff-ebus.toml", EBUS),
            ("vendors/beckhoff/devices/EK1100.toml", EK1100),
            ("vendors/beckhoff/devices/EL1008.toml", EL1008),
            ("vendors/wago/devices/HP-1.toml", HEAT_PUMP),
        ]);
        dir.catalog_format(3, &files);
        let catalog = load(&dir.0).unwrap();
        let coupler = &catalog.devices[&("beckhoff".to_string(), "EK1100".to_string())];
        assert_eq!(coupler.identity["ethercat"]["vendor_id"], 2);
        assert_eq!(coupler.identity["ethercat"]["product_code"], 0x044c2c52);
        assert_eq!(coupler.diagnostics["ethercat"]["state"], "al");
        let module = &catalog.devices[&("beckhoff".to_string(), "EL1008".to_string())];
        assert_eq!(module.channels.len(), 1);
        let inputs = &module.channels[0];
        assert_eq!((inputs.count, inputs.direction, inputs.kind.as_str(), inputs.point), (8, Direction::Input, "BOOL", false));
        assert_eq!(inputs.names()[7], "DI8");
        assert_eq!(inputs.protocol["ethercat"]["entry"], "0x6000:{n}");
        // The EL1008 hangs below the EK1100 through the E-bus, as WAGO modules below a coupler.
        assert!(catalog.link(module, coupler).is_some());
        let pump = &catalog.devices[&("wago".to_string(), "HP-1".to_string())];
        assert_eq!(pump.communication["modbus"]["unit"], 1);
        assert_eq!(pump.channels.len(), 2);
        assert!(pump.channels.iter().all(|c| c.point));
        assert_eq!(pump.channels[0].scale, Some(0.1));
        assert_eq!(pump.channels[1].direction, Direction::InOut);
        assert_eq!(pump.channels[1].protocol["modbus"]["address"], 40);
        // A format 2 file is still read under format 3.
        assert!(catalog.devices.contains_key(&("wago".to_string(), "750-466".to_string())));
    }

    /// Written by `procerion-profinet gsdml --catalog` from the driver's synthetic GSDML
    /// (made-up numbers), shortened to one module.
    const PROFINET_COUPLER: &str = r#"article = "EX-100"
name = "Example PROFINET coupler"
category = "coupler"
# From "synthetic-gsdml.xml" by procerion-profinet gsdml. Do not edit by hand.
[identity.profinet]
vendor_id = "0xfff0"
device_id = "0x0042"

[communication.profinet]
gsdml = "synthetic-gsdml.xml"
access_point = "DAP 1"
ident = "0x00000001"
slots = "0..8"
min_device_interval = 32
send_clock = [32]
reduction_ratios = [1, 2, 4, 8, 16]
max_input = 256
max_output = 256

[[communication.profinet.submodule]]
subslot = 32768
ident = "0x00008000"
input = 0
output = 0

[[communication.profinet.module]]
id = "AI2"
order = "EX-AI2"
name = "2 analog inputs"
ident = "0x00000201"
slots = "1..8"

[[communication.profinet.module.submodule]]
subslot = 1
ident = "0x00000003"
input = 5
output = 0

[[communication.profinet.module.submodule.record]]
index = 128
transfer = 1
data = "105203e8"
"#;

    const BACNET_IP: &str = "id = \"bacnet-ip\"\nname = \"BACnet/IP\"\nkind = \"network\"\n[[link]]\nupstream = \"client\"\ndownstream = \"server\"\n";
    /// An invented controller: vendor ID 999 is the one the simulated device in the runtime's
    /// tests answers with.
    const ROOM_CONTROLLER: &str = r#"article = "RC-100"
name = "Room controller"
category = "device"
[[port]]
bus = "bacnet-ip"
role = "server"
[identity.bacnet]
vendor_id = 999
model_name = "RC-100"
[communication.bacnet]
priority = 14
[[point]]
name = "RoomTemp"
direction = "input"
type = "REAL"
unit = "°C"
[point.bacnet]
object = "analog-input"
instance = 1
[[point]]
name = "Setpoint"
direction = "inout"
type = "REAL"
[point.bacnet]
object = "analog-value"
instance = 2
"#;

    #[test]
    fn a_bacnet_device_is_found_by_vendor_id_and_model_name() {
        let dir = Temp::new("bacnet");
        let mut files = base();
        files.push(("buses/bacnet-ip.toml", BACNET_IP));
        files.push(("vendors/wago/devices/RC-100.toml", ROOM_CONTROLLER));
        dir.catalog_format(3, &files);
        let catalog = load(&dir.0).unwrap();
        // What Who-Is and ReadProperty of the device object give.
        let found: BTreeMap<String, serde_json::Value> = [
            ("device_instance".to_string(), serde_json::json!(1030)),
            ("vendor_id".to_string(), serde_json::json!(999)),
            ("vendor_name".to_string(), serde_json::json!("Example Controls")),
            ("model_name".to_string(), serde_json::json!("rc-100 ")),
        ]
        .into();
        let entry = catalog.by_identity("bacnet", &found).unwrap();
        assert_eq!(entry.article, "RC-100");
        assert!(crate::field_points::is_field_device(entry));
        let points: Vec<Channel> = entry.channels.iter().filter(|c| c.point).cloned().collect();
        let objects = crate::bacnet_list::from_channels(&points);
        assert_eq!(
            objects.iter().map(|p| (p.name.as_str(), p.object.as_str(), p.instance)).collect::<Vec<_>>(),
            [("RoomTemp", "analog-input", 1), ("Setpoint", "analog-value", 2)]
        );
        crate::bacnet_list::check(&objects).unwrap();
        let wanted = &entry.identity["bacnet"];
        assert!(crate::bacnet_list::identity_differs(wanted, &found).is_none());
        // Another model of the same maker is not this device, and the difference is named.
        let mut other = found.clone();
        other.insert("model_name".into(), serde_json::json!("RC-200"));
        assert!(catalog.by_identity("bacnet", &other).is_none());
        let differs = crate::bacnet_list::identity_differs(wanted, &other).unwrap();
        assert!(differs.contains("RC-200") && differs.contains("RC-100"), "{differs}");
        other.remove("model_name");
        assert!(crate::bacnet_list::identity_differs(wanted, &other).is_some());
        // The vendor ID alone names a maker, not a device.
        let mut maker_only = files.clone();
        maker_only.pop();
        maker_only.push(("vendors/wago/devices/RC-100.toml", "article = \"RC-100\"\nname = \"Room controller\"\ncategory = \"device\"\n[identity.bacnet]\nvendor_id = 999\n"));
        let dir = Temp::new("bacnet-maker");
        dir.catalog_format(3, &maker_only);
        assert!(load(&dir.0).unwrap().by_identity("bacnet", &found).is_none());
    }

    const ETHERNET_IP: &str = "id = \"ethernet-ip\"
name = \"EtherNet/IP\"
kind = \"network\"
[[link]]
upstream = \"scanner\"
downstream = \"adapter\"
";
    /// An invented adapter (vendor ID 9999, as the EDS sample in eds.rs).
    const EIP_ADAPTER: &str = r#"article = "IO-16"
name = "I/O adapter"
category = "device"
[[port]]
bus = "ethernet-ip"
role = "adapter"
[identity.ethernetip]
vendor_id = 9999
device_type = 12
product_code = "0x16B"
[communication.ethernetip]
rpi_ms = 20
input = { instance = 101, size = 8 }
output = { instance = 151, size = 2 }
config = { instance = 0 }
multiplier = 3
"#;

    #[test]
    fn an_ethernet_ip_adapter_is_added_from_the_catalog_and_found_by_its_identity() {
        let dir = Temp::new("eip");
        let mut files = base();
        files.push(("buses/ethernet-ip.toml", ETHERNET_IP));
        files.push(("vendors/wago/devices/IO-16.toml", EIP_ADAPTER));
        dir.catalog_format(3, &files);
        let catalog = load(&dir.0).unwrap();
        let entry = catalog.device("wago", "IO-16").unwrap();
        assert!(crate::eip_view::is_catalog_adapter(entry));
        assert!(catalog
            .couplers()
            .iter()
            .flat_map(|(_, entries)| entries)
            .any(|e| e.article == "IO-16"));
        // What ListIdentity answers.
        let found: BTreeMap<String, serde_json::Value> = [
            ("vendor_id".to_string(), serde_json::json!(9999)),
            ("device_type".to_string(), serde_json::json!(12)),
            ("product_code".to_string(), serde_json::json!(363)),
            ("revision".to_string(), serde_json::json!("2.1")),
        ]
        .into();
        assert_eq!(catalog.by_identity("ethernetip", &found).unwrap().article, "IO-16");
        let wanted = &entry.identity["ethernetip"];
        let mut other = found.clone();
        other.insert("product_code".into(), serde_json::json!(364));
        assert!(catalog.by_identity("ethernetip", &other).is_none());
        let differs = crate::bacnet_list::identity_differs(wanted, &other).unwrap();
        assert!(differs.contains("364"), "{differs}");
        // The coupler starts with the catalog's connection, the identity as a key of any revision.
        let mut coupler = crate::io_topology::Coupler::from_catalog(4, entry);
        assert!(coupler.is_eip());
        let settings = coupler.eip.clone().unwrap();
        assert_eq!(
            (settings.rpi_ms, settings.input_instance, settings.input_size, settings.output_size, settings.config_instance, settings.multiplier),
            (20, 101, 8, 2, 0, 3)
        );
        assert!(settings.run_idle_output);
        let key = settings.key.unwrap();
        assert_eq!((key.vendor_id, key.device_type, key.product_code, key.major), (9999, 12, 0x16B, 0));
        assert!(!key.compatible);
        // fieldbus.json carries the keys the runtime reads, and only those.
        coupler.endpoint = "192.168.1.40".into();
        coupler.input_offset = 200;
        coupler.output_offset = 200;
        let text = crate::device_view::fieldbus_sources(&[coupler.clone()], None).unwrap().unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        let communication = &value["buses"][0]["devices"][0]["communication"];
        assert_eq!(communication["input"], serde_json::json!({"instance": 101, "size": 8}));
        assert_eq!(communication["key"]["product_code"], 0x16B);
        assert!(crate::eip_view::has_eip_without_config(&text));
        assert_eq!(crate::eip_view::from_catalog(entry), settings);
    }

    #[test]
    fn a_profinet_device_from_its_gsdml_is_found_by_vendor_and_device_id() {
        let dir = Temp::new("profinet");
        let mut files = base();
        files.push(("vendors/wago/devices/EX-100.toml", PROFINET_COUPLER));
        dir.catalog_format(3, &files);
        let catalog = load(&dir.0).unwrap();
        // DCP answers with numbers; the catalog writes them as hexadecimal texts.
        let found: BTreeMap<String, serde_json::Value> = [
            ("vendor_id".to_string(), serde_json::json!(0xfff0)),
            ("device_id".to_string(), serde_json::json!(0x42)),
            ("name_of_station".to_string(), serde_json::json!("")),
        ]
        .into();
        let entry = catalog.by_identity("profinet", &found).unwrap();
        assert_eq!(entry.article, "EX-100");
        let module = &entry.communication["profinet"]["module"][0];
        assert_eq!(module["submodule"][0]["record"][0]["data"], "105203e8");
        let mut other = found.clone();
        other.insert("device_id".into(), serde_json::json!(0x43));
        assert!(catalog.by_identity("profinet", &other).is_none());
    }

    /// EL terminals from an ESI file behind an EK1100 that packs in line order (EtherCAT driver
    /// 0.2.0): each terminal starts on its alignment, every PDO entry gets its address, a field
    /// of two bits gives two BOOLs, and fieldbus.json gives the driver the terminals' identity,
    /// bytes and alignment. A terminal from an older catalog (EL1008 without entries) follows
    /// its channels; a passive one takes no place.
    #[test]
    fn el_terminals_from_an_esi_file_get_addresses_behind_an_ek1100() {
        let esi = crate::esi::Esi::parse(crate::esi::tests::SAMPLE).unwrap();
        let generated = |article: &str| -> &'static str {
            let device = esi.devices.iter().find(|d| d.article == article).unwrap();
            Box::leak(crate::esi::catalog_toml(&esi, device, "Example.xml").into_boxed_str())
        };
        let ek1100: &'static str = Box::leak(format!("{EK1100}[communication.ethercat]\npacking = \"line-order\"\n").into_boxed_str());
        let cap = "article = \"EL9011\"\nname = \"End cap\"\ncategory = \"device\"\n[[port]]\nbus = \"beckhoff-ebus\"\nrole = \"module\"\n";
        let dir = Temp::new("esi-line");
        let mut files = base();
        files.extend([
            ("vendors/beckhoff/vendor.toml", BECKHOFF),
            ("buses/beckhoff-ebus.toml", EBUS),
            ("vendors/beckhoff/devices/EK1100.toml", ek1100),
            ("vendors/beckhoff/devices/EL1008.toml", EL1008),
            ("vendors/beckhoff/devices/EL9011.toml", cap),
            ("vendors/beckhoff/devices/XT1008.toml", generated("XT1008")),
            ("vendors/beckhoff/devices/XT3062.toml", generated("XT3062")),
            ("vendors/beckhoff/devices/XT2004.toml", generated("XT2004")),
        ]);
        dir.catalog_format(3, &files);
        let catalog = load(&dir.0).unwrap();
        let head = catalog.device("beckhoff", "EK1100").unwrap();
        assert!(catalog.link(catalog.device("beckhoff", "XT3062").unwrap(), head).is_some());
        assert!(io_addresses::packs_in_line_order(&head.communication["ethercat"]));
        let module = |slot: u16, model: &str| crate::io_topology::Module {
            slot,
            model: model.into(),
            version: String::new(),
            source_hash: "0".repeat(64),
            submodule: String::new(),
            channels: Vec::new(),
            parameters: Vec::new(),
        };
        let modules = vec![module(1, "XT1008"), module(2, "XT3062"), module(3, "XT2004"), module(4, "EL1008"), module(5, "EL9011")];
        let find = |model: &str| io_addresses::Found::in_catalog(&catalog, model);
        let layout = io_addresses::ethercat_layout_with(&modules, &Default::default(), find);
        assert!(layout.unknown.is_empty());
        let rows: Vec<(u16, &str, &str, &str)> = layout
            .rows
            .iter()
            .map(|r| (r.slot, r.channel.as_str(), r.address.as_deref().unwrap(), r.iec_type.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                (1, "Ch1 Input", "%IX0.0", "BOOL"),
                (1, "Ch2 Input", "%IX0.1", "BOOL"),
                (1, "Ch3 Input", "%IX0.2", "BOOL"),
                // The analog terminal starts on a word: byte 2.
                (2, "Ch1 Status Underrange", "%IX2.0", "BOOL"),
                (2, "Ch1 Status Limit 1.0", "%IX2.1", "BOOL"),
                (2, "Ch1 Status Limit 1.1", "%IX2.2", "BOOL"),
                (2, "Ch1 Value", "%IW2", "INT"),
                (2, "Ch2 Status Underrange", "%IX6.0", "BOOL"),
                (2, "Ch2 Status Limit 1.0", "%IX6.1", "BOOL"),
                (2, "Ch2 Status Limit 1.1", "%IX6.2", "BOOL"),
                (2, "Ch2 Value", "%IW4", "INT"),
                (3, "Ch1 Output", "%QX0.0", "BOOL"),
                (3, "Ch2 Output", "%QX0.1", "BOOL"),
                (4, "DI1", "%IX10.0", "BOOL"),
                (4, "DI2", "%IX10.1", "BOOL"),
                (4, "DI3", "%IX10.2", "BOOL"),
                (4, "DI4", "%IX10.3", "BOOL"),
                (4, "DI5", "%IX10.4", "BOOL"),
                (4, "DI6", "%IX10.5", "BOOL"),
                (4, "DI7", "%IX10.6", "BOOL"),
                (4, "DI8", "%IX10.7", "BOOL"),
            ]
        );
        assert_eq!((layout.input_word_bytes, layout.output_word_bytes), (11, 1));
        // An unknown terminal makes the addresses after it uncertain.
        let unknown = io_addresses::ethercat_layout_with(&[module(1, "XT9999"), module(2, "XT1008")], &Default::default(), find);
        assert_eq!(unknown.unknown, [(1, "XT9999".to_string())]);
        assert!(unknown.rows.iter().all(|r| r.address.is_none()));

        // What the driver gets (the end cap is no slave).
        let mut coupler = crate::io_topology::Coupler::from_catalog(1, head);
        coupler.modules = modules.clone();
        coupler.input_offset = 1000;
        coupler.output_offset = 1000;
        let terminals = crate::device_view::ethercat_terminals(&coupler, &[&coupler], find).unwrap();
        let terminals = terminals.as_array().unwrap();
        assert_eq!(terminals.len(), 4);
        assert_eq!(terminals[1]["module"], "XT3062");
        assert_eq!(terminals[1]["identity"]["product_code"], "0x00020002");
        assert_eq!((terminals[1]["input_bytes"].as_u64(), terminals[1]["input_align"].as_u64()), (Some(8), Some(2)));
        assert_eq!((terminals[2]["output_bytes"].as_u64(), terminals[2]["output_align"].as_u64()), (Some(1), Some(1)));
        assert_eq!(terminals[3]["identity"]["vendor_id"], 2);
        // Alone on its line, on a multiple of 8, every terminal described.
        coupler.input_offset = 1004;
        assert!(crate::device_view::ethercat_terminals(&coupler, &[&coupler], find).unwrap_err().contains("8"));
        coupler.input_offset = 1000;
        let mut other = coupler.clone();
        other.id = 2;
        assert!(crate::device_view::ethercat_terminals(&coupler, &[&coupler, &other], find).is_err());
        coupler.modules.push(module(6, "XT9999"));
        assert!(crate::device_view::ethercat_terminals(&coupler, &[&coupler], find).unwrap_err().contains("XT9999"));
    }

    /// The catalog's EK1100 packs in line order and its EL terminals get their addresses from
    /// their `[process]` (the typed entries come only from an ESI import). Run with
    /// PROCERION_DEVICE_CATALOG.
    #[test]
    #[ignore]
    fn the_catalogs_ek1100_lays_out_its_el_terminals() {
        let directory = std::env::var_os("PROCERION_DEVICE_CATALOG").expect("PROCERION_DEVICE_CATALOG");
        let catalog = load(Path::new(&directory)).unwrap();
        let head = catalog.device("beckhoff", "EK1100").unwrap();
        assert!(io_addresses::packs_in_line_order(&head.communication["ethercat"]));
        let module = |slot: u16, model: &str| crate::io_topology::Module {
            slot,
            model: model.into(),
            version: String::new(),
            source_hash: "0".repeat(64),
            submodule: String::new(),
            channels: Vec::new(),
            parameters: Vec::new(),
        };
        let modules = vec![module(1, "EL1008"), module(2, "EL3062"), module(3, "EL2008"), module(4, "EL4002")];
        for m in &modules {
            assert!(catalog.link(catalog.find(&m.model).unwrap(), head).is_some(), "{}", m.model);
        }
        let layout = io_addresses::ethercat_layout_with(&modules, &Default::default(), |m| io_addresses::Found::in_catalog(&catalog, m));
        for row in &layout.rows {
            println!("{} {:<28} {:<8} {}", row.slot, row.channel, row.address.as_deref().unwrap_or("?"), row.iec_type);
        }
        // The EL1008's eight bits, then the EL3062's eight bytes as they lie.
        assert_eq!(layout.rows.iter().filter(|r| r.slot == 1).count(), 8);
        assert!(layout.rows.iter().any(|r| r.slot == 2 && r.address.as_deref().is_some_and(|a| a.starts_with("%IB"))));
        assert!(!catalog.device("beckhoff", "EL3062").unwrap().communication.contains_key("ethercat"));
    }

    #[test]
    fn couplers_of_every_manufacturer_can_be_added_from_their_description() {
        let dir = Temp::new("couplers");
        let mut files = base();
        files.extend([
            ("vendors/beckhoff/vendor.toml", BECKHOFF),
            ("buses/beckhoff-ebus.toml", EBUS),
            ("vendors/beckhoff/devices/EK1100.toml", EK1100),
        ]);
        dir.catalog_format(3, &files);
        let catalog = load(&dir.0).unwrap();
        let couplers: Vec<(String, Vec<String>)> = catalog
            .couplers()
            .into_iter()
            .map(|(vendor, entries)| (vendor, entries.iter().map(|e| e.article.clone()).collect()))
            .collect();
        assert_eq!(couplers[0], ("Beckhoff".to_string(), vec!["EK1100".to_string()]));
        assert!(couplers[1].1.contains(&"750-362".to_string()) && couplers[1].1.contains(&"750-354".to_string()));
        // Any manufacturer's head is found by its article; WAGO's by their module text.
        assert_eq!(catalog.find("ek1100").map(|e| e.vendor.as_str()), Some("beckhoff"));
        assert_eq!(catalog.find("750-362").map(|e| e.vendor.as_str()), Some("wago"));

        let ek1100 = catalog.device("beckhoff", "EK1100").unwrap();
        let coupler = crate::io_topology::Coupler::from_catalog(3, ek1100);
        assert_eq!(coupler.definition, "org.procerion.beckhoff.EK1100");
        assert_eq!(coupler.description(), Some(("beckhoff", "EK1100")));
        assert_eq!((coupler.protocol.as_str(), coupler.bus.as_str()), ("ethercat", "beckhoff-ebus"));
        assert_eq!((coupler.fieldbus_protocol(), coupler.is_modbus()), ("ethercat", false));
        assert_eq!(coupler.name, "BECKHOFF_EK1100_3");
        coupler.validate().unwrap();
        // The 750-362 keeps the definition existing projects have.
        let wago = crate::io_topology::Coupler::from_catalog(1, catalog.wago("750-362").unwrap());
        assert_eq!(wago, crate::io_topology::Coupler::wago(1));
        let other = crate::io_topology::Coupler::from_catalog(2, catalog.wago("750-354").unwrap());
        assert_eq!(other.definition, "org.procerion.wago.750-354");
        other.validate().unwrap();

        // A scan's identity finds the device, numbers written either way; a partial one does not.
        let found: BTreeMap<String, serde_json::Value> = [
            ("vendor_id".to_string(), serde_json::json!(2)),
            ("product_code".to_string(), serde_json::json!("0x044c2c52")),
            ("revision".to_string(), serde_json::json!(0x0011_0000)),
        ]
        .into();
        assert_eq!(catalog.by_identity("ethercat", &found).map(|e| e.article.as_str()), Some("EK1100"));
        let mut other_product = found.clone();
        other_product.insert("product_code".into(), serde_json::json!(1));
        assert!(catalog.by_identity("ethercat", &other_product).is_none());
        assert!(catalog.by_identity("modbus", &found).is_none());
    }

    #[test]
    fn format_three_parts_need_format_three_and_valid_values() {
        let dir = Temp::new("format3-old");
        let mut files = base();
        files.push(("vendors/wago/devices/HP-1.toml", HEAT_PUMP));
        dir.catalog(&files);
        assert!(load(&dir.0).unwrap_err().contains("format 3"), "a format 2 catalog");
        let bad = |change: &str| {
            let dir = Temp::new("format3-bad");
            let mut files = base();
            let text = format!("{HEAT_PUMP}{change}");
            files.push(("vendors/wago/devices/HP-1.toml", Box::leak(text.into_boxed_str())));
            dir.catalog_format(3, &files);
            load(&dir.0).unwrap_err()
        };
        assert!(bad("[[point]]\nname = \"1x\"\ndirection = \"input\"\ntype = \"INT\"\n").contains("name"));
        assert!(bad("[[point]]\nname = \"X\"\ndirection = \"sideways\"\ntype = \"INT\"\n").contains("direction"));
        assert!(bad("[[point]]\nname = \"X\"\ndirection = \"input\"\ntype = \"WSTRING\"\n").contains("type"));
        assert!(bad("[[point]]\nname = \"X\"\ncount = 2\ndirection = \"input\"\ntype = \"INT\"\n").contains("count"));
        assert!(bad("[[point]]\nname = \"X\"\ndirection = \"input\"\ntype = \"INT\"\nscale = 0.0\n").contains("scale"));
        assert!(bad("[[point]]\nname = \"X\"\ndirection = \"input\"\ntype = \"INT\"\nmodbus = 5\n").contains("table"));
        assert!(bad("[identity.modbus]\nprobe = [1, 2]\n").contains("identity"));
        assert!(bad("[communication]\nmodbus = 5\n").contains("communication"));
    }

    #[test]
    fn a_catalog_is_read_when_every_file_matches() {
        let dir = Temp::new("ok");
        dir.catalog(&base());
        let catalog = load(&dir.0).unwrap();
        assert_eq!(catalog.version, "2.0.0");
        assert_eq!(catalog.vendors["wago"].name, "WAGO");
        assert_eq!(
            catalog.buses["wago-kbus"].layout.as_deref(),
            Some("wago-750")
        );
        let mpbus = catalog.find("WAGO 750-643/000-000").unwrap();
        assert_eq!(mpbus.kind, io_addresses::module_kind("750-643"));
        assert_eq!(
            mpbus.block,
            Some(Block {
                fb: "FB_MPBUS",
                library: "wago-mpbus",
                inputs: ", Enable := TRUE"
            })
        );
        assert_eq!(
            mpbus.description.get("nb").map(String::as_str),
            Some("MP-Bus-master.")
        );
        let ai = catalog.wago("750-466").unwrap();
        assert_eq!(ai.kind, io_addresses::module_kind("750-466"));
        let drawing = ai.drawing.as_ref().unwrap();
        assert_eq!(
            (drawing.width, drawing.height, drawing.shapes.len()),
            (30.0, 144.0, 4)
        );
        assert_eq!(catalog.wago("750-362").unwrap().max_modules, Some(64));
        assert_eq!(catalog.wago("750-8212").unwrap().kind, None);
        assert_eq!(catalog.modules(WAGO).count(), 2);
    }

    #[test]
    fn devices_hang_below_what_their_buses_link_to() {
        let dir = Temp::new("links");
        dir.catalog(&base());
        let catalog = load(&dir.0).unwrap();
        let get = |a: &str| catalog.wago(a).unwrap();
        let (pfc, coupler, ecat, ai) = (
            get("750-8212"),
            get("750-362"),
            get("750-354"),
            get("750-466"),
        );
        // The same module fits every head with a K-bus.
        assert_eq!(
            catalog.link(ai, pfc).map(|b| b.id.as_str()),
            Some("wago-kbus")
        );
        assert_eq!(
            catalog.link(ai, coupler).map(|b| b.id.as_str()),
            Some("wago-kbus")
        );
        assert_eq!(
            catalog.link(ai, ecat).map(|b| b.id.as_str()),
            Some("wago-kbus")
        );
        // A Modbus TCP coupler below a controller that is a Modbus TCP client.
        assert_eq!(
            catalog.link(coupler, pfc).map(|b| b.id.as_str()),
            Some("modbus-tcp")
        );
        // Not the other way round, and an EtherCAT coupler needs an EtherCAT master.
        assert_eq!(catalog.link(pfc, coupler), None);
        assert_eq!(catalog.link(ecat, pfc), None);
        assert_eq!(catalog.link(pfc, ai), None);
        let modules: Vec<&str> = catalog
            .modules_for(coupler)
            .iter()
            .map(|e| e.article.as_str())
            .collect();
        assert_eq!(modules, ["750-466", "750-643"]);
        assert_eq!(
            catalog.port_names(coupler),
            ["K-bus (head)", "Modbus TCP (server)"]
        );
    }

    #[test]
    fn a_changed_or_unlisted_file_is_refused() {
        let dir = Temp::new("changed");
        dir.catalog(&base());
        std::fs::write(
            dir.0.join("vendors/wago/devices/750-466.toml"),
            AI.replace("2 AI", "3 AI"),
        )
        .unwrap();
        assert!(load(&dir.0).unwrap_err().contains("SHA-256"));
        // Paths outside the catalog folders are refused before anything is read.
        for path in [
            "../x.toml",
            "vendors/../../x.toml",
            "vendors/wago/devices/../../../x.toml",
            "tools/build.mjs",
            "vendors/WAGO/vendor.toml",
            "vendors/wago/devices/.hidden.toml",
            "buses/a/b.toml",
        ] {
            let manifest = format!(
                "format = 2\nversion = \"2\"\n[[file]]\npath = \"{path}\"\nsha256 = \"00\"\n"
            );
            std::fs::write(dir.0.join("catalog.toml"), manifest).unwrap();
            assert!(
                load(&dir.0).unwrap_err().contains("not a catalog path"),
                "{path}"
            );
        }
        std::fs::write(dir.0.join("catalog.toml"), "format = 1\nversion = \"1\"\n").unwrap();
        assert!(load(&dir.0).unwrap_err().contains("format 1"));
    }

    #[test]
    fn devices_must_use_known_manufacturers_and_buses() {
        let dir = Temp::new("refs");
        let mut files = base();
        files.retain(|(p, _)| *p != "buses/ethercat.toml");
        dir.catalog(&files);
        assert!(load(&dir.0).unwrap_err().contains("ethercat slave"));
        let mut files = base();
        files.retain(|(p, _)| *p != "vendors/wago/vendor.toml");
        dir.catalog(&files);
        // The K-bus names WAGO as its manufacturer, so it is refused first.
        assert!(load(&dir.0)
            .unwrap_err()
            .contains("manufacturer wago is not in the catalog"));
        files.retain(|(p, _)| *p != "buses/wago-kbus.toml");
        files.retain(|(p, _)| !p.contains("750-"));
        files.push((
            "vendors/wago/devices/750-8212.toml",
            "article = \"750-8212\"\nname = \"PFC200\"\ncategory = \"controller\"\n",
        ));
        dir.catalog(&files);
        assert!(load(&dir.0).unwrap_err().contains("no vendor.toml"));
    }

    #[test]
    fn devices_with_bad_values_are_refused() {
        let dir = Temp::new("buses");
        dir.catalog(&base());
        let buses = load(&dir.0).unwrap().buses;
        for (text, why) in [
            (
                AI.replace("750-466\"\nname", "750-467\"\nname"),
                "the file says",
            ),
            (AI.replace("inputs = 2", "inputs = 0"), "process image"),
            (AI.replace("inputs = 2", "inputs = 65"), "process image"),
            (AI.replace("io-module", "robot"), "category"),
            (
                AI.replace("role = \"module\"", "role = \"master\""),
                "not a role",
            ),
            (AI.replace("[process]", "[x]"), "unknown field"),
            (
                PFC.to_owned() + "[process]\nkind = \"analog\"\ninputs = 2\n",
                "only I/O modules",
            ),
            (
                MPBUS.replace(", Enable := TRUE", "); Danger(); (*"),
                "block",
            ),
            (
                MPBUS.replace("FB_MPBUS\"\nlibrary", "FB MPBUS\"\nlibrary"),
                "block",
            ),
            (
                MPBUS.replace("wago-mpbus\"\ninputs", "../x\"\ninputs"),
                "block",
            ),
            (
                MPBUS.replace("input_bytes = 8", "input_bytes = 300"),
                "process image",
            ),
        ] {
            let article = text
                .split('"')
                .nth(1)
                .map(|a| if a == "750-467" { "750-466" } else { a })
                .unwrap()
                .to_owned();
            let error = device(&text, "wago", &article, &buses, 3).unwrap_err();
            assert!(error.contains(why), "{why}: {error}");
        }
        assert!(valid_inputs(", Enable := TRUE, Layout := 1"));
        assert!(!valid_inputs(", Enable := X"));
        assert!(!valid_inputs("Enable := TRUE"));
        // Order numbers of other manufacturers are paths too.
        assert!(
            valid_article("2688310") && valid_article("1315170000") && valid_article("UR20-4DI-P")
        );
        assert!(!valid_article("../x") && !valid_article(".x") && !valid_article("a/b"));
    }

    #[test]
    fn drawings_outside_the_subset_are_not_used() {
        assert!(parse_drawing(DRAWING).is_some());
        for bad in [
            DRAWING.replace("<line", "<script>alert(1)</script><line"),
            DRAWING.replace("<line", "<path d=\"M0 0 A1 1 0 0 1 2 2\"/><line"),
            DRAWING.replace("#9a9a9a", "url(#g)"),
            DRAWING.replace("0 0 30 144", "0 0 30 5000"),
            DRAWING.replace("<line", "<image href=\"x.png\"/><line"),
            DRAWING.replace("</svg>", ""),
            DRAWING.replace("x2=\"28\"", "x2=\"NaN\""),
        ] {
            assert_eq!(parse_drawing(&bad), None, "{bad}");
        }
    }

    #[test]
    fn settings_are_checked_before_git_sees_them() {
        assert!(Settings::default().check().is_ok());
        let with = |url: &str, version: &str| Settings {
            url: url.into(),
            version: version.into(),
        };
        assert!(with("--upload-pack=x", "v2.0.0").check().is_err());
        assert!(with("http://host/a b", "v2.0.0").check().is_err());
        assert!(with(DEFAULT_URL, "main").check().is_err());
        assert!(with(DEFAULT_URL, "v2.0.0/../x").check().is_err());
        assert!(with(DEFAULT_URL, "1.2.3").check().is_ok());
    }

    #[test]
    fn a_tagged_catalog_is_fetched_with_git_and_checked() {
        let source = Temp::new("source");
        source.catalog(&base());
        let git = |args: &[&str]| {
            let status = Command::new("git")
                .arg("-C")
                .arg(&source.0)
                .args(args)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .unwrap();
            assert!(status.success(), "{args:?}");
        };
        git(&["init", "--quiet"]);
        git(&["-c", "core.autocrlf=false", "add", "."]);
        git(&[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--quiet",
            "-m",
            "catalog",
        ]);
        git(&["tag", "v2.0.0"]);
        let cache = Temp::new("cache");
        let settings = Settings {
            url: source.0.to_string_lossy().into(),
            version: "v2.0.0".into(),
        };
        let catalog = fetch_into(&settings, &cache.0).unwrap();
        assert_eq!(catalog.devices.len(), 5);
        assert!(cache.0.join("v2.0.0/catalog.toml").is_file());
        assert!(!cache.0.join("v2.0.0/.git").exists());
        assert_eq!(load(&cache.0.join("v2.0.0")).unwrap(), catalog);
        // A version that does not exist leaves the fetched one alone.
        let missing = Settings {
            version: "v9.9.9".into(),
            ..settings
        };
        assert!(fetch_into(&missing, &cache.0)
            .unwrap_err()
            .contains("v9.9.9"));
        assert!(cache.0.join("v2.0.0/catalog.toml").is_file());
    }

    /// The published catalog's 750-375 is what a PROFINET scan of it finds, and WAGO's GSDML
    /// imported as an own device gives it its modules. Run with PROCERION_DEVICE_CATALOG set to
    /// a checkout of procerion-devices, PROCERION_GSDML to WAGO's GSDML-V2.43 file for the
    /// 750/753 series and PROCERION_GSDML_DAP=DIM 41.
    #[test]
    #[ignore]
    fn the_750_375_is_found_by_what_dcp_answers() {
        let directory =
            std::env::var_os("PROCERION_DEVICE_CATALOG").expect("PROCERION_DEVICE_CATALOG");
        let published = load(Path::new(&directory)).unwrap();
        // Only our own data: the coupler and its identity, no tables from the GSDML.
        let bare = published.wago("750-375").unwrap();
        assert!(!bare.communication.contains_key("profinet"));
        assert!(bare.identity.contains_key("profinet"));
        let catalog = crate::own_devices::with_makers_gsdml(Path::new(&directory));
        // VendorID 0x011D (WAGO) and DeviceID 0x02EE (the 750/753 family) from WAGO's GSDML.
        let found: BTreeMap<String, serde_json::Value> = [
            ("vendor_id".to_string(), serde_json::json!(0x011d)),
            ("device_id".to_string(), serde_json::json!(0x02ee)),
        ]
        .into();
        let coupler = catalog.by_identity("profinet", &found).unwrap();
        assert_eq!(coupler.article, "750-375");
        let profinet = &coupler.communication["profinet"];
        assert_eq!(profinet["ident"], "0x0b000177");
        let modules = profinet["module"].as_array().unwrap();
        let power = modules.iter().find(|m| m["order"] == "75x-495").unwrap();
        assert_eq!(power["submodule"][0]["input"], 24);
        let pfc = catalog.wago("750-8212").unwrap();
        // The PFC200 is the IO controller the coupler hangs below.
        assert!(catalog.link(coupler, pfc).is_some());
    }

    /// The catalog's UR20-FBC-MOD-TCP packs its modules in slot order, its modules are found by
    /// the IDs the coupler lists, and the station of the runtime's simulated UR20 gets the places
    /// the coupler reports (modbus_io::tests::Ur20). Run with PROCERION_DEVICE_CATALOG.
    #[test]
    #[ignore]
    fn a_ur20_station_is_laid_out_as_the_coupler_reports_it() {
        let directory =
            std::env::var_os("PROCERION_DEVICE_CATALOG").expect("PROCERION_DEVICE_CATALOG");
        let catalog = load(Path::new(&directory)).unwrap();
        let entry = catalog.device("weidmuller", "UR20-FBC-MOD-TCP").unwrap();
        let mut coupler = crate::io_topology::Coupler::from_catalog(1, entry);
        assert_eq!(catalog.couplers().iter().flat_map(|(_, list)| list).filter(|e| e.vendor == "weidmuller").count(), 2);
        let module = catalog.device("weidmuller", "UR20-4DI-P").unwrap();
        assert!(catalog.link(module, entry).is_some());
        set_active(Some(catalog));
        let packing = crate::device_view::packing(Some(&coupler)).unwrap();
        assert!(io_addresses::packs_in_slot_order(&packing));
        let registers = io_addresses::CouplerRegisters::from_communication(&packing).unwrap();
        assert_eq!(registers.module_ids, Some([0x27FE, 0x2A00, 0x2B00, 0x8000]));
        let ids = [(0x0009_1F84u32, None, Some(0)), (0x0401_15C4, None, Some(16)), (0x0013_1FC1, None, Some(80)), (0x0101_2FA0, Some(0), None), (0x0103_AFD0, Some(16), None)];
        let identified: Vec<io_addresses::Identified> = ids
            .iter()
            .map(|&(id, output_offset, input_offset)| io_addresses::Identified { id, output_offset, input_offset })
            .collect();
        let (modules, differences) = io_addresses::from_identifiers(&identified, &[], &io_addresses::Overrides::new());
        let models: Vec<&str> = modules.iter().map(|m| m.model.as_str()).collect();
        assert_eq!(models, ["UR20-4DI-P", "UR20-4AI-UI-16", "UR20-8DI-P-2W", "UR20-4DO-P", "UR20-16DO-P"]);
        assert_eq!(differences.len(), 5);
        coupler.modules = modules;
        // The project now has the coupler's modules: no differences, the places match.
        let (_, differences) = io_addresses::from_identifiers(&identified, &coupler.modules, &io_addresses::Overrides::new());
        assert!(differences.is_empty(), "{differences:?}");
        let layout = crate::device_view::station_layout(Some(&packing), &coupler.modules, &io_addresses::Overrides::new());
        let first = |slot: u16| layout.rows.iter().find(|r| r.slot == slot).and_then(|r| r.address.clone()).unwrap();
        assert_eq!([first(1), first(2), first(3), first(4), first(5)], ["%IX0.0", "%IW1", "%IX10.0", "%QX0.0", "%QX2.0"]);
        assert_eq!(io_addresses::compare_slot_order(&layout, [32, 88, 0, 0]), crate::i18n::tr("Stemmer med kobleren."));
        // fieldbus.json carries the description, which needs runtime v0.54.0.
        coupler.endpoint = "192.168.10.230:502".into();
        coupler.input_offset = 1000;
        coupler.output_offset = 1000;
        let json = crate::device_view::fieldbus_sources(std::slice::from_ref(&coupler), None).unwrap().unwrap();
        assert!(json.contains("slot-order") && json.contains("identifiers"), "{json}");
        assert!(crate::field_points::has_identified_coupler(&json));
        set_active(None);
    }

    /// The published catalog gives the same process images as the built-in table, and the
    /// heads Studio uses take those modules. Run with PROCERION_DEVICE_CATALOG set to a
    /// checkout of procerion-devices.
    #[test]
    #[ignore]
    fn the_catalog_matches_the_built_in_table() {
        let directory =
            std::env::var_os("PROCERION_DEVICE_CATALOG").expect("PROCERION_DEVICE_CATALOG");
        let catalog = load(Path::new(&directory)).unwrap();
        // 750-652 is drawn with its latches reaching over the module before it.
        let serial = catalog.wago("750-652").unwrap().drawing.as_ref().unwrap();
        assert!(serial.x < 0.0 && serial.shapes.len() > 30);
        for entry in catalog.modules(WAGO) {
            let article = &entry.article;
            assert_eq!(entry.kind, io_addresses::module_kind(article), "{article}");
            // Modules are drawn at real size: 12 mm housings, 100 mm high.
            let drawing = entry.drawing.as_ref().expect(article);
            assert!(drawing.millimetres, "{article}: millimetres");
            assert_eq!(
                (drawing.body(), drawing.height),
                ((0.0, 12.0), 100.0),
                "{article}"
            );
            let block = crate::device_view::block(article);
            assert_eq!(
                entry.block.as_ref().map(|b| (b.fb, b.library, b.inputs)),
                block.map(|b| (b.fb, b.library, b.inputs)),
                "{article}"
            );
        }
        let pfc = catalog.wago("750-8212").unwrap();
        let coupler = catalog.wago("750-362").unwrap();
        for article in crate::device_view::ARTICLES {
            let entry = catalog
                .wago(article)
                .unwrap_or_else(|| panic!("{article} missing"));
            assert!(catalog.link(entry, pfc).is_some(), "{article} on the PFC");
            assert!(
                catalog.link(entry, coupler).is_some(),
                "{article} on the coupler"
            );
        }
        assert_eq!(
            catalog.link(coupler, pfc).map(|b| b.id.as_str()),
            Some("modbus-tcp")
        );
        for vendor in ["wago", "phoenix-contact", "weidmuller", "beckhoff"] {
            assert!(catalog.vendors.contains_key(vendor), "{vendor}");
        }
        // Format 3: how the runtime talks to the 750-362 today, as data, and how an EtherCAT
        // scan recognises the EK1100.
        let modbus = &coupler.communication["modbus"];
        assert_eq!(modbus["inputs"]["function"], "input");
        assert_eq!(modbus["image_sizes"]["digital_in_bits"], "0x1025");
        assert_eq!(modbus["watchdog"]["time"], "0x1000");
        let ek1100 = catalog.device("beckhoff", "EK1100").expect("EK1100");
        assert_eq!(ek1100.identity["ethercat"]["product_code"], 0x044c2c52);
        assert!(catalog.link(ek1100, pfc).is_none(), "an EtherCAT slave needs an EtherCAT master");
    }
}
