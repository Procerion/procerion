//! Signal bus v1 contract: every case in docs/bus/v1/examples.json is checked against the JSON
//! Schema and against procerion-bus, and the byte layout in docs/SIGNALBUSS.md is pinned.
use procerion_bus::layout::{Item, ELEMENTARY_TYPES};
use procerion_bus::region::{region_size, slot_size, HEADER_SIZE, MAGIC, SLOTS, SLOT_HEADER};
use procerion_bus::{create_all, Layout, Message, Published, Value, Writer};
use serde_json::{Map, Value as Json};
use sha2::{Digest, Sha256};

const SCHEMA: &str = include_str!("../../../docs/bus/v1/bus.schema.json");
const EXAMPLES: &str = include_str!("../../../docs/bus/v1/examples.json");

/// The subset of JSON Schema 2020-12 the bus schema uses. Unknown keywords and patterns fail
/// the test, so the schema cannot rely on something that is not checked here.
struct Validator<'a> {
    defs: &'a Map<String, Json>,
}

fn word(text: &str, first: fn(u8) -> bool, rest: fn(u8) -> bool, max: usize) -> bool {
    let mut bytes = text.bytes();
    text.len() <= max && bytes.next().is_some_and(first) && bytes.all(rest)
}

fn lower_word(text: &str, max: usize) -> bool {
    word(
        text,
        |b| b.is_ascii_lowercase(),
        |b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_',
        max,
    )
}

fn pattern(rule: &str, text: &str) -> bool {
    match rule {
        "^[A-Za-z_][A-Za-z0-9_]{0,63}$" => word(
            text,
            |b| b.is_ascii_alphabetic() || b == b'_',
            |b| b.is_ascii_alphanumeric() || b == b'_',
            64,
        ),
        "^(runtime|motion|script|edge)(\\.[a-z][a-z0-9_]{0,31})?$" => {
            let (process, instance) = match text.split_once('.') {
                Some((p, i)) => (p, Some(i)),
                None => (text, None),
            };
            ["runtime", "motion", "script", "edge"].contains(&process)
                && instance.is_none_or(|i| lower_word(i, 32))
        }
        "^[a-z][a-z0-9_]*(\\.[a-z][a-z0-9_]*){0,3}$" => {
            text.split('.').count() <= 4 && text.split('.').all(|w| lower_word(w, usize::MAX))
        }
        other => panic!("pattern {other}"),
    }
}

impl Validator<'_> {
    fn valid(&self, schema: &Json, value: &Json) -> bool {
        let schema = schema.as_object().unwrap();
        schema.iter().all(|(keyword, rule)| match keyword.as_str() {
            "$schema" | "$id" | "title" | "description" | "$defs" => true,
            "$ref" => {
                let name = rule.as_str().unwrap().strip_prefix("#/$defs/").unwrap();
                self.valid(&self.defs[name], value)
            }
            "type" => match rule.as_str().unwrap() {
                "object" => value.is_object(),
                "array" => value.is_array(),
                "string" => value.is_string(),
                "integer" => value.is_i64() || value.is_u64(),
                other => panic!("type {other}"),
            },
            "const" => value == rule,
            "enum" => rule.as_array().unwrap().contains(value),
            "required" => rule
                .as_array()
                .unwrap()
                .iter()
                .all(|key| !value.is_object() || value.get(key.as_str().unwrap()).is_some()),
            "properties" => value.as_object().is_none_or(|object| {
                rule.as_object().unwrap().iter().all(|(key, schema)| {
                    object.get(key).is_none_or(|item| self.valid(schema, item))
                })
            }),
            "additionalProperties" => {
                assert_eq!(rule, &Json::Bool(false));
                let known = schema["properties"].as_object().unwrap();
                value
                    .as_object()
                    .is_none_or(|object| object.keys().all(|key| known.contains_key(key)))
            }
            "items" => value
                .as_array()
                .is_none_or(|items| items.iter().all(|item| self.valid(rule, item))),
            "minItems" => value
                .as_array()
                .is_none_or(|a| a.len() as u64 >= rule.as_u64().unwrap()),
            "maxItems" => value
                .as_array()
                .is_none_or(|a| a.len() as u64 <= rule.as_u64().unwrap()),
            "maxLength" => value
                .as_str()
                .is_none_or(|s| s.chars().count() as u64 <= rule.as_u64().unwrap()),
            "minimum" => value
                .as_i64()
                .map_or(value.is_u64() || !value.is_number(), |i| {
                    i >= rule.as_i64().unwrap()
                }),
            "maximum" => value.as_u64().is_none_or(|u| u <= rule.as_u64().unwrap()),
            "pattern" => value
                .as_str()
                .is_none_or(|text| pattern(rule.as_str().unwrap(), text)),
            "oneOf" => {
                rule.as_array()
                    .unwrap()
                    .iter()
                    .filter(|s| self.valid(s, value))
                    .count()
                    == 1
            }
            other => panic!("Unsupported schema keyword {other}"),
        })
    }
}

/// procerion-bus decoding, re-encoded for the round-trip check.
fn host(def: &str, value: &Json) -> Result<Json, String> {
    let text = value.to_string();
    match def {
        "layout" => Layout::parse(&text).map(|layout| serde_json::to_value(layout).unwrap()),
        "message" => Message::parse(text.as_bytes()).map(|m| serde_json::to_value(m).unwrap()),
        other => panic!("No Rust type for {other}"),
    }
}

#[test]
fn examples_match_the_schema_and_the_rust_types() {
    let schema: Json = serde_json::from_str(SCHEMA).unwrap();
    let examples: Json = serde_json::from_str(EXAMPLES).unwrap();
    let validator = Validator {
        defs: schema["$defs"].as_object().unwrap(),
    };
    let cases = examples["cases"].as_array().unwrap();
    assert!(cases.len() >= 20);
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let def = case["def"].as_str().unwrap();
        let value = &case["value"];
        let valid = case["valid"].as_bool().unwrap();
        let accepts = case
            .get("host_accepts")
            .map_or(valid, |v| v.as_bool().unwrap());
        assert_eq!(
            validator.valid(&validator.defs[def], value),
            valid,
            "schema verdict for '{name}'"
        );
        let decoded = host(def, value);
        assert_eq!(
            decoded.is_ok(),
            accepts,
            "Rust verdict for '{name}': {decoded:?}"
        );
        if valid && accepts {
            assert_eq!(&decoded.unwrap(), value, "round trip of '{name}'");
        }
    }
}

#[test]
fn schema_lists_exactly_the_rust_elementary_types() {
    let schema: Json = serde_json::from_str(SCHEMA).unwrap();
    let listed: Vec<_> = schema["$defs"]["elementaryType"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(listed, ELEMENTARY_TYPES);
    assert_eq!(
        schema["$defs"]["layout"]["properties"]["format"]["const"],
        procerion_bus::layout::LAYOUT_FORMAT
    );
    assert_eq!(
        schema["$defs"]["messageId"]["maximum"],
        procerion_bus::message::MAX_ID
    );
}

const PRICES: &str = r#"{"format":1,"groups":[{"name":"Prices","owner":"script.prices",
    "period_ms":900000,"stale_ms":2700000,"signals":[
    {"name":"SpotPriceNow","type":"REAL"},{"name":"Area","type":"STRING","length":8},
    {"name":"Series","type":"TABLE","rows":48,"columns":[
    {"name":"FromS","type":"LINT"},{"name":"ToS","type":"LINT"},{"name":"Price","type":"REAL"}]}]}]}"#;

/// The offsets, group id and region bytes documented in docs/SIGNALBUSS.md. A change here is
/// a format change and needs a new format number.
#[test]
fn binary_format_is_locked() {
    let layout = Layout::parse(PRICES).unwrap();
    let group = layout.group("Prices").unwrap();
    let canonical = "procerion-bus/1\ngroup Prices\nowner script.prices\n\
        signal SpotPriceNow REAL\nsignal Area STRING(8)\ntable Series 48\n\
        column FromS LINT\ncolumn ToS LINT\ncolumn Price REAL\n";
    let id: [u8; 32] = Sha256::digest(canonical.as_bytes()).into();
    assert_eq!(group.id, id);
    let offsets: Vec<_> = group
        .items
        .iter()
        .map(|item| match item {
            Item::Scalar(field) => (field.name.as_str(), field.offset),
            Item::Table(table) => (table.name.as_str(), table.offset),
        })
        .collect();
    assert_eq!(offsets, [("SpotPriceNow", 0), ("Area", 4), ("Series", 16)]);
    let Item::Table(series) = &group.items[2] else {
        panic!()
    };
    let columns: Vec<_> = series.columns.iter().map(|c| c.offset).collect();
    assert_eq!((columns, series.row_size), (vec![0, 8, 16], 24));
    assert_eq!(group.payload_size, 1176);
    assert_eq!(slot_size(group.payload_size), 1280);
    assert_eq!(region_size(group.payload_size), 3968);

    let dir = tempfile::tempdir().unwrap();
    create_all(dir.path(), &layout).unwrap();
    let mut writer = Writer::open(dir.path(), &layout, "Prices", "script.prices").unwrap();
    writer
        .publish(Published::Good, |p| {
            p.set("SpotPriceNow", Value::Real(1.25))?;
            p.set("Area", Value::Text("NO1".into()))?;
            p.set_table(
                "Series",
                &[vec![Value::Int(10), Value::Int(20), Value::Real(-0.5)]],
            )
        })
        .unwrap();
    let bytes = std::fs::read(dir.path().join("Prices.bus")).unwrap();
    let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let u64_at = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
    assert_eq!(bytes.len(), 3968);
    assert_eq!(bytes[..8], MAGIC);
    assert_eq!(&bytes[..8], b"PRCBUS\0\x01");
    assert_eq!(u32_at(8), 1, "region format");
    assert_eq!(u32_at(12) as usize, HEADER_SIZE);
    assert_eq!(u32_at(16) as usize, SLOTS);
    assert_eq!(u32_at(20), 1280);
    assert_eq!(u32_at(24), 1176);
    assert_eq!(u32_at(28), 0, "not retired");
    assert_eq!(bytes[32..64], id);
    // The first publish goes to slot 1; slot 0 is the initial all-zero version.
    assert_eq!(u32_at(64), 1, "latest slot");
    assert!(bytes[68..128].iter().all(|&b| b == 0));
    let slot = HEADER_SIZE + 1280;
    assert_eq!(u32_at(slot), 2, "sequence: even, one complete write");
    assert_eq!(u32_at(slot + 4), 1, "quality good");
    assert_eq!(u64_at(slot + 8), 1, "generation");
    assert!(u64_at(slot + 16) > 0, "publish time");
    assert!(bytes[slot + 24..slot + SLOT_HEADER].iter().all(|&b| b == 0));
    let payload = slot + SLOT_HEADER;
    assert_eq!(bytes[payload..payload + 4], 1.25f32.to_le_bytes());
    assert_eq!(bytes[payload + 4..payload + 9], [3, 0, b'N', b'O', b'1']);
    assert_eq!(u32_at(payload + 16), 1, "table rows in use");
    assert_eq!(u64_at(payload + 24), 10);
    assert_eq!(u64_at(payload + 32), 20);
    assert_eq!(bytes[payload + 40..payload + 44], (-0.5f32).to_le_bytes());
    assert!(bytes[HEADER_SIZE..HEADER_SIZE + 1280]
        .iter()
        .all(|&b| b == 0));
}
