//! The symbol configuration (runtime v0.42.0): which variables the HMI gateway on the PLC may
//! see and change, as CODESYS's Symbol Configuration. A program package may carry
//! `symbols.json`; with it, the gateway's login (the service role, [`crate::control`]) reads and
//! subscribes only to the listed symbols and writes only to those marked `read_write`, and only
//! as a plain write, never a force. Users who log in (Studio) are not limited by it. A program
//! without the file keeps the earlier behaviour, where the gateway reaches every variable.
//!
//! A listed structure or function block instance covers its members: `MAININSTANCE.PUMP`
//! covers `MAININSTANCE.PUMP.RUN`. Paths are compared without regard to case, as ST does.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// The file in a program package and its folder.
pub const FILE: &str = "symbols.json";
/// At most this many symbols in a configuration.
pub const MAX_SYMBOLS: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// Read and subscribe.
    Read,
    /// Also write (not force).
    ReadWrite,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Symbol {
    pub path: String,
    pub access: Access,
}

/// `symbols.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SymbolConfig {
    pub format: u32,
    pub symbols: Vec<Symbol>,
}

impl SymbolConfig {
    pub fn check(&self) -> Result<(), String> {
        if self.format != 1 {
            return Err(format!(
                "{FILE}: format {} is not known (this runtime reads format 1)",
                self.format
            ));
        }
        if self.symbols.len() > MAX_SYMBOLS {
            return Err(format!("{FILE}: at most {MAX_SYMBOLS} symbols"));
        }
        let mut seen = std::collections::BTreeSet::new();
        for symbol in &self.symbols {
            let path = symbol.path.trim();
            if path.is_empty()
                || path.len() > 512
                || path.chars().any(|c| c.is_control() || c.is_whitespace())
            {
                return Err(format!("{FILE}: {:?} is not a variable path", symbol.path));
            }
            if !seen.insert(path.to_ascii_uppercase()) {
                return Err(format!("{FILE}: {path} is listed twice"));
            }
        }
        Ok(())
    }
}

/// The symbols as the control port looks them up.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Symbols {
    /// Upper-case path → access.
    access: BTreeMap<String, Access>,
}

impl Symbols {
    pub fn new(config: &SymbolConfig) -> Self {
        Self {
            access: config
                .symbols
                .iter()
                .map(|s| (s.path.trim().to_ascii_uppercase(), s.access))
                .collect(),
        }
    }

    /// What `path` may do: its own entry, else the nearest listed structure or instance it is
    /// a member of (`A.B` covers `A.B.C` and `A.B[2]`); none when it is not listed.
    pub fn access(&self, path: &str) -> Option<Access> {
        let mut key = path.trim().to_ascii_uppercase();
        loop {
            if let Some(access) = self.access.get(&key) {
                return Some(*access);
            }
            let cut = key.rfind(['.', '['])?;
            key.truncate(cut);
        }
    }

    pub fn len(&self) -> usize {
        self.access.len()
    }

    pub fn is_empty(&self) -> bool {
        self.access.is_empty()
    }
}

/// What the MQTT brokers of `setup` publish that `symbols` does not give out to be read
/// (runtime v0.77.0): "broker: path", in the order of the file. A symbol configuration limits
/// what leaves the PLC, so a published value must be listed like one the HMI or OPC UA reads.
pub fn unpublishable(
    setup: &plc_runtime_client::datasources::DataSetup,
    symbols: &Symbols,
) -> Vec<String> {
    setup
        .mqtt
        .iter()
        .flat_map(|broker| broker.publish.iter().map(move |p| (broker, p)))
        .filter(|(_, publish)| symbols.access(&publish.path).is_none())
        .map(|(broker, publish)| format!("{}: {}", broker.name, publish.path.trim()))
        .collect()
}

/// The error for [`unpublishable`] paths; none when there are none.
pub fn publish_problem(
    setup: &plc_runtime_client::datasources::DataSetup,
    symbols: &Symbols,
) -> Option<String> {
    let missing = unpublishable(setup, symbols);
    (!missing.is_empty()).then(|| {
        let shown: Vec<&str> = missing.iter().take(8).map(String::as_str).collect();
        format!(
            "MQTT publishes variables the symbol configuration does not give out: {}{}",
            shown.join(", "),
            if missing.len() > shown.len() {
                format!(" and {} more", missing.len() - shown.len())
            } else {
                String::new()
            }
        )
    })
}

/// The configuration a program folder holds; none without the file.
pub fn load(dir: &Path) -> Result<Option<SymbolConfig>, String> {
    let path = dir.join(FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{FILE}: {error}")),
    };
    let config: SymbolConfig =
        serde_json::from_str(&text).map_err(|error| format!("{FILE}: {error}"))?;
    config.check()?;
    Ok(Some(config))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(text: &str) -> SymbolConfig {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn mqtt_may_publish_only_what_the_configuration_gives_out() {
        let symbols = Symbols::new(&config(
            r#"{"format":1,"symbols":[{"path":"MainInstance.Pump","access":"read"},{"path":"MainInstance.Setpoint","access":"read_write"}]}"#,
        ));
        let setup: plc_runtime_client::datasources::DataSetup = serde_json::from_str(
            r#"{"format":1,"mqtt":[{"name":"Broker","url":"mqtt://broker.local","client_id":"plc","control":{"status":"MainInstance.MqttStatus","age":"MainInstance.MqttAge"},"publish":[
                {"topic":"plant/pump","path":"MAININSTANCE.PUMP.SPEED","type":"REAL"},
                {"topic":"plant/setpoint","path":"MainInstance.Setpoint","type":"REAL"},
                {"topic":"plant/secret","path":"MainInstance.Code","type":"DINT"}]}]}"#,
        )
        .unwrap();
        assert_eq!(
            unpublishable(&setup, &symbols),
            ["Broker: MainInstance.Code"]
        );
        assert!(publish_problem(&setup, &symbols)
            .unwrap()
            .contains("Broker: MainInstance.Code"));
        let open = Symbols::new(&config(
            r#"{"format":1,"symbols":[{"path":"MainInstance","access":"read"}]}"#,
        ));
        assert!(publish_problem(&setup, &open).is_none());
    }

    #[test]
    fn a_listed_instance_covers_its_members_and_case_does_not_matter() {
        let config = config(
            r#"{"format":1,"symbols":[{"path":"MainInstance.Pump","access":"read"},{"path":"MAININSTANCE.PUMP.SETPOINT","access":"read_write"},{"path":"G.Values","access":"read"}]}"#,
        );
        config.check().unwrap();
        let symbols = Symbols::new(&config);
        assert_eq!(symbols.access("MAININSTANCE.PUMP"), Some(Access::Read));
        assert_eq!(symbols.access("maininstance.pump.run"), Some(Access::Read));
        assert_eq!(
            symbols.access("MAININSTANCE.PUMP.SETPOINT"),
            Some(Access::ReadWrite)
        );
        assert_eq!(symbols.access("G.VALUES[3]"), Some(Access::Read));
        assert_eq!(symbols.access("MAININSTANCE.PUMPS"), None);
        assert_eq!(symbols.access("MAININSTANCE"), None);
    }

    #[test]
    fn a_bad_configuration_is_refused() {
        assert!(config(r#"{"format":2,"symbols":[]}"#).check().is_err());
        assert!(config(r#"{"format":1,"symbols":[{"path":"A","access":"read"},{"path":"a","access":"read_write"}]}"#).check().is_err());
        assert!(
            config(r#"{"format":1,"symbols":[{"path":"A B","access":"read"}]}"#)
                .check()
                .is_err()
        );
        assert!(serde_json::from_str::<SymbolConfig>(
            r#"{"format":1,"symbols":[{"path":"A","access":"write"}]}"#
        )
        .is_err());
        let dir = std::env::temp_dir().join(format!("procerion-symbols-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(load(&dir), Ok(None));
        std::fs::write(
            dir.join(FILE),
            r#"{"format":1,"symbols":[{"path":"A","access":"read"}]}"#,
        )
        .unwrap();
        assert_eq!(load(&dir).unwrap().unwrap().symbols.len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
