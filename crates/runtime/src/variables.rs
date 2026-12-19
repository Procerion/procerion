//! Plugin API v1.1 variable access: symbols, typed IEC values and `runtime.read`.
//!
//! The wire format is specified in `docs/plugin-api/v1/plugin-api.schema.json`.
use serde::{de::Error as _, Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

pub const READ_METHOD: &str = "runtime.read";
pub const MAX_PROGRAM_CHARS: usize = 128;
pub const MAX_PATH_CHARS: usize = 256;
pub const MAX_ADDRESS_BYTES: usize = 1024;
/// Upper bound for `variables.max_symbols`; keeps one reply well below the 1 MiB frame limit.
pub const MAX_SYMBOLS_PER_CALL: u32 = 4096;

/// Elementary IEC 61131-3 types that v1.1 can transport; STRING from v1.13, only to a runtime
/// that announces `variables.strings`.
pub const ELEMENTARY_TYPES: [&str; 17] = [
    "BOOL", "SINT", "INT", "DINT", "LINT", "USINT", "UINT", "UDINT", "ULINT", "BYTE", "WORD",
    "DWORD", "LWORD", "REAL", "LREAL", "TIME", "STRING",
];

/// Bytes of text a STRING value carries (UTF-8), as the STruC++ debug interface transports it.
pub const MAX_STRING_BYTES: usize = 126;
/// A STRING's memory image: one length byte, then `MAX_STRING_BYTES` bytes, zero-padded.
pub const STRING_IMAGE_BYTES: usize = 1 + MAX_STRING_BYTES;

/// What a plugin, or the runtime it is connected to, offers for variable access.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VariableAccess {
    pub read: bool,
    pub write: bool,
    /// `runtime.subscribe` is offered (v1.6).
    pub subscribe: bool,
    /// Largest number of symbols the plugin accepts in one `runtime.read`, and in one
    /// `runtime.subscribe`.
    pub max_symbols: u32,
    /// Shortest sampling interval `runtime.subscribe` uses (v1.6). 0 when not announced.
    #[serde(skip_serializing_if = "is_zero")]
    pub min_interval_ms: u32,
    /// What `runtime.write` can do (v1.5). Empty unless `write` is set.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub write_modes: Vec<crate::WriteMode>,
    /// STRING variables can be read, written and forced (v1.13). Hosts send no STRING symbol
    /// to a runtime without it, so an older runtime keeps working.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub strings: bool,
}

impl VariableAccess {
    /// Whether a symbol of `kind` can be sent to this runtime.
    pub fn carries(&self, kind: &str) -> bool {
        kind != "STRING" || self.strings
    }
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// One variable of a built program. `address` is defined by the plugin that built the
/// program and is passed back unchanged; hosts never interpret it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Symbol {
    pub path: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub address: Value,
}

/// The symbols of one build, as stored by hosts (for example for the HMI gateway).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolTable {
    pub schema_version: u32,
    /// Package id of the runtime plugin that understands the addresses.
    pub runtime: String,
    pub program: String,
    pub symbols: Vec<Symbol>,
    /// Paths of the RETAIN and PERSISTENT variables the runtime keeps over a restart, a
    /// download and an update (v1.31). None when the plugin does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retained: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadRequest {
    pub program: String,
    pub symbols: Vec<Symbol>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadResult {
    pub program: String,
    pub values: Vec<Reading>,
    /// Scans the program has run since its start, read with the values (v1.34,
    /// capabilities.life). Stands still while the program is stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scans: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub path: String,
    #[serde(flatten)]
    pub value: IecValue,
    /// How far the device trusts the value (v1.12, device role); none from built programs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<crate::Quality>,
    /// Why the quality is not good, as the device reports it (v1.12).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality_text: Option<String>,
}

/// A typed value. 64-bit integers and TIME (nanoseconds) travel as decimal strings so
/// JSON parsers with IEEE doubles cannot lose precision.
#[derive(Clone, Debug, PartialEq)]
pub enum IecValue {
    Bool(bool),
    Sint(i8),
    Int(i16),
    Dint(i32),
    Lint(i64),
    Usint(u8),
    Uint(u16),
    Udint(u32),
    Ulint(u64),
    Byte(u8),
    Word(u16),
    Dword(u32),
    Lword(u64),
    Real(f32),
    Lreal(f64),
    /// Duration in nanoseconds.
    Time(i64),
    /// Text, at most `MAX_STRING_BYTES` bytes of UTF-8 (v1.13).
    String(String),
}

/// Byte width of an elementary type in a little-endian memory image.
pub fn width(kind: &str) -> Option<usize> {
    match kind {
        "BOOL" | "SINT" | "USINT" | "BYTE" => Some(1),
        "INT" | "UINT" | "WORD" => Some(2),
        "DINT" | "UDINT" | "DWORD" | "REAL" => Some(4),
        "LINT" | "ULINT" | "LWORD" | "LREAL" | "TIME" => Some(8),
        "STRING" => Some(STRING_IMAGE_BYTES),
        _ => None,
    }
}

/// `text` cut to at most `MAX_STRING_BYTES` bytes at a character boundary.
pub fn fit_string(text: &str) -> &str {
    let mut end = text.len().min(MAX_STRING_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn decimal(text: &str, signed: bool) -> bool {
    let digits = match text.strip_prefix('-') {
        Some(rest) if signed => rest,
        _ => text,
    };
    !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
        && (digits == "0" || !digits.starts_with('0'))
        && digits.len() <= 20
}

fn special(value: f64) -> Option<&'static str> {
    if value.is_nan() {
        Some("NaN")
    } else if value == f64::INFINITY {
        Some("Infinity")
    } else if value == f64::NEG_INFINITY {
        Some("-Infinity")
    } else {
        None
    }
}

impl IecValue {
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Bool(_) => "BOOL",
            Self::Sint(_) => "SINT",
            Self::Int(_) => "INT",
            Self::Dint(_) => "DINT",
            Self::Lint(_) => "LINT",
            Self::Usint(_) => "USINT",
            Self::Uint(_) => "UINT",
            Self::Udint(_) => "UDINT",
            Self::Ulint(_) => "ULINT",
            Self::Byte(_) => "BYTE",
            Self::Word(_) => "WORD",
            Self::Dword(_) => "DWORD",
            Self::Lword(_) => "LWORD",
            Self::Real(_) => "REAL",
            Self::Lreal(_) => "LREAL",
            Self::Time(_) => "TIME",
            Self::String(_) => "STRING",
        }
    }

    pub fn to_json(&self) -> Value {
        let float = |value: f64, number: Value| special(value).map_or(number, Value::from);
        match *self {
            Self::String(ref text) => text.clone().into(),
            Self::Bool(v) => v.into(),
            Self::Sint(v) => v.into(),
            Self::Int(v) => v.into(),
            Self::Dint(v) => v.into(),
            Self::Usint(v) | Self::Byte(v) => v.into(),
            Self::Uint(v) | Self::Word(v) => v.into(),
            Self::Udint(v) | Self::Dword(v) => v.into(),
            Self::Lint(v) | Self::Time(v) => v.to_string().into(),
            Self::Ulint(v) | Self::Lword(v) => v.to_string().into(),
            // The shortest decimal that identifies the f32, not its widened f64 digits.
            Self::Real(v) => float(
                v.into(),
                v.to_string()
                    .parse::<f64>()
                    .map_or(Value::Null, Value::from),
            ),
            Self::Lreal(v) => float(v, v.into()),
        }
    }

    pub fn from_json(kind: &str, value: &Value) -> Result<Self, String> {
        let invalid = || procerion_i18n::format("Invalid {} value", &[kind]);
        let int = || value.as_i64().ok_or_else(invalid);
        let uint = || value.as_u64().ok_or_else(invalid);
        let text = |signed| {
            value
                .as_str()
                .filter(|text| decimal(text, signed))
                .ok_or_else(invalid)
        };
        let float = || -> Result<f64, String> {
            match value {
                Value::Number(n) => n.as_f64().ok_or_else(invalid),
                Value::String(s) if s == "NaN" => Ok(f64::NAN),
                Value::String(s) if s == "Infinity" => Ok(f64::INFINITY),
                Value::String(s) if s == "-Infinity" => Ok(f64::NEG_INFINITY),
                _ => Err(invalid()),
            }
        };
        let range = |_| invalid();
        Ok(match kind {
            "BOOL" => Self::Bool(value.as_bool().ok_or_else(invalid)?),
            "SINT" => Self::Sint(int()?.try_into().map_err(range)?),
            "INT" => Self::Int(int()?.try_into().map_err(range)?),
            "DINT" => Self::Dint(int()?.try_into().map_err(range)?),
            "USINT" => Self::Usint(uint()?.try_into().map_err(range)?),
            "BYTE" => Self::Byte(uint()?.try_into().map_err(range)?),
            "UINT" => Self::Uint(uint()?.try_into().map_err(range)?),
            "WORD" => Self::Word(uint()?.try_into().map_err(range)?),
            "UDINT" => Self::Udint(uint()?.try_into().map_err(range)?),
            "DWORD" => Self::Dword(uint()?.try_into().map_err(range)?),
            "LINT" => Self::Lint(text(true)?.parse().map_err(|_| invalid())?),
            "TIME" => Self::Time(text(true)?.parse().map_err(|_| invalid())?),
            "ULINT" => Self::Ulint(text(false)?.parse().map_err(|_| invalid())?),
            "LWORD" => Self::Lword(text(false)?.parse().map_err(|_| invalid())?),
            "REAL" => {
                let wide = float()?;
                let narrow = wide as f32;
                if wide.is_finite() && !narrow.is_finite() {
                    return Err(invalid());
                }
                Self::Real(narrow)
            }
            "LREAL" => Self::Lreal(float()?),
            "STRING" => {
                let text = value.as_str().ok_or_else(invalid)?;
                if text.len() > MAX_STRING_BYTES {
                    return Err(procerion_i18n::format("The STRING value is longer than {} bytes", &[&MAX_STRING_BYTES.to_string()]));
                }
                if text.contains('\0') {
                    return Err(invalid());
                }
                Self::String(text.to_owned())
            }
            _ => return Err(procerion_i18n::format("The data type {} is not supported", &[kind])),
        })
    }

    /// Decodes a little-endian memory image of `kind`.
    pub fn from_le_bytes(kind: &str, bytes: &[u8]) -> Result<Self, String> {
        if width(kind) != Some(bytes.len()) {
            return Err(procerion_i18n::format("The data type {} is not supported", &[kind]));
        }
        if kind == "STRING" {
            let length = (bytes[0] as usize).min(MAX_STRING_BYTES);
            let text = String::from_utf8_lossy(&bytes[1..1 + length]);
            // A string cut inside a character by the program keeps what is whole.
            return Ok(Self::String(text.trim_end_matches('\u{fffd}').to_owned()));
        }
        let mut raw = [0u8; 8];
        raw[..bytes.len()].copy_from_slice(bytes);
        let value = u64::from_le_bytes(raw);
        Ok(match kind {
            "BOOL" => match value {
                0 => Self::Bool(false),
                1 => Self::Bool(true),
                _ => return Err(procerion_i18n::tr("Invalid BOOL value").into()),
            },
            "SINT" => Self::Sint(value as i8),
            "INT" => Self::Int(value as i16),
            "DINT" => Self::Dint(value as i32),
            "LINT" => Self::Lint(value as i64),
            "USINT" => Self::Usint(value as u8),
            "BYTE" => Self::Byte(value as u8),
            "UINT" => Self::Uint(value as u16),
            "WORD" => Self::Word(value as u16),
            "UDINT" => Self::Udint(value as u32),
            "DWORD" => Self::Dword(value as u32),
            "ULINT" => Self::Ulint(value),
            "LWORD" => Self::Lword(value),
            "REAL" => Self::Real(f32::from_bits(value as u32)),
            "LREAL" => Self::Lreal(f64::from_bits(value)),
            _ => Self::Time(value as i64),
        })
    }

    /// The little-endian memory image of the value, as `from_le_bytes` reads it.
    pub fn to_le_bytes(&self) -> Vec<u8> {
        match *self {
            Self::String(ref text) => {
                let text = fit_string(text);
                let mut image = vec![0u8; STRING_IMAGE_BYTES];
                image[0] = text.len() as u8;
                image[1..1 + text.len()].copy_from_slice(text.as_bytes());
                image
            }
            Self::Bool(v) => vec![v.into()],
            Self::Sint(v) => v.to_le_bytes().to_vec(),
            Self::Int(v) => v.to_le_bytes().to_vec(),
            Self::Dint(v) => v.to_le_bytes().to_vec(),
            Self::Lint(v) | Self::Time(v) => v.to_le_bytes().to_vec(),
            Self::Usint(v) | Self::Byte(v) => vec![v],
            Self::Uint(v) | Self::Word(v) => v.to_le_bytes().to_vec(),
            Self::Udint(v) | Self::Dword(v) => v.to_le_bytes().to_vec(),
            Self::Ulint(v) | Self::Lword(v) => v.to_le_bytes().to_vec(),
            Self::Real(v) => v.to_le_bytes().to_vec(),
            Self::Lreal(v) => v.to_le_bytes().to_vec(),
        }
    }

    /// Text for Watch, trends and HMI signals.
    pub fn display(&self) -> String {
        match *self {
            Self::String(ref text) => text.clone(),
            Self::Bool(true) => "TRUE".into(),
            Self::Bool(false) => "FALSE".into(),
            Self::Sint(v) => v.to_string(),
            Self::Int(v) => v.to_string(),
            Self::Dint(v) => v.to_string(),
            Self::Lint(v) => v.to_string(),
            Self::Usint(v) | Self::Byte(v) => v.to_string(),
            Self::Uint(v) | Self::Word(v) => v.to_string(),
            Self::Udint(v) | Self::Dword(v) => v.to_string(),
            Self::Ulint(v) | Self::Lword(v) => v.to_string(),
            Self::Real(v) => v.to_string(),
            Self::Lreal(v) => v.to_string(),
            Self::Time(ns) => format!("{:.3} ms", ns as f64 / 1_000_000.0),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Wire {
    #[serde(rename = "type")]
    kind: String,
    value: Value,
}

impl Serialize for IecValue {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Wire {
            kind: self.type_name().into(),
            value: self.to_json(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for IecValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = Wire::deserialize(deserializer)?;
        Self::from_json(&wire.kind, &wire.value).map_err(D::Error::custom)
    }
}

fn printable(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= max && !text.chars().any(char::is_control)
}

pub fn validate_program(program: &str) -> Result<(), String> {
    printable(program, MAX_PROGRAM_CHARS)
        .then_some(())
        .ok_or_else(|| procerion_i18n::tr("Invalid program identity").into())
}

/// Checks a symbol list before it is sent to, or accepted by, a plugin.
pub fn validate_symbols(program: &str, symbols: &[Symbol], max: usize) -> Result<(), String> {
    validate_program(program)?;
    if symbols.is_empty() || symbols.len() > max {
        return Err(procerion_i18n::format("Choose between 1 and {} variables", &[&max.to_string()]));
    }
    for symbol in symbols {
        if !printable(&symbol.path, MAX_PATH_CHARS) {
            return Err(procerion_i18n::tr("Invalid variable path").into());
        }
        if !ELEMENTARY_TYPES.contains(&symbol.kind.as_str()) {
            return Err(procerion_i18n::format("{} has the data type {}, which cannot be read", &[&(symbol.path).to_string(), &(symbol.kind).to_string()]));
        }
        if serde_json::to_vec(&symbol.address).map_or(true, |b| b.len() > MAX_ADDRESS_BYTES) {
            return Err(procerion_i18n::format("{} has an address that is too large", &[&(symbol.path).to_string()]));
        }
    }
    Ok(())
}

/// Checks that a reply answers `request`: same program, one value per symbol in order,
/// with the requested path and type.
pub fn check_reply(request: &ReadRequest, reply: &ReadResult) -> Result<(), String> {
    if reply.program != request.program {
        return Err(procerion_i18n::tr("The runtime runs a different program than the symbols belong to").into());
    }
    if reply.values.len() != request.symbols.len()
        || reply
            .values
            .iter()
            .zip(&request.symbols)
            .any(|(reading, symbol)| {
                reading.path != symbol.path || reading.value.type_name() != symbol.kind
            })
    {
        return Err(procerion_i18n::tr("The read answer does not match the request").into());
    }
    if reply.values.iter().any(|reading| {
        reading.quality_text.as_ref().is_some_and(|text| {
            text.chars().count() > crate::MAX_QUALITY_TEXT_CHARS || text.chars().any(char::is_control)
        })
    }) {
        return Err(procerion_i18n::tr("Invalid quality text in the read answer").into());
    }
    Ok(())
}

impl SymbolTable {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != 1 {
            return Err(procerion_i18n::format("Symbol table version {} is not supported", &[&(self.schema_version).to_string()]));
        }
        if !printable(&self.runtime, 128)
            || !self
                .runtime
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        {
            return Err(procerion_i18n::tr("Invalid runtime ID in the symbol table").into());
        }
        if self.symbols.len() > 65_536 {
            return Err(procerion_i18n::tr("The symbol table has too many symbols").into());
        }
        if let Some(retained) = &self.retained {
            if retained.len() > 65_536 || retained.iter().any(|path| !printable(path, 1024)) {
                return Err(procerion_i18n::tr("Invalid list of retained variables in the symbol table").into());
            }
        }
        let readable: Vec<_> = self
            .symbols
            .iter()
            .filter(|s| ELEMENTARY_TYPES.contains(&s.kind.as_str()))
            .cloned()
            .collect();
        if readable.is_empty() {
            return printable(&self.program, MAX_PROGRAM_CHARS)
                .then_some(())
                .ok_or(procerion_i18n::tr("Invalid program identity").into());
        }
        validate_symbols(&self.program, &readable, readable.len())
    }

    /// Readable symbols for `paths` (case-insensitive, as IEC identifiers), renamed to the
    /// requested spelling, plus the paths the table cannot serve.
    pub fn resolve<'a>(
        &self,
        paths: impl IntoIterator<Item = &'a str>,
    ) -> (Vec<Symbol>, Vec<String>) {
        let mut found = Vec::new();
        let mut missing = Vec::new();
        for path in paths {
            let mut matches = self
                .symbols
                .iter()
                .filter(|symbol| symbol.path.eq_ignore_ascii_case(path));
            match (matches.next(), matches.next()) {
                (Some(symbol), None) if ELEMENTARY_TYPES.contains(&symbol.kind.as_str()) => {
                    found.push(Symbol {
                        path: path.to_owned(),
                        ..symbol.clone()
                    });
                }
                _ => missing.push(path.to_owned()),
            }
        }
        (found, missing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn values_round_trip_without_losing_precision() {
        for value in [
            IecValue::Bool(true),
            IecValue::Sint(-128),
            IecValue::Int(-32768),
            IecValue::Dint(i32::MIN),
            IecValue::Lint(i64::MAX),
            IecValue::Ulint(u64::MAX),
            IecValue::Lword(u64::MAX),
            IecValue::Udint(u32::MAX),
            IecValue::Real(0.1),
            IecValue::Lreal(f64::MIN_POSITIVE),
            IecValue::Lreal(f64::NEG_INFINITY),
            IecValue::Time(-1_500_000),
        ] {
            let text = serde_json::to_string(&value).unwrap();
            assert_eq!(
                serde_json::from_str::<IecValue>(&text).unwrap(),
                value,
                "{text}"
            );
        }
        let nan: IecValue = serde_json::from_value(json!({"type":"REAL","value":"NaN"})).unwrap();
        assert!(matches!(nan, IecValue::Real(v) if v.is_nan()));
        assert_eq!(
            serde_json::to_value(IecValue::Lint(9_223_372_036_854_775_807)).unwrap(),
            json!({"type":"LINT","value":"9223372036854775807"})
        );
    }

    #[test]
    fn invalid_or_lossy_encodings_are_rejected() {
        for (kind, value) in [
            ("BOOL", json!(1)),
            ("INT", json!(32768)),
            ("USINT", json!(-1)),
            ("DINT", json!(1.5)),
            ("LINT", json!(5)),
            ("LINT", json!("+5")),
            ("LINT", json!("007")),
            ("ULINT", json!("-1")),
            ("ULINT", json!("18446744073709551616")),
            ("REAL", json!(1e39)),
            ("REAL", json!("nan")),
            ("WSTRING", json!("x")),
            ("STRING", json!(1)),
            ("STRING", json!("x".repeat(MAX_STRING_BYTES + 1))),
            ("STRING", json!("a\u{0}b")),
        ] {
            assert!(IecValue::from_json(kind, &value).is_err(), "{kind} {value}");
        }
    }

    #[test]
    fn strings_travel_as_text_and_as_the_debug_image() {
        let value = IecValue::String("Pumpe 1 · ÆØÅ".into());
        let json = serde_json::to_value(&value).unwrap();
        assert_eq!(json, json!({"type": "STRING", "value": "Pumpe 1 · ÆØÅ"}));
        assert_eq!(serde_json::from_value::<IecValue>(json).unwrap(), value);
        let image = value.to_le_bytes();
        assert_eq!(image.len(), STRING_IMAGE_BYTES);
        assert_eq!(image[0] as usize, "Pumpe 1 · ÆØÅ".len());
        assert_eq!(IecValue::from_le_bytes("STRING", &image).unwrap(), value);
        assert_eq!(value.display(), "Pumpe 1 · ÆØÅ");
        // Too long: cut at a character boundary in the image.
        let long = IecValue::String("ø".repeat(100));
        let back = IecValue::from_le_bytes("STRING", &long.to_le_bytes()).unwrap();
        assert_eq!(back, IecValue::String("ø".repeat(63)));
        // An image cut inside a character by the program keeps the whole characters.
        let mut cut = IecValue::String("aø".into()).to_le_bytes();
        cut[0] = 2;
        assert_eq!(IecValue::from_le_bytes("STRING", &cut).unwrap(), IecValue::String("a".into()));
        assert!(IecValue::from_le_bytes("STRING", &[0; 10]).is_err());
        // Only a runtime that says so gets STRING symbols.
        let mut access = VariableAccess::default();
        assert!(access.carries("INT") && !access.carries("STRING"));
        access.strings = true;
        assert!(access.carries("STRING"));
        assert!(!serde_json::to_string(&VariableAccess::default()).unwrap().contains("strings"));
    }

    #[test]
    fn memory_images_decode_like_the_runtime_stores_them() {
        let decode = |kind, bytes: &[u8]| IecValue::from_le_bytes(kind, bytes).unwrap().display();
        assert_eq!(decode("BOOL", &[1]), "TRUE");
        assert_eq!(decode("INT", &[0xff, 0xff]), "-1");
        assert_eq!(decode("UINT", &[0xff, 0xff]), "65535");
        assert_eq!(decode("TIME", &1_500_000i64.to_le_bytes()), "1.500 ms");
        assert_eq!(decode("REAL", &1.5f32.to_le_bytes()), "1.5");
        assert!(IecValue::from_le_bytes("BOOL", &[2]).is_err());
        assert!(IecValue::from_le_bytes("INT", &[0]).is_err());
        for value in [
            IecValue::Bool(true),
            IecValue::Int(-2),
            IecValue::Udint(u32::MAX),
            IecValue::Lint(i64::MIN),
            IecValue::Real(1.5),
            IecValue::Lreal(-0.25),
            IecValue::Time(1_500_000),
        ] {
            let bytes = value.to_le_bytes();
            assert_eq!(Some(bytes.len()), width(value.type_name()));
            assert_eq!(
                IecValue::from_le_bytes(value.type_name(), &bytes).unwrap(),
                value
            );
        }
    }

    #[test]
    fn replies_must_match_the_request() {
        let symbol = |path: &str, kind: &str| Symbol {
            path: path.into(),
            kind: kind.into(),
            address: json!({}),
        };
        let request = ReadRequest {
            program: "p1".into(),
            symbols: vec![symbol("A", "BOOL"), symbol("B", "INT")],
        };
        validate_symbols(&request.program, &request.symbols, 2).unwrap();
        assert!(validate_symbols(&request.program, &request.symbols, 1).is_err());
        assert!(validate_symbols("p1", &[symbol("S", "WSTRING")], 1).is_err());
        assert!(validate_symbols("p1", &[symbol("S", "STRING")], 1).is_ok());
        let reading = |path: &str, value| Reading {
            path: path.into(),
            value,
            quality: None,
            quality_text: None,
        };
        let mut reply = ReadResult {
            program: "p1".into(),
            values: vec![
                reading("A", IecValue::Bool(true)),
                reading("B", IecValue::Int(3)),
            ],
            scans: None,
        };
        check_reply(&request, &reply).unwrap();
        reply.values.swap(0, 1);
        assert!(check_reply(&request, &reply).is_err());
        reply.values.swap(0, 1);
        reply.program = "p2".into();
        assert!(check_reply(&request, &reply).is_err());
    }

    #[test]
    fn symbol_tables_resolve_paths_case_insensitively() {
        let table = SymbolTable {
            schema_version: 1,
            runtime: "org.example.runtime".into(),
            program: "build-7".into(),
            symbols: vec![
                Symbol {
                    path: "RES0.MAIN.X".into(),
                    kind: "BOOL".into(),
                    address: json!(1),
                },
                Symbol {
                    path: "RES0.MAIN.S".into(),
                    kind: "WSTRING".into(),
                    address: json!(2),
                },
            ],
            retained: None,
        };
        table.validate().unwrap();
        let (found, missing) = table.resolve(["res0.main.x", "RES0.MAIN.S", "NONE"]);
        assert_eq!(found[0].path, "res0.main.x");
        assert_eq!(found[0].address, json!(1));
        assert_eq!(missing, ["RES0.MAIN.S", "NONE"]);
    }
}
