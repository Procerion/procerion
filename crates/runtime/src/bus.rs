//! Plugin API v1.14: scanning a fieldbus (`bus.scan`). A runtime that drives buses
//! (`capabilities.fieldbus`, `capabilities.scan`) answers what hangs on one: each device with
//! its position, address, identity and modules. A host looks the identities up in its device
//! catalog (format 3, `[identity.<protocol>]`) and compares them with the project; see
//! docs/FELTBUSS-OG-ENHETSPAKKER.md.
use crate::IoModule;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const SCAN_METHOD: &str = "bus.scan";
/// Most devices one scan reports.
pub const MAX_SCANNED: usize = 512;

/// What to scan.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScanRequest {
    /// `modbus`, `ethercat`, `ethernetip`, `bacnet` … as in the device catalog.
    pub protocol: String,
    /// For TCP/IP protocols: the device (`host:port`) or the network to search.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// Modbus unit ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<u8>,
    /// For a fieldbus master: the network interface (EtherCAT).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interface: Option<String>,
    /// The expected device's `[communication.<protocol>]`, when it tells how to read its
    /// identity (a coupler's module list register).
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub communication: Value,
}

/// What was found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScanResult {
    pub protocol: String,
    pub devices: Vec<ScannedDevice>,
}

/// One device on the bus.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScannedDevice {
    /// Its place: 1 is the first device on an EtherCAT line; 1 for a single TCP/IP device.
    pub position: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// What the protocol tells about it, keyed as in the catalog's `[identity.<protocol>]`
    /// (EtherCAT `vendor_id`, `product_code`, `revision`; Modbus `module_list`).
    #[serde(default)]
    pub identity: BTreeMap<String, Value>,
    /// What the device calls itself, if it says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Its modules, for a modular coupler that lists them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modules: Vec<IoModule>,
}

/// Plugin API v1.28: setting a device up on a bus (`bus.configure`), for buses whose devices
/// are named and addressed over the bus itself, as PROFINET devices are with DCP. Offered for
/// the protocols in `capabilities.configure`.
pub const CONFIGURE_METHOD: &str = "bus.configure";

/// What to set up on which device.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigureRequest {
    pub protocol: String,
    /// The network interface the bus is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interface: Option<String>,
    /// The device, as a scan gave it: its MAC address for PROFINET (`mac` in its identity).
    pub device: String,
    pub action: ConfigureAction,
}

/// What to do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ConfigureAction {
    /// Give the device its name on the bus (PROFINET name of station); empty takes it away.
    Name {
        name: String,
        /// Kept over a power cycle; false: until the device is switched off.
        #[serde(default = "permanent")]
        permanent: bool,
    },
    /// Give the device an IPv4 address; `gateway` empty or 0.0.0.0 for none.
    Ip {
        ip: String,
        mask: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        gateway: String,
        #[serde(default = "permanent")]
        permanent: bool,
    },
    /// Make the device flash its LEDs, to find it in the cabinet.
    Signal,
}

fn permanent() -> bool {
    true
}

/// The answer: what was done, and the device as it is now when the bus can tell.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigureResult {
    pub protocol: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<ScannedDevice>,
}

impl ConfigureRequest {
    pub fn validate(&self) -> Result<(), String> {
        ScanRequest {
            protocol: self.protocol.clone(),
            address: None,
            unit: None,
            interface: self.interface.clone(),
            communication: Value::Null,
        }
        .validate()?;
        let short = |text: &str, most: usize| !text.chars().any(char::is_control) && text.len() <= most;
        let fits = !self.device.is_empty()
            && short(&self.device, 64)
            && match &self.action {
                ConfigureAction::Name { name, .. } => short(name, 240),
                ConfigureAction::Ip { ip, mask, gateway, .. } => short(ip, 15) && short(mask, 15) && short(gateway, 15) && !ip.is_empty() && !mask.is_empty(),
                ConfigureAction::Signal => true,
            };
        if fits {
            Ok(())
        } else {
            Err(procerion_i18n::tr("Invalid device setting").into())
        }
    }
}

impl ScanRequest {
    pub fn validate(&self) -> Result<(), String> {
        if self.protocol.is_empty()
            || self.protocol.len() > 40
            || !self.protocol.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(procerion_i18n::format("Invalid protocol {}", &[&format!("{:?}", self.protocol)]));
        }
        for text in [&self.address, &self.interface].into_iter().flatten() {
            if text.is_empty() || text.len() > 255 || text.chars().any(char::is_control) {
                return Err(procerion_i18n::tr("Invalid address or network interface").into());
            }
        }
        Ok(())
    }
}

impl ScanResult {
    /// Checks a reply against its request.
    pub fn check(&self, request: &ScanRequest) -> Result<(), String> {
        if self.protocol != request.protocol {
            return Err(procerion_i18n::tr("The scan answered for another protocol").into());
        }
        if self.devices.len() > MAX_SCANNED {
            return Err(procerion_i18n::format("The scan found more than {} devices", &[&MAX_SCANNED.to_string()]));
        }
        if self.devices.iter().any(|d| d.identity.len() > 32 || d.modules.len() > 255) {
            return Err(procerion_i18n::tr("Invalid device in the scan").into());
        }
        Ok(())
    }
}
