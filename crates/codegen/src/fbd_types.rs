//! Explicit port types. INT I/O is supported; DINT and REAL remain groundwork.
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0 (moved from Studio in Studio 0.999.260)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum SignalType {
    #[default]
    Bool,
    Int,
    Dint,
    Real,
    Time,
}
impl SignalType {
    pub fn initial(self) -> &'static str {
        match self {
            Self::Bool => "FALSE",
            Self::Time => "T#0ms",
            _ => "0",
        }
    }
    pub fn is_bool(&self) -> bool {
        *self == Self::Bool
    }
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_uppercase().as_str() {
            "BOOL" => Some(Self::Bool),
            "INT" => Some(Self::Int),
            "DINT" => Some(Self::Dint),
            "REAL" => Some(Self::Real),
            "TIME" => Some(Self::Time),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Bool => "BOOL",
            Self::Int => "INT",
            Self::Dint => "DINT",
            Self::Real => "REAL",
            Self::Time => "TIME",
        }
    }
}
/// No implicit numeric conversion or numeric inversion is allowed.
pub fn connection(source: SignalType, target: SignalType, inverted: bool) -> Result<(), String> {
    if source != target {
        return Err(procerion_i18n::format(
            "Kan ikke koble {} til {}. Bruk en eksplisitt konvertering.",
            &[source.name(), target.name()],
        ));
    }
    if inverted && source != SignalType::Bool {
        return Err(procerion_i18n::format(
            "Invertering krever BOOL, ikke {}.",
            &[source.name()],
        ));
    }
    Ok(())
}
