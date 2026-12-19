//! Plugin API v1.5 `runtime.write`: forcing and releasing variables, and plain writes for
//! runtimes that offer them. Plugins announce the modes in `variables.write_modes`.
use crate::{validate_symbols, IecValue, Symbol};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

pub const WRITE_METHOD: &str = "runtime.write";
/// Targets per `runtime.write`. Writes are confirmed by a person, not streamed.
pub const MAX_WRITE_TARGETS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WriteMode {
    /// Sets the value once; the program may assign another value in the next scan.
    Write,
    /// Pins the value until it is released, whatever the program assigns.
    Force,
    /// Ends a force; the program owns the variable again.
    Release,
}

impl WriteMode {
    pub const ALL: [Self; 3] = [Self::Write, Self::Force, Self::Release];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Write => "write",
            Self::Force => "force",
            Self::Release => "release",
        }
    }
}

/// A symbol with the value to write or force. `release` targets have no value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WriteTarget {
    #[serde(flatten)]
    pub symbol: Symbol,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}

impl WriteTarget {
    pub fn with_value(symbol: Symbol, value: IecValue) -> Result<Self, String> {
        if value.type_name() != symbol.kind {
            return Err(procerion_i18n::format("{} has the data type {}, not {}", &[&(symbol.path).to_string(), &(symbol.kind).to_string(), (value.type_name())]));
        }
        Ok(Self {
            symbol,
            value: Some(value.to_json()),
        })
    }

    pub fn release(symbol: Symbol) -> Self {
        Self {
            symbol,
            value: None,
        }
    }

    pub fn typed(&self) -> Result<Option<IecValue>, String> {
        self.value
            .as_ref()
            .map(|value| IecValue::from_json(&self.symbol.kind, value))
            .transpose()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WriteRequest {
    pub program: String,
    pub mode: WriteMode,
    pub targets: Vec<WriteTarget>,
}

impl WriteRequest {
    pub fn validate(&self) -> Result<(), String> {
        let symbols: Vec<_> = self.targets.iter().map(|t| t.symbol.clone()).collect();
        validate_symbols(&self.program, &symbols, MAX_WRITE_TARGETS)?;
        let mut seen = BTreeSet::new();
        for target in &self.targets {
            let path = &target.symbol.path;
            if !seen.insert(path.to_ascii_lowercase()) {
                return Err(procerion_i18n::format("{} appears more than once in the same write", &[&path.to_string()]));
            }
            match (self.mode, target.typed()?) {
                (WriteMode::Release, None) | (WriteMode::Write | WriteMode::Force, Some(_)) => {}
                (WriteMode::Release, Some(_)) => {
                    return Err(procerion_i18n::format("{} must not have a value when a force is released", &[&path.to_string()]))
                }
                _ => return Err(procerion_i18n::format("{} has no value", &[&path.to_string()])),
            }
        }
        Ok(())
    }
}

/// Success means the runtime accepted every target. It may apply them in a later scan;
/// hosts read the variables to see the values.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WriteResult {
    pub program: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn symbol(path: &str, kind: &str) -> Symbol {
        Symbol {
            path: path.into(),
            kind: kind.into(),
            address: json!({"array": 0, "element": 1}),
        }
    }

    #[test]
    fn requests_carry_typed_values_except_for_release() {
        let force = WriteRequest {
            program: "p1".into(),
            mode: WriteMode::Force,
            targets: vec![
                WriteTarget::with_value(symbol("A", "LINT"), IecValue::Lint(-5)).unwrap(),
            ],
        };
        force.validate().unwrap();
        assert_eq!(
            serde_json::to_value(&force).unwrap(),
            json!({"program":"p1","mode":"force","targets":[
                {"path":"A","type":"LINT","address":{"array":0,"element":1},"value":"-5"}]})
        );
        assert!(WriteTarget::with_value(symbol("A", "INT"), IecValue::Bool(true)).is_err());
        let release = WriteRequest {
            mode: WriteMode::Release,
            targets: vec![WriteTarget::release(symbol("A", "LINT"))],
            ..force.clone()
        };
        release.validate().unwrap();
        for invalid in [
            WriteRequest {
                mode: WriteMode::Release,
                ..force.clone()
            },
            WriteRequest {
                mode: WriteMode::Force,
                ..release.clone()
            },
            WriteRequest {
                targets: vec![force.targets[0].clone(), force.targets[0].clone()],
                ..force.clone()
            },
            WriteRequest {
                targets: vec![WriteTarget {
                    value: Some(json!(5)),
                    ..force.targets[0].clone()
                }],
                ..force.clone()
            },
            WriteRequest {
                targets: Vec::new(),
                ..force.clone()
            },
        ] {
            assert!(invalid.validate().is_err(), "{invalid:?}");
        }
    }
}
