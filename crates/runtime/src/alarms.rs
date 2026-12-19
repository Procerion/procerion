//! The alarm history on the PLC (plugin API v1.25): the runtime watches the alarms the program
//! evaluates (Studio's Alarm Configuration) and keeps what happened to them in a file on the
//! PLC, also when no IDE or HMI is connected. The alarms come with the program
//! (`alarms.json` in the package): for each, a BOOL that is TRUE while it is active and,
//! when it must be acknowledged, a BOOL that is TRUE until it is.
use serde::{Deserialize, Serialize};

pub const ALARM_HISTORY_METHOD: &str = "runtime.alarms.history";
/// Erases the history on the PLC (v1.26); a user's login only, not the HMI gateway's.
pub const ALARM_ERASE_METHOD: &str = "runtime.alarms.erase";

/// The package file with the alarms.
pub const FILE: &str = "alarms.json";
/// At most this many alarms.
pub const MAX_ALARMS: usize = 512;
/// The longest name and message.
pub const MAX_NAME: usize = 40;
pub const MAX_MESSAGE: usize = 200;
/// Events kept on the PLC: at least, by default and at most.
pub const MIN_KEEP: u32 = 100;
pub const DEFAULT_KEEP: u32 = 1000;
pub const MAX_KEEP: u32 = 10_000;
/// Events in one reply at most.
pub const MAX_READ: u32 = 2000;

pub const EVENT_RAISED: &str = "raised";
pub const EVENT_CLEARED: &str = "cleared";
pub const EVENT_ACKNOWLEDGED: &str = "acknowledged";
/// Changes left out because there were too many in a minute (`message` says how many).
pub const EVENT_SUPPRESSED: &str = "suppressed";
/// The history was erased (v1.26): the first event of what is kept after it, with who and how
/// many in `message`. A reader drops what it holds from before it. The alarms active then
/// follow it as `raised`, so the history still says which are on.
pub const EVENT_ERASED: &str = "erased";

/// One alarm of the program.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlarmDefinition {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message: String,
    /// 1 info, 2 low, 3 medium, 4 high.
    pub severity: u8,
    /// The BOOL that is TRUE while the alarm is active.
    pub active: String,
    /// The BOOL that is TRUE until the alarm is acknowledged; none: it is not acknowledged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unacked: Option<String>,
}

fn keep() -> u32 {
    DEFAULT_KEEP
}

/// `alarms.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlarmSetup {
    /// 1.
    pub format: u32,
    pub alarms: Vec<AlarmDefinition>,
    /// Events kept on the PLC; the oldest go.
    #[serde(default = "keep")]
    pub keep: u32,
}

fn is_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 512
        && !path.chars().any(|c| c.is_control() || c.is_whitespace())
}

impl AlarmSetup {
    pub fn parse(text: &str) -> Result<Self, String> {
        let setup: Self = serde_json::from_str(text).map_err(|e| format!("{FILE}: {e}"))?;
        setup.check()?;
        Ok(setup)
    }

    pub fn check(&self) -> Result<(), String> {
        if self.format != 1 {
            return Err(format!(
                "{FILE}: format {} is not known (1 is).",
                self.format
            ));
        }
        if self.alarms.len() > MAX_ALARMS {
            return Err(format!("{FILE}: at most {MAX_ALARMS} alarms."));
        }
        if !(MIN_KEEP..=MAX_KEEP).contains(&self.keep) {
            return Err(format!("{FILE}: keep {MIN_KEEP} to {MAX_KEEP} events."));
        }
        let mut names = std::collections::BTreeSet::new();
        for alarm in &self.alarms {
            if alarm.name.is_empty()
                || alarm.name.chars().count() > MAX_NAME
                || !alarm
                    .name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                return Err(format!("{FILE}: {:?} is not an alarm name.", alarm.name));
            }
            if !names.insert(alarm.name.to_ascii_uppercase()) {
                return Err(format!("{FILE}: the alarm {} is there twice.", alarm.name));
            }
            if alarm.message.chars().count() > MAX_MESSAGE
                || alarm.message.chars().any(char::is_control)
            {
                return Err(format!(
                    "{FILE}: {}: the message has at most {MAX_MESSAGE} characters on one line.",
                    alarm.name
                ));
            }
            if !(1..=4).contains(&alarm.severity) {
                return Err(format!("{FILE}: {}: severity 1 to 4.", alarm.name));
            }
            if !is_path(&alarm.active) || alarm.unacked.as_deref().is_some_and(|p| !is_path(p)) {
                return Err(format!(
                    "{FILE}: {}: the variables are not paths.",
                    alarm.name
                ));
            }
        }
        Ok(())
    }
}

/// Something that happened to an alarm.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlarmEvent {
    /// Counts up over the PLC's whole history, also across restarts and uploads.
    pub seq: u64,
    /// When, in ms since 1970 (UTC), as the PLC's clock has it.
    pub time_ms: u64,
    pub alarm: String,
    /// `raised`, `cleared`, `acknowledged`, `suppressed` or (v1.26) `erased`.
    pub event: String,
    pub severity: u8,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message: String,
}

/// `runtime.alarms.history` params: the events after `after` (a `seq`; 0: from the oldest
/// kept), at most `max`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlarmHistoryRequest {
    #[serde(default)]
    pub after: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u32>,
}

/// `runtime.alarms.erase` result (v1.26).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlarmErase {
    /// The events erased.
    pub erased: u32,
    /// The `seq` of the `erased` event.
    pub seq: u64,
}

/// `runtime.alarms.history` result, oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlarmHistory {
    /// The running program brought alarms.
    pub configured: bool,
    /// The alarms watched.
    #[serde(default)]
    pub alarms: u32,
    /// The newest event's `seq` on the PLC (0: none). Lower than an `after` already read: the
    /// history was started anew, so read it again from 0.
    #[serde(default)]
    pub last: u64,
    pub events: Vec<AlarmEvent>,
    /// More events after these than `max` let through.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
    /// Why the alarms are not watched, when they are not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setup_has_defaults_and_limits() {
        let setup = AlarmSetup::parse(r#"{"format": 1, "alarms": [{"name": "TankHigh", "message": "Tank level high", "severity": 4, "active": "MAININSTANCE.Alarm_TankHigh_Active", "unacked": "MAININSTANCE.Alarm_TankHigh_Unacked"}]}"#).unwrap();
        assert_eq!(setup.keep, DEFAULT_KEEP);
        assert_eq!(
            setup.alarms[0].unacked.as_deref(),
            Some("MAININSTANCE.Alarm_TankHigh_Unacked")
        );
        let one = |alarm: &str| format!(r#"{{"format": 1, "alarms": [{alarm}]}}"#);
        for broken in [
            r#"{"format": 2, "alarms": []}"#.to_string(),
            r#"{"format": 1, "alarms": [], "keep": 5}"#.to_string(),
            r#"{"format": 1, "alarms": [], "extra": 1}"#.to_string(),
            one(r#"{"name": "Tank High", "severity": 4, "active": "A"}"#),
            one(r#"{"name": "T", "severity": 5, "active": "A"}"#),
            one(r#"{"name": "T", "severity": 1, "active": "A B"}"#),
            one(r#"{"name": "T", "severity": 1, "active": "A", "message": "a\nb"}"#),
            r#"{"format": 1, "alarms": [{"name": "T", "severity": 1, "active": "A"}, {"name": "t", "severity": 1, "active": "B"}]}"#.to_string(),
        ] {
            assert!(AlarmSetup::parse(&broken).is_err(), "{broken}");
        }
    }
}
