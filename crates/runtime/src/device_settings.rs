// SPDX-License-Identifier: MIT OR Apache-2.0
//! The settings of a device that is not programmed as a PLC (Studio 0.999.363): a protection
//! relay, a drive, a meter. An extension ([`crate::engineering`]) reads and writes the maker's
//! file and says what each setting means and allows; Studio keeps the settings in the project,
//! shows and edits them, and compares versions. The extension's knowledge is stored with the
//! values, so a project opens and reads the same without the extension.
//!
//! A setting is named by its path, `<section>/<setting>`, everywhere: in proposals, problems
//! and links from other programs. Paths must stay the same from one import to the next.
use procerion_i18n::{format, tr};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_SECTIONS: usize = 512;
pub const MAX_SETTINGS: usize = 20_000;
/// The most one value may be: a page of logic equations is one setting.
pub const MAX_VALUE_BYTES: usize = 64 * 1024;
/// The most the settings of one device may be, as JSON.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceSettings {
    /// What the project calls the device, for example "Feeder 1 relay".
    pub name: String,
    /// The device's type as its file says it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    /// What the extension needs to write the file again and Studio only keeps, such as the
    /// file's header. One text, never shown as a setting.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub keep: String,
    pub sections: Vec<Section>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Section {
    /// Letters, digits, `_`, `-` and `.`.
    pub id: String,
    pub name: String,
    /// Sections with the same group stand together, for example "Settings group 1".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<Setting>,
}

/// What a value is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Text,
    /// A decimal number with a point, within `min` and `max`.
    Number,
    /// One of `choices`.
    Choice,
    /// Equations in the device's own language, one or many lines. The extension checks them.
    Logic,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    /// The setting's name in the device, unique in its section: letters, digits, `_`, `-`, `.`.
    pub id: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub default: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
    #[serde(default, skip_serializing_if = "is_text")]
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// Shown but not changed: a serial number, a firmware version.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
    /// The values a choice may have, with a text for each (empty: the value says it).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub value: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

fn is_text(kind: &Kind) -> bool {
    *kind == Kind::Text
}

/// Whether `text` can be the ID of a section or a setting.
pub fn valid_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

impl Setting {
    /// Whether the setting can have this value, as far as its description tells.
    pub fn check(&self, value: &str) -> Result<(), String> {
        if value.len() > MAX_VALUE_BYTES || value.contains('\0') {
            return Err(format("The value of {} is too long", &[&self.id]));
        }
        if self.kind != Kind::Logic && value.contains(['\n', '\r']) {
            return Err(format("The value of {} must be one line", &[&self.id]));
        }
        match self.kind {
            Kind::Number => {
                let number = value.trim().parse::<f64>().ok().filter(|n| n.is_finite());
                let Some(number) = number else {
                    return Err(format("{} is not a number", &[value]));
                };
                if self.min.is_some_and(|min| number < min)
                    || self.max.is_some_and(|max| number > max)
                {
                    return Err(format("{} is outside {}", &[value, &self.range()]));
                }
                Ok(())
            }
            Kind::Choice if !self.choices.iter().any(|c| c.value == value) => Err(format(
                "{} is not one of the choices of {}",
                &[value, &self.id],
            )),
            _ => Ok(()),
        }
    }

    /// `0.05 … 16`, or nothing.
    pub fn range(&self) -> String {
        match (self.min, self.max) {
            (Some(min), Some(max)) => format!("{min} … {max}"),
            (Some(min), None) => format!("≥ {min}"),
            (None, Some(max)) => format!("≤ {max}"),
            (None, None) => String::new(),
        }
    }

    pub fn is_changed(&self) -> bool {
        !self.default.is_empty() && self.value != self.default
    }
}

impl DeviceSettings {
    /// Whether Studio can keep these settings. A value the device would refuse is no reason not
    /// to: a file with an error must open so it can be mended.
    pub fn check(&self) -> Result<(), String> {
        let bad = |text: &str, limit: usize| text.len() > limit || text.contains('\0');
        if self.name.trim().is_empty()
            || bad(&self.name, 200)
            || self.name.contains(['\n', '\r'])
            || bad(&self.model, 200)
        {
            return Err(tr("The device's settings need a name of one line").into());
        }
        let count: usize = self.sections.iter().map(|s| s.settings.len()).sum();
        if self.sections.len() > MAX_SECTIONS || count > MAX_SETTINGS {
            return Err(tr("The device has too many settings").into());
        }
        let mut sections = BTreeSet::new();
        for section in &self.sections {
            if !valid_id(&section.id)
                || !sections.insert(&section.id)
                || bad(&section.name, 200)
                || bad(&section.group, 200)
            {
                return Err(format(
                    "Invalid section of the device's settings: {}",
                    &[&section.id],
                ));
            }
            let mut ids = BTreeSet::new();
            for setting in &section.settings {
                if !valid_id(&setting.id)
                    || !ids.insert(&setting.id)
                    || bad(&setting.value, MAX_VALUE_BYTES)
                    || bad(&setting.default, MAX_VALUE_BYTES)
                    || bad(&setting.description, 4000)
                    || bad(&setting.unit, 40)
                    || setting.choices.len() > 1000
                    || [setting.min, setting.max]
                        .iter()
                        .flatten()
                        .any(|n| !n.is_finite())
                {
                    return Err(format(
                        "Invalid setting: {}",
                        &[&format!("{}/{}", section.id, setting.id)],
                    ));
                }
            }
        }
        let size = serde_json::to_vec(self).map_or(usize::MAX, |b| b.len());
        if size > MAX_BYTES {
            return Err(tr("The device's settings are larger than 8 MiB").into());
        }
        Ok(())
    }

    pub fn setting(&self, path: &str) -> Option<&Setting> {
        let (section, setting) = path.split_once('/')?;
        let section = self.sections.iter().find(|s| s.id == section)?;
        section.settings.iter().find(|s| s.id == setting)
    }

    pub fn setting_mut(&mut self, path: &str) -> Option<&mut Setting> {
        let (section, setting) = path.split_once('/')?;
        let section = self.sections.iter_mut().find(|s| s.id == section)?;
        section.settings.iter_mut().find(|s| s.id == setting)
    }

    /// Every setting with its path, in order.
    pub fn all(&self) -> impl Iterator<Item = (String, &Setting)> {
        self.sections.iter().flat_map(|section| {
            section
                .settings
                .iter()
                .map(move |s| (format!("{}/{}", section.id, s.id), s))
        })
    }

    /// The values by path.
    pub fn values(&self) -> BTreeMap<String, String> {
        self.all()
            .map(|(path, setting)| (path, setting.value.clone()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relay() -> DeviceSettings {
        let number = Setting {
            id: "50P1P".into(),
            value: "5.00".into(),
            default: "5.00".into(),
            kind: Kind::Number,
            min: Some(0.25),
            max: Some(100.),
            ..Default::default()
        };
        let choice = Setting {
            id: "E50P".into(),
            value: "1".into(),
            kind: Kind::Choice,
            choices: ["N", "1", "2"]
                .map(|v| Choice {
                    value: v.into(),
                    text: String::new(),
                })
                .into(),
            ..Default::default()
        };
        let trip = Setting {
            id: "TR".into(),
            value: "50P1 OR\n51S1T".into(),
            kind: Kind::Logic,
            ..Default::default()
        };
        DeviceSettings {
            name: "Feeder 1".into(),
            sections: vec![Section {
                id: "G1".into(),
                name: "Group 1".into(),
                settings: vec![number, choice, trip],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn a_value_is_checked_by_what_the_setting_says() {
        let relay = relay();
        relay.check().unwrap();
        let pickup = relay.setting("G1/50P1P").unwrap();
        assert!(
            pickup.check("0.25").is_ok()
                && pickup.check("0.2").is_err()
                && pickup.check("OFF").is_err()
                && pickup.check("NaN").is_err()
        );
        assert_eq!(pickup.range(), "0.25 … 100");
        assert!(relay.setting("G1/E50P").unwrap().check("3").is_err());
        assert!(relay.setting("G1/TR").unwrap().check("A\nB").is_ok());
        assert!(relay.setting("G2/TR").is_none() && relay.setting("TR").is_none());
    }

    #[test]
    fn what_studio_cannot_keep_is_refused_but_not_a_wrong_value() {
        let mut wrong = relay();
        wrong.setting_mut("G1/50P1P").unwrap().value = "900".into();
        assert!(wrong.check().is_ok());
        let mut twice = relay();
        let again = twice.sections[0].settings[0].clone();
        twice.sections[0].settings.push(again);
        assert!(twice.check().is_err());
        let mut slash = relay();
        slash.sections[0].id = "G/1".into();
        assert!(slash.check().is_err());
    }
}
