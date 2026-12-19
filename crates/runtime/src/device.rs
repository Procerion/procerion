//! Plugin API v1.12: the `device` role.
//!
//! A device runs its own application, not a program Studio built, for example a
//! building controller from another vendor. The plugin lists the points it can read with
//! `device.points`, in the same symbol format a build produces, so hosts use them with
//! `runtime.read` and `runtime.subscribe` exactly as they use build symbols. `program` is
//! the identity of the device's current application: when it changes, the points must be
//! listed again.
use crate::variables::{validate_symbols, Symbol};
use serde::{Deserialize, Serialize};

pub const POINTS_METHOD: &str = "device.points";
/// Most points one `device.points` reply may list; keeps the reply below the frame limit.
pub const MAX_POINTS: usize = 4096;
/// Longest `quality_text` in a reading.
pub const MAX_QUALITY_TEXT_CHARS: usize = 256;

/// `device.points` result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Points {
    pub program: String,
    pub symbols: Vec<Symbol>,
    /// The device has more points than the reply lists.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

impl Points {
    pub fn validate(&self) -> Result<(), String> {
        if self.symbols.is_empty() {
            return crate::variables::validate_program(&self.program);
        }
        validate_symbols(&self.program, &self.symbols, MAX_POINTS)?;
        let mut paths = std::collections::HashSet::new();
        for symbol in &self.symbols {
            if !paths.insert(symbol.path.to_lowercase()) {
                return Err(procerion_i18n::format("{} appears more than once in the point list", &[&(symbol.path).to_string()]));
            }
        }
        Ok(())
    }
}

/// How far a device trusts a reading (v1.12). Missing means the plugin does not say,
/// which is the case for programs Studio built.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    Good,
    Uncertain,
    Bad,
}

impl Quality {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Good => "good",
            Self::Uncertain => "uncertain",
            Self::Bad => "bad",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn symbol(path: &str) -> Symbol {
        Symbol {
            path: path.into(),
            kind: "LREAL".into(),
            address: json!({"object": 16}),
        }
    }

    #[test]
    fn points_need_a_program_and_unique_readable_paths() {
        let points = Points {
            program: "device:1".into(),
            symbols: vec![symbol("Plant.TS"), symbol("Plant.SP")],
            truncated: false,
        };
        assert!(points.validate().is_ok());
        let mut twice = points.clone();
        twice.symbols.push(symbol("plant.ts"));
        assert!(twice.validate().unwrap_err().contains("more than once"));
        let mut unreadable = points.clone();
        unreadable.symbols[0].kind = "WSTRING".into();
        assert!(unreadable.validate().is_err());
        let empty = Points {
            program: "device:1".into(),
            symbols: Vec::new(),
            truncated: false,
        };
        assert!(empty.validate().is_ok());
        assert!(Points { program: String::new(), ..empty }.validate().is_err());
    }

    #[test]
    fn quality_is_lowercase_on_the_wire() {
        assert_eq!(serde_json::to_value(Quality::Uncertain).unwrap(), json!("uncertain"));
        assert_eq!(Quality::Bad.as_str(), "bad");
    }
}
