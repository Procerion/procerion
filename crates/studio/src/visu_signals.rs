use crate::visu_native::{SignalSource, WidgetSignal};
use std::{collections::BTreeMap, io::Read, path::Path};

pub const MAX_SIGNALS: usize = 512;
pub const MAX_PATH_CHARS: usize = 160;
pub const MAX_TEXT_CHARS: usize = 64;
pub const MAX_SERIES: usize = 512;

#[derive(Clone, Debug, PartialEq)]
pub enum Signal {
    Text(String),
    Series(Vec<f64>),
}

pub type Signals = BTreeMap<String, Signal>;

impl Signal {
    pub fn as_widget(&self) -> WidgetSignal<'_> {
        match self {
            Self::Text(value) => WidgetSignal::Text(value),
            Self::Series(values) => WidgetSignal::Series(values),
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        match self {
            Self::Text(value) => value.as_str().into(),
            Self::Series(values) => values.as_slice().into(),
        }
    }
}

pub fn valid_path(path: &str) -> bool {
    !path.trim().is_empty()
        && path.chars().count() <= MAX_PATH_CHARS
        && !path.chars().any(char::is_control)
}

/// Converts one JSON value of a signal snapshot or gateway message into a display signal.
pub fn parse_value(path: &str, value: serde_json::Value) -> Result<Signal, String> {
    Ok(match value {
        serde_json::Value::String(text)
            if text.chars().count() <= MAX_TEXT_CHARS && !text.chars().any(char::is_control) =>
        {
            Signal::Text(text)
        }
        serde_json::Value::Number(number) => Signal::Text(number.to_string()),
        serde_json::Value::Bool(on) => Signal::Text(if on { "On" } else { "Off" }.into()),
        serde_json::Value::Null => Signal::Text("—".into()),
        serde_json::Value::Array(values) if values.len() <= MAX_SERIES => {
            let series = values
                .iter()
                .map(|value| value.as_f64().filter(|number| number.is_finite()))
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| format!("Invalid series for signal {path}."))?;
            Signal::Series(series)
        }
        _ => return Err(format!("Invalid value for signal {path}.")),
    })
}

pub fn parse_signals(values: BTreeMap<String, serde_json::Value>) -> Result<Signals, String> {
    if values.len() > MAX_SIGNALS {
        return Err(format!(
            "Signal snapshot contains more than {MAX_SIGNALS} signals."
        ));
    }
    values
        .into_iter()
        .map(|(path, value)| {
            if !valid_path(&path) {
                return Err("Invalid signal path.".into());
            }
            let signal = parse_value(&path, value)?;
            Ok((path, signal))
        })
        .collect()
}

pub fn read_signals(path: &Path) -> Result<Signals, String> {
    const MAX_BYTES: u64 = 128 * 1024;
    let metadata = std::fs::metadata(path).map_err(|error| error.to_string())?;
    if !metadata.is_file() {
        return Err("Choose a regular signal snapshot file.".into());
    }
    let mut data = Vec::new();
    std::fs::File::open(path)
        .map_err(|error| error.to_string())?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut data)
        .map_err(|error| error.to_string())?;
    if data.len() as u64 > MAX_BYTES {
        return Err("Signal snapshot exceeds 128 KiB.".into());
    }
    parse_signals(serde_json::from_slice(&data).map_err(|error| error.to_string())?)
}

/// A live signal source backed by a map of current values.
pub struct LiveSignals<'a>(pub &'a Signals);

impl SignalSource for LiveSignals<'_> {
    fn signal(&self, binding: &str) -> WidgetSignal<'_> {
        self.0
            .get(binding.trim())
            .map_or(WidgetSignal::Missing, Signal::as_widget)
    }

    fn live(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_values_become_text_or_series_and_invalid_input_is_rejected() {
        let signals = parse_signals(
            serde_json::from_str(r#"{"A":1.5,"B":true,"C":"Run","D":null,"E":[1,2]}"#).unwrap(),
        )
        .unwrap();
        assert_eq!(signals["A"], Signal::Text("1.5".into()));
        assert_eq!(signals["B"], Signal::Text("On".into()));
        assert_eq!(signals["C"], Signal::Text("Run".into()));
        assert_eq!(signals["D"], Signal::Text("—".into()));
        assert_eq!(signals["E"], Signal::Series(vec![1., 2.]));
        assert_eq!(signals["E"].to_json(), serde_json::json!([1., 2.]));
        for invalid in [
            r#"{" ":1}"#,
            r#"{"A":{"x":1}}"#,
            r#"{"A":["x"]}"#,
            r#"{"A":"line\nbreak"}"#,
        ] {
            assert!(parse_signals(serde_json::from_str(invalid).unwrap()).is_err());
        }
        let live = LiveSignals(&signals);
        assert_eq!(live.signal(" C "), WidgetSignal::Text("Run"));
        assert_eq!(live.signal("Z"), WidgetSignal::Missing);
    }
}
