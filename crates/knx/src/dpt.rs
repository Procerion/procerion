//! Datapoint types: how a group address's bytes become a value. Written as `main.sub`
//! (`1.001`, `9.001`); the main number decides the format, the sub number only matters for
//! 5.001 (percent) and 5.003 (angle).
use crate::cemi::Payload;
use std::fmt;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dpt {
    /// 1.x: one bit (switch, up/down, alarm…).
    Bool,
    /// 2.x: two bits, control and value (0..3).
    Control,
    /// 3.x: four bits, direction (bit 3) and step code (bits 0..2), as 0..15.
    Dimming,
    /// 5.001: 0..100 %.
    Percent,
    /// 5.003: 0..360°.
    Angle,
    /// 5.x: 0..255.
    U8,
    /// 6.x: -128..127.
    I8,
    /// 7.x: 0..65535.
    U16,
    /// 8.x: -32768..32767.
    I16,
    /// 9.x: KNX 2-byte float (temperature, lux, ppm…).
    Float16,
    /// 12.x.
    U32,
    /// 13.x (counters, energy in Wh).
    I32,
    /// 14.x: IEEE 754 single precision (power, current, voltage…).
    Float32,
    /// 16.x: up to 14 characters, zero padded.
    Text14,
    /// 17.001: scene number 0..63.
    Scene,
    /// Bytes as they are, for types not decoded here (time, date, colour…).
    Raw(u8),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    Bytes(Vec<u8>),
}

impl Value {
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Bool(b) => Some(f64::from(u8::from(*b))),
            Value::Int(i) => Some(*i as f64),
            Value::Float(f) => Some(*f),
            _ => None,
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Value::Bool(b) => write!(f, "{b}"),
            Value::Int(i) => write!(f, "{i}"),
            Value::Float(v) => write!(f, "{v}"),
            Value::Text(t) => write!(f, "{t:?}"),
            Value::Bytes(b) => {
                for (i, byte) in b.iter().enumerate() {
                    if i > 0 {
                        f.write_str(" ")?;
                    }
                    write!(f, "{byte:02X}")?;
                }
                Ok(())
            }
        }
    }
}

impl FromStr for Dpt {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let t = text.trim().to_ascii_lowercase();
        let t = t
            .strip_prefix("dpst-")
            .or_else(|| t.strip_prefix("dpt-"))
            .or_else(|| t.strip_prefix("dpt"))
            .unwrap_or(&t);
        let (main, sub) = match t.split_once(['.', '-']) {
            Some((m, s)) => (m, Some(s)),
            None => (t, None),
        };
        let main: u16 = main
            .trim()
            .parse()
            .map_err(|_| format!("unknown datapoint type {text:?}"))?;
        let sub: Option<u16> = match sub {
            Some(s) => Some(
                s.trim()
                    .parse()
                    .map_err(|_| format!("unknown datapoint type {text:?}"))?,
            ),
            None => None,
        };
        Ok(match (main, sub) {
            (1, _) => Dpt::Bool,
            (2, _) => Dpt::Control,
            (3, _) => Dpt::Dimming,
            (5, Some(1)) => Dpt::Percent,
            (5, Some(3)) => Dpt::Angle,
            (5, _) => Dpt::U8,
            (6, _) => Dpt::I8,
            (7, _) => Dpt::U16,
            (8, _) => Dpt::I16,
            (9, _) => Dpt::Float16,
            (10 | 11, _) => Dpt::Raw(3),
            (12, _) => Dpt::U32,
            (13, _) => Dpt::I32,
            (14, _) => Dpt::Float32,
            (16, _) => Dpt::Text14,
            (17, _) => Dpt::Scene,
            (18 | 20, _) => Dpt::U8,
            (232, _) => Dpt::Raw(3),
            _ => return Err(format!("datapoint type {text:?} is not supported")),
        })
    }
}

fn int(value: &Value) -> Result<i64, String> {
    match value {
        Value::Bool(b) => Ok(i64::from(*b)),
        Value::Int(i) => Ok(*i),
        Value::Float(f) if f.is_finite() => Ok(f.round() as i64),
        other => Err(format!("{other} is not a number")),
    }
}

fn float(value: &Value) -> Result<f64, String> {
    value
        .as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| format!("{value} is not a number"))
}

fn ranged(value: &Value, min: i64, max: i64) -> Result<i64, String> {
    let v = int(value)?;
    if (min..=max).contains(&v) {
        Ok(v)
    } else {
        Err(format!("{v} is outside {min}..{max}"))
    }
}

/// KNX 2-byte float: `MEEEEMMM MMMMMMMM`, value = 0.01 · M · 2^E with a 12-bit signed M.
pub fn encode_float16(value: f64) -> Result<[u8; 2], String> {
    if !value.is_finite() || !(-671_088.64..=670_760.96).contains(&value) {
        return Err(format!("{value} is outside the 2-byte float range"));
    }
    let hundredths = value * 100.0;
    let mut exponent = 0;
    let mut mantissa = hundredths.round();
    while !(-2048.0..=2047.0).contains(&mantissa) {
        exponent += 1;
        mantissa = (hundredths / f64::from(1u32 << exponent)).round();
    }
    let m = (mantissa as i32 & 0xFFF) as u16;
    let raw = (m & 0x800) << 4 | (exponent as u16) << 11 | (m & 0x7FF);
    if raw == 0x7FFF {
        // Reserved for "invalid".
        return Err(format!("{value} is outside the 2-byte float range"));
    }
    Ok(raw.to_be_bytes())
}

pub fn decode_float16(bytes: [u8; 2]) -> Result<f64, String> {
    let raw = u16::from_be_bytes(bytes);
    if raw == 0x7FFF {
        return Err("invalid value (0x7FFF)".into());
    }
    let mut mantissa = i32::from(raw & 0x7FF);
    if raw & 0x8000 != 0 {
        mantissa -= 2048;
    }
    let exponent = (raw >> 11) & 15;
    Ok(0.01 * f64::from(mantissa) * f64::from(1u32 << exponent))
}

impl Dpt {
    /// The payload for a write or response.
    pub fn encode(self, value: &Value) -> Result<Payload, String> {
        Ok(match self {
            Dpt::Bool => Payload::Small(ranged(value, 0, 1)? as u8),
            Dpt::Control => Payload::Small(ranged(value, 0, 3)? as u8),
            Dpt::Dimming => Payload::Small(ranged(value, 0, 15)? as u8),
            Dpt::Percent => {
                let pct = float(value)?;
                if !(0.0..=100.0).contains(&pct) {
                    return Err(format!("{pct} is outside 0..100 %"));
                }
                Payload::Bytes(vec![(pct * 255.0 / 100.0).round() as u8])
            }
            Dpt::Angle => {
                let deg = float(value)?;
                if !(0.0..=360.0).contains(&deg) {
                    return Err(format!("{deg} is outside 0..360°"));
                }
                Payload::Bytes(vec![(deg * 255.0 / 360.0).round() as u8])
            }
            Dpt::U8 => Payload::Bytes(vec![ranged(value, 0, 255)? as u8]),
            Dpt::I8 => Payload::Bytes(vec![ranged(value, -128, 127)? as i8 as u8]),
            Dpt::U16 => Payload::Bytes((ranged(value, 0, 65535)? as u16).to_be_bytes().to_vec()),
            Dpt::I16 => Payload::Bytes(
                (ranged(value, -32768, 32767)? as i16)
                    .to_be_bytes()
                    .to_vec(),
            ),
            Dpt::Float16 => Payload::Bytes(encode_float16(float(value)?)?.to_vec()),
            Dpt::U32 => Payload::Bytes(
                (ranged(value, 0, i64::from(u32::MAX))? as u32)
                    .to_be_bytes()
                    .to_vec(),
            ),
            Dpt::I32 => Payload::Bytes(
                (ranged(value, i64::from(i32::MIN), i64::from(i32::MAX))? as i32)
                    .to_be_bytes()
                    .to_vec(),
            ),
            Dpt::Float32 => Payload::Bytes((float(value)? as f32).to_be_bytes().to_vec()),
            Dpt::Text14 => {
                let Value::Text(text) = value else {
                    return Err(format!("{value} is not text"));
                };
                let mut bytes = Vec::with_capacity(14);
                for c in text.chars() {
                    let code = u32::from(c);
                    if code > 255 {
                        return Err(format!("{c:?} cannot be sent as KNX text"));
                    }
                    bytes.push(code as u8);
                }
                if bytes.len() > 14 {
                    return Err("KNX text is at most 14 characters".into());
                }
                bytes.resize(14, 0);
                Payload::Bytes(bytes)
            }
            Dpt::Scene => Payload::Bytes(vec![ranged(value, 0, 63)? as u8]),
            Dpt::Raw(n) => match value {
                Value::Bytes(b) if b.len() == usize::from(n) => Payload::Bytes(b.clone()),
                other => return Err(format!("{other} is not {n} bytes")),
            },
        })
    }

    /// The value of a write or response.
    pub fn decode(self, payload: &Payload) -> Result<Value, String> {
        let bytes = payload.bytes();
        let need = |n: usize| -> Result<&[u8], String> {
            bytes
                .get(..n)
                .filter(|_| bytes.len() == n)
                .ok_or_else(|| format!("{} bytes, expected {n}", bytes.len()))
        };
        Ok(match self {
            Dpt::Bool => Value::Bool(need(1)?[0] & 1 != 0),
            Dpt::Control => Value::Int(i64::from(need(1)?[0] & 3)),
            Dpt::Dimming => Value::Int(i64::from(need(1)?[0] & 15)),
            Dpt::Percent => Value::Float(f64::from(need(1)?[0]) * 100.0 / 255.0),
            Dpt::Angle => Value::Float(f64::from(need(1)?[0]) * 360.0 / 255.0),
            Dpt::U8 => Value::Int(i64::from(need(1)?[0])),
            Dpt::I8 => Value::Int(i64::from(need(1)?[0] as i8)),
            Dpt::U16 => Value::Int(i64::from(u16::from_be_bytes(need(2)?.try_into().unwrap()))),
            Dpt::I16 => Value::Int(i64::from(i16::from_be_bytes(need(2)?.try_into().unwrap()))),
            Dpt::Float16 => Value::Float(decode_float16(need(2)?.try_into().unwrap())?),
            Dpt::U32 => Value::Int(i64::from(u32::from_be_bytes(need(4)?.try_into().unwrap()))),
            Dpt::I32 => Value::Int(i64::from(i32::from_be_bytes(need(4)?.try_into().unwrap()))),
            Dpt::Float32 => {
                Value::Float(f64::from(f32::from_be_bytes(need(4)?.try_into().unwrap())))
            }
            Dpt::Text14 => Value::Text(
                need(14)?
                    .iter()
                    .take_while(|b| **b != 0)
                    .map(|b| char::from(*b))
                    .collect(),
            ),
            Dpt::Scene => Value::Int(i64::from(need(1)?[0] & 63)),
            Dpt::Raw(n) => Value::Bytes(need(usize::from(n))?.to_vec()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dpt(text: &str) -> Dpt {
        text.parse().unwrap()
    }

    #[test]
    fn datapoint_types_parse_from_ets_notation() {
        assert_eq!(dpt("1.001"), Dpt::Bool);
        assert_eq!(dpt("DPST-9-1"), Dpt::Float16);
        assert_eq!(dpt("dpt14"), Dpt::Float32);
        assert_eq!(dpt("5.001"), Dpt::Percent);
        assert_eq!(dpt("5.010"), Dpt::U8);
        assert!("4.001".parse::<Dpt>().is_err());
        assert!("x".parse::<Dpt>().is_err());
    }

    #[test]
    fn the_two_byte_float_matches_the_specification() {
        assert_eq!(encode_float16(21.0).unwrap(), [0x0C, 0x1A]);
        assert_eq!(encode_float16(-30.0).unwrap(), [0x8A, 0x24]);
        assert_eq!(encode_float16(0.0).unwrap(), [0x00, 0x00]);
        assert_eq!(encode_float16(-0.01).unwrap(), [0x87, 0xFF]);
        assert_eq!(encode_float16(670_433.28).unwrap(), [0x7F, 0xFE]);
        assert!(encode_float16(670_760.96).is_err());
        assert_eq!(encode_float16(-671_088.64).unwrap(), [0xF8, 0x00]);
        assert!(encode_float16(1e7).is_err());
        assert_eq!(decode_float16([0x0C, 0x1A]).unwrap(), 21.0);
        assert_eq!(decode_float16([0x8A, 0x24]).unwrap(), -30.0);
        assert!(decode_float16([0x7F, 0xFF]).is_err());
        for v in [0.5, 21.37, -12.5, 1234.0, 25_000.0] {
            let back = decode_float16(encode_float16(v).unwrap()).unwrap();
            assert!((back - v).abs() <= v.abs() * 0.001 + 0.01, "{v} -> {back}");
        }
    }

    #[test]
    fn values_round_trip_through_their_payloads() {
        let cases = [
            ("1.001", Value::Bool(true), Payload::Small(1)),
            ("3.007", Value::Int(9), Payload::Small(9)),
            ("5.001", Value::Float(100.0), Payload::Bytes(vec![255])),
            ("6.001", Value::Int(-5), Payload::Bytes(vec![0xFB])),
            ("7.001", Value::Int(1000), Payload::Bytes(vec![0x03, 0xE8])),
            ("8.001", Value::Int(-2), Payload::Bytes(vec![0xFF, 0xFE])),
            ("13.010", Value::Int(-1), Payload::Bytes(vec![0xFF; 4])),
            (
                "14.056",
                Value::Float(1.5),
                Payload::Bytes(vec![0x3F, 0xC0, 0, 0]),
            ),
            ("17.001", Value::Int(12), Payload::Bytes(vec![12])),
        ];
        for (name, value, payload) in cases {
            let d = dpt(name);
            assert_eq!(d.encode(&value).unwrap(), payload, "{name}");
            assert_eq!(d.decode(&payload).unwrap(), value, "{name}");
        }
        let text = dpt("16.001").encode(&Value::Text("Hei".into())).unwrap();
        assert_eq!(text.bytes().len(), 14);
        assert_eq!(
            dpt("16.001").decode(&text).unwrap(),
            Value::Text("Hei".into())
        );
        assert!(dpt("1.001").encode(&Value::Int(2)).is_err());
        assert!(dpt("5.001").encode(&Value::Float(101.0)).is_err());
        assert!(dpt("9.001").decode(&Payload::Small(1)).is_err());
        assert!(dpt("16.000")
            .encode(&Value::Text("fifteen chars!!".into()))
            .is_err());
    }
}
