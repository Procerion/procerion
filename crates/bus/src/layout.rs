//! Bus layout: the groups, their owners and signals, as Studio generates them.
//!
//! The JSON form is checked against `docs/bus/v1/bus.schema.json`. The byte offsets computed
//! here are part of the locked format described in `docs/SIGNALBUSS.md`.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

/// Layout format this crate reads and writes.
pub const LAYOUT_FORMAT: u32 = 1;
pub const MAX_GROUPS: usize = 256;
pub const MAX_SIGNALS: usize = 1024;
pub const MAX_COLUMNS: usize = 64;
pub const MAX_ROWS: u32 = 4096;
pub const MAX_STRING: u32 = 1024;
/// Largest payload of one group.
pub const MAX_PAYLOAD: usize = 1024 * 1024;
pub const MAX_PERIOD_MS: u64 = 86_400_000;
/// IEC types a signal or table column can have, besides `STRING`.
pub const ELEMENTARY_TYPES: [&str; 16] = [
    "BOOL", "SINT", "INT", "DINT", "LINT", "USINT", "UINT", "UDINT", "ULINT", "BYTE", "WORD",
    "DWORD", "LWORD", "REAL", "LREAL", "TIME",
];
/// Processes that can own a group. The visu gateway and the supervisor only read.
pub const OWNER_PROCESSES: [&str; 4] = ["runtime", "motion", "script", "edge"];

/// The whole bus of one project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub format: u32,
    pub groups: Vec<Group>,
}

/// A set of signals with one owner, written together.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub name: String,
    pub owner: String,
    /// How often the owner publishes, also when nothing changed.
    pub period_ms: u64,
    /// Age after which readers treat the group as stale.
    pub stale_ms: u64,
    pub signals: Vec<Signal>,
}

/// One signal: an IEC value, a string or a table.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signal {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    /// Maximum length in bytes, for `STRING`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<u32>,
    /// Number of rows, for `TABLE`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<u32>,
    /// Columns, for `TABLE`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<Vec<Column>>,
}

/// One column of a table: an IEC value or a string.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<u32>,
}

/// A value's encoding in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
    Bool,
    Sint,
    Int,
    Dint,
    Lint,
    Usint,
    Uint,
    Udint,
    Ulint,
    Byte,
    Word,
    Dword,
    Lword,
    Real,
    Lreal,
    Time,
    /// UTF-8 text of at most this many bytes, stored after a `u16` length.
    String(u32),
}

impl Scalar {
    fn parse(kind: &str, length: Option<u32>) -> Result<Self, String> {
        let scalar = match kind {
            "BOOL" => Self::Bool,
            "SINT" => Self::Sint,
            "INT" => Self::Int,
            "DINT" => Self::Dint,
            "LINT" => Self::Lint,
            "USINT" => Self::Usint,
            "UINT" => Self::Uint,
            "UDINT" => Self::Udint,
            "ULINT" => Self::Ulint,
            "BYTE" => Self::Byte,
            "WORD" => Self::Word,
            "DWORD" => Self::Dword,
            "LWORD" => Self::Lword,
            "REAL" => Self::Real,
            "LREAL" => Self::Lreal,
            "TIME" => Self::Time,
            "STRING" => {
                let length = length.ok_or("STRING needs a length")?;
                if !(1..=MAX_STRING).contains(&length) {
                    return Err(format!("STRING length must be 1–{MAX_STRING}"));
                }
                return Ok(Self::String(length));
            }
            other => return Err(format!("unknown type {other}")),
        };
        if length.is_some() {
            return Err(format!("{kind} has no length"));
        }
        Ok(scalar)
    }

    /// Bytes the value occupies.
    pub fn size(self) -> usize {
        match self {
            Self::Bool | Self::Sint | Self::Usint | Self::Byte => 1,
            Self::Int | Self::Uint | Self::Word => 2,
            Self::Dint | Self::Udint | Self::Dword | Self::Real => 4,
            Self::Lint | Self::Ulint | Self::Lword | Self::Lreal | Self::Time => 8,
            Self::String(length) => 2 + length as usize,
        }
    }

    /// Alignment of the value's offset.
    pub fn align(self) -> usize {
        match self {
            Self::String(_) => 2,
            other => other.size(),
        }
    }

    /// The IEC name, `STRING(n)` for strings.
    pub fn name(self) -> String {
        match self {
            Self::String(length) => format!("STRING({length})"),
            other => format!("{other:?}").to_ascii_uppercase(),
        }
    }
}

/// Where a scalar sits in the payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub scalar: Scalar,
    pub offset: usize,
}

/// Where a table sits in the payload. The first `u32` is the number of rows in use, then
/// `rows` rows of `row_size` bytes from `offset + 8`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub name: String,
    pub offset: usize,
    pub rows: usize,
    pub row_size: usize,
    /// Column offsets are relative to the start of a row.
    pub columns: Vec<Field>,
}

impl Table {
    /// Offset of the first byte of a row.
    pub fn row_offset(&self, row: usize) -> usize {
        self.offset + 8 + row * self.row_size
    }
}

/// A signal's place in the payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Scalar(Field),
    Table(Table),
}

impl Item {
    pub fn name(&self) -> &str {
        match self {
            Self::Scalar(field) => &field.name,
            Self::Table(table) => &table.name,
        }
    }
}

/// A validated group with its computed memory layout.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupLayout {
    pub group: Group,
    pub items: Vec<Item>,
    /// Payload bytes, a multiple of 8.
    pub payload_size: usize,
    /// SHA-256 of the group's canonical text. Writers and readers with different ids refuse
    /// to share a region.
    pub id: [u8; 32],
}

impl GroupLayout {
    pub fn item(&self, name: &str) -> Option<&Item> {
        self.items
            .iter()
            .find(|item| item.name().eq_ignore_ascii_case(name))
    }

    pub fn id_hex(&self) -> String {
        self.id.iter().map(|b| format!("{b:02x}")).collect()
    }
}

fn align(offset: usize, to: usize) -> usize {
    offset.div_ceil(to) * to
}

/// IEC identifier: a letter or `_`, then letters, digits or `_`, at most 64 characters.
pub fn valid_identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 64
        && bytes
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// `runtime`, `motion`, `script` or `edge`, optionally followed by `.instance` in lower case.
pub fn valid_owner(owner: &str) -> bool {
    let (process, instance) = match owner.split_once('.') {
        Some((process, instance)) => (process, Some(instance)),
        None => (owner, None),
    };
    OWNER_PROCESSES.contains(&process)
        && instance.is_none_or(|instance| {
            let mut bytes = instance.bytes();
            instance.len() <= 32
                && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
                && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
}

/// Studio's default stale limit: three periods, never shorter than three runtime cycles,
/// at most 24 hours.
pub fn default_stale_ms(period_ms: u64, cycle_ms: u64) -> u64 {
    period_ms
        .saturating_mul(3)
        .max(cycle_ms.saturating_mul(3))
        .min(MAX_PERIOD_MS)
}

fn unique(names: impl IntoIterator<Item = String>, what: &str) -> Result<(), String> {
    let mut seen = HashSet::new();
    for name in names {
        if !valid_identifier(&name) {
            return Err(format!("{what} «{name}» is not a valid identifier"));
        }
        if !seen.insert(name.to_ascii_uppercase()) {
            return Err(format!("{what} «{name}» appears twice"));
        }
    }
    Ok(())
}

impl Group {
    /// Validates the group and computes where each signal lives.
    pub fn compile(&self) -> Result<GroupLayout, String> {
        let context = |error: String| format!("group {}: {error}", self.name);
        if !valid_identifier(&self.name) {
            return Err(format!("group «{}» is not a valid identifier", self.name));
        }
        if !valid_owner(&self.owner) {
            return Err(context(format!("owner «{}» is not allowed", self.owner)));
        }
        if !(1..=MAX_PERIOD_MS).contains(&self.period_ms) {
            return Err(context(format!("period_ms must be 1–{MAX_PERIOD_MS}")));
        }
        if !(self.period_ms..=MAX_PERIOD_MS).contains(&self.stale_ms) {
            return Err(context(format!(
                "stale_ms must be between period_ms and {MAX_PERIOD_MS}"
            )));
        }
        if self.signals.is_empty() || self.signals.len() > MAX_SIGNALS {
            return Err(context(format!("needs 1–{MAX_SIGNALS} signals")));
        }
        unique(self.signals.iter().map(|s| s.name.clone()), "signal").map_err(context)?;
        let mut canonical = format!(
            "procerion-bus/{LAYOUT_FORMAT}\ngroup {}\nowner {}\n",
            self.name, self.owner
        );
        let mut offset = 0;
        let mut items = Vec::new();
        for signal in &self.signals {
            let name = signal.name.clone();
            if signal.kind == "TABLE" {
                if signal.length.is_some() {
                    return Err(context(format!("table {name} has no length")));
                }
                let rows = signal
                    .rows
                    .filter(|rows| (1..=MAX_ROWS).contains(rows))
                    .ok_or_else(|| context(format!("table {name} needs 1–{MAX_ROWS} rows")))?;
                let columns = signal
                    .columns
                    .as_ref()
                    .filter(|c| !c.is_empty() && c.len() <= MAX_COLUMNS)
                    .ok_or_else(|| {
                        context(format!("table {name} needs 1–{MAX_COLUMNS} columns"))
                    })?;
                unique(columns.iter().map(|c| c.name.clone()), "column").map_err(context)?;
                canonical.push_str(&format!("table {name} {rows}\n"));
                let mut row = 0;
                let mut fields = Vec::new();
                for column in columns {
                    let scalar = Scalar::parse(&column.kind, column.length)
                        .map_err(|e| context(format!("{name}.{}: {e}", column.name)))?;
                    row = align(row, scalar.align());
                    fields.push(Field {
                        name: column.name.clone(),
                        scalar,
                        offset: row,
                    });
                    row += scalar.size();
                    canonical.push_str(&format!("column {} {}\n", column.name, scalar.name()));
                }
                let row_size = align(row, 8);
                offset = align(offset, 8);
                items.push(Item::Table(Table {
                    name,
                    offset,
                    rows: rows as usize,
                    row_size,
                    columns: fields,
                }));
                offset += 8 + rows as usize * row_size;
            } else {
                if signal.rows.is_some() || signal.columns.is_some() {
                    return Err(context(format!("{name} is not a table")));
                }
                let scalar = Scalar::parse(&signal.kind, signal.length)
                    .map_err(|e| context(format!("{name}: {e}")))?;
                offset = align(offset, scalar.align());
                items.push(Item::Scalar(Field {
                    name: name.clone(),
                    scalar,
                    offset,
                }));
                offset += scalar.size();
                canonical.push_str(&format!("signal {name} {}\n", scalar.name()));
            }
            if offset > MAX_PAYLOAD {
                return Err(context(format!("larger than {MAX_PAYLOAD} bytes")));
            }
        }
        Ok(GroupLayout {
            group: self.clone(),
            items,
            payload_size: align(offset, 8),
            id: Sha256::digest(canonical.as_bytes()).into(),
        })
    }
}

impl Layout {
    pub fn parse(json: &str) -> Result<Self, String> {
        let layout: Self = serde_json::from_str(json).map_err(|e| e.to_string())?;
        layout.validate()?;
        Ok(layout)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.format != LAYOUT_FORMAT {
            return Err(format!(
                "bus layout format {} is not supported (expected {LAYOUT_FORMAT})",
                self.format
            ));
        }
        if self.groups.len() > MAX_GROUPS {
            return Err(format!("at most {MAX_GROUPS} groups"));
        }
        unique(self.groups.iter().map(|g| g.name.clone()), "group")?;
        for group in &self.groups {
            group.compile()?;
        }
        Ok(())
    }

    /// The compiled layout of one group, by name (case-insensitive, like IEC).
    pub fn group(&self, name: &str) -> Result<GroupLayout, String> {
        self.groups
            .iter()
            .find(|group| group.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| format!("the bus has no group {name}"))?
            .compile()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scalar(name: &str, kind: &str) -> Signal {
        Signal {
            name: name.into(),
            kind: kind.into(),
            length: None,
            rows: None,
            columns: None,
        }
    }

    fn group(signals: Vec<Signal>) -> Group {
        Group {
            name: "Prices".into(),
            owner: "script.prices".into(),
            period_ms: 900_000,
            stale_ms: 2_700_000,
            signals,
        }
    }

    #[test]
    fn offsets_follow_natural_alignment_and_the_payload_is_padded_to_eight() {
        let mut text = scalar("Area", "STRING");
        text.length = Some(5);
        let layout = group(vec![
            scalar("Valid", "BOOL"),
            scalar("Price", "REAL"),
            text,
            scalar("Stamp", "LINT"),
        ])
        .compile()
        .unwrap();
        let offsets: Vec<_> = layout
            .items
            .iter()
            .map(|item| match item {
                Item::Scalar(field) => field.offset,
                Item::Table(table) => table.offset,
            })
            .collect();
        // BOOL at 0, REAL aligned to 4, STRING(5) = 2 + 5 bytes at 8, LINT aligned to 16.
        assert_eq!(offsets, [0, 4, 8, 16]);
        assert_eq!(layout.payload_size, 24);
    }

    #[test]
    fn tables_start_on_eight_with_a_row_count_and_padded_rows() {
        let mut table = scalar("Series", "TABLE");
        table.rows = Some(3);
        table.columns = Some(vec![
            Column {
                name: "FromS".into(),
                kind: "LINT".into(),
                length: None,
            },
            Column {
                name: "Price".into(),
                kind: "REAL".into(),
                length: None,
            },
        ]);
        let layout = group(vec![scalar("Valid", "BOOL"), table])
            .compile()
            .unwrap();
        let Item::Table(table) = &layout.items[1] else {
            panic!()
        };
        assert_eq!((table.offset, table.row_size), (8, 16));
        assert_eq!(table.row_offset(2), 8 + 8 + 32);
        assert_eq!(layout.payload_size, 8 + 8 + 48);
    }

    #[test]
    fn the_id_depends_on_memory_layout_and_owner_but_not_on_timing() {
        let base = group(vec![scalar("Price", "REAL")]);
        let id = base.compile().unwrap().id;
        let mut slower = base.clone();
        slower.stale_ms = 3_600_000;
        assert_eq!(slower.compile().unwrap().id, id);
        let mut other_owner = base.clone();
        other_owner.owner = "script.weather".into();
        assert_ne!(other_owner.compile().unwrap().id, id);
        let mut other_type = base.clone();
        other_type.signals[0].kind = "LREAL".into();
        assert_ne!(other_type.compile().unwrap().id, id);
    }

    #[test]
    fn invalid_groups_are_refused() {
        let ok = group(vec![scalar("Price", "REAL")]);
        ok.compile().unwrap();
        let mut bad = ok.clone();
        bad.owner = "gateway".into();
        assert!(bad.compile().is_err());
        let mut bad = ok.clone();
        bad.stale_ms = bad.period_ms - 1;
        assert!(bad.compile().is_err());
        let mut bad = ok.clone();
        bad.signals.push(scalar("PRICE", "INT"));
        assert!(bad.compile().unwrap_err().contains("twice"));
        let mut bad = ok.clone();
        bad.signals[0].kind = "STRING".into();
        assert!(bad.compile().is_err());
        let mut bad = ok.clone();
        bad.signals[0].length = Some(4);
        assert!(bad.compile().is_err());
        let mut bad = ok;
        bad.signals[0].name = "2Price".into();
        assert!(bad.compile().is_err());
    }

    #[test]
    fn owners_and_default_stale_limits() {
        for owner in ["runtime", "motion", "script.prices", "edge.vpn_1"] {
            assert!(valid_owner(owner), "{owner}");
        }
        for owner in [
            "gateway",
            "script.",
            "script.Prices",
            "runtime.x.y",
            "Runtime",
        ] {
            assert!(!valid_owner(owner), "{owner}");
        }
        assert_eq!(default_stale_ms(900_000, 10), 2_700_000);
        assert_eq!(default_stale_ms(1, 4), 12);
        assert_eq!(default_stale_ms(MAX_PERIOD_MS, 10), MAX_PERIOD_MS);
    }
}
