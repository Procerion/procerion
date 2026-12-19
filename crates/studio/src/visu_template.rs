//! Visu designs as templates: `{name}` in a signal path, title or row label is a parameter
//! that each instance of the template fills in, for example `MAININSTANCE.{zone}.TEMP`
//! with `zone = ZONE1` for one climate zone and `zone = ZONE2` for the next.
use crate::visu_design::Design;
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_PARAMETERS: usize = 8;
const MAX_NAME_CHARS: usize = 32;
const MAX_VALUE_CHARS: usize = 64;

fn texts(design: &Design) -> impl Iterator<Item = &str> {
    design.widgets.iter().flat_map(|widget| {
        let preset = &widget.preset;
        [preset.title.as_str(), preset.binding.as_str()]
            .into_iter()
            .chain(
                preset
                    .rows
                    .iter()
                    .flat_map(|row| [row.label.as_str(), row.binding.as_str()]),
            )
    })
}

fn texts_mut(design: &mut Design) -> impl Iterator<Item = &mut String> {
    design.widgets.iter_mut().flat_map(|widget| {
        let preset = &mut widget.preset;
        [&mut preset.title, &mut preset.binding].into_iter().chain(
            preset
                .rows
                .iter_mut()
                .flat_map(|row| [&mut row.label, &mut row.binding]),
        )
    })
}

pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    name.len() <= MAX_NAME_CHARS
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A value must stay inside one signal path: letters, digits, `_`, `.`, `[` and `]`.
pub fn valid_value(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_VALUE_CHARS
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '[' | ']'))
}

/// The `{name}` parameters in one text, in order of appearance.
pub fn parameters_in(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        rest = &rest[start + 1..];
        if let Some(end) = rest.find('}') {
            let name = &rest[..end];
            if valid_name(name) {
                found.push(name);
                rest = &rest[end + 1..];
            }
        }
    }
    found
}

/// Every parameter the design uses.
pub fn parameters(design: &Design) -> BTreeSet<String> {
    texts(design)
        .flat_map(parameters_in)
        .map(str::to_owned)
        .collect()
}

pub fn is_template(design: &Design) -> bool {
    texts(design).any(|text| !parameters_in(text).is_empty())
}

/// Replaces the parameters of one text. Fails on the first parameter without a value.
pub fn fill(text: &str, values: &BTreeMap<String, String>) -> Result<String, String> {
    let mut result = text.to_owned();
    for name in parameters_in(text) {
        let value = values
            .get(name)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| format!("{{{name}}} has no value"))?;
        result = result.replace(&format!("{{{name}}}"), value);
    }
    Ok(result)
}

/// The design of one instance: every parameter replaced by its value.
pub fn instantiate(design: &Design, values: &BTreeMap<String, String>) -> Result<Design, String> {
    let mut missing: BTreeSet<&str> = BTreeSet::new();
    for name in texts(design).flat_map(parameters_in) {
        if values.get(name).is_none_or(|value| value.is_empty()) {
            missing.insert(name);
        }
    }
    if !missing.is_empty() {
        let names: Vec<String> = missing.iter().map(|name| format!("{{{name}}}")).collect();
        return Err(format!("No value for {}", names.join(", ")));
    }
    let mut instance = design.clone();
    for text in texts_mut(&mut instance) {
        *text = fill(text, values)?;
    }
    instance.validate()?;
    Ok(instance)
}

/// A path picked from one instance, written as a template path: every path segment that
/// equals a value of `values` (ignoring case) becomes its `{parameter}`.
pub fn generalize(path: &str, values: &BTreeMap<String, String>) -> String {
    let segments: Vec<&str> = path.split('.').collect();
    let mut result: Vec<String> = segments.iter().map(|s| (*s).to_owned()).collect();
    for (name, value) in values.iter().filter(|(_, value)| valid_value(value)) {
        let parts: Vec<&str> = value.split('.').collect();
        if parts.len() > segments.len() {
            continue;
        }
        for start in 0..=segments.len() - parts.len() {
            let window = &segments[start..start + parts.len()];
            if window
                .iter()
                .zip(&parts)
                .all(|(segment, part)| segment.eq_ignore_ascii_case(part))
                && result[start..start + parts.len()]
                    .iter()
                    .all(|segment| !segment.starts_with('{'))
            {
                result[start] = format!("{{{name}}}");
                for segment in &mut result[start + 1..start + parts.len()] {
                    segment.clear();
                }
            }
        }
    }
    result
        .into_iter()
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>()
        .join(".")
}

/// A proposal for the next instance's value: `ZONE1` → `ZONE2`, `Zone[3]` → `Zone[4]`.
pub fn next_value(value: &str) -> String {
    let digits_end = value
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_ascii_digit())
        .map(|(index, _)| index + 1);
    let Some(end) = digits_end else {
        return value.to_owned();
    };
    let start = value[..end]
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_ascii_digit())
        .last()
        .map_or(end, |(index, _)| index);
    let number: u64 = value[start..end].parse().unwrap_or(0);
    let next = (number + 1).to_string();
    format!(
        "{}{:0>width$}{}",
        &value[..start],
        next,
        &value[end..],
        width = end - start
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visu_design::{Canvas, DataRow, Kind, Preset, Widget};

    fn zone_design() -> Design {
        let mut gauge = Preset::builtin(Kind::Gauge);
        gauge.title = "Temperatur {zone}".into();
        gauge.binding = "MAININSTANCE.{zone}.TEMP".into();
        let mut alarms = Preset::builtin(Kind::AlarmList);
        alarms.rows = vec![DataRow {
            label: "Høy temperatur".into(),
            binding: "MAININSTANCE.{zone}.HIGH".into(),
            ..Default::default()
        }];
        let mut fan = Preset::builtin(Kind::Fan);
        fan.binding = "{ahu}.FAN".into();
        Design {
            widgets: [gauge, alarms, fan]
                .into_iter()
                .enumerate()
                .map(|(index, preset)| Widget::new(preset, index, Canvas::Standard))
                .collect(),
            ..Default::default()
        }
    }

    fn values(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn parameters_are_found_and_filled_in_titles_bindings_and_rows() {
        let design = zone_design();
        assert!(is_template(&design));
        assert_eq!(
            parameters(&design).into_iter().collect::<Vec<_>>(),
            ["ahu", "zone"]
        );
        assert_eq!(parameters_in("{a}.{ b }.{1x}.{c"), ["a"]);
        let instance =
            instantiate(&design, &values(&[("zone", "ZONE2"), ("ahu", "AHU1")])).unwrap();
        assert!(!is_template(&instance));
        assert_eq!(instance.widgets[0].preset.title, "Temperatur ZONE2");
        assert_eq!(
            instance.widgets[0].preset.binding,
            "MAININSTANCE.ZONE2.TEMP"
        );
        assert_eq!(
            instance.widgets[1].preset.rows[0].binding,
            "MAININSTANCE.ZONE2.HIGH"
        );
        assert_eq!(instance.widgets[2].preset.binding, "AHU1.FAN");
        let error = instantiate(&design, &values(&[("zone", "ZONE2")])).unwrap_err();
        assert!(error.contains("{ahu}"), "{error}");
    }

    #[test]
    fn a_picked_path_becomes_a_template_path() {
        let first = values(&[("zone", "Zone1"), ("ahu", "AHU1")]);
        assert_eq!(
            generalize("MAININSTANCE.ZONE1.TEMP", &first),
            "MAININSTANCE.{zone}.TEMP"
        );
        assert_eq!(generalize("AHU1.FAN", &first), "{ahu}.FAN");
        assert_eq!(
            generalize("MAININSTANCE.ZONE10.TEMP", &first),
            "MAININSTANCE.ZONE10.TEMP"
        );
        let dotted = values(&[("zone", "Zones.Z1")]);
        assert_eq!(
            generalize("MAIN.ZONES.Z1.TEMP", &dotted),
            "MAIN.{zone}.TEMP"
        );
    }

    #[test]
    fn values_and_names_are_checked_and_the_next_value_is_proposed() {
        assert!(valid_name("zone") && valid_name("_z2") && !valid_name("2z") && !valid_name("a-b"));
        assert!(
            valid_value("Zone[3]") && valid_value("A.B") && !valid_value("") && !valid_value("a b")
        );
        assert_eq!(next_value("ZONE1"), "ZONE2");
        assert_eq!(next_value("Zone9"), "Zone10");
        assert_eq!(next_value("Zone[3]"), "Zone[4]");
        assert_eq!(next_value("Z07"), "Z08");
        assert_eq!(next_value("AHU"), "AHU");
    }
}
