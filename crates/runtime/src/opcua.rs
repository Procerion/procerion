//! The OPC UA server on the PLC (runtime v0.73.0, plugin API v1.40).
//!
//! A program package may carry [`FILE`] (`opcua.json`). The runtime then starts
//! `procerion-opcua` next to itself with [`SYMBOLS`], the program's variables the server may
//! offer, each marked writable or not. The server logs in on the control port as a service,
//! offers the variables to OPC UA clients, and checks each client's user name and password with
//! the runtime (`runtime.users.verify`): a client gets the role of that user. Writing needs
//! `writes`, a writable variable and the role operator or above.
use crate::Symbol;
use serde::{Deserialize, Serialize};

pub const FILE: &str = "opcua.json";
/// The variables the server offers, written by the runtime beside the program.
pub const SYMBOLS: &str = "opcua-symbols.json";
pub const FORMAT: u32 = 1;
/// The port OPC UA servers listen at.
pub const DEFAULT_PORT: u16 = 4840;
/// The shortest and longest sampling interval.
pub const MIN_INTERVAL_MS: u32 = 100;
pub const MAX_INTERVAL_MS: u32 = 60_000;

fn default_port() -> u16 {
    DEFAULT_PORT
}

fn format_one() -> u32 {
    FORMAT
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// `opcua.json`: how the OPC UA server on the PLC runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpcuaSetup {
    #[serde(default = "format_one")]
    pub format: u32,
    /// The name or address clients and Studio reach the PLC at; the control port's certificate
    /// is made for it.
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    /// Clients with the role operator or above may write variables the symbol configuration
    /// lets them write.
    #[serde(default, skip_serializing_if = "is_false")]
    pub writes: bool,
    /// Clients without a user name may read, as viewers.
    #[serde(default, skip_serializing_if = "is_false")]
    pub anonymous: bool,
    /// Also an endpoint without signing and encryption (security policy None). Only for a
    /// closed network; user names and passwords then travel unprotected, so the server refuses
    /// them there and takes only anonymous clients on it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub security_none: bool,
    /// How often the server samples the program's values, in ms (standard 500).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_ms: Option<u32>,
}

impl OpcuaSetup {
    pub fn check(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err(format!(
                "the OPC UA setup has format {}, this runtime reads {FORMAT}",
                self.format
            ));
        }
        let host = self.host.trim();
        if host.is_empty()
            || host.len() > 253
            || !host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".-:[]".contains(c))
        {
            return Err(format!(
                "the OPC UA setup names an invalid host {:?}",
                self.host
            ));
        }
        if self.port == 0 {
            return Err("the OPC UA setup names port 0".into());
        }
        if self
            .interval_ms
            .is_some_and(|ms| !(MIN_INTERVAL_MS..=MAX_INTERVAL_MS).contains(&ms))
        {
            return Err(format!(
                "the OPC UA setup's interval must be {MIN_INTERVAL_MS}–{MAX_INTERVAL_MS} ms"
            ));
        }
        Ok(())
    }

    /// The address clients connect to, for example `opc.tcp://plc:4840`.
    pub fn endpoint(&self) -> String {
        let host = self.host.trim();
        let host = if host.contains(':') && !host.starts_with('[') {
            format!("[{host}]")
        } else {
            host.to_owned()
        };
        format!("opc.tcp://{host}:{}", self.port)
    }
}

/// One variable the server offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpcuaSymbol {
    pub symbol: Symbol,
    /// The symbol configuration lets clients write it (when the setup allows writing at all).
    #[serde(default, skip_serializing_if = "is_false")]
    pub writable: bool,
}

/// [`SYMBOLS`]: the variables of the running program the server offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpcuaSymbols {
    /// The build's identity, as in the symbol table.
    pub program: String,
    /// The runtime plugin that understands the addresses.
    pub runtime: String,
    pub symbols: Vec<OpcuaSymbol>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setup_is_checked_and_names_its_endpoint() {
        let setup: OpcuaSetup = serde_json::from_str(r#"{"host":"plc-1"}"#).unwrap();
        assert_eq!(setup.port, DEFAULT_PORT);
        assert!(!setup.writes && !setup.anonymous && !setup.security_none);
        setup.check().unwrap();
        assert_eq!(setup.endpoint(), "opc.tcp://plc-1:4840");
        let v6 = OpcuaSetup {
            host: "fd00::5".into(),
            ..setup.clone()
        };
        assert_eq!(v6.endpoint(), "opc.tcp://[fd00::5]:4840");
        assert!(OpcuaSetup {
            host: "plc; rm".into(),
            ..setup.clone()
        }
        .check()
        .is_err());
        assert!(OpcuaSetup {
            port: 0,
            ..setup.clone()
        }
        .check()
        .is_err());
        assert!(OpcuaSetup {
            interval_ms: Some(50),
            ..setup.clone()
        }
        .check()
        .is_err());
        assert!(OpcuaSetup {
            format: 2,
            ..setup.clone()
        }
        .check()
        .is_err());
        assert!(serde_json::from_str::<OpcuaSetup>(r#"{"host":"a","other":1}"#).is_err());
        let text = serde_json::to_string(&setup).unwrap();
        assert_eq!(text, r#"{"format":1,"host":"plc-1","port":4840}"#);
    }
}
