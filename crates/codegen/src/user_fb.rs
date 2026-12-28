//! Interfaces of project function blocks, derived from the compiler and cached on diagram
//! instances.
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0 (moved from Studio in Studio 0.999.260)
use crate::fbd_types;
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Port {
    pub name: String,
    pub kind: fbd_types::SignalType,
}
/// Which way a variable-bound port goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Input,
    Output,
    InOut,
}
impl Direction {
    pub fn keyword(self) -> &'static str {
        match self {
            Self::Input => "VAR_INPUT",
            Self::Output => "VAR_OUTPUT",
            Self::InOut => "VAR_IN_OUT",
        }
    }
}
/// A port whose type has no FBD wire (arrays, STRING, structures) or that is VAR_IN_OUT: it is
/// bound to a declared variable of the same type in the block's properties instead of wired.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoundPort {
    pub name: String,
    /// The declared type, normalized with [`type_key`].
    pub datatype: String,
    pub direction: Direction,
}
/// Variable name (upper case) → declared type text, from every VAR… section of an ST source.
pub fn declared_types(source: &str) -> std::collections::BTreeMap<String, String> {
    let tokens: Vec<&str> = crate::lex::lex(source, crate::lex::Dialect::Portable)
        .into_iter()
        .filter(|t| !matches!(t.kind, crate::lex::Kind::Comment | crate::lex::Kind::Whitespace))
        .map(|t| &source[t.bytes])
        .collect();
    let mut types = std::collections::BTreeMap::new();
    let mut index = 0;
    while index < tokens.len() {
        let upper = tokens[index].to_ascii_uppercase();
        if !upper.starts_with("VAR") || upper == "VAR_CONFIG" {
            index += 1;
            continue;
        }
        let Some(end) = tokens[index..].iter().position(|t| t.eq_ignore_ascii_case("END_VAR")) else {
            break;
        };
        let section = &tokens[index + 1..index + end];
        // Skip qualifiers such as CONSTANT or RETAIN before the first declaration.
        for declaration in section.split(|t| *t == ";") {
            let Some(colon) = declaration.iter().position(|t| *t == ":") else {
                continue;
            };
            let type_end = declaration
                .windows(2)
                .position(|pair| pair == [":", "="])
                .unwrap_or(declaration.len());
            let datatype = declaration[colon + 1..type_end.max(colon + 1)].join(" ");
            for name in declaration[..colon].split(|t| *t == ",") {
                if let Some(name) = name.last() {
                    types.insert(name.to_ascii_uppercase(), datatype.clone());
                }
            }
        }
        index += end + 1;
    }
    types
}
/// A type written for comparison: upper case, without spaces (`ARRAY[0..7]OFBYTE`).
pub fn type_key(datatype: &str) -> String {
    datatype.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_uppercase()
}
/// A type for display: `ARRAY[0..7]OFBYTE` → `ARRAY[0..7] OF BYTE`.
pub fn type_text(datatype: &str) -> String {
    let key = type_key(datatype);
    match key.find("]OF") {
        Some(at) => format!("{} OF {}", &key[..=at], &key[at + 3..]),
        None => key,
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub object_name: String,
    pub type_name: String,
    pub inputs: Vec<Port>,
    pub output: Port,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_outputs: Vec<Port>,
    /// Ports bound to variables instead of wired.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bound: Vec<BoundPort>,
}
impl Definition {
    pub fn outputs(&self) -> impl Iterator<Item = &Port> {
        std::iter::once(&self.output).chain(self.additional_outputs.iter())
    }
    pub fn output_at(&self, pin: usize) -> Option<&Port> {
        self.outputs().nth(pin)
    }

    pub fn validate(&self) -> Result<(), String> {
        crate::check_name(&self.object_name)?;
        crate::check_name(&self.type_name)?;
        if self.inputs.len() > 16 {
            return Err(procerion_i18n::tr("Project FB supports at most 16 inputs.").into());
        }
        let mut names = Vec::new();
        if self.additional_outputs.len() >= 16 {
            return Err(procerion_i18n::tr("Project FB supports at most 16 outputs.").into());
        }
        if self.bound.len() > 32 {
            return Err(procerion_i18n::tr("Project FB supports at most 32 variable-bound ports.").into());
        }
        let bound = self.bound.iter().map(|port| &port.name);
        for name in self.inputs.iter().chain(self.outputs()).map(|port| &port.name).chain(bound) {
            crate::check_unique_name(name, &names)?;
            names.push(name.clone());
        }
        Ok(())
    }
    /// The variable-bound ports that must be bound before a build (VAR_IN_OUT).
    pub fn required(&self) -> impl Iterator<Item = &BoundPort> {
        self.bound.iter().filter(|port| port.direction == Direction::InOut)
    }
    /// The process-image ports a module fills: VAR_IN_OUT `Inputs` and `Outputs`.
    pub const MODULE_PORTS: [&'static str; 2] = ["Inputs", "Outputs"];
    /// Sizes of `Inputs`/`Outputs` when the FB drives an I/O module through them
    /// (`VAR_IN_OUT ARRAY[0..N] OF BYTE`, as FB_MPBUS); such a block can take a module as port.
    pub fn module_bytes(&self) -> Option<(usize, usize)> {
        let size = |name: &str| {
            let port = self.bound.iter().find(|port| {
                port.direction == Direction::InOut && port.name.eq_ignore_ascii_case(name)
            })?;
            let last = port
                .datatype
                .strip_prefix("ARRAY[0..")?
                .strip_suffix("]OFBYTE")?
                .parse::<usize>()
                .ok()?;
            Some(last + 1)
        };
        Some((size(Self::MODULE_PORTS[0])?, size(Self::MODULE_PORTS[1])?))
    }
}
