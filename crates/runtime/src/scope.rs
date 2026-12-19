//! Scope recordings (plugin API v1.18): the runtime records chosen variables after every run of
//! one task, stamped with the task's release time, into a ring buffer; the host reads what is
//! new in blocks. Unlike `runtime.subscribe`, which sends changed values at an interval and is
//! stamped when it arrives, no cycle is lost and the time axis is the runtime's own.
use crate::Symbol;
use serde::{Deserialize, Serialize};

pub const SCOPE_START_METHOD: &str = "runtime.scope.start";
pub const SCOPE_READ_METHOD: &str = "runtime.scope.read";
pub const SCOPE_STOP_METHOD: &str = "runtime.scope.stop";
/// A note from the host in the recordings (v1.22): an HMI gateway's alarm.
pub const SCOPE_NOTE_METHOD: &str = "runtime.scope.note";

/// At most this many variables in a recording.
pub const MAX_SCOPE_CHANNELS: usize = 16;
/// At most this many samples kept in the ring buffer.
pub const MAX_SCOPE_SAMPLES: u32 = 500_000;
/// At most this many samples in one read.
pub const MAX_SCOPE_READ: u32 = 20_000;

fn one() -> u32 {
    1
}

fn default_samples() -> u32 {
    100_000
}

/// Starts a recording; a recording already running is replaced.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScopeStart {
    /// The build the symbols belong to.
    pub program: String,
    /// The variables: numbers, BOOL and TIME (not STRING).
    pub channels: Vec<Symbol>,
    /// The task after whose runs the variables are taken; none: the bus cycle task (or the
    /// first task).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// Every n-th run of the task (1: every run).
    #[serde(default = "one")]
    pub every: u32,
    /// The ring buffer's length in samples.
    #[serde(default = "default_samples")]
    pub samples: u32,
    /// Captures a window around a trigger instead of every sample (v1.19).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<ScopeTrigger>,
}

/// When a channel crosses `level` (v1.19).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    /// From below to at or above.
    Rising,
    /// From above to at or below.
    Falling,
    /// Either way.
    Both,
}

impl Edge {
    /// Whether going from `previous` to `value` crosses `level` this way.
    pub fn crosses(self, previous: f64, value: f64, level: f64) -> bool {
        let rising = previous < level && value >= level;
        let falling = previous > level && value <= level;
        match self {
            Edge::Rising => rising,
            Edge::Falling => falling,
            Edge::Both => rising || falling,
        }
    }
}

fn half() -> f64 {
    0.5
}

fn default_pre() -> u32 {
    20
}

/// A trigger (v1.19): when channel `channel` crosses `level` the runtime keeps a window of
/// `window` samples, `pre` percent of them before the trigger, and hands it to the next read.
/// `single`: the recording ends after the first window; otherwise it waits for the next trigger.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScopeTrigger {
    pub channel: u32,
    pub edge: Edge,
    /// 0.5 suits a BOOL channel.
    #[serde(default = "half")]
    pub level: f64,
    #[serde(default = "default_pre")]
    pub pre: u32,
    pub window: u32,
    #[serde(default)]
    pub single: bool,
    /// What triggers (v1.33, `capabilities.scope_auto`): the channel crossing the level, or an
    /// overrun of the recorded task (`channel`, `edge` and `level` are then not used).
    #[serde(default, skip_serializing_if = "TriggerSource::is_channel")]
    pub source: TriggerSource,
    /// Auto (v1.33): when nothing triggers for one window of samples after it was armed, a
    /// window is kept anyway (`reason` `auto` in the data), so the picture never stands still.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto: bool,
}

/// What a trigger waits for (v1.33).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerSource {
    #[default]
    Channel,
    Overrun,
}

impl TriggerSource {
    pub fn is_channel(&self) -> bool {
        *self == TriggerSource::Channel
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScopeStarted {
    pub recording: u64,
    /// The task recorded after.
    pub task: String,
    /// The time between two samples: the task's period times `every` (0 for event and
    /// freewheeling tasks).
    pub period_ns: u64,
    pub every: u32,
    pub samples: u32,
}

/// Reads the samples after `after` (the `next` of the previous read; 0 at first).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScopeRead {
    pub recording: u64,
    #[serde(default)]
    pub after: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScopeData {
    pub recording: u64,
    /// The number of the first sample in this block.
    pub first: u64,
    /// Each sample's time: the task's release, in nanoseconds since the program started.
    pub times_ns: Vec<u64>,
    /// Per channel, in the order of the start request, a value per sample (BOOL 0 or 1, TIME
    /// in nanoseconds). A value that could not be read is NaN here and `null` on the wire.
    #[serde(deserialize_with = "nullable")]
    pub values: Vec<Vec<f64>>,
    /// The `after` for the next read.
    pub next: u64,
    /// Samples overwritten before they were read, since `after`.
    pub lost: u64,
    /// False when the recording has ended (stopped, or the program changed).
    pub running: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// With a trigger (v1.19): when it triggered, in the same time as `times_ns`; none while
    /// there is no new window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_ns: Option<u64>,
    /// With a trigger: the window's number (the `after` for the next read).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    /// With a trigger: true while it waits for the trigger, false while it fills the window
    /// after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub armed: Option<bool>,
    /// With a trigger (v1.33): why the window was kept when it was not the trigger itself:
    /// `auto` (nothing triggered for a window), or `overrun`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// What happened in the samples of this block (v1.21): writes, forces, releases and
    /// overruns, each at the sample it belongs to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<ScopeEvent>,
}

/// Something that happened while recording (v1.21), on the recording's time axis.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeEvent {
    /// The sample it belongs to: the first sample after a write, force or release took effect,
    /// the last sample before a scan overran its cycle.
    pub sample: u64,
    /// That sample's time.
    pub time_ns: u64,
    /// `write`, `force`, `release` or `overrun`; `upload` and `alarm` from v1.22.
    pub kind: String,
    /// What it was, e.g. `MAIN.SPEED := 12.5`.
    pub text: String,
}

/// The event kinds (v1.21).
pub const EVENT_WRITE: &str = "write";
pub const EVENT_FORCE: &str = "force";
pub const EVENT_RELEASE: &str = "release";
pub const EVENT_OVERRUN: &str = "overrun";
/// A new program (v1.22): at the first sample of a recording that goes on through the upload,
/// or at the last of one that ends with it.
pub const EVENT_UPLOAD: &str = "upload";
/// An alarm raised, cleared or acknowledged, as the HMI gateway saw it (v1.22).
pub const EVENT_ALARM: &str = "alarm";
/// A note written in an IDE at a sample of a recording (v1.24).
pub const EVENT_NOTE: &str = "note";

/// At most this many characters in a note's text.
pub const MAX_NOTE_CHARS: usize = 200;

/// `runtime.scope.note` params (v1.22): an event at the newest sample of the scope recording
/// and the black box, if they record: `alarm`, or (v1.24) `note`, which may name a sample of a
/// scope recording by its time instead.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopeNote {
    pub kind: String,
    pub text: String,
    /// The alarm came (not went or was acknowledged): a black box with `on_alarm` saves the
    /// window around it (v1.23, `capabilities.alarm_saves`). Sent only when true, so runtimes
    /// before it take the other notes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub raised: bool,
    /// The scope recording whose sample `time_ns` names (v1.24, with `time_ns`): the note
    /// goes at that sample, and at the black box's sample of the same moment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recording: Option<u64>,
    /// The sample's time, as `runtime.scope.read` gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_ns: Option<u64>,
}

/// Checks a note before it reaches the runtime.
pub fn validate_note(note: &ScopeNote) -> Result<(), String> {
    if note.kind != EVENT_ALARM && note.kind != EVENT_NOTE {
        return Err(format!("A note is of kind {EVENT_ALARM} or {EVENT_NOTE}."));
    }
    if note.raised && note.kind != EVENT_ALARM {
        return Err("Only an alarm is raised.".into());
    }
    if note.recording.is_some() != note.time_ns.is_some() {
        return Err("A note names both a recording and a time, or neither.".into());
    }
    let chars = note.text.chars().count();
    if chars == 0 || chars > MAX_NOTE_CHARS || note.text.chars().any(char::is_control) {
        return Err(format!("A note has 1 to {MAX_NOTE_CHARS} characters on one line."));
    }
    Ok(())
}

/// `null` (how JSON writes NaN) as NaN.
pub fn nullable<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<Vec<f64>>, D::Error> {
    let raw: Vec<Vec<Option<f64>>> = Deserialize::deserialize(deserializer)?;
    Ok(raw.into_iter().map(|column| column.into_iter().map(|v| v.unwrap_or(f64::NAN)).collect()).collect())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScopeStop {
    pub recording: u64,
}

/// Checks a start request before it reaches the runtime.
pub fn validate_start(request: &ScopeStart) -> Result<(), String> {
    if request.channels.is_empty() || request.channels.len() > MAX_SCOPE_CHANNELS {
        return Err(format!("A recording has 1 to {MAX_SCOPE_CHANNELS} variables."));
    }
    if let Some(symbol) = request.channels.iter().find(|s| s.kind == "STRING") {
        return Err(format!("{}: STRING cannot be recorded.", symbol.path));
    }
    if request.every == 0 {
        return Err("every must be at least 1.".into());
    }
    if !(10..=MAX_SCOPE_SAMPLES).contains(&request.samples) {
        return Err(format!("samples must be 10 to {MAX_SCOPE_SAMPLES}."));
    }
    if let Some(trigger) = &request.trigger {
        if trigger.channel as usize >= request.channels.len() {
            return Err("The trigger channel is not one of the channels.".into());
        }
        if trigger.pre > 100 {
            return Err("pre is a percentage, 0 to 100.".into());
        }
        if !(10..=MAX_SCOPE_READ).contains(&trigger.window) {
            return Err(format!("A trigger window has 10 to {MAX_SCOPE_READ} samples."));
        }
        if !trigger.level.is_finite() {
            return Err("The trigger level must be a number.".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_request_has_defaults_and_limits() {
        let request: ScopeStart = serde_json::from_value(serde_json::json!({
            "program": "abc",
            "channels": [{"path": "MAIN.X", "type": "INT", "address": null}],
        }))
        .unwrap();
        assert_eq!((request.every, request.samples, request.task.as_deref()), (1, 100_000, None));
        assert!(validate_start(&request).is_ok());
        let mut bad = request.clone();
        bad.channels[0].kind = "STRING".into();
        assert!(validate_start(&bad).unwrap_err().contains("STRING"));
        let mut bad = request.clone();
        bad.channels = (0..17).map(|_| request.channels[0].clone()).collect();
        assert!(validate_start(&bad).is_err());
        let mut bad = request.clone();
        bad.samples = 5;
        assert!(validate_start(&bad).is_err());
        // A trigger: on one of the channels, a percentage before it, a window that fits a read.
        let mut triggered = request;
        triggered.trigger = Some(serde_json::from_value(serde_json::json!({"channel": 0, "edge": "rising", "window": 500})).unwrap());
        assert_eq!(triggered.trigger.unwrap().level, 0.5);
        assert_eq!(triggered.trigger.unwrap().pre, 20);
        assert!(validate_start(&triggered).is_ok());
        for broken in [r#"{"channel": 1, "edge": "rising", "window": 500}"#, r#"{"channel": 0, "edge": "rising", "window": 5}"#, r#"{"channel": 0, "edge": "rising", "window": 500, "pre": 150}"#] {
            let mut bad = triggered.clone();
            bad.trigger = Some(serde_json::from_str(broken).unwrap());
            assert!(validate_start(&bad).is_err(), "{broken}");
        }
        assert!(Edge::Rising.crosses(0., 1., 0.5) && !Edge::Rising.crosses(1., 0., 0.5));
        assert!(Edge::Falling.crosses(10., 5., 5.) && !Edge::Falling.crosses(5., 5., 5.));
        assert!(Edge::Both.crosses(0., 1., 0.5) && Edge::Both.crosses(1., 0., 0.5));
    }

    #[test]
    fn a_note_is_an_alarm_on_one_short_line() {
        let note = |kind: &str, text: &str| ScopeNote { kind: kind.into(), text: text.into(), ..Default::default() };
        // v1.24: a note of one's own, now or at a sample of a recording.
        assert!(validate_note(&note("note", "valve opened by hand")).is_ok());
        let at = ScopeNote { recording: Some(3), time_ns: Some(1_500_000), ..note("note", "here") };
        assert!(validate_note(&at).is_ok());
        assert!(validate_note(&ScopeNote { time_ns: None, ..at.clone() }).is_err(), "a recording without a time");
        assert!(validate_note(&ScopeNote { raised: true, ..at }).is_err(), "only an alarm is raised");
        // `raised` crosses the wire only when true, so runtimes before v1.23 take the rest.
        assert_eq!(serde_json::to_value(note("alarm", "cleared: A")).unwrap(), serde_json::json!({"kind": "alarm", "text": "cleared: A"}));
        let raised: ScopeNote = serde_json::from_str(r#"{"kind": "alarm", "text": "raised: A", "raised": true}"#).unwrap();
        assert!(raised.raised && validate_note(&raised).is_ok());
        assert!(validate_note(&note("alarm", "raised: Zone 1 high")).is_ok());
        assert!(validate_note(&note("write", "MAIN.X := 1")).is_err());
        assert!(validate_note(&note("alarm", "")).is_err());
        assert!(validate_note(&note("alarm", "two
lines")).is_err());
        assert!(validate_note(&note("alarm", &"x".repeat(MAX_NOTE_CHARS + 1))).is_err());
        assert!(serde_json::from_str::<ScopeNote>(r#"{"kind": "alarm", "text": "a", "extra": 1}"#).is_err());
    }

    #[test]
    fn a_value_that_could_not_be_read_crosses_the_wire_as_null() {
        let data = ScopeData { recording: 1, times_ns: vec![0, 1], values: vec![vec![1.5, f64::NAN]], next: 2, running: true, ..Default::default() };
        let text = serde_json::to_string(&data).unwrap();
        assert!(text.contains("[[1.5,null]]"), "{text}");
        let back: ScopeData = serde_json::from_str(&text).unwrap();
        assert!(back.values[0][0] == 1.5 && back.values[0][1].is_nan());
    }
}
