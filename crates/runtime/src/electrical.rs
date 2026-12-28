// SPDX-License-Identifier: MIT OR Apache-2.0
//! The PLC part of an electrical design (Studio 0.999.349): the stations, I/O cards and
//! channels a design tool such as OpenECraft has drawn, with their part numbers, addresses,
//! tag names and texts. A tool of a package with `scope = "design"` (`[[tools]]` in
//! package.toml) reads the design tool's own file (`{input}`) and writes a [`Design`] as JSON
//! (`{output}`); Studio shows the difference to the controller's device view and brings in
//! what the user ticks. The design tool's file is only read.
//!
//! The IDs are the design tool's own and stay the same from one export to the next: Studio
//! remembers which module and variable each one became, so a later import shows only what
//! changed.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub use crate::extension_setup::{read, write};

pub const FORMAT: u32 = 1;
pub const MAX_STATIONS: usize = 256;
pub const MAX_CARDS: usize = 4096;
pub const MAX_CHANNELS: usize = 65_536;
/// The most characters of one text.
pub const MAX_TEXT: usize = 1000;
/// The largest file Studio reads.
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Design {
    pub format: u32,
    /// The design tool, for example "OpenECraft".
    pub source: String,
    /// The design's own name.
    #[serde(default)]
    pub project: String,
    pub stations: Vec<Station>,
    /// What the user should know about the reading, one sentence each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

/// A controller or a remote I/O station with its cards in slot order. A station without a
/// name holds the cards the design puts in no station.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Station {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// Remote I/O; false for a controller.
    #[serde(default)]
    pub remote: bool,
    /// The name of the station whose controller reads a remote station; empty when not known.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub controller: String,
    /// Order or part number of the controller or coupler.
    #[serde(default)]
    pub order_number: String,
    /// IP address or bus address.
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub cards: Vec<Card>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Card {
    pub id: String,
    /// The device tag, for example "=PLC+CAB1-A1".
    pub tag: String,
    /// Order or part number, for example "750-430" or "WAG.750-430".
    #[serde(default)]
    pub order_number: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub channels: Vec<Channel>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Channel {
    pub id: String,
    /// Into the controller (an input); false for an output.
    pub input: bool,
    #[serde(default)]
    pub analog: bool,
    /// The channel's number among the card's channels of the same direction and kind, from 0;
    /// none when the design does not tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u16>,
    /// The address in the design's own form, for example "I0.3" or "%IX0.3".
    #[serde(default)]
    pub address: String,
    /// The tag name, when the design has one.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub data_type: String,
    /// The function text, for example "Pump 1 ready".
    #[serde(default)]
    pub description: String,
    /// What the channel is wired to, for example "=P1+CAB1-Q1:14".
    #[serde(default)]
    pub connected: String,
}

impl Design {
    /// Whether a host can use the design: known format, sane sizes and IDs that are unique.
    pub fn check(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err(procerion_i18n::format(
                "Unknown format {} of the electrical design",
                &[&self.format.to_string()],
            ));
        }
        let cards = || self.stations.iter().flat_map(|s| &s.cards);
        let channels = || cards().flat_map(|c| &c.channels);
        if self.stations.len() > MAX_STATIONS
            || cards().count() > MAX_CARDS
            || channels().count() > MAX_CHANNELS
        {
            return Err(procerion_i18n::tr(
                "The electrical design has too many stations, cards or channels",
            )
            .into());
        }
        unique("station", self.stations.iter().map(|s| s.id.as_str()))?;
        unique("card", cards().map(|c| c.id.as_str()))?;
        unique("channel", channels().map(|c| c.id.as_str()))?;
        let texts = [&self.source, &self.project]
            .into_iter()
            .chain(&self.notes)
            .chain(
                self.stations
                    .iter()
                    .flat_map(|s| [&s.id, &s.name, &s.controller, &s.order_number, &s.address]),
            )
            .chain(cards().flat_map(|c| [&c.id, &c.tag, &c.order_number, &c.description]))
            .chain(channels().flat_map(|c| {
                [
                    &c.id,
                    &c.address,
                    &c.name,
                    &c.data_type,
                    &c.description,
                    &c.connected,
                ]
            }));
        for text in texts {
            if text.chars().count() > MAX_TEXT {
                return Err(procerion_i18n::format(
                    "A text of the electrical design is longer than {} characters",
                    &[&MAX_TEXT.to_string()],
                ));
            }
        }
        Ok(())
    }
}

fn unique<'a>(what: &str, ids: impl Iterator<Item = &'a str>) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    for id in ids {
        if !seen.insert(id) {
            return Err(procerion_i18n::format(
                "The electrical design has the ID {} twice ({})",
                &[id, what],
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn design() -> Design {
        serde_json::from_str(
            r#"{"format": 1, "source": "Example", "project": "Pumps", "stations": [
                {"id": "PLC1", "name": "PLC1", "order_number": "750-8212", "cards": [
                    {"id": "-A1", "tag": "-A1", "order_number": "750-430", "channels": [
                        {"id": "95", "input": true, "index": 0, "address": "%IX0.0", "description": "Pump 1 ready"},
                        {"id": "99", "input": true, "address": "DI?"}]}]}]}"#,
        )
        .unwrap()
    }

    #[test]
    fn a_design_goes_through_json() {
        let design = design();
        design.check().unwrap();
        let text = serde_json::to_string(&design).unwrap();
        assert_eq!(serde_json::from_str::<Design>(&text).unwrap(), design);
        assert_eq!(design.stations[0].cards[0].channels[1].index, None);
    }

    #[test]
    fn ids_must_be_unique_and_texts_short() {
        let mut twice = design();
        twice.stations[0].cards[0].channels[1].id = "95".into();
        assert!(twice.check().unwrap_err().contains("95"));
        let mut long = design();
        long.stations[0].cards[0].description = "x".repeat(MAX_TEXT + 1);
        assert!(long.check().is_err());
        let mut newer = design();
        newer.format = 2;
        assert!(newer.check().is_err());
    }
}
