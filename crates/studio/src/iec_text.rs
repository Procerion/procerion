//! Values typed by a person (Watch, HMI commands) read as IEC 61131-3 values: TRUE/FALSE or
//! 1/0, decimal or 16#/8#/2# integers with _ separators, decimals, and T#1.5s / 1500 ms.
use plc_runtime_client::IecValue;
use serde_json::{json, Value};

/// Reads what the user typed as a value of `kind`, with IEC literal prefixes. A STRING is
/// taken as typed, or as an IEC literal in single quotes with $ escapes ('It$'s', $N, $T, $$).
pub fn parse(kind: &str, input: &str) -> Result<IecValue, String> {
    if kind == "STRING" {
        return IecValue::from_json(kind, &Value::String(string_literal(input)?));
    }
    let text = input.trim().replace('_', "");
    let invalid = || procerion_i18n::format("Ugyldig {}-verdi: {}", &[kind, input.trim()]);
    let value = match kind {
        "BOOL" => match text.to_ascii_uppercase().as_str() {
            "TRUE" | "1" => Value::Bool(true),
            "FALSE" | "0" => Value::Bool(false),
            _ => return Err(invalid()),
        },
        "REAL" | "LREAL" => {
            // 17,9 is 17.9: the decimal comma used in many countries.
            let number: f64 = text.replace(',', ".").parse().map_err(|_| invalid())?;
            if !number.is_finite() {
                return Err(invalid());
            }
            json!(number)
        }
        "TIME" => {
            let lower = text.to_ascii_lowercase();
            let body = lower
                .strip_prefix("time#")
                .or_else(|| lower.strip_prefix("t#"))
                .unwrap_or(&lower);
            let (number, scale) = [("ms", 1e6), ("us", 1e3), ("ns", 1.0), ("s", 1e9)]
                .iter()
                .find_map(|(unit, scale)| body.strip_suffix(unit).map(|n| (n, *scale)))
                .unwrap_or((body, 1e6));
            // T#1h30m, T#90m, 2m30s: with minutes and hours too, as Visu reads a time.
            let nanos = match number.trim().parse::<f64>() {
                Ok(number) => number * scale,
                Err(_) => crate::visu_design::parse_time_ms(&text).ok_or_else(invalid)? as f64 * 1e6,
            };
            if !nanos.is_finite() || nanos.abs() > i64::MAX as f64 || nanos.fract() != 0.0 {
                return Err(invalid());
            }
            Value::String((nanos as i64).to_string())
        }
        _ => {
            let (negative, digits) = match text.strip_prefix('-') {
                Some(rest) => (true, rest),
                None => (false, text.as_str()),
            };
            let (radix, digits) = match digits.split_once('#') {
                Some(("16", d)) => (16, d),
                Some(("8", d)) => (8, d),
                Some(("2", d)) => (2, d),
                Some(("10", d)) => (10, d),
                Some(_) => return Err(invalid()),
                None => (10, digits),
            };
            let magnitude = i128::from_str_radix(digits, radix).map_err(|_| invalid())?;
            let number = if negative { -magnitude } else { magnitude };
            if matches!(kind, "LINT" | "ULINT" | "LWORD") {
                Value::String(number.to_string())
            } else {
                serde_json::Number::from_i128(number)
                    .map(Value::Number)
                    .ok_or_else(invalid)?
            }
        }
    };
    IecValue::from_json(kind, &value).map_err(|_| invalid())
}

/// The text of a STRING the user typed: a quoted IEC literal is unescaped, anything else is
/// taken as it is.
fn string_literal(input: &str) -> Result<String, String> {
    let quoted = input.trim();
    let body = match quoted.strip_prefix('\'').and_then(|rest| rest.strip_suffix('\'')) {
        Some(body) if quoted.len() >= 2 => body,
        _ => return Ok(input.to_owned()),
    };
    let bad = || procerion_i18n::tr("Ugyldig $-tegn i STRING-verdien").to_string();
    let mut text = String::new();
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        if c != '$' {
            text.push(c);
            continue;
        }
        match chars.next() {
            Some('$') => text.push('$'),
            Some('\'') => text.push('\''),
            Some('N' | 'n' | 'L' | 'l') => text.push('\n'),
            Some('R' | 'r') => text.push('\r'),
            Some('T' | 't') => text.push('\t'),
            Some('P' | 'p') => text.push('\u{c}'),
            Some(high) => {
                let low = chars.next().ok_or_else(bad)?;
                let code = u8::from_str_radix(&format!("{high}{low}"), 16).map_err(|_| bad())?;
                text.push(code as char);
            }
            None => return Err(bad()),
        }
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_are_taken_as_typed_or_as_iec_literals() {
        let text = |input: &str| match parse("STRING", input).unwrap() {
            IecValue::String(text) => text,
            other => panic!("{other:?}"),
        };
        assert_eq!(text("Pumpe 1 i drift"), "Pumpe 1 i drift");
        assert_eq!(text("  med mellomrom "), "  med mellomrom ", "typed text is kept");
        assert_eq!(text("'It$'s 5 $$'"), "It's 5 $");
        assert_eq!(text("'linje1$Nlinje2$T$41'"), "linje1\nlinje2\tA");
        assert_eq!(text("''"), "");
        assert_eq!(text("'"), "'", "a lone quote is text");
        assert!(parse("STRING", "'bad $'").is_err());
        assert!(parse("STRING", &"x".repeat(127)).is_err(), "longer than the runtime carries");
        assert_eq!(text("ÆØÅ æøå"), "ÆØÅ æøå");
    }

    #[test]
    fn a_time_may_have_hours_and_minutes() {
        let ms = |input: &str| match parse("TIME", input).unwrap() {
            IecValue::Time(ns) => ns / 1_000_000,
            other => panic!("{other:?}"),
        };
        assert_eq!(ms("T#1.5s"), 1500);
        assert_eq!(ms("1500"), 1500, "a plain number is milliseconds");
        assert_eq!(ms("T#60m"), 3_600_000);
        assert_eq!(ms("T#1h30m"), 5_400_000);
        assert_eq!(ms("t#1m30s"), 90_000);
        assert!(parse("TIME", "T#5x").is_err());
    }
}
