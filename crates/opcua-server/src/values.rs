//! IEC values as OPC UA values and back.
use opcua::types::{DataTypeId, Variant};
use plc_runtime_client::{IecValue, MAX_STRING_BYTES};

/// The OPC UA data type of an elementary IEC type. TIME is a Duration (milliseconds as a
/// Double), as OPC UA keeps durations.
pub fn data_type(kind: &str) -> Option<DataTypeId> {
    Some(match kind {
        "BOOL" => DataTypeId::Boolean,
        "SINT" => DataTypeId::SByte,
        "INT" => DataTypeId::Int16,
        "DINT" => DataTypeId::Int32,
        "LINT" => DataTypeId::Int64,
        "USINT" | "BYTE" => DataTypeId::Byte,
        "UINT" | "WORD" => DataTypeId::UInt16,
        "UDINT" | "DWORD" => DataTypeId::UInt32,
        "ULINT" | "LWORD" => DataTypeId::UInt64,
        "REAL" => DataTypeId::Float,
        "LREAL" => DataTypeId::Double,
        "TIME" => DataTypeId::Duration,
        "STRING" => DataTypeId::String,
        _ => return None,
    })
}

/// The value as OPC UA carries it.
pub fn variant(value: &IecValue) -> Variant {
    match value {
        IecValue::Bool(v) => Variant::Boolean(*v),
        IecValue::Sint(v) => Variant::SByte(*v),
        IecValue::Int(v) => Variant::Int16(*v),
        IecValue::Dint(v) => Variant::Int32(*v),
        IecValue::Lint(v) => Variant::Int64(*v),
        IecValue::Usint(v) | IecValue::Byte(v) => Variant::Byte(*v),
        IecValue::Uint(v) | IecValue::Word(v) => Variant::UInt16(*v),
        IecValue::Udint(v) | IecValue::Dword(v) => Variant::UInt32(*v),
        IecValue::Ulint(v) | IecValue::Lword(v) => Variant::UInt64(*v),
        IecValue::Real(v) => Variant::Float(*v),
        IecValue::Lreal(v) => Variant::Double(*v),
        IecValue::Time(ns) => Variant::Double(*ns as f64 / 1_000_000.0),
        IecValue::String(text) => Variant::from(text.as_str()),
    }
}

/// A value an OPC UA client writes, as the variable's IEC type. The client sends the data type
/// the variable has; a number of another type is taken when it fits exactly.
pub fn iec(kind: &str, value: &Variant) -> Result<IecValue, String> {
    let integer = || -> Option<i128> {
        Some(match value {
            Variant::SByte(v) => i128::from(*v),
            Variant::Byte(v) => i128::from(*v),
            Variant::Int16(v) => i128::from(*v),
            Variant::UInt16(v) => i128::from(*v),
            Variant::Int32(v) => i128::from(*v),
            Variant::UInt32(v) => i128::from(*v),
            Variant::Int64(v) => i128::from(*v),
            Variant::UInt64(v) => i128::from(*v),
            _ => return None,
        })
    };
    let float = || -> Option<f64> {
        match value {
            Variant::Float(v) => Some(f64::from(*v)),
            Variant::Double(v) => Some(*v),
            _ => integer().map(|n| n as f64),
        }
    };
    let wrong = || format!("{kind} does not take {:?}", value.type_id());
    macro_rules! whole {
        ($variant:ident, $t:ty) => {{
            let n = integer().ok_or_else(wrong)?;
            IecValue::$variant(
                <$t>::try_from(n).map_err(|_| format!("{n} does not fit in {kind}"))?,
            )
        }};
    }
    Ok(match kind {
        "BOOL" => match value {
            Variant::Boolean(v) => IecValue::Bool(*v),
            _ => return Err(wrong()),
        },
        "SINT" => whole!(Sint, i8),
        "INT" => whole!(Int, i16),
        "DINT" => whole!(Dint, i32),
        "LINT" => whole!(Lint, i64),
        "USINT" => whole!(Usint, u8),
        "BYTE" => whole!(Byte, u8),
        "UINT" => whole!(Uint, u16),
        "WORD" => whole!(Word, u16),
        "UDINT" => whole!(Udint, u32),
        "DWORD" => whole!(Dword, u32),
        "ULINT" => whole!(Ulint, u64),
        "LWORD" => whole!(Lword, u64),
        "REAL" => IecValue::Real(float().ok_or_else(wrong)? as f32),
        "LREAL" => IecValue::Lreal(float().ok_or_else(wrong)?),
        "TIME" => {
            let ms = float().ok_or_else(wrong)?;
            let ns = (ms * 1_000_000.0).round();
            if !ns.is_finite() || ns.abs() > i64::MAX as f64 {
                return Err(format!("{ms} ms does not fit in TIME"));
            }
            IecValue::Time(ns as i64)
        }
        "STRING" => match value {
            Variant::String(text) => {
                let text = text.as_ref().to_owned();
                if text.len() > MAX_STRING_BYTES {
                    return Err(format!("A STRING holds at most {MAX_STRING_BYTES} bytes"));
                }
                IecValue::String(text)
            }
            _ => return Err(wrong()),
        },
        _ => return Err(format!("{kind} is not offered over OPC UA")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_go_to_opc_ua_and_back() {
        for (kind, value) in [
            ("BOOL", IecValue::Bool(true)),
            ("SINT", IecValue::Sint(-5)),
            ("INT", IecValue::Int(-300)),
            ("DINT", IecValue::Dint(70_000)),
            ("LINT", IecValue::Lint(-1 << 40)),
            ("BYTE", IecValue::Byte(200)),
            ("WORD", IecValue::Word(60_000)),
            ("UDINT", IecValue::Udint(4_000_000_000)),
            ("ULINT", IecValue::Ulint(1 << 63)),
            ("REAL", IecValue::Real(1.5)),
            ("LREAL", IecValue::Lreal(-2.25)),
            ("TIME", IecValue::Time(1_500_000_000)),
            ("STRING", IecValue::String("Pumpe å".into())),
        ] {
            assert!(data_type(kind).is_some(), "{kind}");
            assert_eq!(iec(kind, &variant(&value)).unwrap(), value, "{kind}");
        }
        assert_eq!(variant(&IecValue::Time(2_000_000)), Variant::Double(2.0));
        // A number of another type, when it fits.
        assert_eq!(iec("INT", &Variant::Int32(12)).unwrap(), IecValue::Int(12));
        assert!(iec("INT", &Variant::Int32(40_000)).is_err());
        assert!(iec("BOOL", &Variant::Int32(1)).is_err());
        assert!(iec(
            "STRING",
            &Variant::from("x".repeat(MAX_STRING_BYTES + 1).as_str())
        )
        .is_err());
        assert!(iec("WSTRING", &Variant::Boolean(true)).is_err());
    }
}
