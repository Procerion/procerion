//! The parameters of PROFINET modules (docs/PROFINET.md, P7): the settings the catalog names in
//! each parameter record (from the GSDML's `Ref`s, `[communication.profinet.fields]`), the
//! values a project sets, and the record bytes the driver writes before PrmEnd.
//!
//! The project keeps only the settings that differ from the catalog's defaults
//! ([`Parameter`]); a build fills them into the records' default bytes and sends the records
//! with a setting to the driver (`records` of the module in fieldbus.json, slot 0 for the head).
use crate::io_addresses::{catalog_number, is_submodule, profinet_entry};
use crate::io_topology::Parameter;
use serde_json::Value;

/// A setting of a parameter record.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    /// The menu it stands in, such as a channel; empty when none.
    pub group: String,
    pub byte: u32,
    pub bit: u32,
    pub data_type: String,
    pub bits: u32,
    pub default: i64,
    /// `AllowedValues` (`0..2`, `1 3 5`); empty = every value of the type.
    pub allowed: String,
    /// The named values (value, text), only those allowed.
    pub values: Vec<(i64, String)>,
}

impl Field {
    /// The smallest and largest value of its type.
    pub fn type_range(&self) -> (i64, i64) {
        match self.data_type.as_str() {
            "Bit" => (0, 1),
            "BitArea" => (0, (1i64 << self.bits.clamp(1, 8)) - 1),
            "Unsigned8" => (0, u8::MAX as i64),
            "Unsigned16" => (0, u16::MAX as i64),
            "Unsigned32" => (0, u32::MAX as i64),
            "Integer8" => (i8::MIN as i64, i8::MAX as i64),
            "Integer16" => (i16::MIN as i64, i16::MAX as i64),
            "Integer32" => (i32::MIN as i64, i32::MAX as i64),
            _ => (0, 0),
        }
    }

    /// The smallest and largest value it may have (its allowed values, else its type).
    pub fn range(&self) -> (i64, i64) {
        let ranges = allowed_ranges(&self.allowed);
        let (low, high) = self.type_range();
        if ranges.is_empty() {
            return (low, high);
        }
        let min = ranges.iter().map(|r| r.0).min().unwrap_or(low).max(low);
        let max = ranges.iter().map(|r| r.1).max().unwrap_or(high).min(high);
        (min, max)
    }

    /// Whether it may have this value.
    pub fn allows(&self, value: i64) -> bool {
        let (low, high) = self.type_range();
        let ranges = allowed_ranges(&self.allowed);
        (low..=high).contains(&value)
            && (ranges.is_empty() || ranges.iter().any(|(a, b)| (*a..=*b).contains(&value)))
    }

    /// The text of a value: its name when it has one.
    pub fn value_text(&self, value: i64) -> String {
        self.values
            .iter()
            .find(|(v, _)| *v == value)
            .map_or_else(|| value.to_string(), |(_, text)| text.clone())
    }

    /// Whether a parameter of the project is this setting.
    pub fn is(&self, record: &Record, parameter: &Parameter) -> bool {
        parameter.subslot == record.subslot
            && parameter.index == record.index
            && parameter.byte == self.byte
            && parameter.bit == self.bit
    }

    /// Writes a value into record bytes (big-endian numbers, bits within their byte).
    pub fn put(&self, data: &mut [u8], value: i64) {
        let byte = self.byte as usize;
        match self.data_type.as_str() {
            "Bit" | "BitArea" => {
                let bits = if self.data_type == "Bit" {
                    1
                } else {
                    self.bits.clamp(1, 8)
                };
                if let Some(b) = data.get_mut(byte) {
                    let mask = ((((1u16 << bits) - 1) << (self.bit % 8)) & 0xff) as u8;
                    *b = (*b & !mask) | ((((value as u16) << (self.bit % 8)) & 0xff) as u8 & mask);
                }
            }
            kind => {
                let width = width(kind);
                let bytes = value.to_be_bytes();
                for (i, b) in bytes[8 - width..].iter().enumerate() {
                    if let Some(slot) = data.get_mut(byte + i) {
                        *slot = *b;
                    }
                }
            }
        }
    }

    /// The value it has in record bytes.
    #[cfg(test)]
    pub fn get(&self, data: &[u8]) -> i64 {
        let byte = self.byte as usize;
        match self.data_type.as_str() {
            "Bit" | "BitArea" => {
                let bits = if self.data_type == "Bit" {
                    1
                } else {
                    self.bits.clamp(1, 8)
                };
                let b = data.get(byte).copied().unwrap_or(0) as u16;
                ((b >> (self.bit % 8)) & ((1 << bits) - 1)) as i64
            }
            kind => {
                let width = width(kind);
                let mut raw = 0u64;
                for i in 0..width {
                    raw = (raw << 8) | data.get(byte + i).copied().unwrap_or(0) as u64;
                }
                if kind.starts_with("Integer") {
                    let shift = 64 - 8 * width as u32;
                    ((raw << shift) as i64) >> shift
                } else {
                    raw as i64
                }
            }
        }
    }
}

fn width(kind: &str) -> usize {
    match kind {
        "Unsigned16" | "Integer16" => 2,
        "Unsigned32" | "Integer32" => 4,
        _ => 1,
    }
}

/// `AllowedValues` as ranges: `0..2 5` → (0, 2), (5, 5).
pub fn allowed_ranges(text: &str) -> Vec<(i64, i64)> {
    let number = |t: &str| -> Option<i64> {
        let t = t.trim();
        match t.strip_prefix('-') {
            Some(rest) => catalog_number(&Value::String(rest.to_owned())).map(|n| -(n as i64)),
            None => catalog_number(&Value::String(t.to_owned())).map(|n| n as i64),
        }
    };
    text.split_whitespace()
        .filter_map(|part| match part.split_once("..") {
            Some((a, b)) => Some((number(a)?, number(b)?)),
            None => number(part).map(|n| (n, n)),
        })
        .collect()
}

/// A parameter record of a submodule with its settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub subslot: u16,
    pub index: u16,
    pub name: String,
    /// The default bytes.
    pub data: Vec<u8>,
    pub fields: Vec<Field>,
}

impl Record {
    /// The bytes with the project's settings filled in.
    pub fn with(&self, parameters: &[Parameter]) -> Vec<u8> {
        let mut data = self.data.clone();
        for field in &self.fields {
            if let Some(p) = parameters.iter().find(|p| field.is(self, p)) {
                field.put(&mut data, p.value);
            }
        }
        data
    }
}

/// The records with settings of a PROFINET module (the submodule chosen per subslot, as the
/// driver chooses it); none when the catalog does not know the module.
pub fn module_records(communication: &Value, model: &str, submodule: &str) -> Vec<Record> {
    let Some(entry) = profinet_entry(communication, model) else {
        return Vec::new();
    };
    records(communication, &chosen(entry, submodule))
}

/// The records with settings of the coupler itself (the access point's own submodules).
pub fn head_records(communication: &Value) -> Vec<Record> {
    let own: Vec<&Value> = communication
        .get("submodule")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    records(communication, &own)
}

/// Per subslot the fixed submodule, or of several the one asked for, the preset or the first.
fn chosen<'a>(owner: &'a Value, wanted: &str) -> Vec<&'a Value> {
    let all: Vec<&Value> = owner
        .get("submodule")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    let subslot = |s: &Value| s.get("subslot").and_then(catalog_number);
    let mut subslots: Vec<u64> = all.iter().filter_map(|s| subslot(s)).collect();
    subslots.sort_unstable();
    subslots.dedup();
    subslots
        .into_iter()
        .filter_map(|n| {
            let here: Vec<&Value> = all
                .iter()
                .copied()
                .filter(|s| subslot(s) == Some(n))
                .collect();
            let preset =
                |s: &&Value| matches!(s.get("use").and_then(Value::as_str), None | Some("default"));
            here.iter()
                .copied()
                .find(|s| here.len() > 1 && is_submodule(s, wanted))
                .or_else(|| here.iter().copied().find(preset))
                .or_else(|| here.first().copied())
        })
        .collect()
}

fn records(communication: &Value, submodules: &[&Value]) -> Vec<Record> {
    let lists = communication.get("fields");
    let values = communication.get("values");
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
    let number = |v: &Value, key: &str| v.get(key).and_then(Value::as_i64).unwrap_or(0);
    let mut out = Vec::new();
    for sub in submodules {
        let subslot = sub.get("subslot").and_then(catalog_number).unwrap_or(1) as u16;
        for record in sub
            .get("record")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(list) = record
                .get("fields")
                .and_then(Value::as_str)
                .and_then(|key| lists?.get(key))
                .and_then(Value::as_array)
            else {
                continue;
            };
            let hex = text(record, "data");
            let data: Vec<u8> = (0..hex.len() / 2)
                .filter_map(|i| u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok())
                .collect();
            let fields = list
                .iter()
                .map(|f| {
                    let mut field = Field {
                        name: text(f, "name"),
                        group: text(f, "group"),
                        byte: number(f, "byte") as u32,
                        bit: number(f, "bit") as u32,
                        data_type: text(f, "type"),
                        bits: number(f, "bits") as u32,
                        default: number(f, "default"),
                        allowed: text(f, "allowed"),
                        values: Vec::new(),
                    };
                    let named = values
                        .and_then(|v| v.get(text(f, "values")))
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(|v| Some((v.get("value")?.as_i64()?, text(v, "text"))))
                        .filter(|(v, _)| field.allows(*v))
                        .collect();
                    field.values = named;
                    field
                })
                .collect();
            out.push(Record {
                subslot,
                index: record.get("index").and_then(catalog_number).unwrap_or(0) as u16,
                name: text(record, "name"),
                data,
                fields,
            });
        }
    }
    out
}

/// The records to send to the driver for a module or the head: those the project sets a value
/// in, with the values filled in, as `[{"subslot", "index", "data"}]`. A setting the catalog
/// does not have (any more), or a value it does not allow, is an error naming it (`owner`).
pub fn records_to_send(
    records: &[Record],
    parameters: &[Parameter],
    owner: &str,
) -> Result<Vec<Value>, String> {
    for p in parameters {
        let field = records
            .iter()
            .find_map(|r| r.fields.iter().find(|f| f.is(r, p)).map(|f| (r, f)));
        match field {
            None => {
                return Err(crate::i18n::format(
                    "{}: innstillingen i post {} (byte {}, bit {}) finnes ikke i katalogen. Se parametrene i enhetsvisningen.",
                    &[owner, &p.index.to_string(), &p.byte.to_string(), &p.bit.to_string()],
                ))
            }
            Some((_, f)) if !f.allows(p.value) => {
                return Err(crate::i18n::format(
                    "{}: «{}» kan ikke være {}.",
                    &[owner, &f.name, &p.value.to_string()],
                ))
            }
            Some(_) => {}
        }
    }
    Ok(records
        .iter()
        .filter(|r| {
            parameters
                .iter()
                .any(|p| p.subslot == r.subslot && p.index == r.index)
        })
        .map(|r| {
            let data: String = r
                .with(parameters)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            serde_json::json!({"subslot": r.subslot, "index": r.index, "data": data})
        })
        .collect())
}

/// The parameters after one setting is given a value: a value equal to the default is not kept.
pub fn set(parameters: &mut Vec<Parameter>, record: &Record, field: &Field, value: i64) {
    parameters.retain(|p| !field.is(record, p));
    if value != field.default {
        parameters.push(Parameter {
            subslot: record.subslot,
            index: record.index,
            byte: field.byte,
            bit: field.bit,
            value,
        });
        parameters.sort_by_key(|p| (p.subslot, p.index, p.byte, p.bit));
    }
}

/// The value a setting has in the project (its default when none is set).
pub fn value_of(parameters: &[Parameter], record: &Record, field: &Field) -> i64 {
    parameters
        .iter()
        .find(|p| field.is(record, p))
        .map_or(field.default, |p| p.value)
}

/// The communication tables a driver needs: without the settings' texts and lists (only Studio
/// shows them), and with only the modules the coupler uses (`ids`, the catalog's module IDs;
/// all with `None`, for a scan that names what it finds).
pub fn for_driver(communication: &Value, ids: Option<&[&str]>) -> Value {
    let mut out = communication.clone();
    if let Some(map) = out.as_object_mut() {
        map.remove("fields");
        map.remove("values");
        if let (Some(ids), Some(modules)) =
            (ids, map.get_mut("module").and_then(Value::as_array_mut))
        {
            modules.retain(|m| {
                m.get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| ids.contains(&id))
            });
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A coupler with a module whose record has three settings (as the catalog writes them
    /// from the driver's synthetic GSDML) and a head record of its own.
    pub(crate) fn communication() -> Value {
        serde_json::json!({
            "access_point": "DAP 1",
            "submodule": [{ "subslot": 1, "ident": "0x1", "input": 0, "output": 0,
                "record": [{ "index": 4096, "data": "0000", "name": "Coupler", "fields": "DAP/4096" }] }],
            "module": [
                { "id": "AI2", "order": "EX-AI2", "name": "2 analog inputs", "ident": "0x3",
                  "submodule": [
                    { "subslot": 1, "ident": "0x3", "name": "2 analog inputs", "use": "default", "input": 5, "output": 0,
                      "record": [{ "index": 128, "transfer": 1, "data": "105203e8",
                                   "name": "Channel settings", "fields": "AI2 sub/128" }] },
                    { "subslot": 1, "ident": "0x4", "name": "packed", "use": "alternative", "input": 4, "output": 0 }
                  ] },
                { "id": "DI8", "order": "EX-DI8", "name": "8 digital inputs", "ident": "0x1",
                  "submodule": [{ "subslot": 1, "ident": "0x1", "input": 1, "output": 0 }] }
            ],
            "fields": {
                "AI2 sub/128": [
                    { "name": "Filter time", "byte": 2, "type": "Unsigned16", "default": 1000, "allowed": "100..10000" },
                    { "name": "Enable", "group": "Channel 1", "byte": 1, "bit": 1, "type": "Bit", "default": 1 },
                    { "name": "Range", "group": "Channel 1", "byte": 1, "bit": 4, "type": "BitArea", "bits": 3,
                      "default": 5, "allowed": "0..2 5", "values": "V_Range" }
                ],
                "DAP/4096": [{ "name": "Outputs on fault", "byte": 1, "type": "Unsigned8", "default": 0, "values": "V_Fault" }]
            },
            "values": {
                "V_Range": [{ "value": 0, "text": "0-10 V" }, { "value": 1, "text": "+-10 V" },
                            { "value": 2, "text": "0-20 mA" }, { "value": 3, "text": "never allowed" },
                            { "value": 5, "text": "4-20 mA" }],
                "V_Fault": [{ "value": 0, "text": "Off" }, { "value": 1, "text": "Hold" }]
            }
        })
    }

    #[test]
    fn a_modules_settings_come_from_the_catalog_with_their_allowed_values() {
        let c = communication();
        let records = module_records(&c, "EX-AI2", "");
        assert_eq!(records.len(), 1);
        let r = &records[0];
        assert_eq!(
            (r.subslot, r.index, r.name.as_str()),
            (1, 128, "Channel settings")
        );
        let range = &r.fields[2];
        // Only the named values that are allowed.
        let texts: Vec<&str> = range.values.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(texts, ["0-10 V", "+-10 V", "0-20 mA", "4-20 mA"]);
        assert_eq!(range.get(&r.data), 5);
        assert_eq!(r.fields[0].get(&r.data), 1000);
        assert_eq!(r.fields[0].range(), (100, 10000));
        assert!(!r.fields[0].allows(99) && r.fields[0].allows(100));
        assert_eq!(r.fields[1].range(), (0, 1));
        assert_eq!(
            allowed_ranges("-5..-1 3 0x10"),
            [(-5, -1), (3, 3), (16, 16)]
        );
        // The alternative without records has none; an unknown module neither.
        assert!(module_records(&c, "EX-AI2", "0x4").is_empty());
        assert!(module_records(&c, "EX-NOTHING", "").is_empty());
        assert_eq!(head_records(&c)[0].fields[0].value_text(1), "Hold");
    }

    #[test]
    fn settings_fill_the_record_bytes_and_defaults_are_not_kept() {
        let c = communication();
        let records = module_records(&c, "EX-AI2", "");
        let r = &records[0];
        let mut parameters = Vec::new();
        set(&mut parameters, r, &r.fields[2], 2);
        set(&mut parameters, r, &r.fields[0], 100);
        set(&mut parameters, r, &r.fields[1], 1); // the default: nothing kept
        assert_eq!(parameters.len(), 2);
        assert_eq!(value_of(&parameters, r, &r.fields[2]), 2);
        assert_eq!(value_of(&parameters, r, &r.fields[1]), 1);
        // 0x52 = 0101 0010: range 5 → 2 gives 0010 0010.
        assert_eq!(r.with(&parameters), [0x10, 0x22, 0x00, 0x64]);
        let sent = records_to_send(&records, &parameters, "IO1 plass 2").unwrap();
        assert_eq!(
            sent,
            [serde_json::json!({"subslot": 1, "index": 128, "data": "10220064"})]
        );
        assert!(records_to_send(&records, &[], "x").unwrap().is_empty());
        // A value the catalog does not allow, or a setting it does not have.
        let mut wrong = parameters.clone();
        wrong[0].value = 3;
        assert!(records_to_send(&records, &wrong, "x")
            .unwrap_err()
            .contains("Range"));
        wrong[0].byte = 3;
        assert!(records_to_send(&records, &wrong, "x").is_err());
        // Signed numbers read back with their sign.
        let field = Field {
            data_type: "Integer16".into(),
            ..r.fields[0].clone()
        };
        let mut data = vec![0; 4];
        field.put(&mut data, -2);
        assert_eq!((data[2], data[3], field.get(&data)), (0xff, 0xfe, -2));
    }

    #[test]
    fn the_driver_gets_the_used_modules_without_the_texts() {
        let c = communication();
        let sent = for_driver(&c, Some(&["AI2"]));
        assert!(sent.get("fields").is_none() && sent.get("values").is_none());
        assert_eq!(sent["module"].as_array().unwrap().len(), 1);
        assert_eq!(for_driver(&c, None)["module"].as_array().unwrap().len(), 2);
        assert_eq!(sent["submodule"], c["submodule"]);
    }
}
