//! Project-owned remote-I/O topology; no network traffic or inferred channel addresses.
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Module {
    pub slot: u16,
    pub model: String,
    pub version: String,
    pub source_hash: String,
    /// The submodule chosen where a PROFINET module offers several for one subslot (its ident
    /// as in the catalog, e.g. `0x44000003`); empty = the catalog's preset. Before `channels`:
    /// TOML writes plain values before tables.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub submodule: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channels: Vec<crate::io_mapping::Channel>,
    /// Settings of its PROFINET parameter records changed from the catalog's defaults.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<Parameter>,
}

/// A setting of a PROFINET parameter record (a GSDML `Ref`) set to another value than the
/// catalog's default: where it lies (subslot, record index, byte, bit) and its value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parameter {
    pub subslot: u16,
    pub index: u16,
    pub byte: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bit: u32,
    pub value: i64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Coupler {
    pub id: u64,
    pub name: String,
    pub definition: String,
    pub version: String,
    pub protocol: String,
    pub bus: String,
    pub endpoint: String,
    pub unit: u8,
    /// Where the coupler's data starts in the Procerion runtime's process image (bytes, schema
    /// 16). 0: the coupler is the runtime's own I/O source ("io": {"kind": "modbus"}). Before
    /// `modules`: TOML writes plain values before tables.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub input_offset: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub output_offset: u32,
    #[serde(default)]
    pub modules: Vec<Module>,
    /// Settings of the coupler's own PROFINET parameter records (slot 0) changed from the
    /// catalog's defaults.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<Parameter>,
    /// How the runtime reads a field device with its own register list (F1); None: the
    /// catalog's `[communication.modbus]`, or the runtime's defaults.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading: Option<PointReading>,
    /// The serial line of a Modbus RTU field device (`endpoint` is the port).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<SerialLine>,
    /// A field device's own register list (imported from CSV); empty: the catalog's points.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<FieldPoint>,
    /// How a BACnet/IP device is reached and written (F4, Studio 0.999.232).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bacnet: Option<BacnetSettings>,
    /// A BACnet/IP device's objects as points (imported from an EDE file).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<BacnetPoint>,
    /// How an EtherNet/IP adapter is connected (F3, Studio 0.999.235).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eip: Option<EipSettings>,
}

/// An EtherNet/IP adapter's class 1 connection (runtime v0.57.0): the assembly instances and
/// their sizes, the packet interval and the electronic key. The input assembly lands from the
/// device's input offset, the output assembly is sent from its output offset.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EipSettings {
    /// The requested packet interval (ms) in both directions.
    pub rpi_ms: u32,
    pub input_instance: u32,
    pub input_size: u16,
    /// Size 0: an input-only connection, the instance is the adapter's heartbeat.
    pub output_instance: u32,
    pub output_size: u16,
    pub config_instance: u32,
    /// Configuration data sent with the Forward_Open (hex); empty for none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub config_data: String,
    /// The outputs carry the run/idle header (most adapters want it).
    pub run_idle_output: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub run_idle_input: bool,
    /// The connection times out after RPI × (4 << multiplier).
    pub multiplier: u8,
    /// low, high, scheduled or urgent.
    pub priority: String,
    /// The product an EDS file named, for example "WAGO 750-363" (Studio 0.999.237).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub product: String,
    /// The electronic key the adapter checks; None: any device answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<EipKey>,
}

impl Default for EipSettings {
    fn default() -> Self {
        Self {
            rpi_ms: 10,
            input_instance: 100,
            input_size: 0,
            output_instance: 150,
            output_size: 0,
            config_instance: 151,
            config_data: String::new(),
            run_idle_output: true,
            run_idle_input: false,
            multiplier: 2,
            priority: "scheduled".into(),
            product: String::new(),
            key: None,
        }
    }
}

/// The identity an EtherNet/IP adapter must have to take the connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EipKey {
    pub vendor_id: u16,
    pub device_type: u16,
    pub product_code: u16,
    #[serde(default)]
    pub major: u8,
    #[serde(default)]
    pub minor: u8,
    /// A device that says it is compatible with this revision is enough.
    pub compatible: bool,
}

/// One object of a BACnet device as a point (F4): the catalog's `[[point]]` with its
/// `[point.bacnet]` flattened.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BacnetPoint {
    pub name: String,
    /// `input`, `output` or `inout`.
    pub direction: String,
    /// The IEC type the program sees.
    #[serde(rename = "type")]
    pub kind: String,
    /// `analog-input`, `binary-output` … as the runtime names them.
    pub object: String,
    pub instance: u32,
    /// Empty: present-value.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub property: String,
    /// The output's priority instead of the device's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<f64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}
// Scale and offset are checked finite before a point is kept.
impl Eq for BacnetPoint {}

/// How a BACnet/IP device is reached and written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BacnetSettings {
    /// The device object's instance (from the EDE file or a scan).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_instance: Option<u32>,
    /// A device behind a BACnet router: its network and MAC there (hex); `endpoint` is the
    /// router's address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<u16>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mac: String,
    /// The priority outputs are written at (1–16).
    pub priority: u8,
    /// When the program stops: give the priority back (write NULL) instead of holding.
    #[serde(default)]
    pub relinquish: bool,
    /// Most properties in one ReadPropertyMultiple.
    pub max_objects: u16,
    /// Subscribe to the changes of the inputs (COV, runtime v0.56.0) instead of reading them
    /// every cycle.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cov: bool,
    /// How long a subscription lasts (s), renewed at half of it.
    #[serde(default = "cov_lifetime")]
    pub cov_lifetime: u32,
}

fn cov_lifetime() -> u32 {
    300
}
impl Default for BacnetSettings {
    fn default() -> Self {
        Self {
            device_instance: None,
            network: None,
            mac: String::new(),
            priority: 16,
            relinquish: false,
            max_objects: 20,
            cov: false,
            cov_lifetime: 300,
        }
    }
}

/// A point of a field device's own register list, as the catalog's `[[point]]` with its
/// `[point.modbus]` flattened (F1, Studio 0.999.229).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldPoint {
    pub name: String,
    /// `input`, `output` or `inout`.
    pub direction: String,
    /// The IEC type the program sees.
    #[serde(rename = "type")]
    pub kind: String,
    /// `coil`, `discrete`, `input` or `holding`.
    pub function: String,
    /// The protocol address (from 0).
    pub address: u16,
    /// `bool`, `int16`, `uint16`, `int32`, `uint32` or `float32`.
    pub format: String,
    /// `big` or `little`; empty: the device's.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub word_order: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bit: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<f64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}
// Scale and offset are checked finite before a point is kept.
impl Eq for FieldPoint {}

/// How a field device with its own register list is read (`[communication.modbus]`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointReading {
    pub max_registers: u16,
    #[serde(default)]
    pub max_gap: u16,
    /// `big` or `little`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub word_order: String,
    #[serde(default)]
    pub write_multiple: bool,
}
impl Default for PointReading {
    fn default() -> Self {
        Self {
            max_registers: 120,
            max_gap: 0,
            word_order: String::new(),
            write_multiple: false,
        }
    }
}

/// The settings of a serial line (Modbus RTU): every device on one port has the same.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SerialLine {
    pub baud: u32,
    /// `none`, `even` or `odd`.
    pub parity: String,
    pub stop_bits: u8,
}
impl Default for SerialLine {
    fn default() -> Self {
        Self {
            baud: 19200,
            parity: "even".into(),
            stop_bits: 1,
        }
    }
}
pub const BAUD_RATES: [u32; 8] = [1200, 2400, 4800, 9600, 19200, 38400, 57600, 115_200];

/// The definition of a Modbus TCP field device with its own register list (no catalog entry).
pub const GENERIC_MODBUS: &str = "org.procerion.generic.modbus-tcp";
/// The same on a serial line (Modbus RTU).
pub const GENERIC_MODBUS_RTU: &str = "org.procerion.generic.modbus-rtu";
/// A BACnet/IP device with its own object list (F4).
pub const GENERIC_BACNET: &str = "org.procerion.generic.bacnet-ip";
/// An EtherNet/IP adapter with its assemblies set by hand (F3).
pub const GENERIC_EIP: &str = "org.procerion.generic.ethernet-ip";
fn is_zero(value: &u32) -> bool {
    *value == 0
}
/// The definition of the first coupler Studio knew, kept so existing projects stay as they are.
pub const WAGO_750_362: &str = "org.procerion.wago-750-362";
const DEFINITION_PREFIX: &str = "org.procerion.";

/// A short id as the device catalog writes them (vendors, buses, protocols).
fn valid_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 40
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A network interface name as Linux allows it (empty: not set yet).
pub fn valid_interface(text: &str) -> bool {
    text.len() <= 15 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// A BACnet/IP address: a numeric IP, or IP:PORT.
pub fn valid_bacnet_address(text: &str) -> bool {
    text.parse::<std::net::IpAddr>().is_ok() || text.parse::<std::net::SocketAddr>().is_ok()
}

/// A serial port name: `/dev/ttyO0`, `/dev/ttyUSB0`, `/dev/serial/by-id/…` or `COM3`.
pub fn valid_serial_port(text: &str) -> bool {
    let dev = text.strip_prefix("/dev/").is_some_and(|rest| {
        !rest.is_empty()
            && !rest.contains("..")
            && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-/:".contains(&b))
    });
    let com = text
        .strip_prefix("COM")
        .is_some_and(|n| !n.is_empty() && n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit()));
    text.len() <= 96 && (dev || com)
}

/// A bus by its catalog name, or a known one by its usual name.
pub fn bus_name(id: &str) -> String {
    if let Some(bus) = crate::device_catalog::active().and_then(|c| c.buses.get(id).cloned()) {
        return bus.name;
    }
    match id {
        "modbus-tcp" => "Modbus TCP",
        "modbus-rtu" => "Modbus RTU",
        "ethercat" => "EtherCAT",
        "profinet" => "PROFINET",
        "ethernetip" | "ethernet-ip" => "EtherNet/IP",
        "bacnet" | "bacnet-ip" => "BACnet/IP",
        "beckhoff-ebus" => "E-bus",
        "beckhoff-kbus" => "Beckhoff K-bus",
        other => other,
    }
    .into()
}

/// The definition naming a device description: `org.procerion.<vendor>.<article>`.
pub fn definition_for(vendor: &str, article: &str) -> String {
    if vendor == "wago" && article == "750-362" {
        WAGO_750_362.into()
    } else {
        format!("{DEFINITION_PREFIX}{vendor}.{article}")
    }
}

/// A PROFINET name of station made from a name in the project: small letters, digits and
/// hyphens ("Kobler 1" gives "kobler-1", "Tilluft Øst" "tilluft-ost"), at most 63 characters;
/// a name the standard keeps for other uses ("port-001", one that looks like an IP address)
/// gets "io-" in front, and an empty one "io-<fallback>".
pub fn station_name(name: &str, fallback: u64) -> String {
    let mut out = String::new();
    for c in name.trim().to_lowercase().chars() {
        let part = match c {
            'a'..='z' | '0'..='9' => c.to_string(),
            'æ' | 'ä' => "ae".into(),
            'ø' | 'ö' => "o".into(),
            'å' | 'á' | 'à' | 'â' => "a".into(),
            'ü' | 'ú' => "u".into(),
            'é' | 'è' | 'ê' => "e".into(),
            'ß' => "ss".into(),
            _ => "-".into(),
        };
        if part == "-" && (out.is_empty() || out.ends_with('-')) {
            continue;
        }
        out.push_str(&part);
    }
    let mut out = out.trim_end_matches('-').to_owned();
    let looks_like_ip = !out.is_empty() && out.chars().all(|c| c.is_ascii_digit() || c == '-');
    if out.is_empty() {
        out = format!("io-{fallback}");
    } else if out.starts_with("port-") || looks_like_ip {
        out = format!("io-{out}");
    }
    out.truncate(63);
    out.trim_end_matches('-').to_owned()
}

#[cfg(test)]
mod station_tests {
    #[test]
    fn a_name_in_the_project_becomes_a_name_of_station() {
        use super::station_name;
        assert_eq!(station_name("Kobler 1", 1), "kobler-1");
        assert_eq!(station_name("  Tilluft Øst / Rom 2 ", 1), "tilluft-ost-rom-2");
        assert_eq!(station_name("Kjøkken-Æbleskive", 1), "kjokken-aebleskive");
        assert_eq!(station_name("---", 4), "io-4");
        assert_eq!(station_name("port-001", 1), "io-port-001");
        assert_eq!(station_name("192.168.0.1", 1), "io-192-168-0-1");
        assert_eq!(station_name(&"x".repeat(80), 1).len(), 63);
    }
}

impl Coupler {
    /// A PROFINET coupler's name of station: its name in the project ([`station_name`]). The
    /// driver finds the device by it; "find and name devices" gives the device this name.
    pub fn station_name(&self) -> String {
        station_name(&self.name, self.id)
    }

    /// The device description it is: vendor and article in the device catalog.
    pub fn description(&self) -> Option<(&str, &str)> {
        if self.definition == WAGO_750_362 {
            return Some(("wago", "750-362"));
        }
        let (vendor, article) = self.definition.strip_prefix(DEFINITION_PREFIX)?.split_once('.')?;
        let article_ok = !article.is_empty()
            && article.len() <= 64
            && article
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/'));
        (valid_id(vendor) && article_ok).then_some((vendor, article))
    }
    /// Whether this is the WAGO 750-362, the coupler with the built-in tables.
    /// A Modbus TCP field device whose points are its own register list.
    pub fn is_generic_modbus(&self) -> bool {
        self.definition == GENERIC_MODBUS || self.definition == GENERIC_MODBUS_RTU
    }
    /// A BACnet/IP device (F4; `endpoint` is its IP address, with a port when not 47808).
    pub fn is_bacnet(&self) -> bool {
        self.protocol == "bacnet-ip"
    }
    /// A BACnet/IP device with its own object list, to fill from an EDE file.
    pub fn generic_bacnet(id: u64) -> Self {
        Self {
            name: format!("BACNET_{id}"),
            definition: GENERIC_BACNET.into(),
            protocol: "bacnet-ip".into(),
            bus: String::new(),
            bacnet: Some(BacnetSettings::default()),
            ..Self::wago(id)
        }
    }
    /// An EtherNet/IP adapter (F3; `endpoint` is its IP address, with a port when not 44818).
    pub fn is_eip(&self) -> bool {
        self.protocol == "ethernet-ip"
    }
    /// A device reached by its IP address (Modbus TCP, BACnet/IP, EtherNet/IP).
    pub fn is_ip_device(&self) -> bool {
        self.is_modbus() || self.is_bacnet() || self.is_eip()
    }
    /// An EtherNet/IP adapter whose assemblies are set in the device view.
    pub fn generic_eip(id: u64) -> Self {
        Self {
            name: format!("EIP_{id}"),
            definition: GENERIC_EIP.into(),
            protocol: "ethernet-ip".into(),
            bus: String::new(),
            eip: Some(EipSettings::default()),
            ..Self::wago(id)
        }
    }
    /// Whether the device is on a serial line (Modbus RTU; `endpoint` is the port).
    pub fn is_rtu(&self) -> bool {
        self.protocol == "modbus-rtu"
    }
    /// A Modbus RTU field device with its own register list, to fill from CSV.
    pub fn generic_rtu(id: u64) -> Self {
        Self {
            name: format!("RTU_{id}"),
            definition: GENERIC_MODBUS_RTU.into(),
            protocol: "modbus-rtu".into(),
            bus: String::new(),
            line: Some(SerialLine::default()),
            ..Self::wago(id)
        }
    }
    /// A Modbus TCP field device with its own register list, to fill from CSV.
    pub fn generic_modbus(id: u64) -> Self {
        Self {
            name: format!("MODBUS_{id}"),
            definition: GENERIC_MODBUS.into(),
            bus: String::new(),
            ..Self::wago(id)
        }
    }
    pub fn is_wago_750_362(&self) -> bool {
        self.definition == WAGO_750_362
    }
    /// Whether the coupler is reached over Modbus TCP (IP address and unit).
    pub fn is_modbus(&self) -> bool {
        self.protocol == "modbus-tcp"
    }
    /// The protocol in a program package's `fieldbus.json` and in `bus.scan`.
    pub fn fieldbus_protocol(&self) -> &str {
        match self.protocol.as_str() {
            "modbus-tcp" => "modbus",
            "bacnet-ip" => "bacnet",
            "ethernet-ip" => "ethernetip",
            other => other,
        }
    }
    /// The network it is reached on, for example "Modbus TCP" or "EtherCAT".
    pub fn network_name(&self) -> String {
        bus_name(&self.protocol)
    }
    /// The bus its modules are on, for example "K-bus"; empty when it has none.
    pub fn module_bus_name(&self) -> String {
        match self.bus.as_str() {
            "" => String::new(),
            "k-bus" => "K-bus".into(),
            other => bus_name(other),
        }
    }
    /// For example "WAGO 750-362", with the vendor's name from the catalog when it has one.
    pub fn product(&self) -> String {
        if self.definition == GENERIC_MODBUS {
            return crate::i18n::tr("Modbus TCP-enhet").to_owned();
        }
        if self.definition == GENERIC_MODBUS_RTU {
            return crate::i18n::tr("Modbus RTU-enhet").to_owned();
        }
        if self.definition == GENERIC_BACNET {
            return crate::i18n::tr("BACnet/IP-enhet").to_owned();
        }
        if self.definition == GENERIC_EIP {
            return match self.eip.as_ref().filter(|e| !e.product.is_empty()) {
                Some(settings) => settings.product.clone(),
                None => crate::i18n::tr("EtherNet/IP-enhet").to_owned(),
            };
        }
        let Some((vendor, article)) = self.description() else {
            return self.definition.clone();
        };
        let name = crate::device_catalog::active()
            .and_then(|catalog| catalog.vendors.get(vendor).map(|v| v.name.clone()))
            .unwrap_or_else(|| vendor.to_ascii_uppercase());
        format!("{name} {article}")
    }
    /// A coupler from its catalog description: the network it is reached on (its port with
    /// another role than `head` or `node`) and the module bus behind it (its `head` port).
    pub fn from_catalog(id: u64, entry: &crate::device_catalog::Entry) -> Self {
        if entry.vendor == "wago" && entry.article == "750-362" {
            return Self::wago(id);
        }
        let network = entry
            .ports
            .iter()
            .find(|p| p.role != "head" && p.role != "node")
            .map_or("modbus-tcp", |p| p.bus.as_str());
        let bus = entry
            .ports
            .iter()
            .find(|p| p.role == "head")
            .map_or("", |p| p.bus.as_str());
        let tag: String = format!("{}_{}", entry.vendor, entry.article)
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' })
            .collect();
        // An EtherNet/IP adapter starts with the catalog's connection, to change in the project.
        let eip = (network == "ethernet-ip").then(|| crate::eip_view::from_catalog(entry));
        Self {
            id,
            name: format!("{tag}_{id}"),
            definition: definition_for(&entry.vendor, &entry.article),
            version: "0.1.0-draft".into(),
            protocol: network.into(),
            bus: bus.into(),
            endpoint: String::new(),
            unit: 1,
            modules: Vec::new(),
            input_offset: 0,
            output_offset: 0,
            parameters: Vec::new(),
            reading: None,
            line: None,
            points: Vec::new(),
            bacnet: None,
            objects: Vec::new(),
            eip,
        }
    }
    pub fn wago(id: u64) -> Self {
        Self {
            id,
            name: format!("WAGO_750_362_{id}"),
            definition: "org.procerion.wago-750-362".into(),
            version: "0.1.0-draft".into(),
            protocol: "modbus-tcp".into(),
            bus: "k-bus".into(),
            endpoint: String::new(),
            unit: 1,
            modules: Vec::new(),
            input_offset: 0,
            output_offset: 0,
            parameters: Vec::new(),
            reading: None,
            line: None,
            points: Vec::new(),
            bacnet: None,
            objects: Vec::new(),
            eip: None,
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.id == 0
            || self.id == u64::MAX
            || self.name.trim().is_empty()
            || self.name.len() > 128
            || self.description().is_none()
            || self.version != "0.1.0-draft"
            || !valid_id(&self.protocol)
            // The 750-362 keeps the names it was written with.
            || (self.is_wago_750_362() && (self.protocol != "modbus-tcp" || self.bus != "k-bus"))
            || !(self.bus.is_empty() || valid_id(&self.bus))
            || self.modules.len() > 250
            || self.input_offset > 65_000
            || self.output_offset > 65_000
            || !self.input_offset.is_multiple_of(2)
            || !self.output_offset.is_multiple_of(2)
        {
            return Err("Invalid remote-I/O coupler description".into());
        }
        // Modbus TCP: numeric IP:PORT. A fieldbus master (EtherCAT): the network interface the
        // line is on, for example eth1.
        if self.is_modbus() {
            if !self.endpoint.is_empty() && self.endpoint.parse::<std::net::SocketAddr>().is_err() {
                return Err("Remote I/O endpoint must be numeric IP:PORT or empty".into());
            }
        } else if self.is_bacnet() {
            if !self.endpoint.is_empty() && !valid_bacnet_address(&self.endpoint) {
                return Err("A BACnet/IP address is a numeric IP, with :PORT when not 47808".into());
            }
            if let Some(settings) = &self.bacnet {
                if !(1..=16).contains(&settings.priority)
                    || !(1..=64).contains(&settings.max_objects)
                    || settings.device_instance.is_some_and(|i| i > 4_194_302)
                {
                    return Err("Invalid BACnet settings".into());
                }
            }
        } else if self.is_eip() {
            if !self.endpoint.is_empty() && !valid_bacnet_address(&self.endpoint) {
                return Err("An EtherNet/IP address is a numeric IP, with :PORT when not 44818".into());
            }
            if let Some(settings) = &self.eip {
                crate::eip_view::check_settings(settings)?;
            }
        } else if self.is_rtu() {
            if !self.endpoint.is_empty() && !valid_serial_port(&self.endpoint) {
                return Err("A serial port is /dev/… or COMn".into());
            }
            if let Some(line) = &self.line {
                if !BAUD_RATES.contains(&line.baud)
                    || !["none", "even", "odd"].contains(&line.parity.as_str())
                    || !(1..=2).contains(&line.stop_bits)
                {
                    return Err("Invalid serial line settings".into());
                }
            }
        } else if !valid_interface(&self.endpoint) {
            return Err("A network interface name has 1–15 letters, digits, '.', '-' or '_'".into());
        }
        let mut slots = std::collections::BTreeSet::new();
        for module in &self.modules {
            if module.channels.len() > 128 {
                return Err("Too many channels".into());
            }
            let mut channel_ids = std::collections::BTreeSet::new();
            for channel in &module.channels {
                channel.validate()?;
                if !channel_ids.insert(channel.id) {
                    return Err("Duplicate channel ID".into());
                }
            }

            if module.slot == 0
                || module.slot > 250
                || !slots.insert(module.slot)
                || module.model.trim().is_empty()
                || module.model.len() > 128
                || module.version.len() > 128
                || module.source_hash.len() != 64
                || !module
                    .source_hash
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit())
            {
                return Err("Invalid or duplicate K-bus slot / device-library source".into());
            }
        }
        Ok(())
    }
}
pub fn validate(couplers: &[Coupler]) -> Result<(), String> {
    if couplers.len() > 64 {
        return Err("Too many remote-I/O couplers".into());
    }
    let mut ids = std::collections::BTreeSet::new();
    let mut writers = std::collections::BTreeSet::new();
    for coupler in couplers {
        coupler.validate()?;
        for module in &coupler.modules {
            for channel in &module.channels {
                if channel.direction == crate::io_mapping::Direction::Input {
                    if let Some(target) = &channel.target {
                        if !writers.insert(target.path.to_ascii_uppercase()) {
                            return Err("Multiple input channels write the same variable".into());
                        }
                    }
                }
            }
        }

        if !ids.insert(coupler.id) {
            return Err("Duplicate remote-I/O ID".into());
        }
    }
    Ok(())
}
impl crate::Studio {
    pub(super) fn remote_io_tree(&mut self, ui: &mut eframe::egui::Ui, owner: u64, index: usize) {
        let couplers = self.instances[index].remote_io.clone();
        eframe::egui::CollapsingHeader::new(crate::i18n::tr("Devices / Remote I/O"))
            .id_salt(("remote-io", owner))
            .default_open(true)
            .show(ui, |ui| {
                for coupler in couplers {
                    eframe::egui::CollapsingHeader::new(format!("{} · {}", coupler.name, coupler.network_name()))
                        .id_salt((owner, coupler.id))
                        .default_open(true)
                        .show(ui, |ui| {
                            if ui.selectable_label(false, format!("{} · {}", coupler.network_name(), coupler.product())).clicked() {
                                self.select_device(Some(owner));
                                self.open(crate::Tab::Io);
                            }
                            eframe::egui::CollapsingHeader::new(match coupler.module_bus_name() { name if name.is_empty() => crate::i18n::tr("Moduler").to_owned(), name => name })
                                .id_salt((owner, coupler.id, "kbus"))
                                .default_open(true)
                                .show(ui, |ui| {
                                    for module in &coupler.modules {
                                        if ui
                                            .selectable_label(
                                                false,
                                                format!("{} · {}", module.slot, module.model),
                                            )
                                            .on_hover_text(format!(
                                                "{} · {}",
                                                crate::i18n::tr("Enhetsbeskrivelser"),
                                                module.version
                                            ))
                                            .clicked()
                                        {
                                            self.io_module_selection
                                                .insert((owner, coupler.id), module.slot);
                                            self.select_device(Some(owner));
                                            self.open(crate::Tab::Io);
                                        }
                                        if !module.channels.is_empty() {
                                            ui.indent(
                                                (owner, coupler.id, module.slot, "channels"),
                                                |ui| {
                                                    for channel in &module.channels {
                                                        let path = channel
                                                            .target
                                                            .as_ref()
                                                            .map_or("—", |target| {
                                                                target.path.as_str()
                                                            });
                                                        if ui
                                                            .selectable_label(
                                                                false,
                                                                format!(
                                                                    "{} / {}",
                                                                    channel.name, path
                                                                ),
                                                            )
                                                            .clicked()
                                                        {
                                                            self.io_module_selection.insert(
                                                                (owner, coupler.id),
                                                                module.slot,
                                                            );
                                                            self.select_device(Some(owner));
                                                            self.open(crate::Tab::Io);
                                                        }
                                                    }
                                                },
                                            );
                                        }
                                    }
                                });
                        });
                }
                if ui
                    .button(crate::i18n::tr("Konfigurer fjern-I/O …"))
                    .clicked()
                {
                    self.select_device(Some(owner));
                    self.open(crate::Tab::Io);
                }
            });
    }
    pub(super) fn reset_io_sessions(&mut self) {
        self.wago_scanners.clear();
        self.channel_reads.clear();
        self.io_address_history.clear();
        self.io_module_selection.clear();
        self.io_mapping_search.clear();
        self.modbus_inspector = Default::default();
    }
    pub(super) fn remote_io_ui(&mut self, ui: &mut eframe::egui::Ui) {
        use eframe::egui;
        let instances = &self.instances;
        self.wago_scanners.retain(|(owner, coupler), _| {
            instances.iter().any(|device| {
                device.id == *owner && device.remote_io.iter().any(|io| io.id == *coupler)
            })
        });
        self.channel_reads.retain(|(owner, coupler, slot), _| {
            instances.iter().any(|device| {
                device.id == *owner
                    && device.remote_io.iter().any(|io| {
                        io.id == *coupler && io.modules.iter().any(|module| module.slot == *slot)
                    })
            })
        });
        let reads = &self.channel_reads;
        self.io_address_history
            .retain(|key, _| reads.contains_key(key));
        for scanner in self.wago_scanners.values_mut() {
            scanner.poll();
        }
        if self.wago_scanners.values().any(|scanner| scanner.busy()) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        for ((owner, coupler, slot), reader) in &mut self.channel_reads {
            if let Some(io) = instances
                .iter()
                .find(|device| device.id == *owner)
                .and_then(|device| device.remote_io.iter().find(|io| io.id == *coupler))
            {
                if let Some(module) = io.modules.iter().find(|module| module.slot == *slot) {
                    reader.retain_channel_samples(&io.endpoint, io.unit, *slot, &module.channels);
                }
            }
            reader.poll();
            reader.advance_channel_batch();
        }
        if self.channel_reads.values().any(|reader| reader.busy()) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        let Some(index) = self
            .active_device
            .and_then(|owner| self.instances.iter().position(|device| device.id == owner))
        else {
            ui.label(crate::i18n::tr(
                "Velg en runtime-enhet i treet for å legge til fjern-I/O.",
            ));
            return;
        };
        crate::page::header(
            ui,
            crate::icons::Icon::Io,
            crate::i18n::tr("I/O configuration"),
            &format!("{} · Modbus TCP", self.instances[index].name),
            &[
                crate::i18n::tr("The couplers and Modbus devices this PLC reads and writes, and which variable each channel belongs to."),
                crate::i18n::tr("Project channel mappings remain drafts; this explicit configuration defines the runtime exchange."),
                crate::i18n::tr("DINT reads use low-word-first order. Keep-last-value requires a heartbeat watchdog in the PLC program. DINT points are imported; the channel editor edits BOOL points only."),
            ]
            .join("\n\n"),
            |_| (),
        );
        let current = self.device_analysis_current();
        let candidates = if current {
            self.device_semantic
                .result
                .as_ref()
                .and_then(|result| result.as_ref().ok())
                .filter(|report| {
                    report.symbol_total == report.symbols.len()
                        && !report
                            .diagnostics
                            .iter()
                            .any(|finding| finding.severity == "error")
                })
                .map(|report| {
                    crate::io_mapping::candidates(
                        report,
                        &self.instances[index].runtime.task.entries(),
                        &self.objects,
                        &self.source,
                    )
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let (analyze,mut add,declare,declare_dint)=ui.horizontal_wrapped(|ui| {
            {let runtime=&mut self.instances[index].runtime;runtime.runtime_io_history.controls(ui,&mut runtime.runtime_io);}
            ui.separator();
            let add=ui.add_enabled(self.instances[index].remote_io.len()<64,egui::Button::new(crate::i18n::tr("Add coupler"))).clicked();
            let (mut declare,mut declare_dint)=(false,false);
            procerion_ui::menu::button(ui, crate::i18n::tr("Declare variable"),|ui| {
                declare=ui.button(crate::i18n::tr("Declare BOOL…")).on_hover_text(crate::i18n::tr("Create an AT-located BOOL in Main or a GVL for I/O binding.")).clicked();
                declare_dint=ui.button(crate::i18n::tr("Declare DINT…")).on_hover_text(crate::i18n::tr("Add missing DINT AT declarations for a Modbus data source in Main or a GVL.")).clicked();
                if declare || declare_dint {procerion_ui::menu::close(ui);}
            });
            let analyze=ui.add_enabled(!self.device_semantic.busy,egui::Button::new(crate::i18n::tr("Analyze variables"))).on_hover_text(crate::i18n::tr("Refresh ST, GVL and task-bound FB mapping targets.")).clicked();
            if self.device_semantic.busy {ui.spinner();}
            if !current {crate::theme::note(ui,crate::i18n::tr("Variable analysis needed")).on_hover_text(crate::i18n::tr("Analyze this device for current mapping targets. ST/FB targets require configured program instances."));}
            (analyze,add,declare,declare_dint)
        }).inner;
        let declaration_request = self.io_declaration_dialog(ui, declare);
        if analyze {
            match self.device_analysis_source() {
                Ok(source) => {
                    self.device_semantic_owner = self.active_device;
                    self.device_semantic.request(source, ui.ctx());
                }
                Err(error) => self.project_message = error,
            }
        }
        let mut mapping_search = std::mem::take(&mut self.io_mapping_search);
        let selected = self.devices.selected_entry().filter(|entry| {
            entry.device.vendor.eq_ignore_ascii_case("WAGO") && entry.device.device_type == "32776"
        });
        let binding_source = self.device_analysis_source().unwrap_or_default();
        let owner = self.instances[index].id;
        let selections = &mut self.io_module_selection;
        let (io, runtime_io, runtime_history) = {
            let device = &mut self.instances[index];
            (
                &mut device.remote_io,
                &mut device.runtime.runtime_io,
                &mut device.runtime.runtime_io_history,
            )
        };
        let runtime_before = runtime_io.clone();
        if io.is_empty() && runtime_io.is_none() {
            add |= crate::page::empty(
                ui,
                crate::icons::Icon::Io,
                crate::i18n::tr("No couplers yet"),
                crate::i18n::tr("Add a WAGO 750-362 to map its channels to variables, or read registers from any Modbus TCP device below."),
                Some(crate::i18n::tr("Add coupler")),
            );
        }
        if add {
            let id = io
                .iter()
                .map(|coupler| coupler.id)
                .max()
                .unwrap_or(0)
                .saturating_add(1);
            io.push(Coupler::wago(id));
        }
        let mut remove = None;
        let mut source_request = None;
        let mut dint_request = None;
        ui.add_space(4.);
        crate::runtime::card(ui,"Runtime connections",|ui| {
            ui.spacing_mut().item_spacing.y=6.;
            crate::theme::note(ui,crate::i18n::tr("All configured Modbus peers, including software data sources without a physical coupler."));
            ui.horizontal_wrapped(|ui| {
                match crate::runtime_io::show_datasource(ui,owner,runtime_io,&binding_source) {
                    Some(crate::runtime_io::probe::Action::Source(request))=>source_request=Some(request),
                    Some(crate::runtime_io::probe::Action::Declare(request))=>dint_request=Some(request),
                    None=>{}
                }
                if let Some(message)=crate::runtime_io::import_button(ui,runtime_io) {self.project_message=message;}
            });
            crate::runtime_io::show(ui,runtime_io);
            if let Some(config)=runtime_io.as_ref() {
                match config.show_overview(ui,&binding_source) {
                    Some(crate::runtime_io::OverviewAction::Source(request))=>source_request=Some(request),
                    Some(crate::runtime_io::OverviewAction::Declare(request))=>dint_request=Some(request),
                    Some(crate::runtime_io::OverviewAction::Edit(request))=>crate::runtime_io::queue_datasource_edit(ui.ctx(),owner,request),
                    Some(crate::runtime_io::OverviewAction::Remove(request))=>crate::runtime_io::queue_datasource_removal(ui.ctx(),owner,request),
                    Some(crate::runtime_io::OverviewAction::Probe(request))=>crate::runtime_io::queue_datasource_probe(ui.ctx(),owner,request),
                    None=>{}
                }
            }
        });
        for coupler in io.iter_mut() {
            ui.add_space(8.);
            if !coupler.is_wago_750_362() {
                // The scanner and channel reads below are the 750-362's registers.
                crate::runtime::card(ui,"",|ui| ui.horizontal_wrapped(|ui| {
                    ui.strong(&coupler.name);
                    crate::theme::note(ui,format!("{} · {}",coupler.product(),crate::i18n::tr("vises i enhetsvisningen")));
                }));
                continue;
            }
            crate::runtime::card(ui,"",|ui| egui::CollapsingHeader::new(egui::RichText::new(&coupler.name).strong().size(15.)).id_salt(("remote-io-config",coupler.id)).default_open(true).show_unindented(ui,|ui| {
                let mut runtime_channel=None;
                let scanner=self.wago_scanners.entry((owner,coupler.id)).or_default();
                let slot=selections.entry((owner,coupler.id)).or_insert(0);
                if *slot==0 {*slot=coupler.modules.first().map_or(0,|module|module.slot);}
                ui.horizontal_wrapped(|ui| {
                    ui.label(if coupler.endpoint.is_empty() {crate::i18n::tr("Set address in Device setup")} else {coupler.endpoint.as_str()});
                    crate::theme::note(ui, crate::i18n::format("Unit {}", &[&coupler.unit.to_string()]));
                    scanner.show_toolbar(ui,&coupler.endpoint,coupler.unit);
                });
                crate::theme::view_tabs(ui, &mut scanner.view, &["Channels / Mapping", "Values", "Device setup"], crate::i18n::tr("These tabs show different views of the same coupler. Project mappings remain drafts until physically verified and integrated with the runtime. Scan and value reads are historical observations."));
                ui.add_space(4.);
                if scanner.view!=2 {ui.horizontal_wrapped(|ui| {
                    ui.add(crate::theme::field(&mut scanner.rack_search).hint_text(crate::theme::hint(crate::i18n::tr("Search I/O modules, channels, variables or PLC addresses…"))).desired_width(ui.available_width().min(470.))).on_hover_text(crate::i18n::tr("Filters connections and modules together. All search words must match. Use slot 3, #3 or 3 for an exact slot."));
                    if !scanner.rack_search.is_empty() && ui.button(crate::i18n::tr("Clear")).clicked() {scanner.rack_search.clear();}
                });}

                if crate::runtime_io::needs_connection(runtime_io,coupler) && scanner.view!=1 {
                    crate::runtime_io::show_create(ui,runtime_io,coupler,&binding_source);
                }
                if scanner.view==0 {
                    if let Some(config)=runtime_io.as_mut() {
                        match config.show_connections(ui,coupler,&binding_source,&scanner.rack_search) {
                            Some(crate::runtime_io::ConnectionAction::Module(selected))=>{*slot=selected;}
                            Some(crate::runtime_io::ConnectionAction::Source(request))=>{source_request=Some(request);}
                            None=>{}
                        }
                    }
                }
                let runtime_labels=runtime_io.as_ref().and_then(|config|config.channel_labels(coupler,&binding_source).ok());
                if scanner.view==2 {
                let (mut ip, mut port) = address_parts(&coupler.endpoint);
                egui::Grid::new(("coupler-setup",coupler.id)).num_columns(2).spacing([18.,8.]).show(ui,|ui| {
                    ui.label(crate::i18n::tr("Navn")); ui.add(crate::theme::field(&mut coupler.name).desired_width(252.)); ui.end_row();
                    ui.label(crate::i18n::tr("IP-adresse"));
                    let ip_changed = ui.add(crate::theme::field(&mut ip).hint_text(crate::theme::hint("192.168.1.10")).desired_width(252.)).changed();
                    ui.end_row();
                    ui.label(crate::i18n::tr("Port"));
                    let port_changed = ui.add_enabled(!ip.trim().is_empty(), egui::DragValue::new(&mut port).range(1..=65535)).changed();
                    if ip_changed || port_changed { coupler.endpoint = endpoint(&ip, port); }
                    ui.end_row();
                    ui.label("Unit ID"); ui.add(egui::DragValue::new(&mut coupler.unit).range(0..=255)); ui.end_row();
                });
                crate::theme::note(ui,crate::i18n::tr("Modbus TCP fieldbus coupler · K-bus")).on_hover_text(format!("{} / {}", coupler.definition, coupler.version));
                crate::runtime_io::peer_settings(ui,runtime_io,coupler);
                if let Err(error) = coupler.validate() { ui.colored_label(crate::theme::warning(), error); }
                if let Some(entry) = &selected { crate::theme::note(ui, format!("{}: {} · {}", crate::i18n::tr("Enhetsbeskrivelser"), entry.device.name, entry.device.version)); }
                if ui.add_enabled(selected.is_some() && coupler.modules.len() < 250, egui::Button::new(crate::i18n::tr("Legg valgt bibliotekenhet til K-bus"))).clicked() {
                    if let Some(entry) = &selected { let slot = coupler.modules.iter().map(|module| module.slot).max().unwrap_or(0) + 1; if slot <= 250 { coupler.modules.push(Module { submodule: String::new(), parameters: Vec::new(), slot, model: entry.device.name.clone(), version: entry.device.version.clone(), source_hash: entry.source_hash.clone(), channels: self.devices.channel_definitions(&entry.source_hash).map(|definitions| definitions.iter().enumerate().map(|(index, definition)| { crate::io_mapping::Channel::from_description(index as u16 + 1, definition) }).collect()).unwrap_or_default() }); } }
                }
                crate::theme::note(ui,crate::i18n::tr("Velg modul i enhetsbeskrivelsene først. Kompatibilitet må bekreftes før fysisk mapping."));
                if crate::page::danger(ui,true,crate::i18n::tr("Fjern kobler fra prosjektet")).clicked() { remove = Some(coupler.id); }
                    if let Some(module)=coupler.modules.iter().find(|module|module.slot==*slot) {
                        ui.separator();ui.strong(crate::i18n::format("Selected slot {} · {}", &[&module.slot.to_string(), &module.model.to_string()])).on_hover_text(crate::i18n::format("Metadata {} · {}", &[&module.version.to_string(), &module.source_hash.to_string()]));
                    }
                } else {
                    let wide=ui.available_width()>=1050. && scanner.rack.list && !scanner.rack.hidden;
                    ui.columns(if wide {2} else {1},|panes| {
                        {
                            let ui=&mut panes[0];
                    let reported=scanner.display_scan(&coupler.endpoint,coupler.unit).map(|scan|scan.modules.clone());
                    let slots=rack_slots(coupler.modules.iter().map(|module|module.slot),reported.as_ref().map_or(0,Vec::len));
                    if *slot==0 {*slot=slots.first().copied().unwrap_or(0);}
                    let visible:Vec<_>=slots.iter().copied().filter(|number|rack_matches_in(*number,coupler.modules.iter().find(|module|module.slot==*number),reported.as_ref().and_then(|values|values.get(usize::from(number.saturating_sub(1)))).copied(),&scanner.rack_search,&runtime_labels.as_ref().map_or_else(String::new,|labels|labels.search_text(*number)))).collect();
                    if !scanner.rack_search.trim().is_empty() {
                        crate::theme::note(ui, crate::i18n::format("{} / {} modules shown", &[&(visible.len()).to_string(), &(slots.len()).to_string()]));
                        if *slot!=0 && !visible.contains(slot) {ui.weak(crate::i18n::format("Selected slot {} is outside the filter; its workspace is kept.", &[&(*slot).to_string()]));}
                    }
                    if visible.is_empty() {ui.weak(if slots.is_empty() {crate::i18n::tr("No modules configured or reported yet.")} else {crate::i18n::tr("No modules match this search.")});}
                    if scanner.rack.show(ui,&coupler.modules,&slots,&visible,slot) {scanner.view=2; ui.ctx().request_repaint();}
                    if scanner.rack.list && !scanner.rack.hidden {
                    ui.scope(|ui| {
                        ui.spacing_mut().item_spacing.y=0.;
                        let columns=[0.07,0.20,0.36,0.09,0.28];
                        crate::theme::table_row(ui,&[crate::i18n::tr("Slot"),crate::i18n::tr("Module"),crate::i18n::tr("Reported by scan"),crate::i18n::tr("Channels"),crate::i18n::tr("Mapping / checked addresses")],&columns,0,false,true);
                        egui::ScrollArea::vertical().id_salt((owner,coupler.id,"rack")).max_height(if wide {500.} else {140.}).show(ui,|ui| {
                            for (row,number) in visible.iter().copied().enumerate() {
                                let module=coupler.modules.iter().find(|module|module.slot==number);
                                let reported=reported.as_ref().map_or_else(||crate::i18n::tr("Not scanned").into(),|values|values.get(usize::from(number.saturating_sub(1))).map_or_else(||crate::i18n::tr("Not reported").into(),|raw|procerion_modbus::wago::module_label(*raw)));
                                let status=module.map_or_else(||crate::i18n::tr("Not configured").into(),|module|crate::i18n::format("{}/{} mapped · {} checked",&[&module.channels.iter().filter(|channel|channel.target.is_some()).count().to_string(),&module.channels.len().to_string(),&module.channels.iter().filter(|channel|channel.address_confirmed).count().to_string()]));
                                let response=crate::theme::table_row(ui,&[&number.to_string(),module.map_or(crate::i18n::tr("Not configured"),|module|module.model.as_str()),&reported,&module.map_or(0,|module|module.channels.len()).to_string(),&status],&columns,row,*slot==number,false);
                                if response.clicked() {*slot=number;}
                            }
                        });
                    });

                    }

                        }
                        {
                            let ui=&mut panes[if wide {1} else {0}];
                    ui.add_space(8.);
                    if scanner.view==1 {
                        ui.strong(crate::i18n::format("Values · selected slot {}", &[&(*slot).to_string()]));
                        scanner.show_values(ui,&coupler.endpoint,coupler.unit,slot);
                    } else {
                if let Some(module) = coupler.modules.iter_mut().find(|module| module.slot == *slot) {
                    ui.scope(|ui| {
                        ui.strong(crate::i18n::format("Slot {} · {}", &[&module.slot.to_string(), &module.model.to_string()])).on_hover_text(crate::i18n::format("Metadata {} · {}", &[&module.version.to_string(), &module.source_hash.to_string()]));
                        if module.channels.is_empty() && ui.button(crate::i18n::tr("Load channels from device description")).clicked() {
                            match self.devices.channel_definitions(&module.source_hash) {
                                Ok(definitions) => { module.channels = definitions.iter().enumerate().map(|(index, definition)| {
                                    crate::io_mapping::Channel::from_description(index as u16 + 1, definition)
                                }).collect(); }
                                Err(error) => self.project_message = error,
                            }
                        }

                        let history=self.io_address_history.entry((owner,coupler.id,module.slot)).or_default();
                        if let Some(message)=history.show_controls(ui,&mut module.channels) {self.project_message=message;}
                        let can_propose=scanner.proposal_scan(&coupler.endpoint,coupler.unit).is_some();
                        if ui.horizontal(|ui| ui.add_enabled(can_propose,egui::Button::new(crate::i18n::tr("Address suggestions…"))).on_disabled_hover_text(crate::i18n::tr("Run Remote Scan to review address drafts.")).clicked()).inner {scanner.proposals_open=true;}
                        let mut open=scanner.proposals_open;
                        if open {
                            egui::Window::new(crate::i18n::format("Address suggestions · Slot {} · {}", &[&module.slot.to_string(), &module.model.to_string()])).id(egui::Id::unique((owner,coupler.id,"address-proposals-window"))).open(&mut open).resizable(true).default_width(760.).vscroll(true).show(ui.ctx(),|ui| {
                                if let Some(scan)=scanner.proposal_scan(&coupler.endpoint,coupler.unit) {
                                    for direction in [crate::io_mapping::Direction::Input,crate::io_mapping::Direction::Output] {
                                        if module.channels.iter().any(|channel|channel.direction==direction) {
                                            if let Some(message)=crate::io_address_proposals::show(ui,scan,module.slot,&mut module.channels,history,direction) {self.project_message=message;}
                                        }
                                    }
                                } else {ui.weak(crate::i18n::tr("Complete Remote Scan for this endpoint before reviewing proposals."));}
                            });
                        }
                        scanner.proposals_open=open;
                        let reader=self.channel_reads.entry((owner,coupler.id,module.slot)).or_default();
                        reader.retain_channel_samples(&coupler.endpoint,coupler.unit,module.slot,&module.channels);
                        if let Some(error)=reader.module_read_controls(ui,&coupler.endpoint,coupler.unit,module.slot,&module.channels) {self.project_message=error;}
                        let available=coupler.endpoint.parse::<std::net::SocketAddr>().is_ok() && !reader.busy();
                        let read=ui.push_id((owner, coupler.id, module.slot), |ui| crate::io_mapping::show(ui, &mut module.channels, &candidates, current, &mut mapping_search,available,|channel|crate::io_mapping::ChannelDisplay {read:reader.channel_status(&coupler.endpoint,coupler.unit,module.slot,channel),runtime:runtime_labels.as_ref().and_then(|labels|labels.label(module.slot,channel))})).inner;
                        match read {
                            Some(crate::io_mapping::ChannelAction::Read(channel))=>{if let Err(error)=reader.read_channel_address(&coupler.endpoint,coupler.unit,module.slot,&channel) {self.project_message=error;}}
                            Some(crate::io_mapping::ChannelAction::Runtime(channel))=>{runtime_channel=Some((module.slot,channel));}
                            None=>{}
                        }
                        if coupler.endpoint.parse::<std::net::SocketAddr>().is_err() {ui.weak(crate::i18n::tr("Set the coupler IP address and port to read channel addresses."));}
                        if reader.has_activity() {egui::CollapsingHeader::new(crate::i18n::tr("Last channel read")).default_open(true).show(ui,|ui| {
                            ui.push_id((owner,coupler.id,module.slot,"channel-read"),|ui|reader.show_compact(ui));
                        });}
                    });
                } else { ui.weak(crate::i18n::tr("Legg til en modul fra enhetsbeskrivelsene for å sette opp kanalene.")); }

                    }
                        }
                    });
                }
                if let Some((slot,channel))=runtime_channel {
                    if let Err(error)=crate::runtime_io::open_channel(ui,runtime_io,coupler,&binding_source,slot,&channel) {self.project_message=error;}
                }
            }));
        }
        if let Some(id) = remove {
            io.retain(|coupler| coupler.id != id);
        }
        if let Err(error) = validate(io) {
            ui.colored_label(crate::theme::warning(), error);
        }
        runtime_history.record(runtime_before, runtime_io.clone());
        self.io_mapping_search = mapping_search;
        if let Some(request) = source_request {
            self.reveal_runtime_declaration(owner, request);
        }
        if let Some(plan) = self.io_dint_declaration_dialog(ui, declare_dint, dint_request) {
            self.apply_io_declaration(plan);
        }
        if let Some(plan) = declaration_request {
            self.apply_io_declaration(plan);
        }
    }
}

#[cfg(test)]
fn rack_matches(slot: u16, module: Option<&Module>, reported: Option<u16>, query: &str) -> bool {
    rack_matches_in(slot, module, reported, query, "")
}
fn rack_matches_in(
    slot: u16,
    module: Option<&Module>,
    reported: Option<u16>,
    query: &str,
    runtime_text: &str,
) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    let explicit = query
        .strip_prefix("slot ")
        .or_else(|| query.strip_prefix('#'));
    if let Ok(number) = explicit.unwrap_or(&query).trim().parse::<u16>() {
        if explicit.is_some() || number <= 250 {
            return slot == number;
        }
    }
    let mut text = format!(
        "slot {slot} {}",
        reported
            .map(procerion_modbus::wago::module_label)
            .unwrap_or_default()
    );
    if let Some(module) = module {
        text.push_str(&format!(" {} {}", module.model, module.version));
        for channel in &module.channels {
            text.push_str(&format!(" {}", channel.name));
            if let Some(target) = &channel.target {
                text.push_str(&format!(
                    " {} {} {}",
                    target.path, target.instance, target.source
                ));
            }
        }
    }
    text.push(' ');
    text.push_str(runtime_text);
    let text = text.to_lowercase();
    query.split_whitespace().all(|term| text.contains(term))
}
fn rack_slots(configured: impl Iterator<Item = u16>, reported: usize) -> Vec<u16> {
    let mut slots: std::collections::BTreeSet<_> = configured.collect();
    slots.extend(1..=reported.min(250) as u16);
    slots.into_iter().collect()
}
fn address_parts(value: &str) -> (String, u16) {
    if let Ok(address) = value.parse::<std::net::SocketAddr>() {
        return (address.ip().to_string(), address.port());
    }
    value
        .rsplit_once(':')
        .map_or((value.to_owned(), 502), |(ip, port)| {
            (
                ip.trim_matches(['[', ']']).to_owned(),
                port.parse().unwrap_or(502),
            )
        })
}
fn endpoint(ip: &str, port: u16) -> String {
    let ip = ip.trim();
    if ip.is_empty() {
        return String::new();
    }
    ip.parse::<std::net::IpAddr>().map_or_else(
        |_| format!("{ip}:{port}"),
        |ip| std::net::SocketAddr::new(ip, port).to_string(),
    )
}

#[cfg(test)]
mod tests {

    #[test]
    fn rack_search_combines_runtime_connection_text_with_module_metadata() {
        let module = super::Module { submodule: String::new(), parameters: Vec::new(),
            slot: 3,
            model: "750-508".into(),
            version: "test".into(),
            source_hash: "0".repeat(64),
            channels: Vec::new(),
        };
        let runtime = "WAGO_Blink1 · %QX0.0 · Write FC15 · 0";
        assert!(super::rack_matches_in(
            3,
            Some(&module),
            None,
            "750-508 %qx0.0",
            runtime
        ));
        assert!(super::rack_matches_in(
            3,
            Some(&module),
            None,
            "wago_blink1",
            runtime
        ));
        assert!(!super::rack_matches_in(
            3,
            Some(&module),
            None,
            "%IX0.0",
            runtime
        ));
        assert!(!super::rack_matches_in(
            3,
            Some(&module),
            None,
            "slot 1",
            runtime
        ));
    }
    #[test]
    fn rack_search_matches_channel_and_variable_without_losing_slot_identity() {
        let mut channel = crate::io_mapping::Channel::new(1);
        channel.name = "DI1".into();
        channel.target = Some(crate::io_mapping::Target {
            source: "Main".into(),
            scope: "Main".into(),
            instance: "MainInstance".into(),
            path: "MainInstance.WAGO_BLINK1".into(),
            datatype: crate::io_mapping::DataType::Bool,
            writable: true,
        });
        let module = super::Module { submodule: String::new(), parameters: Vec::new(),
            slot: 3,
            model: "750-508".into(),
            version: "2.0".into(),
            source_hash: "0".repeat(64),
            channels: vec![channel],
        };
        for query in [
            "",
            "  ",
            "3",
            "slot 3",
            "#3",
            "750-508",
            "di1",
            "BLINK1",
            "750 blink1",
        ] {
            assert!(
                super::rack_matches(3, Some(&module), Some(0x8203), query),
                "{query}"
            );
        }
        for query in ["slot 1", "#1", "1", "no-such-channel"] {
            assert!(
                !super::rack_matches(3, Some(&module), Some(0x8203), query),
                "{query}"
            );
        }
    }
    #[test]
    fn rack_search_preserves_unconfigured_scan_rows_and_model_family_searches() {
        assert!(super::rack_matches(7, None, Some(0x8402), "digital"));
        assert!(super::rack_matches(7, None, Some(0x8402), "slot 7"));
        assert!(!super::rack_matches(7, None, Some(0x8402), "slot 3"));
        let module = super::Module { submodule: String::new(), parameters: Vec::new(),
            slot: 1,
            model: "750-400".into(),
            version: "1".into(),
            source_hash: "0".repeat(64),
            channels: vec![],
        };
        assert!(super::rack_matches(1, Some(&module), None, "750"));
    }
    #[test]
    fn unified_rack_preserves_configured_gaps_and_unconfigured_reported_slots() {
        assert_eq!(
            super::rack_slots([1, 3, 7].into_iter(), 5),
            vec![1, 2, 3, 4, 5, 7]
        );
        assert_eq!(super::rack_slots([2, 2].into_iter(), 0), vec![2]);
        assert_eq!(super::rack_slots(std::iter::empty(), 0), Vec::<u16>::new());
    }
    #[test]
    fn ip_editor_preserves_empty_and_ipv4_ipv6_endpoints() {
        for (ip, port) in [("192.168.1.20", 502), ("::1", 1502)] {
            assert_eq!(
                super::address_parts(&super::endpoint(ip, port)),
                (ip.to_owned(), port)
            );
        }
        assert_eq!(super::endpoint("", 502), "");
        assert_eq!(super::address_parts("192.:502"), ("192.".into(), 502));
    }
}
