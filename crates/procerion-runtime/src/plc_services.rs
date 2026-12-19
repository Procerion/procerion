//! The PLC services a program package may set (runtime v0.24.0, `plc-services.json`, from
//! Studio): the Modbus TCP server, the status page and Modbus RTU lines.
//!
//! When a package carries the file, its settings replace the runtime configuration's
//! `modbus_server` and `status_page` (a service it leaves out is off). Its RTU lines are
//! remote I/O sources of kind `modbus_rtu`, added to the package's couplers (or the
//! configured ones); together they must keep growing offsets.
//!
//! ```json
//! { "format": 1,
//!   "modbus_server": { "listen": "0.0.0.0:502", "writable": true },
//!   "status_page": { "listen": "0.0.0.0:8080" },
//!   "modbus_rtu": [{ "port": "/dev/ttyO0", "input_offset": 3000, "output_offset": 3000,
//!                    "baud": 19200, "parity": "even", "stop_bits": 1,
//!                    "slaves": [{ "unit": 1, "read": [{ "function": 3, "start": 0, "count": 4 }] }] }] }
//! ```
use crate::modbus_rtu::{Parity, Slave};
use crate::remote_io::RemoteSource;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const FILE: &str = "plc-services.json";
pub const FORMAT: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlcServices {
    pub format: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modbus_server: Option<crate::modbus_server::ModbusServerConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_page: Option<crate::status_page::StatusPageConfig>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modbus_rtu: Vec<RtuLine>,
}

/// A serial Modbus RTU line and its slaves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RtuLine {
    pub port: String,
    pub input_offset: u32,
    pub output_offset: u32,
    #[serde(default = "default_cycle")]
    pub cycle_ms: u64,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
    #[serde(default = "default_baud")]
    pub baud: u32,
    #[serde(default)]
    pub parity: Parity,
    #[serde(default = "one")]
    pub stop_bits: u8,
    pub slaves: Vec<Slave>,
}

fn default_cycle() -> u64 {
    100
}
fn default_timeout() -> u64 {
    200
}
fn default_baud() -> u32 {
    19200
}
fn one() -> u8 {
    1
}

impl RtuLine {
    /// As a remote I/O source.
    pub fn source(&self) -> RemoteSource {
        RemoteSource {
            kind: "modbus_rtu".into(),
            input_offset: self.input_offset,
            output_offset: self.output_offset,
            address: self.port.clone(),
            unit: 1,
            cycle_ms: self.cycle_ms,
            timeout_ms: self.timeout_ms,
            watchdog_ms: 0,
            profile: None,
            bus: Some(serde_json::json!({
                "baud": self.baud, "parity": self.parity, "stop_bits": self.stop_bits, "slaves": self.slaves,
            })),
        }
    }
}

impl PlcServices {
    pub fn parse(text: &str) -> Result<Self, String> {
        let services: Self = serde_json::from_str(text).map_err(|e| format!("{FILE}: {e}"))?;
        if services.format != FORMAT {
            return Err(format!("{FILE}: format {} (this runtime reads {FORMAT})", services.format));
        }
        if let Some(server) = &services.modbus_server {
            server.check().map_err(|e| format!("{FILE}: {e}"))?;
        }
        if let Some(page) = &services.status_page {
            page.check().map_err(|e| format!("{FILE}: {e}"))?;
        }
        for line in &services.modbus_rtu {
            crate::modbus_rtu::RtuBus::parse(line.source().bus.as_ref().unwrap()).map_err(|e| format!("{FILE}: {e}"))?;
        }
        Ok(services)
    }
}

/// The services in an unpacked program package, if it carries them.
pub fn load(dir: &Path) -> Result<Option<PlcServices>, String> {
    match std::fs::read_to_string(dir.join(FILE)) {
        Ok(text) => PlcServices::parse(&text).map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{FILE}: {error}")),
    }
}

/// The couplers with the package's RTU lines added, ordered by offset and checked.
pub fn add_rtu(dir: &Path, mut sources: Vec<RemoteSource>) -> Result<Vec<RemoteSource>, String> {
    let Some(services) = load(dir)? else {
        return Ok(sources);
    };
    if services.modbus_rtu.is_empty() {
        return Ok(sources);
    }
    sources.extend(services.modbus_rtu.iter().map(RtuLine::source));
    sources.sort_by_key(|s| s.input_offset);
    crate::remote_io::validate(&sources).map_err(|e| format!("{FILE}: {e}"))?;
    Ok(sources)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = r#"{ "format": 1,
      "modbus_server": { "listen": "0.0.0.0:502", "writable": true },
      "modbus_rtu": [{ "port": "COM3", "input_offset": 3000, "output_offset": 3000,
                       "slaves": [{ "unit": 1, "read": [{ "function": 3, "start": 0, "count": 4 }] }] }] }"#;

    #[test]
    fn a_package_sets_the_services_and_adds_rtu_lines_to_the_couplers() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), TEXT).unwrap();
        let services = load(dir.path()).unwrap().unwrap();
        assert!(services.modbus_server.as_ref().unwrap().writable);
        assert!(services.status_page.is_none(), "left out: off");
        let coupler = RemoteSource {
            kind: "modbus".into(),
            input_offset: 1000,
            output_offset: 1000,
            address: "192.168.10.225".into(),
            unit: 1,
            cycle_ms: 10,
            timeout_ms: 200,
            watchdog_ms: 0,
            profile: None,
            bus: None,
        };
        let sources = add_rtu(dir.path(), vec![coupler.clone()]).unwrap();
        assert_eq!(sources.len(), 2);
        assert_eq!((sources[1].kind.as_str(), sources[1].address.as_str()), ("modbus_rtu", "COM3"));
        // Offsets must grow: an RTU line below a coupler's area is put first, then checked.
        let mut late = coupler;
        late.input_offset = 3000;
        assert!(add_rtu(dir.path(), vec![late]).is_err());
        assert!(PlcServices::parse(r#"{"format": 2}"#).is_err());
        assert!(PlcServices::parse(r#"{"format": 1, "modbus_rtu": [{"port": "x", "input_offset": 1, "output_offset": 1, "slaves": []}]}"#).is_err());
    }
}
