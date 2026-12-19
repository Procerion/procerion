//! Typed access to a group's payload. All numbers are little-endian.
use crate::layout::{GroupLayout, Item, Scalar};

/// One IEC value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    /// SINT, INT, DINT, LINT.
    Int(i64),
    /// USINT, UINT, UDINT, ULINT, BYTE, WORD, DWORD, LWORD.
    UInt(u64),
    /// REAL (stored as `f32`) and LREAL.
    Real(f64),
    /// TIME in nanoseconds, as in the plugin API.
    Time(i64),
    Text(String),
}

fn signed_range(scalar: Scalar) -> Option<(i64, i64)> {
    Some(match scalar {
        Scalar::Sint => (i8::MIN.into(), i8::MAX.into()),
        Scalar::Int => (i16::MIN.into(), i16::MAX.into()),
        Scalar::Dint => (i32::MIN.into(), i32::MAX.into()),
        Scalar::Lint => (i64::MIN, i64::MAX),
        _ => return None,
    })
}

fn unsigned_max(scalar: Scalar) -> Option<u64> {
    Some(match scalar {
        Scalar::Usint | Scalar::Byte => u8::MAX.into(),
        Scalar::Uint | Scalar::Word => u16::MAX.into(),
        Scalar::Udint | Scalar::Dword => u32::MAX.into(),
        Scalar::Ulint | Scalar::Lword => u64::MAX,
        _ => return None,
    })
}

/// Writes `value` as `scalar` at the start of `out`, which is exactly `scalar.size()` bytes.
pub fn encode(scalar: Scalar, value: &Value, out: &mut [u8]) -> Result<(), String> {
    let mismatch = || format!("{} cannot hold {value:?}", scalar.name());
    match (scalar, value) {
        (Scalar::Bool, Value::Bool(b)) => out[0] = u8::from(*b),
        (Scalar::Real, Value::Real(r)) => out.copy_from_slice(&(*r as f32).to_le_bytes()),
        (Scalar::Lreal, Value::Real(r)) => out.copy_from_slice(&r.to_le_bytes()),
        (Scalar::Time, Value::Time(ns)) => out.copy_from_slice(&ns.to_le_bytes()),
        (Scalar::String(length), Value::Text(text)) => {
            if text.len() > length as usize {
                return Err(format!(
                    "text of {} bytes does not fit in {}",
                    text.len(),
                    scalar.name()
                ));
            }
            out.fill(0);
            out[..2].copy_from_slice(&(text.len() as u16).to_le_bytes());
            out[2..2 + text.len()].copy_from_slice(text.as_bytes());
        }
        (_, Value::Int(i)) => {
            let (min, max) = signed_range(scalar).ok_or_else(mismatch)?;
            if !(min..=max).contains(i) {
                return Err(format!("{i} is outside {}", scalar.name()));
            }
            out.copy_from_slice(&i.to_le_bytes()[..out.len()]);
        }
        (_, Value::UInt(u)) => {
            let max = unsigned_max(scalar).ok_or_else(mismatch)?;
            if *u > max {
                return Err(format!("{u} is outside {}", scalar.name()));
            }
            out.copy_from_slice(&u.to_le_bytes()[..out.len()]);
        }
        _ => return Err(mismatch()),
    }
    Ok(())
}

/// Reads a `scalar` from `bytes`, which is exactly `scalar.size()` bytes. Text that is not
/// valid UTF-8 or longer than its maximum is returned as an error.
pub fn decode(scalar: Scalar, bytes: &[u8]) -> Result<Value, String> {
    let mut wide = [0u8; 8];
    let take = bytes.len().min(8);
    wide[..take].copy_from_slice(&bytes[..take]);
    Ok(match scalar {
        Scalar::Bool => Value::Bool(bytes[0] != 0),
        Scalar::Real => Value::Real(f32::from_le_bytes(bytes.try_into().unwrap()).into()),
        Scalar::Lreal => Value::Real(f64::from_le_bytes(wide)),
        Scalar::Time => Value::Time(i64::from_le_bytes(wide)),
        Scalar::Sint => Value::Int(i8::from_le_bytes([bytes[0]]).into()),
        Scalar::Int => Value::Int(i16::from_le_bytes(bytes.try_into().unwrap()).into()),
        Scalar::Dint => Value::Int(i32::from_le_bytes(bytes.try_into().unwrap()).into()),
        Scalar::Lint => Value::Int(i64::from_le_bytes(wide)),
        Scalar::String(length) => {
            let used = u16::from_le_bytes([bytes[0], bytes[1]]) as usize;
            if used > length as usize {
                return Err(format!("text length {used} exceeds {}", scalar.name()));
            }
            Value::Text(
                std::str::from_utf8(&bytes[2..2 + used])
                    .map_err(|_| "text is not valid UTF-8".to_owned())?
                    .to_owned(),
            )
        }
        _ => Value::UInt(u64::from_le_bytes(wide)),
    })
}

/// Reads and writes signals in a payload buffer by name.
pub struct Payload<'a> {
    pub layout: &'a GroupLayout,
    pub bytes: &'a [u8],
}

impl Payload<'_> {
    pub fn get(&self, name: &str) -> Result<Value, String> {
        match self.layout.item(name) {
            Some(Item::Scalar(field)) => decode(
                field.scalar,
                &self.bytes[field.offset..field.offset + field.scalar.size()],
            ),
            Some(Item::Table(_)) => Err(format!("{name} is a table")),
            None => Err(format!("no signal {name}")),
        }
    }

    /// The rows in use, each with one value per column.
    pub fn table(&self, name: &str) -> Result<Vec<Vec<Value>>, String> {
        let Some(Item::Table(table)) = self.layout.item(name) else {
            return Err(format!("no table {name}"));
        };
        let used = u32::from_le_bytes(
            self.bytes[table.offset..table.offset + 4]
                .try_into()
                .unwrap(),
        ) as usize;
        if used > table.rows {
            return Err(format!("table {name} claims {used} of {} rows", table.rows));
        }
        (0..used)
            .map(|row| {
                let start = table.row_offset(row);
                table
                    .columns
                    .iter()
                    .map(|column| {
                        let at = start + column.offset;
                        decode(column.scalar, &self.bytes[at..at + column.scalar.size()])
                    })
                    .collect()
            })
            .collect()
    }
}

/// Mutable access used while publishing.
pub struct PayloadMut<'a> {
    pub layout: &'a GroupLayout,
    pub bytes: &'a mut [u8],
}

impl PayloadMut<'_> {
    pub fn set(&mut self, name: &str, value: Value) -> Result<(), String> {
        match self.layout.item(name) {
            Some(Item::Scalar(field)) => encode(
                field.scalar,
                &value,
                &mut self.bytes[field.offset..field.offset + field.scalar.size()],
            )
            .map_err(|e| format!("{name}: {e}")),
            Some(Item::Table(_)) => Err(format!("{name} is a table")),
            None => Err(format!("no signal {name}")),
        }
    }

    /// Replaces a table's rows. Unused rows are zeroed. Nothing changes on error.
    pub fn set_table(&mut self, name: &str, rows: &[Vec<Value>]) -> Result<(), String> {
        let Some(Item::Table(table)) = self.layout.item(name) else {
            return Err(format!("no table {name}"));
        };
        if rows.len() > table.rows {
            return Err(format!("table {name} holds {} rows", table.rows));
        }
        let mut block = vec![0u8; 8 + table.rows * table.row_size];
        block[..4].copy_from_slice(&(rows.len() as u32).to_le_bytes());
        for (index, row) in rows.iter().enumerate() {
            if row.len() != table.columns.len() {
                return Err(format!(
                    "{name} row {index} has {} values for {} columns",
                    row.len(),
                    table.columns.len()
                ));
            }
            let start = 8 + index * table.row_size;
            for (column, value) in table.columns.iter().zip(row) {
                let at = start + column.offset;
                encode(
                    column.scalar,
                    value,
                    &mut block[at..at + column.scalar.size()],
                )
                .map_err(|e| format!("{name}[{index}].{}: {e}", column.name))?;
            }
        }
        self.bytes[table.offset..table.offset + block.len()].copy_from_slice(&block);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(scalar: Scalar, value: Value) -> Value {
        let mut bytes = vec![0; scalar.size()];
        encode(scalar, &value, &mut bytes).unwrap();
        decode(scalar, &bytes).unwrap()
    }

    #[test]
    fn values_round_trip_at_their_limits() {
        assert_eq!(round(Scalar::Sint, Value::Int(-128)), Value::Int(-128));
        assert_eq!(
            round(Scalar::Dint, Value::Int(i32::MIN.into())),
            Value::Int(i32::MIN.into())
        );
        assert_eq!(
            round(Scalar::Lint, Value::Int(i64::MIN)),
            Value::Int(i64::MIN)
        );
        assert_eq!(
            round(Scalar::Lword, Value::UInt(u64::MAX)),
            Value::UInt(u64::MAX)
        );
        assert_eq!(round(Scalar::Real, Value::Real(-1.5)), Value::Real(-1.5));
        assert_eq!(round(Scalar::Time, Value::Time(-7)), Value::Time(-7));
        assert_eq!(round(Scalar::Bool, Value::Bool(true)), Value::Bool(true));
        assert_eq!(
            round(Scalar::String(8), Value::Text("NO1 øst".into())),
            Value::Text("NO1 øst".into())
        );
    }

    #[test]
    fn out_of_range_and_wrong_kinds_are_refused() {
        let mut two = [0; 2];
        assert!(encode(Scalar::Int, &Value::Int(40_000), &mut two).is_err());
        assert!(encode(Scalar::Int, &Value::UInt(1), &mut two).is_err());
        assert!(encode(Scalar::Uint, &Value::UInt(65_536), &mut two).is_err());
        let mut four = [0; 4];
        assert!(encode(Scalar::Real, &Value::Int(1), &mut four).is_err());
        let mut text = [0; 5];
        assert!(encode(Scalar::String(3), &Value::Text("abcd".into()), &mut text).is_err());
        assert!(decode(Scalar::String(3), &[9, 0, 0, 0, 0]).is_err());
    }

    #[test]
    fn encoding_is_little_endian() {
        let mut bytes = [0; 4];
        encode(Scalar::Dint, &Value::Int(0x0102_0304), &mut bytes).unwrap();
        assert_eq!(bytes, [4, 3, 2, 1]);
        let mut text = [0xff; 6];
        encode(Scalar::String(4), &Value::Text("ab".into()), &mut text).unwrap();
        assert_eq!(text, [2, 0, b'a', b'b', 0, 0]);
    }
}
