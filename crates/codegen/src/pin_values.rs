//! Values written straight on FBD pins: a constant or a declared variable on an unwired input,
//! and a declared variable an output is copied to. Each value is checked against the pin's
//! exact type, so the generated ST never needs an implicit conversion.
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0 (moved from Studio in Studio 0.999.260)
use crate::fbd_types::SignalType;
use std::collections::BTreeMap;

pub const MAX_LENGTH: usize = 128;

/// What a pin text means.
#[derive(Debug, PartialEq)]
pub enum Value {
    Literal(String),
    Variable(String),
}

/// Classify and check a pin text for a pin of type `kind`. Literals are normalized (TIME
/// becomes `T#<ms>ms`, REAL keeps a decimal point); a variable name is returned as written.
pub fn parse(kind: SignalType, text: &str) -> Result<Value, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(procerion_i18n::tr("Tom pinneverdi.").into());
    }
    if text.len() > MAX_LENGTH {
        return Err(procerion_i18n::tr("Pinneverdien er for lang.").into());
    }
    let upper = text.to_ascii_uppercase();
    if let Some(literal) = typed_literal(kind, &upper)? {
        return Ok(Value::Literal(literal));
    }
    let first = text.chars().next().unwrap_or(' ');
    if first.is_ascii_alphabetic() || first == '_' {
        // A member of a structure is named with its variable: `Power.ThdU`.
        for part in text.split('.') {
            crate::check_name(part)?;
        }
        return Ok(Value::Variable(text.into()));
    }
    literal(kind, text).map(Value::Literal)
}

/// TRUE/FALSE and TIME literals, which start with letters.
fn typed_literal(kind: SignalType, upper: &str) -> Result<Option<String>, String> {
    if upper == "TRUE" || upper == "FALSE" {
        return if kind == SignalType::Bool {
            Ok(Some(upper.into()))
        } else {
            Err(procerion_i18n::format("{} er ikke en {}-verdi.", &[upper, kind.name()]))
        };
    }
    if let Some(duration) = upper.strip_prefix("TIME#").or_else(|| upper.strip_prefix("T#")) {
        if kind != SignalType::Time {
            return Err(procerion_i18n::format("{} er ikke en {}-verdi.", &[upper, kind.name()]));
        }
        return time_ms(duration).map(|ms| Some(format!("T#{ms}ms")));
    }
    Ok(None)
}

/// A numeric literal for `kind`.
fn literal(kind: SignalType, text: &str) -> Result<String, String> {
    let wrong = || procerion_i18n::format("{} er ikke en {}-verdi.", &[text, kind.name()]);
    match kind {
        SignalType::Bool => match text {
            "1" => Ok("TRUE".into()),
            "0" => Ok("FALSE".into()),
            _ => Err(wrong()),
        },
        SignalType::Int => integer(text)
            .and_then(|value| i16::try_from(value).ok())
            .map(|value| value.to_string())
            .ok_or_else(|| procerion_i18n::tr("INT må være et heltall fra -32768 til 32767.").into()),
        SignalType::Dint => integer(text)
            .and_then(|value| i32::try_from(value).ok())
            .map(|value| value.to_string())
            .ok_or_else(|| {
                procerion_i18n::tr("DINT må være et heltall fra -2147483648 til 2147483647.").into()
            }),
        SignalType::Time => text
            .parse::<u32>()
            .ok()
            .filter(|ms| *ms <= 86_400_000)
            .map(|ms| format!("T#{ms}ms"))
            .ok_or_else(|| {
                procerion_i18n::tr("TIME skrives som T#3s, T#1m30s eller hele millisekunder.").into()
            }),
        SignalType::Real => real(text),
    }
}

/// A decimal or `16#`/`8#`/`2#` integer, with optional sign and `_` separators.
fn integer(text: &str) -> Option<i64> {
    let text = text.replace('_', "");
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(&text)),
    };
    let (radix, digits) = match digits.split_once('#') {
        Some(("16", rest)) => (16, rest),
        Some(("8", rest)) => (8, rest),
        Some(("2", rest)) => (2, rest),
        Some(_) => return None,
        None => (10, digits),
    };
    if digits.is_empty() || (radix != 10 && negative) {
        return None;
    }
    let value = i64::from_str_radix(digits, radix).ok()?;
    Some(if negative { -value } else { value })
}

/// A finite 32-bit REAL, printed so the compiler always sees a REAL literal.
pub fn real(text: &str) -> Result<String, String> {
    let error = || {
        procerion_i18n::tr("REAL krever et desimaltall med punktum, eventuelt med eksponent.")
            .to_string()
    };
    if !text
        .chars()
        .all(|ch| ch.is_ascii_digit() || matches!(ch, '.' | '-' | '+' | 'e' | 'E'))
    {
        return Err(error());
    }
    let value = text.parse::<f64>().map_err(|_| error())?;
    let single = value as f32;
    let significand = text.split(['e', 'E']).next().unwrap_or(text);
    let underflow = value == 0. && significand.chars().any(|ch| matches!(ch, '1'..='9'));
    if underflow || !value.is_finite() || !single.is_finite() || (value != 0. && single == 0.) {
        return Err(procerion_i18n::tr("REAL-konstanten er utenfor det endelige 32-bitsområdet.").into());
    }
    Ok(format!("{single:?}"))
}

/// IEC duration after `T#`: units d, h, m, s and ms, each a whole number, at most one day.
fn time_ms(duration: &str) -> Result<u32, String> {
    let error = || {
        procerion_i18n::tr("TIME skrives som T#3s, T#1m30s eller hele millisekunder.").to_string()
    };
    let text = duration.replace('_', "");
    if text.is_empty() || text.starts_with('-') {
        return Err(error());
    }
    let mut total: u64 = 0;
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        if digits == 0 || digits > 9 {
            return Err(error());
        }
        let amount: u64 = rest[..digits].parse().map_err(|_| error())?;
        rest = &rest[digits..];
        let (factor, length) = if rest.starts_with("MS") {
            (1, 2)
        } else if rest.starts_with('D') {
            (86_400_000, 1)
        } else if rest.starts_with('H') {
            (3_600_000, 1)
        } else if rest.starts_with('M') {
            (60_000, 1)
        } else if rest.starts_with('S') {
            (1_000, 1)
        } else {
            return Err(error());
        };
        rest = &rest[length..];
        total += amount * factor;
        if total > 86_400_000 {
            return Err(error());
        }
    }
    Ok(total as u32)
}

/// The ST expression for an input pin text: the literal, or the declared variable of exactly
/// the pin's type.
pub fn input(
    kind: SignalType,
    text: &str,
    variables: &BTreeMap<String, String>,
) -> Result<String, String> {
    match parse(kind, text)? {
        Value::Literal(literal) => Ok(literal),
        Value::Variable(name) => variable(kind, &name, variables),
    }
}

/// An output pin target: a declared variable of exactly the pin's type.
pub fn output(
    kind: SignalType,
    text: &str,
    variables: &BTreeMap<String, String>,
) -> Result<String, String> {
    match parse(kind, text)? {
        Value::Variable(name) => variable(kind, &name, variables),
        Value::Literal(_) => Err(procerion_i18n::tr("En utgang kan bare skrive til en variabel.").into()),
    }
}

fn variable(
    kind: SignalType,
    name: &str,
    variables: &BTreeMap<String, String>,
) -> Result<String, String> {
    match variables.iter().find(|(declared, _)| declared.eq_ignore_ascii_case(name)) {
        Some((_, declared)) if SignalType::parse(declared) == Some(kind) => Ok(name.into()),
        Some((_, declared)) => Err(procerion_i18n::format(
            "'{}' er {}, pinnen krever {}.",
            &[name, declared, kind.name()],
        )),
        None => Err(procerion_i18n::format(
            "'{}' er ikke deklarert. Deklarer den som {} i VAR eller VAR_EXTERNAL.",
            &[name, kind.name()],
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn declared() -> BTreeMap<String, String> {
        [("Start", "BOOL"), ("Setpoint", "REAL"), ("Count", "INT")]
            .into_iter()
            .map(|(name, kind)| (name.to_string(), kind.to_string()))
            .collect()
    }
    #[test]
    fn literals_follow_the_pin_type() {
        use SignalType::*;
        for (kind, text, expected) in [
            (Bool, "true", "TRUE"),
            (Bool, "1", "TRUE"),
            (Bool, "0", "FALSE"),
            (Int, "1", "1"),
            (Int, "-32768", "-32768"),
            (Int, "16#7F", "127"),
            (Dint, "2_000_000", "2000000"),
            (Real, "3", "3.0"),
            (Real, "-1.5e3", "-1500.0"),
            (Time, "T#3S", "T#3000ms"),
            (Time, "t#1m30s", "T#90000ms"),
            (Time, "TIME#1h", "T#3600000ms"),
            (Time, "T#250ms", "T#250ms"),
            (Time, "1500", "T#1500ms"),
        ] {
            assert_eq!(parse(kind, text), Ok(Value::Literal(expected.into())), "{text}");
        }
        for (kind, text) in [
            (Int, "TRUE"),
            (Bool, "2"),
            (Int, "32768"),
            (Int, "1.5"),
            (Real, "1,5"),
            (Real, "1e40"),
            (Time, "T#2d"),
            (Time, "T#1x"),
            (Time, "T#-1s"),
            (Real, "T#1s"),
            (Int, "1; END_PROGRAM"),
            (Int, "-16#10"),
        ] {
            assert!(parse(kind, text).is_err(), "{text}");
        }
    }
    #[test]
    fn variables_must_be_declared_with_the_pin_type() {
        let variables = declared();
        assert_eq!(input(SignalType::Bool, " start ", &variables).unwrap(), "start");
        assert_eq!(input(SignalType::Real, "Setpoint", &variables).unwrap(), "Setpoint");
        assert!(input(SignalType::Int, "Setpoint", &variables).unwrap_err().contains("REAL"));
        assert!(input(SignalType::Bool, "Missing", &variables).is_err());
        assert!(input(SignalType::Bool, "a.b", &variables).is_err());
        assert_eq!(output(SignalType::Int, "Count", &variables).unwrap(), "Count");
        assert!(output(SignalType::Int, "5", &variables).is_err());
    }
}
