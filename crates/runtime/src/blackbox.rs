//! The black box on the PLC (plugin API v1.20): a recording that always runs on the PLC and is
//! saved there, at a trigger, when the watchdog stops the program or when asked, so it can be
//! fetched afterwards, also when no IDE was connected. Its setup comes with the program
//! (`blackbox.json` in the package).
use crate::scope::Edge;
use serde::{Deserialize, Serialize};

pub const BLACKBOX_LIST_METHOD: &str = "runtime.blackbox.list";
pub const BLACKBOX_GET_METHOD: &str = "runtime.blackbox.get";
pub const BLACKBOX_SAVE_METHOD: &str = "runtime.blackbox.save";
pub const BLACKBOX_DELETE_METHOD: &str = "runtime.blackbox.delete";

/// The package file with the setup.
pub const FILE: &str = "blackbox.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlackBoxChannel {
    pub path: String,
    #[serde(rename = "type")]
    pub kind: String,
}

/// When a channel crosses a level, the window around it is saved.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlackBoxTrigger {
    pub channel: u32,
    pub edge: Edge,
    #[serde(default = "half")]
    pub level: f64,
}

fn half() -> f64 {
    0.5
}
fn one() -> u32 {
    1
}
fn eighty() -> u32 {
    80
}
fn yes() -> bool {
    true
}
fn twenty() -> u32 {
    20
}
fn ten() -> u32 {
    10
}

/// `blackbox.json`: what to record and when to save it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlackBoxConfig {
    /// 1.
    pub format: u32,
    /// The task recorded after; none: the bus cycle task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    #[serde(default = "one")]
    pub every: u32,
    /// Samples in a saved window (10 to 20 000).
    pub window: u32,
    /// Percent of the window before the moment it is saved for.
    #[serde(default = "eighty")]
    pub pre: u32,
    /// Save what came before when the watchdog stops the program.
    #[serde(default = "yes")]
    pub on_watchdog: bool,
    /// Save the window around an alarm when the HMI gateway says one came (v1.23); written
    /// only when on, so runtimes before it still read the file.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_alarm: bool,
    /// Saved recordings kept on the PLC (1 to 100); the oldest go.
    #[serde(default = "twenty")]
    pub keep: u32,
    /// Shortest time between two saves for the trigger or an alarm, to spare the flash; saves
    /// asked for and the watchdog's always go through.
    #[serde(default = "ten")]
    pub min_interval_s: u32,
    // The lists last: the project file (TOML) has the values before the tables.
    pub channels: Vec<BlackBoxChannel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<BlackBoxTrigger>,
}

impl BlackBoxConfig {
    pub fn parse(text: &str) -> Result<Self, String> {
        let config: Self = serde_json::from_str(text).map_err(|e| format!("{FILE}: {e}"))?;
        config.check()?;
        Ok(config)
    }

    pub fn check(&self) -> Result<(), String> {
        if self.format != 1 {
            return Err(format!("{FILE}: format {} is not known (1 is).", self.format));
        }
        if self.channels.is_empty() || self.channels.len() > crate::scope::MAX_SCOPE_CHANNELS {
            return Err(format!("{FILE}: 1 to {} channels.", crate::scope::MAX_SCOPE_CHANNELS));
        }
        if let Some(channel) = self.channels.iter().find(|c| c.kind == "STRING" || crate::width(&c.kind).is_none()) {
            return Err(format!("{FILE}: {} ({}) cannot be recorded.", channel.path, channel.kind));
        }
        if self.every == 0 || self.pre > 100 || !(10..=crate::scope::MAX_SCOPE_READ).contains(&self.window) {
            return Err(format!("{FILE}: every ≥ 1, pre 0 to 100 and window 10 to {}.", crate::scope::MAX_SCOPE_READ));
        }
        if self.trigger.is_some_and(|t| t.channel as usize >= self.channels.len() || !t.level.is_finite()) {
            return Err(format!("{FILE}: the trigger channel is not one of the channels."));
        }
        if !(1..=100).contains(&self.keep) {
            return Err(format!("{FILE}: keep 1 to 100 recordings."));
        }
        Ok(())
    }
}

/// One saved recording in the list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlackBoxEntry {
    pub id: String,
    /// When it was saved, in ms since 1970 (UTC).
    pub saved_ms: u64,
    /// `trigger`, `request` or `watchdog: …`.
    pub reason: String,
    pub samples: u32,
    pub bytes: u64,
}

/// `runtime.blackbox.list`: the setup and the saved recordings, newest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BlackBoxList {
    /// The running program brought a black box.
    pub configured: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channels: Vec<BlackBoxChannel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// Triggered saves left out because they came too soon after the last.
    #[serde(default)]
    pub suppressed: u64,
    pub recordings: Vec<BlackBoxEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// A saved recording, as the file on the PLC holds it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlackBoxRecording {
    pub format: u32,
    pub id: String,
    pub saved_ms: u64,
    pub reason: String,
    /// The build that was running.
    pub program: String,
    pub task: String,
    pub period_ns: u64,
    pub channels: Vec<BlackBoxChannel>,
    /// The moment it was saved for (the trigger, the request, the last sample before the
    /// watchdog), in the same time as `times_ns`.
    pub trigger_ns: u64,
    pub times_ns: Vec<u64>,
    #[serde(deserialize_with = "crate::scope::nullable")]
    pub values: Vec<Vec<f64>>,
    /// Writes, forces, releases and overruns in the window (v1.21).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<crate::scope::ScopeEvent>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlackBoxId {
    pub id: String,
}

/// A recording's id: letters, digits, `-` and `_`, so it is a safe file name.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 80 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setup_has_defaults_and_limits() {
        let config = BlackBoxConfig::parse(r#"{"format": 1, "channels": [{"path": "MAIN.SPEED", "type": "REAL"}, {"path": "MAIN.ALARM", "type": "BOOL"}], "window": 2000, "trigger": {"channel": 1, "edge": "rising"}}"#).unwrap();
        assert_eq!((config.every, config.pre, config.keep, config.min_interval_s, config.on_watchdog), (1, 80, 20, 10, true));
        assert_eq!(config.trigger.unwrap().level, 0.5);
        for broken in [
            r#"{"format": 2, "channels": [{"path": "A", "type": "INT"}], "window": 100}"#,
            r#"{"format": 1, "channels": [], "window": 100}"#,
            r#"{"format": 1, "channels": [{"path": "A", "type": "STRING"}], "window": 100}"#,
            r#"{"format": 1, "channels": [{"path": "A", "type": "INT"}], "window": 5}"#,
            r#"{"format": 1, "channels": [{"path": "A", "type": "INT"}], "window": 100, "trigger": {"channel": 1, "edge": "rising"}}"#,
            r#"{"format": 1, "channels": [{"path": "A", "type": "INT"}], "window": 100, "keep": 0}"#,
            r#"{"format": 1, "channels": [{"path": "A", "type": "INT"}], "window": 100, "extra": 1}"#,
        ] {
            assert!(BlackBoxConfig::parse(broken).is_err(), "{broken}");
        }
        assert!(valid_id("bb-1733220000000-trigger") && !valid_id("../x") && !valid_id(""));
    }
}
