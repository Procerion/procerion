//! Procerion Scope (Studio 0.999.134): recordings the runtime takes after every run of a task
//! (`runtime.scope.*`, plugin API v1.18, runtime v0.25.0), drawn on the runtime's own time
//! axis. Unlike the Watch graph, which plots what arrives at the IDE, no cycle is lost and the
//! time between two samples is the task's period.
//!
//! The view: analog channels on a shared axis or each on its own scale, BOOL channels as
//! lanes below, a time axis in s or ms; the mouse wheel zooms around the pointer, a drag pans,
//! a double click fits everything, «Follow» keeps the newest seconds in view. Two cursors
//! give each channel's value and the difference in time and value.
//!
//! Phase 4 (Studio 0.999.137): recordings saved to and opened from files, a reference
//! recording drawn under the live one, math channels, XY and FFT views, and the runtime's
//! events (writes, forces, releases, overruns; runtime v0.28.0) and notes of one's own
//! (0.999.141, a right click in the plot) as marks on the time axis.
use crate::scope_icons::{Glyph, IconButton};
use crate::scope_math::{Math, MathOp};
use crate::spelling::shown as spelled;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke};
use plc_runtime_client::blackbox::{
    BlackBoxChannel, BlackBoxConfig, BlackBoxList, BlackBoxRecording, BlackBoxTrigger, BLACKBOX_DELETE_METHOD,
    BLACKBOX_GET_METHOD, BLACKBOX_LIST_METHOD, BLACKBOX_SAVE_METHOD,
};
use plc_runtime_client::scope::{
    Edge, ScopeEvent, TriggerSource,
    ScopeData, ScopeStarted, MAX_SCOPE_CHANNELS, MAX_SCOPE_READ, SCOPE_READ_METHOD, SCOPE_START_METHOD,
    SCOPE_NOTE_METHOD, SCOPE_STOP_METHOD,
};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Measuring instruments (0.999.371).
#[path = "scope_instruments.rs"]
mod instruments;
pub use instruments::{Config as InstrumentConfig, Instruments};

/// How often a running recording is read.
const POLL: Duration = Duration::from_millis(200);
/// Samples kept in Studio; the oldest go first.
const KEEP: usize = 1_000_000;
/// The height of a BOOL lane.
const LANE: f32 = 22.;
/// Room for the value labels left of the plot and the time labels under it.
const LEFT: f32 = 62.;
const BOTTOM: f32 = 22.;

pub struct Channel {
    pub path: String,
    pub kind: String,
    pub visible: bool,
    /// A math channel, worked out in Studio; these come after the recorded channels.
    pub math: Option<Math>,
    /// An expression's memory after the newest sample (der, integ, …; 0.999.148).
    memory: crate::scope_expr::Memory,
    /// Lines the values should stay between (0.999.166).
    pub limits: Limits,
    /// Shown in a unit between two points (0.999.205); recorded channels only.
    pub scale: Option<crate::scope_filter::Scale>,
    /// Shown smoothed (0.999.205); recorded channels only.
    pub smoothing: Option<crate::scope_filter::Smoothing>,
    /// The recorded values while the channel is scaled or smoothed; `values` then holds what
    /// is shown, which the plot, cursors, statistics, analysis and math channels use.
    raw: Option<VecDeque<f64>>,
    /// The instrument it comes from (0.999.371); the path is `<instrument>.<channel>`.
    pub instrument: Option<String>,
    /// The instrument's unit.
    pub unit: String,
}

impl Channel {
    fn new(path: &str, kind: &str) -> Self {
        Self { path: path.into(), kind: kind.into(), visible: true, math: None, memory: Default::default(), limits: Limits::default(), scale: None, smoothing: None, raw: None, instrument: None, unit: String::new() }
    }

    /// The unit of the shown values: the scale's, or the instrument's.
    fn shown_unit(&self) -> &str {
        self.shown_scale().map_or(self.unit.as_str(), |s| s.unit.as_str())
    }

    /// The scale and the smoothing that are switched on and make sense for it.
    fn shown_scale(&self) -> Option<&crate::scope_filter::Scale> {
        self.scale.as_ref().filter(|s| s.valid() && self.math.is_none() && self.kind != "BOOL" && self.kind != "TIME")
    }

    fn shown_smoothing(&self) -> Option<&crate::scope_filter::Smoothing> {
        self.smoothing.as_ref().filter(|s| s.valid() && self.math.is_none() && self.kind != "BOOL")
    }

    /// Whether what is shown differs from what was recorded.
    fn transformed(&self) -> bool {
        self.shown_scale().is_some() || self.shown_smoothing().is_some()
    }

    /// The type its shown values are written as: a scaled or averaged number has decimals.
    fn shown_kind(&self) -> &str {
        use crate::scope_filter::Filter;
        if self.kind == "TIME" || self.kind == "BOOL" {
            return &self.kind;
        }
        if self.shown_scale().is_some() || self.shown_smoothing().is_some_and(|s| s.filter != Filter::Median) {
            return "LREAL";
        }
        &self.kind
    }

    /// A value as shown, with the scale's unit; a scaled one with the decimals one raw step
    /// gives (2000 ppm over 32760: 0.06 ppm, two decimals), one more when averaged.
    fn text(&self, value: f64) -> String {
        use crate::scope_filter::Filter;
        let Some(scale) = self.shown_scale() else { return self.text_as(self.shown_kind(), value) };
        if !value.is_finite() {
            return "—".into();
        }
        let step = ((scale.high - scale.low) / (scale.raw_high - scale.raw_low)).abs();
        let mut decimals = if step >= 1. || step == 0. { 0 } else { (-step.log10()).ceil() as usize };
        if self.shown_smoothing().is_some_and(|s| s.filter != Filter::Median) {
            decimals += 1;
        }
        let text = format!("{value:.0$}", decimals.min(6));
        if scale.unit.is_empty() { text } else { format!("{text} {}", scale.unit) }
    }

    /// A value written as `kind`, with the scale's unit.
    fn text_as(&self, kind: &str, value: f64) -> String {
        let text = value_text(kind, value);
        match Some(self.shown_unit()).filter(|u| !u.is_empty()) {
            Some(unit) if value.is_finite() => format!("{text} {unit}"),
            _ => text,
        }
    }

    /// The scale and the smoothing in a few words, for the channel's card.
    fn transform_text(&self) -> Option<String> {
        let mut parts = Vec::new();
        if let Some(scale) = self.shown_scale() {
            let unit = if scale.unit.is_empty() { String::new() } else { format!(" {}", scale.unit) };
            parts.push(format!("{}–{} → {}–{}{unit}", number_text(scale.raw_low), number_text(scale.raw_high), number_text(scale.low), number_text(scale.high)));
        }
        if let Some(smoothing) = self.shown_smoothing() {
            parts.push(format!("{} {} s", crate::i18n::tr(smoothing.filter.label()), number_text(smoothing.seconds)));
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
    }
}

/// A channel's lower and upper limit, drawn as dashed lines (0.999.166).
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Limits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high: Option<f64>,
}

impl Limits {
    pub fn is_none(&self) -> bool {
        self.low.is_none() && self.high.is_none()
    }

    /// Whether `v` is outside them.
    fn outside(&self, v: f64) -> bool {
        self.low.is_some_and(|l| v < l) || self.high.is_some_and(|h| v > h)
    }
}

/// At most this many math channels.
const MAX_MATH: usize = 8;

/// The functions over time a channel's right-click menu offers (0.999.149).
const OVER_TIME: [(&str, &str); 4] = [("avg", "Mean over time"), ("rms", "RMS over time"), ("std", "AC RMS over time"), ("freq", "Frequency over time")];

/// What the plot shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    /// The channels over time.
    Time,
    /// One channel against the others.
    Xy,
    /// The amplitude spectrum.
    Fft,
    /// The spectrum over time (0.999.150).
    Spectrogram,
}

/// The spectrogram's sizes of spectrum and ranges in dB.
const SPECTROGRAM_SIZES: [usize; 7] = [64, 128, 256, 512, 1024, 2048, 4096];
const SPECTROGRAM_RANGES: [f64; 4] = [40., 60., 80., 100.];

/// What the spectrogram's picture depends on: the samples' revision, the rows in view, the
/// channel, the size, the columns and pixel rows, the range in dB, the band of frequencies and
/// whether the axis is logarithmic.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SpectrogramKey {
    revision: u64,
    rows: (usize, usize),
    channel: usize,
    size: usize,
    columns: usize,
    height: usize,
    range: u64,
    band: Option<(u64, u64)>,
    log: bool,
}

/// The spectrogram's frequency axis (0.999.153): from `low` to `high` Hz, linear or
/// logarithmic.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FreqAxis {
    low: f64,
    high: f64,
    log: bool,
}

impl FreqAxis {
    /// Where `f` sits, from 0 at the bottom to 1 at the top.
    fn unit(&self, f: f64) -> f64 {
        if self.log {
            (f.max(1e-12).ln() - self.low.ln()) / (self.high.ln() - self.low.ln())
        } else {
            (f - self.low) / (self.high - self.low)
        }
    }

    /// The frequency at `unit` (0 the bottom, 1 the top).
    fn frequency(&self, unit: f64) -> f64 {
        if self.log {
            (self.low.ln() + unit * (self.high.ln() - self.low.ln())).exp()
        } else {
            self.low + unit * (self.high - self.low)
        }
    }

    /// Marks on the axis: about `count` when linear, 1, 2 and 5 of each decade when
    /// logarithmic (only the 1s when those are too many).
    fn ticks(&self, count: usize) -> Vec<f64> {
        if !self.log {
            return ticks(self.low, self.high, count);
        }
        let decades = self.low.log10().floor() as i32..=self.high.log10().ceil() as i32;
        let within = |marks: &[f64]| -> Vec<f64> {
            decades.clone().flat_map(|k| marks.iter().map(move |m| m * 10_f64.powi(k))).filter(|f| *f >= self.low * 0.999 && *f <= self.high * 1.001).collect()
        };
        let all = within(&[1., 2., 5.]);
        if all.len() > count.max(2) * 2 { within(&[1.]) } else { all }
    }
}

/// The spectrogram of the samples in view, kept while they stay the same, and its picture.
struct SpectrogramView {
    key: SpectrogramKey,
    /// The frequencies shown, bottom to top.
    axis: FreqAxis,
    /// Seconds of the first spectrum's middle and between two.
    start: f64,
    step: f64,
    data: Option<crate::scope_math::Spectrogram>,
    /// The highest level in dB, the top of the colours.
    top: f64,
    texture: Option<egui::TextureHandle>,
}

/// A colour for `level` from 0 (quiet) to 1 (loud): dark violet through red to light yellow.
fn heat(level: f64) -> Color32 {
    const STOPS: [(f64, [f32; 3]); 5] = [(0., [0., 0., 4.]), (0.25, [80., 18., 123.]), (0.5, [182., 54., 121.]), (0.75, [251., 136., 97.]), (1., [252., 253., 191.])];
    let level = if level.is_nan() { 0. } else { level.clamp(0., 1.) };
    let at = STOPS.iter().position(|s| s.0 >= level).unwrap_or(4).max(1);
    let ((a, ca), (b, cb)) = (STOPS[at - 1], STOPS[at]);
    let k = ((level - a) / (b - a)) as f32;
    let mix = |i: usize| (ca[i] + (cb[i] - ca[i]) * k).round() as u8;
    Color32::from_rgb(mix(0), mix(1), mix(2))
}

/// A recording to compare with, drawn faintly under the channels of the same name.
struct Reference {
    name: String,
    /// Seconds from its own zero.
    times: Vec<f64>,
    columns: Vec<(String, String, Vec<f64>)>,
    /// Seconds it is moved along the time axis.
    shift: f64,
}

impl Reference {
    fn column(&self, path: &str) -> Option<&[f64]> {
        self.columns.iter().find(|c| c.0 == path).map(|c| c.2.as_slice())
    }

    /// The value of `path` at `t` seconds on the axis (after the shift).
    fn value_at(&self, path: &str, t: f64) -> Option<f64> {
        let values = self.column(path)?;
        let t = t - self.shift;
        let at = self.times.partition_point(|&s| s < t);
        let candidates = [at.saturating_sub(1), at.min(self.times.len().checked_sub(1)?)];
        let row = candidates.into_iter().min_by(|&a, &b| (self.times[a] - t).abs().total_cmp(&(self.times[b] - t).abs()))?;
        values.get(row).copied()
    }
}

/// What the stats between the cursors depend on: the samples' revision, the range of rows and
/// the number of channels.
type StatsKey = (u64, usize, usize, usize);

/// What the power per harmonic depends on: the samples' revision, the range of rows, the
/// voltage and the current.
type HarmonicsKey = (u64, usize, usize, Vec<Option<(usize, usize)>>);

/// The spectra of the visible analog channels, kept while the samples stay the same.
struct Spectra {
    key: (u64, usize, usize, Vec<usize>),
    /// Bin width in Hz, samples used.
    df: f64,
    samples: usize,
    channels: Vec<(usize, Vec<f64>)>,
}

/// A recording as a file (`.pscope`, JSON).
#[derive(serde::Serialize, serde::Deserialize)]
struct ScopeFile {
    format: u32,
    application: String,
    saved_ms: u64,
    #[serde(default)]
    program: String,
    #[serde(default)]
    task: String,
    #[serde(default)]
    period_ns: u64,
    /// The zero of the time axis; `triggered`: it is a trigger's moment.
    origin_ns: u64,
    #[serde(default)]
    triggered: bool,
    channels: Vec<FileChannel>,
    times_ns: Vec<u64>,
    /// The recorded channels' values (not the math channels').
    #[serde(deserialize_with = "plc_runtime_client::scope::nullable")]
    values: Vec<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    events: Vec<ScopeEvent>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct FileChannel {
    path: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    math: Option<Math>,
    #[serde(default, skip_serializing_if = "Limits::is_none")]
    limits: Limits,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scale: Option<crate::scope_filter::Scale>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    smoothing: Option<crate::scope_filter::Smoothing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    instrument: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    unit: String,
    /// Kept, but not drawn until its eye is chosen (0.999.381).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    hidden: bool,
}

/// A channel of a recording made without the scope.
#[derive(Clone, Debug)]
pub(crate) struct RecordedChannel {
    pub path: String,
    pub kind: String,
    pub math: Option<Math>,
    pub limits: Limits,
    pub scale: Option<crate::scope_filter::Scale>,
    pub smoothing: Option<crate::scope_filter::Smoothing>,
    pub unit: String,
    pub hidden: bool,
}

impl RecordedChannel {
    pub fn new(path: &str, kind: &str) -> Self {
        Self { path: path.into(), kind: kind.into(), math: None, limits: Limits::default(), scale: None, smoothing: None, unit: String::new(), hidden: false }
    }
    pub fn of(channel: &crate::scope_trace::TraceChannel) -> Self {
        Self { math: channel.math.clone(), limits: channel.limits, scale: channel.scale.clone(), smoothing: channel.smoothing, unit: channel.unit.clone(), hidden: !channel.visible, ..Self::new(&channel.path, &channel.kind) }
    }
}

/// A recording made without the scope, for a `.pscope` file: the time axis begins at 0, and
/// `values` are those of the channels without math.
pub(crate) struct Recording {
    pub program: String,
    pub task: String,
    pub period_ns: u64,
    pub channels: Vec<RecordedChannel>,
    pub times_ns: Vec<u64>,
    pub values: Vec<Vec<f64>>,
    pub events: Vec<ScopeEvent>,
}

impl Recording {
    pub fn text(self) -> Result<String, String> {
        // The channels with samples first, as the file has them.
        let (recorded, math): (Vec<_>, Vec<_>) = self.channels.into_iter().partition(|c| c.math.is_none());
        let channel = |c: RecordedChannel| FileChannel { path: c.path, kind: c.kind, math: c.math, limits: c.limits, scale: c.scale, smoothing: c.smoothing, instrument: None, unit: c.unit, hidden: c.hidden };
        // A REAL is written as short as it is exact; as LREAL it has nine digits more of nothing.
        let mut values = self.values;
        for (column, _) in values.iter_mut().zip(&recorded).filter(|(_, c)| c.kind == "REAL") {
            for value in column.iter_mut().filter(|v| v.is_finite()) {
                *value = (*value as f32).to_string().parse().unwrap_or(*value);
            }
        }
        let file = ScopeFile {
            format: 1,
            application: format!("Procerion Studio {}", env!("CARGO_PKG_VERSION")),
            saved_ms: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64),
            program: self.program,
            task: self.task,
            period_ns: self.period_ns,
            origin_ns: 0,
            triggered: false,
            channels: recorded.into_iter().chain(math).map(channel).collect(),
            times_ns: self.times_ns,
            values,
            events: self.events,
        };
        serde_json::to_string(&file).map_err(|e| e.to_string())
    }
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    Idle,
    Starting,
    Recording { id: u64, after: u64, task: String, period_ns: u64 },
    Stopped,
}

pub struct Scope {
    pub channels: Vec<Channel>,
    /// The build the channels belong to.
    program: String,
    /// The variables of that build with their types, for the view templates.
    variables: Vec<(String, String)>,
    /// The task to record after; none: the bus cycle task.
    pub task: Option<String>,
    pub every: u32,
    pub buffer: u32,
    state: State,
    inflight: bool,
    /// When the request in flight was sent; one without an answer for long is given up.
    asked: Option<Instant>,
    polled: Option<Instant>,
    start_requested: bool,
    stop_requested: bool,
    /// The first sample's time, the zero of the time axis.
    origin: Option<u64>,
    times: VecDeque<u64>,
    values: Vec<VecDeque<f64>>,
    lost: u64,
    /// The visible time range in seconds from `origin`.
    view: (f64, f64),
    follow: bool,
    /// Seconds in view while following.
    window: f64,
    separate: bool,
    cursors: [Option<f64>; 2],
    /// Which cursor the next click in the plot places.
    placing: Option<usize>,
    dragging_cursor: Option<usize>,
    message: String,
    pub popout: bool,
    id: u64,
    /// The trigger to start with (Studio 0.999.135, runtime v0.26.0).
    pub trigger: TriggerSettings,
    /// The runtime offers triggers (`capabilities.scope_trigger`).
    pub trigger_supported: bool,
    /// The runtime offers auto and overrun triggers (`capabilities.scope_auto`, v0.61.0).
    pub auto_supported: bool,
    /// Why the window shown was kept, when not by the trigger: `auto` or `overrun`.
    frame_reason: Option<String>,
    /// The running recording is triggered: windows instead of a stream.
    triggered: bool,
    /// Windows received, windows dropped, and whether it waits for the trigger.
    windows: u64,
    windows_lost: u64,
    armed: Option<bool>,
    /// The black box set up for the PLC (Studio 0.999.136, runtime v0.27.0): sent as
    /// `blackbox.json` with the next upload, kept in the project.
    pub black_box: Option<BlackBoxConfig>,
    /// The runtime keeps a black box (`capabilities.blackbox`).
    pub blackbox_supported: bool,
    /// The runtime takes notes at a sample of a recording (`capabilities.user_notes`).
    pub notes_supported: bool,
    /// The PLC's scope recording the samples shown came from; none for a file.
    recording_id: Option<u64>,
    blackbox_panel: bool,
    /// The toolbar groups' widths in the frame before (0.999.162).
    toolbar_widths: [f32; 5],
    /// When the recording started (Studio's clock), or the file it came from and when that was
    /// saved (0.999.163).
    started_ms: Option<u64>,
    opened: Option<(String, Option<u64>)>,
    blackbox_list: Option<BlackBoxList>,
    /// Black box requests waiting for the connection.
    queued: VecDeque<(&'static str, Value)>,
    /// When to ask for the list again (after a save, which is written a little later).
    refresh_at: Option<Instant>,
    /// The trigger level is drawn (a triggered recording, not a black box one opened).
    show_level: bool,
    /// Writes, forces, releases and overruns in the samples (runtime v0.28.0).
    events: Vec<ScopeEvent>,
    pub show_events: bool,
    pub mode: ViewMode,
    /// The XY view's X channel.
    xy_x: usize,
    fft_db: bool,
    /// The harmonics as bars instead of the spectrum (0.999.158).
    fft_bars: bool,
    /// EN 50160's limits over the voltage bars (0.999.159).
    /// The limits over the bars: for the voltage (EN 50160 from 0.999.159, IEC 61000-2-2) and
    /// for the current (IEC 61000-3-2, 0.999.164).
    voltage_limits: VoltageLimits,
    current_limits: CurrentLimits,
    /// The FFT view's frequency range in Hz; none: up to half the sample rate.
    fft_view: Option<(f64, f64)>,
    spectra: Option<Spectra>,
    /// The spectrogram's channel, size of spectrum and range in dB (0.999.150).
    spectrogram_channel: usize,
    spectrogram_size: usize,
    spectrogram_range: f64,
    spectrogram: Option<SpectrogramView>,
    /// The band of frequencies shown (none: all) and a logarithmic axis (0.999.153).
    spectrogram_band: Option<(f64, f64)>,
    spectrogram_log: bool,
    /// Each channel's stats between the cursors (0.999.140), kept while the samples, the
    /// cursors and the channels stay the same.
    stats: Option<(StatsKey, Vec<Option<crate::scope_math::Stats>>)>,
    /// The voltage and the current for the power per harmonic (0.999.155), and what it gave
    /// for the samples, the rows and the two channels.
    harmonic_u: Option<String>,
    harmonic_i: Option<String>,
    /// Three-phase (0.999.157): L1 above, L2 and L3 here, and the phase the table shows (3: the
    /// sum).
    three_phase: bool,
    harmonic_more: [(Option<String>, Option<String>); 2],
    harmonic_shown: usize,
    harmonics: Option<(HarmonicsKey, Vec<Option<crate::scope_math::Harmonics>>)>,
    reference: Option<Reference>,
    /// The math channel being edited (its index), or a new one (`channels.len()`).
    math_editor: Option<(usize, Math)>,
    /// The events list's search (0.999.143): kept events have it in their name or text.
    event_filter: String,
    /// Kinds of event left out of the list and of previous and next (0.999.145).
    hidden_kinds: std::collections::BTreeSet<String>,
    /// The event last jumped to, drawn solid until another (its time and kind).
    selected_event: Option<(u64, String)>,
    /// The variables something writes over and over (`repeated_writes`), with how many events they
    /// were found among; their writes are only listed when asked for.
    repeated: (usize, std::collections::BTreeSet<String>),
    show_repeated: bool,
    /// The note being written or changed (0.999.141).
    note_editor: Option<NoteEdit>,
    /// Where the plot was right-clicked (seconds), and the note there, if any.
    menu_at: Option<(f64, Option<usize>)>,
    /// Counts changes to the samples, so the spectra know when to be worked out again.
    revision: u64,
    /// Counts recordings: another one was started or opened, or a triggered window came.
    generation: u64,
    /// The task and period the samples came from, for a saved file.
    source: (String, u64),
    /// The PLC's trace objects (0.999.192), the one the scope was set up from, a new one's name
    /// being written, and a trace chosen in the bar for the runtime panel to open.
    pub traces: Vec<crate::scope_trace::Trace>,
    pub active_trace: Option<usize>,
    trace_draft: Option<String>,
    trace_request: Option<usize>,
    /// Views of one's own beside the plots, with panels of the scope and of analyses (0.999.357).
    pub boards: crate::scope_views::Boards,
    /// What the plots showed when a view was opened, to come back to (0.999.368).
    away: Option<Away>,
    /// Records to compare: of relays, saved ones and what is shown (0.999.358).
    pub records: crate::records::Records,
    /// Measuring instruments beside the PLC (0.999.371).
    pub instruments: Instruments,
    /// Sensors against a reference and the airflow per valve (0.999.373).
    pub commissioning: crate::commissioning_ui::Commissioning,
}

/// The samples a reading is the mean of.
pub(crate) struct Stretch {
    pub rows: std::ops::Range<usize>,
    pub seconds: f64,
    /// The whole time asked for is there.
    pub full: bool,
    /// They are coming in now; otherwise between cursors A and B.
    pub live: bool,
    /// The file the recording was opened from.
    pub from: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerMode {
    Off,
    /// A window at every trigger.
    Normal,
    /// One window, then the recording ends.
    Single,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TriggerSettings {
    pub mode: TriggerMode,
    /// An index into the channels.
    pub channel: usize,
    pub edge: Edge,
    pub level: f64,
    /// Percent of the window before the trigger.
    pub pre: u32,
    /// The window in samples.
    pub window: u32,
    /// The channel crossing the level, or an overrun of the task (0.999.244, runtime v0.61.0).
    pub source: TriggerSource,
    /// A window also when nothing triggers for one (0.999.244, runtime v0.61.0).
    pub auto: bool,
}

impl Default for TriggerSettings {
    fn default() -> Self {
        Self { mode: TriggerMode::Off, channel: 0, edge: Edge::Rising, level: 0.5, pre: 20, window: 1000, source: TriggerSource::Channel, auto: false }
    }
}

impl TriggerSettings {
    /// The level is on a channel (not an overrun trigger).
    pub fn on_channel(&self) -> bool {
        self.mode != TriggerMode::Off && self.source == TriggerSource::Channel
    }
}

impl Default for Scope {
    fn default() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self {
            channels: Vec::new(),
            program: String::new(),
            variables: Vec::new(),
            task: None,
            every: 1,
            buffer: 100_000,
            state: State::Idle,
            inflight: false,
            asked: None,
            polled: None,
            start_requested: false,
            stop_requested: false,
            origin: None,
            times: VecDeque::new(),
            values: Vec::new(),
            lost: 0,
            view: (0., 10.),
            follow: true,
            window: 10.,
            away: None,
            separate: false,
            cursors: [None, None],
            placing: None,
            dragging_cursor: None,
            message: String::new(),
            popout: false,
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            trigger: TriggerSettings::default(),
            trigger_supported: false,
            auto_supported: false,
            frame_reason: None,
            triggered: false,
            windows: 0,
            windows_lost: 0,
            armed: None,
            black_box: None,
            blackbox_supported: false,
            notes_supported: false,
            recording_id: None,
            blackbox_panel: false,
            toolbar_widths: [0.; 5],
            started_ms: None,
            opened: None,
            blackbox_list: None,
            queued: VecDeque::new(),
            refresh_at: None,
            show_level: true,
            events: Vec::new(),
            show_events: true,
            mode: ViewMode::Time,
            xy_x: 0,
            fft_db: false,
            fft_bars: false,
            voltage_limits: VoltageLimits::None,
            current_limits: CurrentLimits::None,
            fft_view: None,
            spectra: None,
            spectrogram_channel: 0,
            spectrogram_size: 256,
            spectrogram_range: 80.,
            spectrogram: None,
            spectrogram_band: None,
            spectrogram_log: false,
            stats: None,
            harmonic_u: None,
            harmonic_i: None,
            three_phase: false,
            harmonic_more: Default::default(),
            harmonic_shown: 0,
            harmonics: None,
            reference: None,
            math_editor: None,
            note_editor: None,
            event_filter: String::new(),
            hidden_kinds: std::collections::BTreeSet::new(),
            selected_event: None,
            repeated: Default::default(),
            show_repeated: false,
            menu_at: None,
            revision: 0,
            generation: 0,
            source: (String::new(), 0),
            traces: Vec::new(),
            active_trace: None,
            trace_draft: None,
            trace_request: None,
            boards: Default::default(),
            records: crate::records::Records::new(),
            instruments: Default::default(),
            commissioning: Default::default(),
        }
    }
}

/// How an edge reads in the status line.
fn edge_text(edge: Edge) -> &'static str {
    crate::i18n::tr(match edge {
        Edge::Rising => "rising through",
        Edge::Falling => "falling through",
        Edge::Both => "crossing",
    })
}

/// A channel's colour, distinct for 16 channels and readable on both themes.
pub(crate) fn color(index: usize) -> Color32 {
    const COLORS: [[u8; 3]; 16] = [
        [0, 114, 189], [217, 83, 25], [119, 172, 48], [126, 47, 142],
        [77, 190, 238], [162, 20, 47], [237, 177, 32], [0, 150, 136],
        [233, 30, 99], [96, 125, 139], [255, 112, 67], [63, 81, 181],
        [139, 195, 74], [121, 85, 72], [0, 188, 212], [205, 220, 57],
    ];
    let [r, g, b] = COLORS[index % COLORS.len()];
    let c = Color32::from_rgb(r, g, b);
    if crate::theme::light() { c } else { c.lerp_to_gamma(Color32::WHITE, 0.25) }
}

fn plottable(kind: &str) -> bool {
    matches!(
        kind,
        "BOOL" | "SINT" | "USINT" | "INT" | "UINT" | "DINT" | "UDINT" | "LINT" | "ULINT" | "REAL" | "LREAL" | "TIME" | "BYTE" | "WORD" | "DWORD" | "LWORD"
    )
}

/// About `count` round values from `min` to `max` (1, 2 or 5 times a power of ten).
pub(crate) fn ticks(min: f64, max: f64, count: usize) -> Vec<f64> {
    if max <= min || !min.is_finite() || !max.is_finite() {
        return vec![min];
    }
    let raw = (max - min) / count.max(1) as f64;
    let power = 10f64.powf(raw.log10().floor());
    let step = [1., 2., 5., 10.].into_iter().map(|m| m * power).find(|s| *s >= raw).unwrap_or(10. * power);
    let mut value = (min / step).ceil() * step;
    let mut out = Vec::new();
    while value <= max + step * 1e-9 && out.len() < 100 {
        out.push(if value.abs() < step * 1e-9 { 0. } else { value });
        value += step;
    }
    out
}

/// The marks of a time axis: whole minutes, hours and days when minutes or more are shown.
pub(crate) fn time_ticks(start: f64, end: f64, count: usize) -> Vec<f64> {
    const STEPS: [f64; 17] = [10., 15., 30., 60., 120., 300., 600., 900., 1800., 3600., 7200., 10800., 21600., 43200., 86400., 172800., 604800.];
    let step = STEPS.into_iter().find(|s| *s * count.max(1) as f64 >= end - start);
    let Some(step) = step.filter(|_| end - start > 120.) else { return ticks(start, end, count) };
    let first = (start / step).ceil() as i64;
    (first..=(end / step).floor() as i64).map(|n| n as f64 * step).collect()
}

/// A time on the axis: as [`time_text`], but 1:05:00 when minutes or more are shown.
pub(crate) fn axis_time(seconds: f64, span: f64) -> String {
    if span <= 120. {
        return time_text(seconds, span);
    }
    let whole = seconds.abs().round() as u64;
    let sign = if seconds < 0. && whole > 0 { "-" } else { "" };
    let (days, hours, minutes, rest) = (whole / 86400, whole / 3600 % 24, whole / 60 % 60, whole % 60);
    match (days, hours) {
        (0, 0) => format!("{sign}{minutes}:{rest:02}"),
        (0, _) => format!("{sign}{hours}:{minutes:02}:{rest:02}"),
        _ => format!("{sign}{days} d {hours}:{minutes:02}"),
    }
}

/// A time in seconds, in s or ms as the span asks.
pub(crate) fn time_text(seconds: f64, span: f64) -> String {
    if span < 2. {
        format!("{:.0} ms", seconds * 1000.)
    } else if span < 20. {
        format!("{seconds:.1} s")
    } else {
        format!("{seconds:.0} s")
    }
}

/// The scale in a channel's menu (0.999.205): two points and a unit.
/// What was chosen in a channel's menu (0.999.206: from the card's button as well as a right click).
#[derive(Default)]
struct ChannelChoice {
    over_time: Option<(usize, &'static str)>,
    transform: Option<usize>,
    power: Option<(usize, usize)>,
}

/// The menu of a recorded or math channel: analysis over time, scale and smoothing, limits and
/// power with another channel.
fn channel_menu(ui: &mut egui::Ui, index: usize, channel: &mut Channel, value: Option<f64>, analog: &[(usize, String)], choice: &mut ChannelChoice) {
    let ChannelChoice { over_time, transform, power } = choice;
    for (func, label) in OVER_TIME {
        if ui.button(crate::i18n::tr(label)).clicked() {
            *over_time = Some((index, func));
            procerion_ui::menu::close(ui);
        }
    }
    // 0.999.160: the distortion in blocks of 10 periods.
    if channel.kind != "BOOL" && ui.button(crate::i18n::tr("THD over time")).clicked() {
        *over_time = Some((index, "thd"));
        procerion_ui::menu::close(ui);
    }
    // 0.999.165: flicker from a voltage.
    if channel.kind != "BOOL" {
        for (func, label) in [("pinst", "Flicker over time (Pinst)"), ("pst", "Flicker severity (Pst, 10 min)")] {
            if ui.button(crate::i18n::tr(label)).clicked() {
                *over_time = Some((index, func));
                procerion_ui::menu::close(ui);
            }
        }
    }
    // 0.999.205: shown in a unit, and smoothed.
    if channel.math.is_none() && channel.kind != "BOOL" {
        let before = (channel.scale.clone(), channel.smoothing);
        ui.separator();
        if channel.kind != "TIME" {
            scale_menu(ui, &mut channel.scale);
        }
        smoothing_menu(ui, &mut channel.smoothing);
        if (channel.scale.clone(), channel.smoothing) != before {
            *transform = Some(index);
        }
    }
    // 0.999.166: the limits, as dashed lines.
    if channel.kind != "BOOL" {
        ui.separator();
        ui.label(egui::RichText::new(crate::i18n::tr("Limits")).strong());
        let shown = value.unwrap_or(0.);
        for (label, limit) in [("Upper", &mut channel.limits.high), ("Lower", &mut channel.limits.low)] {
            ui.horizontal(|ui| {
                let mut on = limit.is_some();
                if ui.checkbox(&mut on, crate::i18n::tr(label)).changed() {
                    *limit = on.then_some(shown);
                }
                if let Some(level) = limit {
                    let speed = (level.abs() * 0.01).max(0.01);
                    ui.add(egui::DragValue::new(level).speed(speed));
                }
            });
        }
    }
    // This one as the voltage, the other as the current.
    if channel.kind != "BOOL" && analog.len() > 1 {
        ui.separator();
        procerion_ui::menu::button(ui, crate::i18n::tr("Power with current"), |ui| {
            for (other, path) in analog.iter().filter(|(other, _)| *other != index) {
                if ui.button(path).on_hover_text(crate::i18n::tr("Active power and power factor, this channel as the voltage")).clicked() {
                    *power = Some((index, *other));
                    procerion_ui::menu::close(ui);
                }
            }
        });
    }
}

fn scale_menu(ui: &mut egui::Ui, scale: &mut Option<crate::scope_filter::Scale>) {
    let tr = crate::i18n::tr;
    let mut on = scale.is_some();
    if ui.checkbox(&mut on, tr("Scale to a unit")).on_hover_text(tr("Shows the raw value in a unit, on a straight line through two points: for example 0 → 0 ppm and 32760 → 2000 ppm")).changed() {
        *scale = on.then(crate::scope_filter::Scale::default);
    }
    let Some(scale) = scale else { return };
    egui::Grid::new("scope-scale").num_columns(3).show(ui, |ui| {
        crate::theme::note(ui, "");
        crate::theme::note(ui, tr("Raw"));
        crate::theme::note(ui, tr("Shown"));
        ui.end_row();
        for (label, raw, shown) in [("Point 1", &mut scale.raw_low, &mut scale.low), ("Point 2", &mut scale.raw_high, &mut scale.high)] {
            ui.label(tr(label));
            for value in [raw, shown] {
                let speed = (value.abs() * 0.001).max(0.01);
                ui.add(egui::DragValue::new(value).speed(speed));
            }
            ui.end_row();
        }
        ui.label(tr("Unit"));
        let mut unit = scale.unit.clone();
        if ui.add(crate::theme::field(&mut unit).desired_width(82.).hint_text(crate::theme::hint("ppm"))).changed() {
            scale.unit = crate::scope_filter::Scale::clean_unit(&unit);
        }
        ui.end_row();
    });
    if !scale.valid() {
        ui.colored_label(crate::theme::error(), tr("The two raw values must differ."));
    }
}

/// The smoothing in a channel's menu (0.999.205).
fn smoothing_menu(ui: &mut egui::Ui, smoothing: &mut Option<crate::scope_filter::Smoothing>) {
    use crate::scope_filter::{Filter, Smoothing, MAX_SECONDS};
    let tr = crate::i18n::tr;
    let mut on = smoothing.is_some();
    if ui.checkbox(&mut on, tr("Smooth")).on_hover_text(tr("Only how it is shown: the recording, the trigger and the black box keep the raw values")).changed() {
        *smoothing = on.then(Smoothing::default);
    }
    let Some(smoothing) = smoothing else { return };
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("scope-smoothing")
            .selected_text(tr(smoothing.filter.label()))
            .show_ui(ui, |ui| {
                for filter in Filter::ALL {
                    let hover = match filter {
                        Filter::Median => tr("The middle value of the window: removes short spikes and dips, and keeps steps sharp and on time"),
                        Filter::Mean => tr("The mean of the window, centred on each sample"),
                        Filter::Lowpass => tr("A first-order low-pass with the time as its time constant; it lags as a filter in the PLC would"),
                    };
                    ui.selectable_value(&mut smoothing.filter, filter, tr(filter.label())).on_hover_text(hover);
                }
            });
        let caption = if smoothing.filter == Filter::Lowpass { tr("Time constant") } else { tr("Window") };
        ui.label(caption);
        ui.add(egui::DragValue::new(&mut smoothing.seconds).range(0.001..=MAX_SECONDS).speed(0.05).suffix(" s"));
    });
    ui.checkbox(&mut smoothing.show_raw, tr("Show the raw curve faintly"));
}

fn value_text(kind: &str, value: f64) -> String {
    if !value.is_finite() {
        return "—".into();
    }
    match kind {
        "BOOL" => if value != 0. { "TRUE".into() } else { "FALSE".into() },
        "REAL" | "LREAL" => format!("{value:.4}"),
        "TIME" => format!("{} ms", (value / 1e3).round() / 1e3),
        _ => format!("{value:.0}"),
    }
}

/// The variable a write went to.
fn written(event: &ScopeEvent) -> Option<&str> {
    (event.kind == "write").then(|| event.text.split(" := ").next().unwrap_or_default())
}

/// The variables written again and again, on average at least once a minute: an extension, an
/// OPC UA client or an HMI at its work. Single writes would drown among theirs.
fn repeated_writes(events: &[ScopeEvent]) -> std::collections::BTreeSet<String> {
    const LEAST: u64 = 20;
    let mut found: std::collections::HashMap<&str, (u64, u64, u64)> = std::collections::HashMap::new();
    for event in events {
        let Some(path) = written(event) else { continue };
        let (count, first, last) = found.entry(path).or_insert((0, event.time_ns, event.time_ns));
        *count += 1;
        (*first, *last) = ((*first).min(event.time_ns), (*last).max(event.time_ns));
    }
    found.into_iter().filter(|(_, (count, first, last))| *count >= LEAST && (last - first) / count < 60_000_000_000).map(|(path, _)| path.to_owned()).collect()
}

/// Events of one kind closer than this in the plot are one mark with their number.
const CROWDED: f32 = 14.;
/// So many together still have a line each.
const FEW: usize = 3;

/// The marks for events at `xs` (pixels, per kind): first and last pixel and how many.
fn crowds(mut xs: Vec<f32>) -> Vec<(f32, f32, usize)> {
    xs.sort_by(f32::total_cmp);
    let mut crowds: Vec<(f32, f32, usize)> = Vec::new();
    for x in xs {
        match crowds.last_mut() {
            Some((_, last, count)) if x - *last < CROWDED => (*last, *count) = (x, *count + 1),
            _ => crowds.push((x, x, 1)),
        }
    }
    crowds
}

/// What a channel's values are multiplied by on the scope's axis: a TIME comes in nanoseconds,
/// and stands in seconds beside the other channels instead of pressing them flat.
fn on_axis(kind: &str) -> f64 {
    if kind == "TIME" { 1e-9 } else { 1. }
}

/// An event's mark and colour.
fn event_mark(kind: &str) -> (&'static str, Color32) {
    match kind {
        "write" => ("W", crate::theme::accent()),
        "force" => ("F", crate::theme::warning()),
        "release" => ("R", crate::theme::muted()),
        "overrun" => ("!", crate::theme::error()),
        "upload" => ("U", crate::theme::success()),
        "alarm" => ("A", crate::theme::error()),
        "note" => ("N", crate::theme::text()),
        _ => ("•", crate::theme::muted()),
    }
}

/// What the scope remembers in the project (0.999.147): the kinds of event left out of the
/// list and the plot, and whether the events are hidden; from 0.999.156 also the spectrogram's
/// logarithmic axis and band, and the voltage and current for the power per harmonic (by
/// path). Kept per PLC; written only when something differs from the default, so older
/// Studios read the file as before.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ScopeView {
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub hidden_kinds: std::collections::BTreeSet<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_events: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub spectrogram_log: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spectrogram_band: Option<(f64, f64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harmonic_u: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harmonic_i: Option<String>,
    /// Three-phase, with L2 and L3 (0.999.157).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub three_phase: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harmonic_u2: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harmonic_i2: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harmonic_u3: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harmonic_i3: Option<String>,
    /// The harmonics as bars in the FFT view (0.999.158).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fft_bars: bool,
    /// EN 50160's limits over the bars (0.999.159); read only, as `voltage_limits` took over.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fft_limits: bool,
    /// The limits over the bars (0.999.164): «en50160» or «iec61000-2-2», and «a» to «d».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voltage_limits: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_limits: Option<String>,
    /// The view of one's own in front (0.999.357); none: the plots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<String>,
}

/// The kind of the scope's own notes (0.999.141): written in Studio, kept with the samples and
/// saved in a `.pscope` file; from 0.999.142 a new one also goes to the PLC's recordings when
/// the runtime takes it.
pub use plc_runtime_client::scope::EVENT_NOTE;

/// The plots' own time while a view is open. The length of time in view belongs to each view and
/// to the plots; the place in the recording is shared, so a view shows what the plots showed.
struct Away {
    window: f64,
    follow: bool,
    view: (f64, f64),
    /// The time in view when the view was opened; the same still: the user has not moved.
    opened: (f64, f64),
}

/// `span` seconds around the middle of `view`.
fn around(view: (f64, f64), span: f64) -> (f64, f64) {
    let middle = (view.0 + view.1) / 2.;
    (middle - span / 2., middle + span / 2.)
}

/// A note being written: the event it changes (none: a new one), its time and its text.
#[derive(Clone, Debug, PartialEq)]
struct NoteEdit {
    index: Option<usize>,
    time_ns: u64,
    text: String,
}

/// A note's text as kept: one line, at most 200 characters, trimmed.
fn note_text(text: &str) -> String {
    let line: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(plc_runtime_client::scope::MAX_NOTE_CHARS).collect();
    line.trim().to_owned()
}

/// A BOOL lane's name beside the plot: a long one keeps its end, where a path differs.
fn lane_name(path: &str) -> String {
    const ROOM: usize = 9;
    let count = path.chars().count();
    if count <= ROOM { path.to_owned() } else { format!("…{}", path.chars().skip(count - (ROOM - 1)).collect::<String>()) }
}

/// An expression that does what A op B did (0.999.148), so a switch keeps the choice.
fn expression_from(math: &Math, op: MathOp) -> String {
    let a = crate::scope_expr::quoted(&math.a);
    let core = match op {
        MathOp::Scale | MathOp::Expr => a,
        MathOp::Add => format!("{a} + {}", crate::scope_expr::quoted(&math.b)),
        MathOp::Sub => format!("{a} - {}", crate::scope_expr::quoted(&math.b)),
        MathOp::Mul => format!("{a} * {}", crate::scope_expr::quoted(&math.b)),
        MathOp::Div => format!("{a} / {}", crate::scope_expr::quoted(&math.b)),
    };
    let scaled = match (math.gain == 1., matches!(op, MathOp::Scale | MathOp::Expr)) {
        (true, _) => core,
        (false, true) => format!("{} * {core}", math.gain),
        (false, false) => format!("{} * ({core})", math.gain),
    };
    let o = math.offset;
    if o == 0. {
        scaled
    } else if o < 0. {
        format!("{scaled} - {}", -o)
    } else {
        format!("{scaled} + {o}")
    }
}

/// What an expression may hold, for the «?» beside it.
fn expression_help() -> String {
    format!(
        "{}\n\n{}\n\n{}\n\n{}\n\n{}",
        crate::i18n::tr("Channels by path (braces round other names), numbers, t (seconds), + - * / % ^, comparisons < <= > >= = <>, and or xor not."),
        crate::i18n::format("Functions: {}. der, delta, prev, integ, lowpass, rising and falling remember the samples before; avg, rms, std and freq take a window in seconds, e.g. rms(MAIN.A, 0.5).", &[&crate::scope_expr::function_names().join(", ")]),
        crate::i18n::tr("power, apparent, reactive, pf and phase take a voltage, a current and a window of whole periods, e.g. pf(MAIN.U, MAIN.I, 0.2): active, apparent and reactive power (positive inductive, negative capacitive), power factor, and the phase in degrees."),
        crate::i18n::tr("harm(x, n) and thd(x) work over blocks of 10 periods of x, as IEC 61000-4-7: the RMS of the n-th harmonic and the distortion in %, held until the next block."),
        crate::i18n::tr("pinst(u), pst(u) and plt(u) measure flicker from a voltage's waveform as IEC 61000-4-15 (230 V lamp, at least 8 samples a period): the instantaneous sensation, the short-term severity over 10 minutes (pst(u, 60): over a minute) and the long-term one from 12 of them.")
    )
}

fn event_name(kind: &str) -> &'static str {
    match kind {
        "write" => "Written",
        "force" => "Forced",
        "release" => "Released",
        "overrun" => "Overrun",
        "upload" => "New program",
        "alarm" => "Alarm",
        "note" => "Note",
        _ => "Event",
    }
}

/// The points of a line through `samples` (seconds, value; `count` of them, in time order):
/// each one while they are fewer than the pixel columns, else per column the first, lowest,
/// highest and last value, so no peak is lost. `step`: hold each value until the next.
pub(crate) fn trace(samples: impl Iterator<Item = (f64, f64)>, count: usize, area: Rect, start: f64, span: f64, y_of: impl Fn(f64) -> f32, step: bool) -> Vec<Pos2> {
    let columns = area.width().max(1.) as usize;
    let x_of = |t: f64| area.left() + ((t - start) / span) as f32 * area.width();
    let mut points: Vec<Pos2> = Vec::new();
    let sparse = count < columns;
    let mut column: Option<(usize, f64, f64, f64, f64)> = None;
    let flush = |points: &mut Vec<Pos2>, (c, first, min, max, last): (usize, f64, f64, f64, f64)| {
        let x = area.left() + c as f32 * area.width() / columns as f32;
        for v in [first, min, max, last] {
            points.push(egui::pos2(x, y_of(v)));
        }
    };
    for (t, v) in samples {
        if !v.is_finite() {
            continue;
        }
        if sparse {
            let p = egui::pos2(x_of(t), y_of(v));
            if step {
                if let Some(last) = points.last().copied() {
                    points.push(egui::pos2(p.x, last.y));
                }
            }
            points.push(p);
            continue;
        }
        let c = ((((t - start) / span) * columns as f64).clamp(-1., columns as f64) as isize).max(0) as usize;
        match &mut column {
            Some((current, _, min, max, last)) if *current == c => {
                *min = min.min(v);
                *max = max.max(v);
                *last = v;
            }
            _ => {
                if let Some(done) = column.take() {
                    flush(&mut points, done);
                }
                column = Some((c, v, v, v, v));
            }
        }
    }
    if let Some(done) = column {
        flush(&mut points, done);
    }
    points
}

/// Draws value ticks and labels on the left of `plot` for `lo..hi`.
pub(crate) fn value_axis(painter: &egui::Painter, plot: Rect, (lo, hi): (f64, f64), tint: Color32) {
    let grid = Stroke::new(1_f32, crate::theme::border().gamma_multiply(0.6));
    for v in ticks(lo, hi, ((plot.height() / 40.) as usize).max(2)) {
        let y = plot.bottom() - ((v - lo) / (hi - lo)) as f32 * plot.height();
        painter.line_segment([egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)], grid);
        painter.text(egui::pos2(plot.left() - 4., y), Align2::RIGHT_CENTER, number_text(v), FontId::proportional(11.), tint);
    }
}

/// Four significant digits.
/// A worked-out amount (a mean, an RMS) in a channel's unit, with the decimals it needs.
fn stat_text(kind: &str, value: f64) -> String {
    match kind {
        "TIME" if value.is_finite() => format!("{} ms", significant(value / 1e6)),
        _ if value.is_finite() => significant(value),
        _ => "—".into(),
    }
}

fn significant(v: f64) -> String {
    if v == 0. || !v.is_finite() {
        return number_text(v);
    }
    let decimals = (3 - v.abs().log10().floor() as i32).clamp(0, 6) as usize;
    format!("{v:.decimals$}")
}

/// The timeline's height under the plot (0.999.163).
const TIMELINE: f32 = 40.;

/// The view moved so it is centred on `t`, as wide as before.
fn timeline_jump((start, end): (f64, f64), t: f64) -> (f64, f64) {
    let half = (end - start) / 2.;
    (t - half, t + half)
}

/// A group of the toolbar under a small caption (0.999.162). It starts a new row when its
/// width from the frame before does not fit what is left of this one, else it follows a
/// separator.
fn toolbar_group(ui: &mut egui::Ui, width: &mut f32, caption: &str, first: bool, add: impl FnOnce(&mut egui::Ui)) {
    let at_start = ui.cursor().min.x <= ui.max_rect().left() + 1.;
    if !first && !at_start {
        // What is left of this row (available_width is the whole row in a wrapping layout).
        if *width > 0. && ui.available_size_before_wrap().x < *width + 12. {
            ui.end_row();
        } else {
            ui.separator();
        }
    }
    let response = ui
        .vertical(|ui| {
            ui.label(egui::RichText::new(caption).small().color(crate::theme::muted()));
            ui.horizontal(add);
        })
        .response;
    *width = response.rect.width();
}

/// The power per harmonic as tab-separated text (0.999.156): a heading, every harmonic, the
/// sums and the distortion, with a decimal point.
fn harmonics_table(h: &crate::scope_math::Harmonics) -> String {
    let mut lines = vec![["n", "Hz", "U", "I", "phase", "P", "Q"].join("\t")];
    for x in &h.list {
        lines.push(format!("{}\t{}\t{}\t{}\t{:.2}\t{}\t{}", x.order, x.order as f64 * h.fundamental, x.u, x.i, x.phase, x.p, x.q));
    }
    lines.push(format!("sum\t\t\t\t\t{}\t{}", h.list.iter().map(|x| x.p).sum::<f64>(), h.list.iter().map(|x| x.q).sum::<f64>()));
    lines.push(format!("THD U\t{}", h.thd_u));
    lines.push(format!("THD I\t{}", h.thd_i));
    lines.join("\n") + "\n"
}

/// EN 50160: the voltage harmonics allowed at the supply terminals in % of the fundamental, up
/// to the 25th (0.999.159); none for the fundamental and above the 25th.
fn en50160(order: usize) -> Option<f64> {
    match order {
        2 => Some(2.),
        3 | 7 => Some(5.),
        4 => Some(1.),
        5 => Some(6.),
        9 | 19 | 23 | 25 => Some(1.5),
        11 => Some(3.5),
        13 => Some(3.),
        15 | 21 => Some(0.5),
        17 => Some(2.),
        n if n % 2 == 0 && (6..=24).contains(&n) => Some(0.5),
        _ => None,
    }
}

/// EN 50160's limit for the voltage's total harmonic distortion, in %.
const EN50160_THD: f64 = 8.;

/// IEC 61000-2-2: the compatibility levels for voltage harmonics in public low-voltage networks
/// in % of the fundamental, up to the 50th (0.999.164).
fn iec61000_2_2(order: usize) -> Option<f64> {
    let h = order as f64;
    match order {
        2 => Some(2.),
        3 | 7 => Some(5.),
        4 => Some(1.),
        5 => Some(6.),
        6 | 8 => Some(0.5),
        9 => Some(1.5),
        11 => Some(3.5),
        13 => Some(3.),
        15 => Some(0.4),
        21 => Some(0.3),
        n if n % 2 == 1 && n % 3 == 0 && (23..=45).contains(&n) => Some(0.2),
        n if n % 2 == 1 && (17..=49).contains(&n) => Some(2.27 * 17. / h - 0.27),
        n if n % 2 == 0 && (10..=50).contains(&n) => Some(0.25 * 10. / h + 0.25),
        _ => None,
    }
}

/// The limits for the voltage harmonics drawn over the bars.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum VoltageLimits {
    #[default]
    None,
    En50160,
    Iec61000_2_2,
}

impl VoltageLimits {
    const ALL: [VoltageLimits; 3] = [VoltageLimits::None, VoltageLimits::En50160, VoltageLimits::Iec61000_2_2];

    fn name(self) -> &'static str {
        match self {
            VoltageLimits::None => "No limits",
            VoltageLimits::En50160 => "EN 50160",
            VoltageLimits::Iec61000_2_2 => "IEC 61000-2-2",
        }
    }

    fn key(self) -> Option<&'static str> {
        match self {
            VoltageLimits::None => None,
            VoltageLimits::En50160 => Some("en50160"),
            VoltageLimits::Iec61000_2_2 => Some("iec61000-2-2"),
        }
    }

    fn from_key(key: &str) -> Self {
        Self::ALL.into_iter().find(|l| l.key() == Some(key)).unwrap_or_default()
    }

    /// In % of the fundamental.
    fn limit(self, order: usize) -> Option<f64> {
        match self {
            VoltageLimits::None => None,
            VoltageLimits::En50160 => en50160(order),
            VoltageLimits::Iec61000_2_2 => iec61000_2_2(order),
        }
    }

    /// Both allow 8 % THD.
    fn thd(self) -> Option<f64> {
        (self != VoltageLimits::None).then_some(EN50160_THD)
    }
}

/// IEC 61000-3-2 class A: the harmonic currents one piece of equipment up to 16 A a phase may
/// draw, in amperes RMS.
fn class_a_amps(order: usize) -> Option<f64> {
    let h = order as f64;
    match order {
        2 => Some(1.08),
        3 => Some(2.30),
        4 => Some(0.43),
        5 => Some(1.14),
        6 => Some(0.30),
        7 => Some(0.77),
        9 => Some(0.40),
        11 => Some(0.33),
        13 => Some(0.21),
        n if n % 2 == 1 && (15..=39).contains(&n) => Some(0.15 * 15. / h),
        n if n % 2 == 0 && (8..=40).contains(&n) => Some(0.23 * 8. / h),
        _ => None,
    }
}

/// The limits for the current harmonics of one piece of equipment, IEC 61000-3-2 (0.999.164).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum CurrentLimits {
    #[default]
    None,
    A,
    B,
    C,
    D,
}

impl CurrentLimits {
    const ALL: [CurrentLimits; 5] = [CurrentLimits::None, CurrentLimits::A, CurrentLimits::B, CurrentLimits::C, CurrentLimits::D];

    fn name(self) -> &'static str {
        match self {
            CurrentLimits::None => "No limits",
            CurrentLimits::A => "IEC 61000-3-2 A",
            CurrentLimits::B => "IEC 61000-3-2 B",
            CurrentLimits::C => "IEC 61000-3-2 C",
            CurrentLimits::D => "IEC 61000-3-2 D",
        }
    }

    fn key(self) -> Option<&'static str> {
        match self {
            CurrentLimits::None => None,
            CurrentLimits::A => Some("a"),
            CurrentLimits::B => Some("b"),
            CurrentLimits::C => Some("c"),
            CurrentLimits::D => Some("d"),
        }
    }

    fn from_key(key: &str) -> Self {
        Self::ALL.into_iter().find(|l| l.key() == Some(key)).unwrap_or_default()
    }

    /// The limit for `order` in amperes RMS, from the fundamental current `i1` (class C is
    /// in % of it), the active power `p` in watts (class D is per watt) and the power factor
    /// `pf` (class C's third).
    fn amps(self, order: usize, i1: f64, p: f64, pf: f64) -> Option<f64> {
        let h = order as f64;
        match self {
            CurrentLimits::None => None,
            CurrentLimits::A => class_a_amps(order),
            CurrentLimits::B => class_a_amps(order).map(|a| a * 1.5),
            CurrentLimits::C => {
                let share = match order {
                    2 => Some(2.),
                    3 => Some(30. * pf.abs()),
                    5 => Some(10.),
                    7 => Some(7.),
                    9 => Some(5.),
                    n if n % 2 == 1 && (11..=39).contains(&n) => Some(3.),
                    _ => None,
                };
                share.map(|s| s / 100. * i1)
            }
            CurrentLimits::D => {
                let per_watt = match order {
                    3 => Some(3.4),
                    5 => Some(1.9),
                    7 => Some(1.0),
                    9 => Some(0.5),
                    11 => Some(0.35),
                    n if n % 2 == 1 && (13..=39).contains(&n) => Some(3.85 / h),
                    _ => None,
                };
                // Milliamperes a watt, never more than class A.
                per_watt.filter(|_| p > 0.).map(|m| (m * p.abs() / 1000.).min(class_a_amps(order).unwrap_or(f64::INFINITY)))
            }
        }
    }

    /// The limit in % of the fundamental current.
    fn share(self, order: usize, i1: f64, p: f64, pf: f64) -> Option<f64> {
        self.amps(order, i1, p, pf).filter(|_| i1 > 0.).map(|a| a / i1 * 100.)
    }
}

/// The orders whose bar (`current`: the current's, else the voltage's) is over its limit.
fn over_limits(bars: &[(usize, f64, f64)], current: bool, limit: impl Fn(usize) -> Option<f64>) -> Vec<usize> {
    bars.iter().filter(|b| limit(b.0).is_some_and(|l| if current { b.2 } else { b.1 } > l)).map(|b| b.0).collect()
}

/// The bars of the harmonics (0.999.158): per order the voltage and the current in % of their
/// fundamental, and the top of the scale: a little over the highest harmonic, at least 1 %,
/// at most a little over 100.
fn harmonic_bars(h: &crate::scope_math::Harmonics) -> (Vec<(usize, f64, f64)>, f64) {
    let (u1, i1) = h.list.first().map_or((0., 0.), |f| (f.u, f.i));
    let share = |v: f64, of: f64| if of > 0. { v / of * 100. } else { 0. };
    let bars: Vec<(usize, f64, f64)> = h.list.iter().map(|x| (x.order, share(x.u, u1), share(x.i, i1))).collect();
    let highest = bars.iter().skip(1).map(|b| b.1.max(b.2)).fold(0., f64::max);
    (bars, (highest * 1.15).clamp(1., 105.))
}

/// The three phases as tab-separated text (0.999.157): each phase's totals and the sum, then
/// each phase's harmonics.
fn phases_table(phases: &[crate::scope_math::Harmonics]) -> String {
    let totals: Vec<crate::scope_math::Totals> = phases.iter().map(|h| h.totals()).collect();
    let mut text = ["phase", "U", "I", "P", "Q", "S", "PF"].join("\t") + "\n";
    for (n, t) in totals.iter().enumerate() {
        text += &format!("L{}\t{}\t{}\t{}\t{}\t{}\t{}\n", n + 1, t.u, t.i, t.p, t.q, t.s, t.pf);
    }
    let (p, q, s) = totals.iter().fold((0., 0., 0.), |(p, q, s), t| (p + t.p, q + t.q, s + t.s));
    text += &format!("sum\t\t\t{p}\t{q}\t{s}\t{}\n", p / s);
    for (n, h) in phases.iter().enumerate() {
        text += &format!("\nL{}\n", n + 1);
        text += &harmonics_table(h);
    }
    text
}

/// A choice of analog channel by path, or none.
fn channel_choice(ui: &mut egui::Ui, salt: impl egui::AsIdSalt, label: &str, choice: &mut Option<String>, analog: &[String]) {
    ui.label(label);
    // A long name keeps its end, so the choices fit the side panel.
    let selected = choice.as_deref().map_or("—".to_owned(), |path| {
        let path = spelled(path);
        let chars: Vec<char> = path.chars().collect();
        if chars.len() > 13 { format!("…{}", chars[chars.len() - 12..].iter().collect::<String>()) } else { path }
    });
    egui::ComboBox::from_id_salt(salt).selected_text(selected).width(100.).show_ui(ui, |ui| {
        ui.selectable_value(choice, None, "—");
        for path in analog {
            ui.selectable_value(choice, Some(path.clone()), spelled(path));
        }
    });
}

/// One phase's harmonics: the fundamental and those above half a percent of it.
fn harmonic_grid(ui: &mut egui::Ui, salt: impl egui::AsIdSalt, h: &crate::scope_math::Harmonics) {
    let (u1, i1) = h.list.first().map_or((0., 0.), |f| (f.u, f.i));
    let (p1, q1) = h.list.first().map_or((0., 0.), |f| (f.p.abs(), f.q.abs()));
    // Four digits; under a thousandth of the fundamental's: 0.
    let short = |v: f64, of: f64| if v.abs() < 1e-3 * of { "0".to_owned() } else { harmonic_text(v) };
    egui::Grid::new(("scope-harmonics", salt)).striped(true).spacing(egui::vec2(6., 2.)).show(ui, |ui| {
        for head in ["n", "U", "I", "φ °", "P", "Q"] {
            crate::theme::note(ui, head);
        }
        ui.end_row();
        for x in h.list.iter().filter(|x| x.order == 1 || x.u > 0.005 * u1 || x.i > 0.005 * i1) {
            ui.monospace(x.order.to_string()).on_hover_text(format!("{} Hz", significant(x.order as f64 * h.fundamental)));
            ui.monospace(short(x.u, u1));
            ui.monospace(short(x.i, i1));
            // No phase without both.
            ui.monospace(if x.u < 1e-3 * u1 || x.i < 1e-3 * i1 { "—".to_owned() } else { format!("{:.1}", x.phase) });
            ui.monospace(short(x.p, p1.max(q1)));
            ui.monospace(short(x.q, p1.max(q1)));
            ui.end_row();
        }
        ui.monospace("Σ");
        for _ in 0..3 {
            ui.label("");
        }
        ui.monospace(short(h.list.iter().map(|x| x.p).sum(), p1.max(q1)));
        ui.monospace(short(h.list.iter().map(|x| x.q).sum(), p1.max(q1)));
        ui.end_row();
    });
}

/// The three phases' active and reactive power per harmonic, added up.
fn phase_sums(phases: &[crate::scope_math::Harmonics]) -> Vec<(usize, f64, f64)> {
    let orders = phases.iter().map(|h| h.list.len()).min().unwrap_or(0);
    (0..orders).map(|n| (phases[0].list[n].order, phases.iter().map(|h| h.list[n].p).sum(), phases.iter().map(|h| h.list[n].q).sum())).collect()
}

fn sum_grid(ui: &mut egui::Ui, id: u64, phases: &[crate::scope_math::Harmonics]) {
    let sums = phase_sums(phases);
    let scale = sums.first().map_or(0., |s| s.1.abs().max(s.2.abs()));
    let short = |v: f64| if v.abs() < 1e-3 * scale { "0".to_owned() } else { harmonic_text(v) };
    egui::Grid::new(("scope-harmonic-sums", id)).striped(true).spacing(egui::vec2(6., 2.)).show(ui, |ui| {
        for head in ["n", "P", "Q"] {
            crate::theme::note(ui, head);
        }
        ui.end_row();
        for (order, p, q) in sums.iter().filter(|s| s.0 == 1 || s.1.abs().max(s.2.abs()) > 0.005 * scale) {
            ui.monospace(order.to_string());
            ui.monospace(short(*p));
            ui.monospace(short(*q));
            ui.end_row();
        }
        ui.monospace("Σ");
        ui.monospace(short(sums.iter().map(|s| s.1).sum()));
        ui.monospace(short(sums.iter().map(|s| s.2).sum()));
        ui.end_row();
    });
}

/// A value in the harmonics table: four digits, a large one without decimals.
fn harmonic_text(v: f64) -> String {
    let decimals = if v == 0. || !v.is_finite() { 0 } else { (3 - v.abs().log10().floor() as i32).clamp(0, 4) as usize };
    format!("{v:.decimals$}")
}

fn number_text(v: f64) -> String {
    if v.abs() >= 1e5 || (v != 0. && v.abs() < 1e-3) { format!("{v:.2e}") } else { format!("{}", (v * 1e6).round() / 1e6) }
}

/// Some room around `lo..hi`, and a span for a flat line.
pub(crate) fn padded((lo, hi): (f64, f64)) -> (f64, f64) {
    if !lo.is_finite() || !hi.is_finite() {
        (0., 1.)
    } else if hi - lo < 1e-12 {
        (lo - 1., hi + 1.)
    } else {
        let m = (hi - lo) * 0.05;
        (lo - m, hi + m)
    }
}

impl Scope {
    pub fn recording(&self) -> bool {
        matches!(self.state, State::Starting | State::Recording { .. })
    }

    #[cfg(test)]
    pub fn samples(&self) -> usize {
        self.times.len()
    }

    /// Follows the build: channels it no longer has go, and a recording ends when it loses one.
    /// With all of them it goes on: a runtime from v0.29.0 records through the upload.
    pub fn configure(&mut self, artifact: Option<&crate::build::Artifact>) {
        let Some(artifact) = artifact else { return };
        if artifact.md5 == self.program {
            return;
        }
        self.program = artifact.md5.clone();
        self.variables = artifact.variables.iter().map(|v| (v.path.clone(), v.kind.clone())).collect();
        let keep: Vec<bool> = self.channels.iter().map(|c| c.math.is_some() || c.instrument.is_some() || artifact.variables.iter().any(|v| v.path == c.path && v.kind == c.kind)).collect();
        let all = keep.iter().all(|&k| k);
        let mut index = 0;
        self.values.retain(|_| {
            index += 1;
            keep.get(index - 1).copied().unwrap_or(false)
        });
        let mut index = 0;
        self.channels.retain(|_| {
            index += 1;
            keep[index - 1]
        });
        self.recompute_math();
        if self.recording() && !all {
            self.state = State::Stopped;
            self.message = crate::i18n::tr("A new build: start the recording again.").into();
        }
    }

    /// Why a variable cannot be a new channel now.
    pub fn refuses(&self, path: &str, kind: &str) -> Option<String> {
        let reason = if self.channels.iter().any(|c| c.path == path) {
            crate::i18n::tr("It is a channel in the scope already.")
        } else if !plottable(kind) {
            crate::i18n::tr("Only BOOL, numbers and TIME can be recorded.")
        } else if self.recording() {
            crate::i18n::tr("Stop the recording to change the channels.")
        } else if self.plc() >= MAX_SCOPE_CHANNELS {
            return Some(crate::i18n::format("A recording has at most {} channels.", &[&MAX_SCOPE_CHANNELS.to_string()]));
        } else {
            return None;
        };
        Some(reason.to_owned())
    }

    /// How many channels are recorded.
    pub fn channel_count(&self) -> usize {
        self.recorded()
    }

    /// The search among all of the program's variables, over the channels.
    fn channel_search(&mut self, ui: &mut egui::Ui) {
        if self.recording() || self.variables.is_empty() {
            return;
        }
        let items: Vec<crate::variable_picker::Item> = self
            .variables
            .iter()
            .filter(|(_, kind)| plottable(kind))
            .map(|(path, kind)| crate::variable_picker::Item { path, kind, chosen: self.channels.iter().any(|c| c.path == *path) })
            .collect();
        let hint = crate::i18n::format("Add a channel: search all {} …", &[&items.len().to_string()]);
        let width = (ui.available_width() - 20.).max(80.);
        let pick = crate::variable_picker::field(ui, ui.scope_id().with(("scope-picker", self.id())), width, &hint, &items, &self.program, 0);
        ui.add_space(4.);
        let Some(pick) = pick else { return };
        if !pick.chosen {
            self.add(&pick.path, &pick.kind);
        } else if let Some(index) = self.channels.iter().position(|c| c.path == pick.path) {
            self.remove(index);
        }
    }

    /// What a drop of `signal` does, or why it cannot be done.
    pub(crate) fn accepts(&self, signal: &crate::watch_trend::Signal) -> Result<String, String> {
        if signal.program != self.program && !self.program.is_empty() {
            return Err(crate::i18n::tr("This variable belongs to another build.").into());
        }
        match self.refuses(&signal.path, &signal.kind) {
            Some(reason) => Err(reason),
            None => Ok(crate::i18n::tr("Add as a channel").into()),
        }
    }

    /// Adds a variable of the build, if it can be drawn and there is room.
    pub fn add(&mut self, path: &str, kind: &str) {
        if self.channels.iter().any(|c| c.path == path) {
            return;
        }
        if let Some(reason) = self.refuses(path, kind) {
            self.message = reason;
            return;
        }
        self.insert(self.plc(), Channel::new(path, kind));
    }

    /// Puts a recorded channel in: the PLC's come first, then the instruments', then the math
    /// channels. The new one has no samples yet.
    fn insert(&mut self, index: usize, channel: Channel) {
        self.channels.insert(index, channel);
        if index <= self.values.len() && !self.values.is_empty() {
            self.values.insert(index, std::iter::repeat_n(f64::NAN, self.times.len()).collect());
        }
        self.message.clear();
    }

    /// The recorded channels (the first ones; the math channels follow).
    fn recorded(&self) -> usize {
        self.channels.iter().take_while(|c| c.math.is_none()).count()
    }

    fn remove(&mut self, index: usize) {
        if self.recording() && self.channels.get(index).is_some_and(|c| c.math.is_none()) {
            return;
        }
        self.channels.remove(index);
        if index < self.values.len() {
            self.values.remove(index);
        }
        self.math_editor = None;
        self.recompute_math();
    }

    /// A math channel with `func` of channel `index` over a sliding window (0.999.149): as wide
    /// as the cursors are apart, or a second without them.
    fn add_over_time(&mut self, index: usize, func: &str) {
        let span = self.window_span();
        let Some(channel) = self.channels.get(index) else { return };
        // The distortion takes no window: its blocks are periods.
        let expr = if matches!(func, "thd" | "pinst" | "pst") { format!("{func}({})", crate::scope_expr::quoted(&channel.path)) } else { format!("{func}({}, {span})", crate::scope_expr::quoted(&channel.path)) };
        if self.channels.len() - self.recorded() >= MAX_MATH {
            self.message = crate::i18n::format("At most {} math channels.", &[&MAX_MATH.to_string()]);
            return;
        }
        self.set_math(self.channels.len(), Math { a: String::new(), op: MathOp::Expr, b: String::new(), gain: 1., offset: 0., expr });
        // The usual limits come with them (0.999.166): THD ≤ 8 % (EN 50160, IEC 61000-2-2), Pst ≤ 1.
        let high = match func {
            "thd" => Some(8.),
            "pst" => Some(1.),
            _ => None,
        };
        if let (Some(high), Some(channel)) = (high, self.channels.last_mut()) {
            channel.limits.high = Some(high);
        }
    }

    /// Active power and power factor of voltage `u` and current `i` (0.999.151), over the
    /// cursors' span or a second, as two math channels.
    fn add_power(&mut self, u: usize, i: usize) {
        let (Some(voltage), Some(current)) = (self.channels.get(u), self.channels.get(i)) else { return };
        let span = self.window_span();
        let (voltage, current) = (crate::scope_expr::quoted(&voltage.path), crate::scope_expr::quoted(&current.path));
        if self.channels.len() - self.recorded() + 2 > MAX_MATH {
            self.message = crate::i18n::format("At most {} math channels.", &[&MAX_MATH.to_string()]);
            return;
        }
        for func in ["power", "pf"] {
            let expr = format!("{func}({voltage}, {current}, {span})");
            self.set_math(self.channels.len(), Math { a: String::new(), op: MathOp::Expr, b: String::new(), gain: 1., offset: 0., expr });
        }
    }

    /// A sliding window as wide as the cursors are apart (to the millisecond), or a second.
    fn window_span(&self) -> f64 {
        match self.cursors {
            [Some(a), Some(b)] if (b - a).abs() >= 1e-3 => ((b - a).abs() * 1e3).round() / 1e3,
            _ => 1.,
        }
    }

    /// Adds or changes a math channel.
    pub fn set_math(&mut self, index: usize, math: Math) {
        let path = math.label();
        // An expression that compares or tests is drawn as a BOOL lane.
        let boolean = self.compile_math(index.min(self.channels.len()), &math).is_some_and(|p| p.boolean);
        let kind = if boolean { "BOOL" } else { "LREAL" }.to_owned();
        if index < self.channels.len() {
            let channel = &mut self.channels[index];
            channel.path = path;
            channel.kind = kind;
            channel.math = Some(math);
        } else if self.channels.len() - self.recorded() < MAX_MATH {
            self.channels.push(Channel { math: Some(math), ..Channel::new(&path, &kind) });
        }
        self.recompute_math();
    }

    /// Works out every math channel again from the recorded ones.
    fn recompute_math(&mut self) {
        let rows = self.times.len();
        if !self.values.is_empty() || self.channels.iter().any(|c| c.math.is_some()) {
            self.values.resize_with(self.channels.len(), || std::iter::repeat_n(f64::NAN, rows).collect());
        }
        self.values.truncate(self.channels.len());
        for index in 0..self.channels.len() {
            if self.channels[index].math.is_some() {
                self.channels[index].memory = Default::default();
                self.values[index] = self.math_rows(index, 0..rows).into();
            }
        }
        self.revision += 1;
    }

    /// The sample period in seconds, from the samples' times.
    fn sample_period(&self) -> f64 {
        match (self.times.front(), self.times.back()) {
            (Some(&first), Some(&last)) if self.times.len() > 1 && last > first => (last - first) as f64 / 1e9 / (self.times.len() - 1) as f64,
            _ => self.source.1 as f64 / 1e9 * self.every.max(1) as f64,
        }
    }

    /// The samples just shown are raw: each channel's scale and smoothing go on them again, then
    /// the math channels.
    fn fresh_samples(&mut self) {
        for channel in &mut self.channels {
            channel.raw = None;
        }
        self.apply_transforms();
    }

    /// Works out what every channel shows from its raw values, then the math channels.
    fn apply_transforms(&mut self) {
        for index in 0..self.recorded() {
            self.apply_transform(index);
        }
        self.recompute_math();
    }

    /// Channel `index` shows its raw values scaled and smoothed, or as they are.
    fn apply_transform(&mut self, index: usize) {
        if index >= self.values.len() || index >= self.channels.len() {
            return;
        }
        if self.channels[index].transformed() {
            if self.channels[index].raw.is_none() {
                self.channels[index].raw = Some(self.values[index].clone());
            }
            self.transform_rows(index, 0);
        } else if let Some(raw) = self.channels[index].raw.take() {
            self.values[index] = raw;
            self.revision += 1;
        }
    }

    /// The shown values of channel `index` from row `from` (and the rows before it a centred
    /// window reaches into), from its raw values.
    fn transform_rows(&mut self, index: usize, from: usize) {
        let dt = self.sample_period();
        let channel = &self.channels[index];
        let (Some(raw), Some(column)) = (channel.raw.as_ref(), self.values.get(index)) else { return };
        let smoothing = channel.shown_smoothing().copied();
        let reach = smoothing.map_or(0, |s| s.reach(dt));
        let from = from.saturating_sub(reach).min(raw.len());
        let start = from.saturating_sub(reach);
        let scale = channel.shown_scale();
        let scaled: Vec<f64> = raw.range(start..).map(|&v| scale.map_or(v, |s| s.apply(v))).collect();
        let shown = match smoothing {
            Some(smoothing) => {
                let times: Vec<f64> = self.times.range(start..).map(|&ns| self.seconds(ns)).collect();
                let previous = from.checked_sub(1).and_then(|row| column.get(row)).copied().unwrap_or(f64::NAN);
                crate::scope_filter::smooth(&smoothing, dt, &times, &scaled, from - start, previous)
            }
            None => scaled[from - start..].to_vec(),
        };
        let column = &mut self.values[index];
        column.truncate(from);
        column.extend(shown);
        self.revision += 1;
    }

    /// A level shown on channel `index` as the raw value the PLC compares with.
    fn raw_level(&self, index: usize, level: f64) -> f64 {
        match self.channels.get(index).and_then(|c| c.shown_scale()) {
            Some(scale) => scale.inverse(level),
            None => level,
        }
    }

    /// An expression compiled against the channels before `index`; none for the other kinds
    /// of math, or when it does not compile.
    fn compile_math(&self, index: usize, math: &Math) -> Option<crate::scope_expr::Program> {
        if math.op != MathOp::Expr {
            return None;
        }
        let names: Vec<&str> = self.channels[..index].iter().map(|c| c.path.as_str()).collect();
        crate::scope_expr::compile(&math.expr, &names).ok()
    }

    /// Math channel `index`'s values for `rows`, from the channels before it. An expression
    /// goes on from the memory its channel kept (empty: from the start).
    fn math_rows(&mut self, index: usize, rows: std::ops::Range<usize>) -> Vec<f64> {
        let Some(math) = self.channels[index].math.as_ref() else { return vec![f64::NAN; rows.len()] };
        let value = |column: Option<&VecDeque<f64>>, row: usize| column.and_then(|c| c.get(row)).copied().unwrap_or(f64::NAN);
        if math.op == MathOp::Expr {
            let Some(program) = self.compile_math(index, math) else { return vec![f64::NAN; rows.len()] };
            let mut memory = std::mem::take(&mut self.channels[index].memory);
            if !memory.fits(&program) {
                memory = program.start();
            }
            let columns: Vec<Option<&VecDeque<f64>>> = program.inputs.iter().map(|i| self.values.get(*i)).collect();
            let mut inputs = vec![0.; columns.len()];
            let out = rows
                .map(|row| {
                    for (input, column) in inputs.iter_mut().zip(&columns) {
                        *input = value(*column, row);
                    }
                    let t = self.times.get(row).map_or(f64::NAN, |ns| self.seconds(*ns));
                    program.eval(&inputs, t, &mut memory)
                })
                .collect();
            self.channels[index].memory = memory;
            return out;
        }
        let source = |path: &str| self.channels[..index].iter().position(|c| c.path == path).and_then(|i| self.values.get(i));
        let (a, b) = (source(&math.a), source(&math.b));
        rows.map(|row| {
            let (a, b) = (value(a, row), if math.op == MathOp::Scale { 0. } else { value(b, row) });
            if a.is_nan() || b.is_nan() { f64::NAN } else { math.apply(a, b) }
        })
        .collect()
    }

    /// The next request for the runtime, when the connection is free: start, stop or read.
    pub fn request(&mut self, artifact: Option<&crate::build::Artifact>, now: Instant) -> Option<(&'static str, Value)> {
        if self.inflight {
            if self.asked.is_some_and(|at| now.duration_since(at) > Duration::from_secs(5)) {
                // The connection ended, or the answer went to another request.
                self.inflight = false;
            } else {
                return None;
            }
        }
        let request = self.next_request(artifact, now);
        if request.is_some() {
            self.asked = Some(now);
        }
        request
    }

    fn next_request(&mut self, artifact: Option<&crate::build::Artifact>, now: Instant) -> Option<(&'static str, Value)> {
        if self.refresh_at.is_some_and(|at| now >= at) {
            self.refresh_at = None;
            self.queued.push_back((BLACKBOX_LIST_METHOD, json!({})));
        }
        if let Some(request) = self.queued.pop_front() {
            self.inflight = true;
            return Some(request);
        }
        if std::mem::take(&mut self.start_requested) {
            let artifact = artifact.filter(|a| a.md5 == self.program)?;
            let variables: Vec<crate::build::Variable> = self
                .channels
                .iter()
                .take(self.plc())
                .filter_map(|c| artifact.variables.iter().find(|v| v.path == c.path && v.kind == c.kind).cloned())
                .collect();
            if variables.is_empty() {
                self.message = crate::i18n::tr("Add channels first: search for a variable beside the plot.").into();
                return None;
            }
            self.inflight = true;
            self.state = State::Starting;
            let mut start = json!({
                "program": artifact.md5,
                "channels": plc_studio::watch_data::symbols(&variables),
                "every": self.every.max(1),
                "samples": self.buffer.clamp(10, plc_runtime_client::scope::MAX_SCOPE_SAMPLES),
            });
            let trigger = &self.trigger;
            if trigger.mode != TriggerMode::Off && self.trigger_supported && trigger.channel < self.plc() {
                let bool_channel = self.channels[trigger.channel].kind == "BOOL";
                start["trigger"] = json!({
                    "channel": trigger.channel,
                    "edge": trigger.edge,
                    "level": if bool_channel { 0.5 } else { self.raw_level(trigger.channel, trigger.level) },
                    "pre": trigger.pre.min(100),
                    "window": trigger.window.clamp(10, MAX_SCOPE_READ),
                    "single": trigger.mode == TriggerMode::Single,
                });
                if self.auto_supported {
                    if trigger.source == TriggerSource::Overrun {
                        start["trigger"]["source"] = json!("overrun");
                    }
                    if trigger.auto {
                        start["trigger"]["auto"] = json!(true);
                    }
                }
            }
            self.frame_reason = None;
            self.triggered = start.get("trigger").is_some();
            self.show_level = self.triggered;
            if let Some(task) = &self.task {
                start["task"] = json!(task);
            }
            return Some((SCOPE_START_METHOD, start));
        }
        if self.local() {
            return None;
        }
        let State::Recording { id, after, .. } = &self.state else { return None };
        if std::mem::take(&mut self.stop_requested) {
            self.inflight = true;
            return Some((SCOPE_STOP_METHOD, json!({"recording": id})));
        }
        if self.polled.is_some_and(|at| now.duration_since(at) < POLL) {
            return None;
        }
        self.polled = Some(now);
        self.inflight = true;
        Some((SCOPE_READ_METHOD, json!({"recording": id, "after": after, "max": MAX_SCOPE_READ})))
    }

    /// The runtime's answer to a request from [`Self::request`].
    pub fn receive(&mut self, method: &str, result: Result<Value, String>) {
        self.inflight = false;
        let asked = self.asked;
        // The black box's answers leave the recording as it is.
        if matches!(method, BLACKBOX_LIST_METHOD | BLACKBOX_GET_METHOD | BLACKBOX_SAVE_METHOD | BLACKBOX_DELETE_METHOD) {
            match (method, result) {
                (_, Err(error)) => self.message = error,
                (BLACKBOX_LIST_METHOD, Ok(value)) => match serde_json::from_value::<BlackBoxList>(value) {
                    Ok(list) => self.blackbox_list = Some(list),
                    Err(error) => self.message = error.to_string(),
                },
                (BLACKBOX_GET_METHOD, Ok(value)) => match serde_json::from_value::<BlackBoxRecording>(value) {
                    Ok(recording) => self.open_recording(recording),
                    Err(error) => self.message = error.to_string(),
                },
                (BLACKBOX_SAVE_METHOD, Ok(_)) => {
                    self.message = crate::i18n::tr("Saving on the PLC: the window is written once the part after now has been recorded.").into();
                    self.refresh_at = Some(Instant::now() + Duration::from_millis(1500));
                }
                (_, Ok(_)) => self.queued.push_back((BLACKBOX_LIST_METHOD, json!({}))),
            }
            return;
        }
        // A note sent to the PLC: only a failure is worth a word; the recording goes on.
        if method == SCOPE_NOTE_METHOD {
            if let Err(error) = result {
                self.message = crate::i18n::format("The note did not reach the PLC: {}", &[&error]);
            }
            return;
        }
        let value = match result {
            Ok(value) => value,
            Err(error) => {
                self.message = error;
                self.state = if method == SCOPE_START_METHOD { State::Idle } else { State::Stopped };
                return;
            }
        };
        match method {
            SCOPE_START_METHOD => match serde_json::from_value::<ScopeStarted>(value) {
                Ok(started) => {
                    let period = started.period_ns;
                    self.begin(started);
                    self.begin_join_now(period);
                }
                Err(error) => {
                    self.message = error.to_string();
                    self.state = State::Idle;
                }
            },
            // Read at once what is left; the read after says it has ended.
            SCOPE_STOP_METHOD => self.polled = None,
            _ => match serde_json::from_value::<ScopeData>(value) {
                Ok(data) => self.take_samples(data, asked),
                Err(error) => self.message = error.to_string(),
            },
        }
    }

    /// A recording has started: what was shown before goes.
    fn begin(&mut self, started: ScopeStarted) {
        self.times.clear();
        self.values = vec![VecDeque::new(); self.channels.len()];
        for channel in &mut self.channels {
            channel.raw = None;
        }
        self.origin = None;
        self.lost = 0;
        self.follow = true;
        self.cursors = [None, None];
        self.message.clear();
        self.polled = None;
        self.windows = 0;
        self.windows_lost = 0;
        self.armed = None;
        self.events.clear();
        self.revision += 1;
        self.recording_id = Some(started.recording);
        self.generation += 1;
        self.source = (started.task.clone(), started.period_ns);
        self.started_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_millis() as u64);
        self.opened = None;
        self.state = State::Recording { id: started.recording, after: 0, task: started.task, period_ns: started.period_ns };
    }

    fn append(&mut self, data: ScopeData) {
        if let State::Recording { after, .. } = &mut self.state {
            *after = data.next;
        }
        self.armed = data.armed;
        // A triggered window replaces what is shown; its time axis starts at the trigger.
        if let Some(trigger_ns) = data.trigger_ns {
            self.windows += 1;
            self.windows_lost += data.lost;
            self.generation += 1;
            self.origin = Some(trigger_ns);
            self.frame_reason = data.reason.clone();
            self.times = data.times_ns.iter().copied().collect();
            self.values = data.values.iter().map(|column| column.iter().copied().collect()).collect();
            self.events = data.events;
            self.fresh_samples();
            if !data.running {
                self.state = State::Stopped;
            }
            return;
        }
        if self.triggered {
            if !data.running {
                self.state = State::Stopped;
            }
            return;
        }
        self.lost += data.lost;
        let recorded = self.recorded();
        if self.values.len() != self.channels.len() || (data.values.len() != recorded && !data.times_ns.is_empty()) {
            self.times.clear();
            self.values = vec![VecDeque::new(); self.channels.len().max(data.values.len())];
            for channel in &mut self.channels {
                channel.raw = None;
            }
        }
        if self.origin.is_none() {
            self.origin = data.times_ns.first().copied();
        }
        let before = self.times.len();
        self.times.extend(data.times_ns.iter().copied());
        for (index, (column, values)) in self.values.iter_mut().zip(&data.values).enumerate() {
            if let Some(channel) = self.channels.get_mut(index).filter(|c| c.transformed()) {
                channel.raw.get_or_insert_with(|| column.clone()).extend(values.iter().copied());
            }
            column.extend(values.iter().copied());
        }
        for index in 0..recorded {
            if self.channels[index].transformed() {
                self.transform_rows(index, before);
            }
        }
        // The math channels for the new rows only.
        for index in recorded..self.channels.len().min(self.values.len()) {
            let rows = self.math_rows(index, before..self.times.len());
            self.values[index].extend(rows);
        }
        self.events.extend(data.events);
        while self.times.len() > KEEP {
            self.times.pop_front();
            for column in &mut self.values {
                column.pop_front();
            }
            for channel in &mut self.channels {
                if let Some(raw) = &mut channel.raw {
                    raw.pop_front();
                }
            }
        }
        if let Some(&oldest) = self.times.front() {
            self.events.retain(|e| e.time_ns >= oldest);
        }
        self.revision += 1;
        if !data.running {
            self.state = State::Stopped;
            if let Some(message) = data.message.filter(|m| m != "Stopped") {
                self.message = crate::i18n::tr(&message).into();
            }
        }
    }

    /// A sample's time in seconds on the axis.
    pub(crate) fn seconds(&self, ns: u64) -> f64 {
        // Before a trigger the times are negative.
        (i128::from(ns) - i128::from(self.origin.unwrap_or(ns))) as f64 / 1e9
    }

    /// The first and last time recorded, in seconds.
    fn extent(&self) -> Option<(f64, f64)> {
        Some((self.seconds(*self.times.front()?), self.seconds(*self.times.back()?)))
    }

    /// The index of the sample nearest `t` seconds.
    fn nearest(&self, t: f64) -> Option<usize> {
        if self.times.is_empty() {
            return None;
        }
        let at = self.times.partition_point(|&ns| self.seconds(ns) < t);
        let candidates = [at.saturating_sub(1), at.min(self.times.len() - 1)];
        candidates.into_iter().min_by(|&a, &b| {
            (self.seconds(self.times[a]) - t).abs().total_cmp(&(self.seconds(self.times[b]) - t).abs())
        })
    }

    /// The samples from `start` to `end` seconds (and one either side, for the lines).
    fn range(&self, start: f64, end: f64) -> std::ops::Range<usize> {
        let first = self.times.partition_point(|&ns| self.seconds(ns) < start).saturating_sub(1);
        let last = (self.times.partition_point(|&ns| self.seconds(ns) <= end) + 1).min(self.times.len());
        first..last.max(first)
    }

    /// Minimum, maximum and mean of a channel in the view.
    /// The share of the samples in view outside the channel's limits, in %; none without
    /// limits or values (0.999.166).
    fn outside_share(&self, channel: usize) -> Option<f64> {
        let limits = self.channels.get(channel)?.limits;
        if limits.is_none() {
            return None;
        }
        let values = self.values.get(channel)?;
        let (outside, count) = self.range(self.view.0, self.view.1).filter_map(|i| values.get(i).copied()).filter(|v| v.is_finite()).fold((0usize, 0usize), |(o, n), v| (o + usize::from(limits.outside(v)), n + 1));
        (count > 0).then(|| outside as f64 / count as f64 * 100.)
    }

    fn statistics(&self, channel: usize) -> Option<(f64, f64, f64)> {
        let range = self.range(self.view.0, self.view.1);
        let values = self.values.get(channel)?;
        let (mut min, mut max, mut sum, mut count) = (f64::INFINITY, f64::NEG_INFINITY, 0., 0usize);
        for i in range {
            let v = values[i];
            if v.is_finite() {
                min = min.min(v);
                max = max.max(v);
                sum += v;
                count += 1;
            }
        }
        (count > 0).then(|| (min, max, sum / count as f64))
    }

    fn fit(&mut self) {
        if let Some((first, last)) = self.extent() {
            self.view = (first, last.max(first + 1e-3));
        }
        self.follow = false;
    }

    fn csv(&self) -> String {
        let mut text = String::from("seconds");
        for channel in &self.channels {
            text.push(',');
            text.push_str(&crate::watch_export::field(&channel.path));
        }
        text.push_str("\r\n");
        for (row, &ns) in self.times.iter().enumerate() {
            text.push_str(&format!("{:.9}", self.seconds(ns)));
            for column in &self.values {
                text.push(',');
                if let Some(v) = column.get(row).filter(|v| v.is_finite()) {
                    text.push_str(&v.to_string());
                }
            }
            text.push_str("\r\n");
        }
        text
    }

    /// The scope as a document; `tasks`: the running program's tasks, to record after.
    pub fn show(&mut self, ui: &mut egui::Ui, tasks: &[String], connected: bool, popped: bool) {
        self.trace_bar(ui);
        self.view_tabs(ui);
        self.toolbar(ui, tasks, connected, popped);
        if self.boards.active.is_some() {
            self.board_ui(ui);
            return;
        }
        let legend = 300_f32.min(ui.available_width() * 0.35);
        // Under the plot over time: the whole recording, the part in view and the events (0.999.163).
        let timeline = matches!(self.mode, ViewMode::Time | ViewMode::Spectrogram) && self.times.len() > 1;
        ui.horizontal_top(|ui| {
            let full = egui::vec2((ui.available_width() - legend - 8.).max(200.), ui.available_height().max(200.));
            let size = egui::vec2(full.x, if timeline { (full.y - TIMELINE - 4.).max(160.) } else { full.y });
            ui.allocate_ui_with_layout(full, egui::Layout::top_down(egui::Align::Min), |ui| {
                self.plot(ui, size);
                if timeline {
                    ui.add_space(4.);
                    self.timeline(ui, size.x);
                }
            });
            ui.separator();
            ui.allocate_ui_with_layout(egui::vec2(legend, full.y), egui::Layout::top_down(egui::Align::Min), |ui| {
                egui::ScrollArea::vertical().id_salt(("scope-legend", self.id)).show(ui, |ui| {
                    self.info_ui(ui);
                    self.legend(ui);
                    if self.blackbox_panel {
                        ui.separator();
                        self.black_box_ui(ui);
                    }
                });
            });
        });
    }

    /// The timeline (0.999.163): the whole recording from first to last sample, the part in
    /// view as a window to drag or click to, the events as diamonds in their colour, the cursors
    /// and the trigger.
    fn timeline(&mut self, ui: &mut egui::Ui, width: f32) {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(width, TIMELINE), Sense::click_and_drag());
        let Some((first, last)) = self.extent() else { return };
        self.find_repeated();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3., crate::theme::editor());
        painter.rect_stroke(rect, 3., Stroke::new(1_f32, crate::theme::border().gamma_multiply(0.7)), egui::StrokeKind::Inside);
        let muted = crate::theme::muted();
        let track = Rect::from_min_max(egui::pos2(rect.left() + 10., rect.top() + 6.), egui::pos2(rect.right() - 10., rect.top() + 22.));
        let span = (last - first).max(1e-9);
        let x_of = |t: f64| track.left() + ((t - first) / span).clamp(0., 1.) as f32 * track.width();
        let t_of = |x: f32| first + ((x - track.left()) / track.width()).clamp(0., 1.) as f64 * span;
        let middle = track.center().y;
        painter.line_segment([egui::pos2(track.left(), middle), egui::pos2(track.right(), middle)], Stroke::new(2_f32, crate::theme::border()));
        for t in time_ticks(first, last, ((track.width() / 120.) as usize).max(2)) {
            let x = x_of(t);
            painter.line_segment([egui::pos2(x, middle + 3.), egui::pos2(x, middle + 7.)], Stroke::new(1_f32, muted));
            // At the ends the label keeps inside.
            let align = if x < track.left() + 20. { Align2::LEFT_TOP } else if x > track.right() - 20. { Align2::RIGHT_TOP } else { Align2::CENTER_TOP };
            painter.text(egui::pos2(x, track.bottom() + 2.), align, axis_time(t, span), FontId::proportional(10.), muted);
        }
        // The part in view.
        let (start, end) = self.time_view();
        let window = Rect::from_min_max(egui::pos2(x_of(start), track.top()), egui::pos2(x_of(end).max(x_of(start) + 3.), track.bottom()));
        let accent = crate::theme::accent();
        // See-through, not darkened: the same on a light and a dark theme.
        painter.rect_filled(window, 2., Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 46));
        painter.rect_stroke(window, 2., Stroke::new(1.5_f32, accent), egui::StrokeKind::Inside);
        // The trigger, the cursors and the events.
        if self.triggered && (first..=last).contains(&0.) {
            let x = x_of(0.);
            painter.add(egui::Shape::convex_polygon(vec![egui::pos2(x - 4., track.top()), egui::pos2(x + 4., track.top()), egui::pos2(x, track.top() + 6.)], crate::theme::error(), Stroke::NONE));
        }
        for (index, cursor) in self.cursors.iter().enumerate() {
            if let Some(t) = cursor {
                let x = x_of(*t);
                painter.line_segment([egui::pos2(x, track.top()), egui::pos2(x, track.bottom())], Stroke::new(1_f32, accent));
                painter.text(egui::pos2(x + 2., track.top() - 1.), Align2::LEFT_TOP, ["A", "B"][index], FontId::proportional(9.), accent);
            }
        }
        let pointer = response.hover_pos();
        let mut near: Option<(f32, String)> = None;
        // A diamond per event, but one for those on the same spot, and none for repeated writes.
        let mut drawn: std::collections::HashSet<(&str, i32)> = std::collections::HashSet::new();
        for (_, event) in self.shown_events().filter(|(_, e)| !self.is_repeated(e)) {
            let x = x_of(self.seconds(event.time_ns));
            let (_, tint) = event_mark(&event.kind);
            let r = 4.5;
            if drawn.insert((event.kind.as_str(), (x / 3.) as i32)) {
                painter.add(egui::Shape::convex_polygon(
                vec![egui::pos2(x, middle - r), egui::pos2(x + r, middle), egui::pos2(x, middle + r), egui::pos2(x - r, middle)],
                tint,
                Stroke::new(1_f32, crate::theme::editor()),
            ));
            }
            if let Some(p) = pointer {
                let distance = (p.x - x).abs();
                if distance < 6. && near.as_ref().is_none_or(|(d, _)| distance < *d) {
                    near = Some((distance, format!("{} · {}\n{}", time_text(self.seconds(event.time_ns), span), crate::i18n::tr(event_name(&event.kind)), event.text)));
                }
            }
        }
        if let Some(p) = pointer {
            let text = near.map_or_else(|| axis_time(t_of(p.x), span), |(_, text)| text);
            response.clone().on_hover_text_at_pointer(text);
        }
        // A click centres the view there; a drag moves it.
        if let Some(p) = response.interact_pointer_pos() {
            if response.clicked() || response.drag_started() {
                self.view = timeline_jump((start, end), t_of(p.x));
                self.follow = false;
            } else if response.dragged() {
                let dt = response.drag_delta().x as f64 / track.width() as f64 * span;
                self.view = (self.view.0 + dt, self.view.1 + dt);
                self.follow = false;
            }
        }
    }

    /// What is known of the recording, for the panel at the top of the side panel (0.999.163):
    /// a name and a value per row.
    fn info_rows(&self) -> Vec<(&'static str, String)> {
        let mut rows = Vec::new();
        let state = match &self.state {
            State::Idle => "Idle",
            State::Starting => "Starting",
            State::Recording { .. } if self.triggered => "Recording, triggered",
            State::Recording { .. } => "Recording",
            State::Stopped => "Stopped",
        };
        rows.push(("State", crate::i18n::tr(state).to_owned()));
        if let Some((name, saved)) = &self.opened {
            rows.push(("File", name.clone()));
            if let Some(ms) = saved {
                rows.push(("Saved", crate::project_report::utc_date(ms / 1000)));
            }
        } else if let Some(ms) = self.started_ms {
            rows.push(("Started", crate::project_report::utc_date(ms / 1000)));
        }
        let (task, period) = &self.source;
        if !task.is_empty() {
            rows.push(("Task", task.clone()));
        }
        let samples = self.times.len();
        // From the samples themselves: what «every» was when they were taken is not known for a
        // file, and the task's period may differ from it.
        let step = self.extent().filter(|_| samples > 1).map(|(first, last)| (last - first) / (samples - 1) as f64).filter(|s| *s > 0.);
        if let Some(step) = step.or((*period > 0).then(|| *period as f64 / 1e9)) {
            rows.push(("Sample period", format!("{} · {} Hz", time_text(step, step), significant(1. / step))));
        }
        rows.push(("Samples", samples.to_string()));
        rows.extend(self.instrument_info());
        let share = if samples > 0 { self.lost as f64 / (samples as u64 + self.lost) as f64 * 100. } else { 0. };
        rows.push(("Lost", format!("{} ({:.3} %)", self.lost, share)));
        if let Some((first, last)) = self.extent() {
            rows.push(("Duration", time_text(last - first, last - first)));
        }
        if self.triggered {
            let channel = self.channels.get(self.trigger.channel).map_or_else(String::new, |c| spelled(&c.path));
            rows.push(("Trigger", format!("{} {} {}", channel, edge_text(self.trigger.edge), self.trigger.level)));
            if self.windows > 0 {
                rows.push(("Windows", format!("{} · {} {}", self.windows, self.windows_lost, crate::i18n::tr("lost"))));
            }
        }
        rows.push(("Events", self.events.len().to_string()));
        let bytes = samples * 8 * (1 + self.values.len());
        rows.push(("Memory", if bytes >= 1_000_000 { format!("{:.1} MB", bytes as f64 / 1e6) } else { format!("{:.0} kB", bytes as f64 / 1e3) }));
        rows
    }

    fn info_ui(&mut self, ui: &mut egui::Ui) {
        let rows = self.info_rows();
        egui::CollapsingHeader::new(egui::RichText::new(crate::i18n::tr("Recording information")).strong())
            .id_salt(("scope-info", self.id))
            .default_open(true)
            .show(ui, |ui| {
                egui::Grid::new(("scope-info-grid", self.id)).num_columns(2).spacing(egui::vec2(10., 2.)).show(ui, |ui| {
                    for (name, value) in rows {
                        ui.label(egui::RichText::new(crate::i18n::tr(name)).small().color(crate::theme::muted()));
                        ui.add(egui::Label::new(egui::RichText::new(value).small()).truncate());
                        ui.end_row();
                    }
                });
            });
        ui.separator();
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, tasks: &[String], connected: bool, popped: bool) {
        // Each group's width from the frame before, so a group that does not fit starts a row.
        let mut widths = self.toolbar_widths;
        ui.horizontal_wrapped(|ui| {
            toolbar_group(ui, &mut widths[0], crate::i18n::tr("Acquisition"), true, |ui| {
                if self.recording() {
                    if ui.add(IconButton::new(Glyph::Stop, crate::i18n::tr("Stop"))).clicked() {
                        self.stop_requested = true;
                    }
                } else {
                    let can = (connected && self.plc() > 0) || self.can_record_alone();
                    if ui
                        .add_enabled(can, IconButton::new(Glyph::Record, crate::i18n::tr("Record")))
                        .on_hover_text(crate::i18n::tr("The runtime records the channels after every run of the task, on its own clock; nothing is lost between two reads."))
                        .on_disabled_hover_text(crate::i18n::tr("Add variables and connect to the runtime, or connect an instrument and tick its channels."))
                        .clicked()
                    {
                        self.start_requested = true;
                    }
                }
                ui.add_enabled_ui(!self.recording(), |ui| {
                    ui.label(crate::i18n::tr("Task"));
                    let selected = self.task.clone().unwrap_or_else(|| crate::i18n::tr("Bus cycle task").into());
                    egui::ComboBox::from_id_salt(("scope-task", self.id)).selected_text(selected).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.task, None, crate::i18n::tr("Bus cycle task"));
                        for task in tasks {
                            ui.selectable_value(&mut self.task, Some(task.clone()), task);
                        }
                    });
                    ui.label(crate::i18n::tr("every"));
                    ui.add(egui::DragValue::new(&mut self.every).range(1..=1000))
                        .on_hover_text(crate::i18n::tr("Every n-th run of the task (1: every run)."));
                    ui.label(crate::i18n::tr("Buffer"));
                    ui.add(egui::DragValue::new(&mut self.buffer).range(10..=plc_runtime_client::scope::MAX_SCOPE_SAMPLES).speed(1000.))
                        .on_hover_text(crate::i18n::tr("Samples the runtime keeps between two reads; Studio keeps up to a million."));
                });
            });
            toolbar_group(ui, &mut widths[1], crate::i18n::tr("Time"), false, |ui| {
                if ui.add(IconButton::new(Glyph::Follow, crate::i18n::tr("Follow")).selected(self.follow)).on_hover_text(crate::i18n::tr("Keep the newest seconds in view")).clicked() {
                    self.follow = !self.follow;
                }
                egui::ComboBox::from_id_salt(("scope-window", self.id))
                    .selected_text(time_text(self.window, self.window))
                    .width(70.)
                    .show_ui(ui, |ui| {
                        for seconds in [0.05, 0.1, 0.2, 0.5, 1., 2., 5., 10., 30., 60., 300.] {
                            if ui.selectable_value(&mut self.window, seconds, time_text(seconds, seconds)).clicked() {
                                self.follow = true;
                            }
                        }
                    });
                if ui.add(IconButton::new(Glyph::Fit, crate::i18n::tr("Fit"))).on_hover_text(crate::i18n::tr("Everything recorded (or double-click the plot)")).clicked() {
                    self.fit();
                }
            });
            toolbar_group(ui, &mut widths[2], crate::i18n::tr("Cursors"), false, |ui| {
                for (index, name) in ["A", "B"].iter().enumerate() {
                    let active = self.placing == Some(index) || self.cursors[index].is_some();
                    if ui
                        .add(IconButton::new(Glyph::Cursor, &crate::i18n::format("Cursor {}", &[name])).selected(active))
                        .on_hover_text(crate::i18n::tr("Click to place it in the plot, drag it there to move it; click here again to remove it."))
                        .clicked()
                    {
                        if self.cursors[index].is_some() || self.placing == Some(index) {
                            self.cursors[index] = None;
                            self.placing = None;
                        } else {
                            self.placing = Some(index);
                        }
                    }
                }
            });
            // A view of one's own has its plots as panels.
            let board = self.boards.active.is_some();
            toolbar_group(ui, &mut widths[3], crate::i18n::tr("View"), false, |ui| {
                for (mode, glyph, label, hint) in [
                    (ViewMode::Time, Glyph::Trend, "y(t)", "The channels over time"),
                    (ViewMode::Xy, Glyph::Xy, "XY", "One channel against the others, over the samples in view"),
                    (ViewMode::Fft, Glyph::Fft, "FFT", "The amplitude spectrum of the samples in view, or between the cursors"),
                    (ViewMode::Spectrogram, Glyph::Spectrogram, "f(t)", "Spectrogram: the spectrum of one channel over time, the loudness as colour; between the cursors when both are placed"),
                ].into_iter().filter(|_| !board) {
                    if ui.add(IconButton::new(glyph, label).selected(self.mode == mode)).on_hover_text(crate::i18n::tr(hint)).clicked() {
                        self.mode = mode;
                    }
                }
                if ui
                    .add(IconButton::new(Glyph::OwnScales, crate::i18n::tr("Own scales")).selected(self.separate))
                    .on_hover_text(crate::i18n::tr("Each analog channel from its own minimum to maximum; the axis shows the first."))
                    .clicked()
                {
                    self.separate = !self.separate;
                }
            });
            toolbar_group(ui, &mut widths[4], crate::i18n::tr("Recording"), false, |ui| {
                crate::scope_icons::menu(ui, Glyph::Folder, crate::i18n::tr("File"), |ui| self.recording_menu(ui))
                    .on_hover_text(crate::i18n::tr("Save, open and export recordings, and a reference to compare with"));
                if ui
                    .add(IconButton::new(Glyph::BlackBox, crate::i18n::tr("Black box")).selected(self.blackbox_panel))
                    .on_hover_text(crate::i18n::tr("A recording that always runs on the PLC and is saved there at a trigger, when the watchdog stops the program, or when asked"))
                    .clicked()
                {
                    self.blackbox_panel = !self.blackbox_panel;
                    if self.blackbox_panel && self.blackbox_supported && connected {
                        self.queued.push_back((BLACKBOX_LIST_METHOD, json!({})));
                    }
                }
                if !popped && ui.add(IconButton::new(Glyph::PopOut, crate::i18n::tr("Pop out"))).on_hover_text(crate::i18n::tr("The scope in its own window")).clicked() {
                    self.popout = true;
                }
            });
        });
        self.toolbar_widths = widths;
        if self.trigger_supported {
            self.trigger_row(ui);
        }
        if self.boards.active.is_none() {
            self.mode_row(ui, self.mode);
        }
        let status = match &self.state {
            // The empty plot says it itself.
            State::Idle if self.channels.is_empty() && self.mode == ViewMode::Time && self.boards.active.is_none() => String::new(),
            State::Idle => crate::i18n::tr("Search for a variable beside the plot, drag one here from Watch, or right-click it in a program. Then Record.").to_string(),
            State::Starting => crate::i18n::tr("Starting…").to_string(),
            State::Recording { .. } if self.triggered => {
                let channel = self.channels.get(self.trigger.channel).map_or_else(String::new, |c| spelled(&c.path));
                let waiting = if self.trigger.source == TriggerSource::Overrun {
                    crate::i18n::tr("Armed · waiting for an overrun of the task").to_string()
                } else {
                    crate::i18n::format("Armed · waiting for {} {} {}", &[&channel, edge_text(self.trigger.edge), &format!("{}", self.trigger.level)])
                };
                let shown = match self.frame_reason.as_deref() {
                    Some("auto") => format!(" · {}", crate::i18n::tr("the last window came by auto: nothing triggered")),
                    Some("overrun") => format!(" · {}", crate::i18n::tr("the last window came by an overrun")),
                    _ => String::new(),
                };
                match self.armed {
                    Some(false) => crate::i18n::tr("Triggered · filling the window…").to_string(),
                    _ if self.windows == 0 => waiting,
                    _ => format!("{}{shown}", crate::i18n::format("{} windows · {} lost · {}", &[&self.windows.to_string(), &self.windows_lost.to_string(), &waiting])),
                }
            }
            State::Stopped if self.triggered && self.windows > 0 => crate::i18n::format("Triggered · {} windows · {} lost", &[&self.windows.to_string(), &self.windows_lost.to_string()]),
            State::Recording { task, period_ns, .. } => crate::i18n::format(
                "Recording after {} every {} · {} samples · {} lost",
                &[task, &time_text(*period_ns as f64 / 1e9, *period_ns as f64 / 1e9), &self.times.len().to_string(), &self.lost.to_string()],
            ),
            State::Stopped => crate::i18n::format("Stopped · {} samples · {} lost", &[&self.times.len().to_string(), &self.lost.to_string()]),
        };
        ui.horizontal_wrapped(|ui| {
            if !status.is_empty() {
                crate::theme::note(ui, status);
            }
            if !self.message.is_empty() {
                ui.colored_label(crate::theme::warning(), &self.message);
            }
        });
    }

    /// Saving and opening recordings, CSV, and the reference to compare with.
    fn recording_menu(&mut self, ui: &mut egui::Ui) {
        let has = !self.times.is_empty();
        if ui
            .add_enabled(self.traces.len() < crate::scope_trace::MAX_TRACES, egui::Button::new(crate::i18n::tr("Save setup as trace…")))
            .on_hover_text(crate::i18n::tr("Keeps the channels, the task, the trigger and the view in the project, under the PLC"))
            .clicked()
        {
            procerion_ui::menu::close(ui);
            self.trace_draft = Some(crate::scope_trace::free_name(crate::i18n::tr("Trace"), &self.traces));
        }
        ui.separator();
        if ui.add_enabled(has, egui::Button::new(crate::i18n::tr("Save recording…"))).clicked() {
            procerion_ui::menu::close(ui);
            if let Some(path) = rfd::FileDialog::new().add_filter(crate::i18n::tr("Procerion scope"), &["pscope"]).set_file_name("scope.pscope").save_file() {
                self.message = match serde_json::to_string(&self.file()).map_err(|e| e.to_string()).and_then(|text| crate::project_backup::write(&path, &text)) {
                    Ok(()) => crate::i18n::tr("Recording saved.").into(),
                    Err(error) => error,
                };
            }
        }
        if ui.add_enabled(!self.recording(), egui::Button::new(crate::i18n::tr("Open recording…"))).clicked() {
            procerion_ui::menu::close(ui);
            if let Some(path) = rfd::FileDialog::new().add_filter(crate::i18n::tr("Recordings"), &["pscope", "json", "cfg", "CFG", "cff", "CFF", "csv", "CSV", "txt"]).pick_file() {
                let is = |ends: [&str; 2]| path.extension().is_some_and(|e| ends.iter().any(|end| e.eq_ignore_ascii_case(end)));
                let result = if is(["cfg", "cff"]) {
                    crate::records::read_comtrade(&path).and_then(|record| self.open_record(&record))
                } else if is(["csv", "txt"]) {
                    crate::logger_csv::read(&path).and_then(|record| self.open_record(&record))
                } else {
                    std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|text| self.open_text(&text))
                };
                if let (Ok(()), Some((name, _))) = (&result, &mut self.opened) {
                    *name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                }
                self.message = match result {
                    Ok(()) => crate::i18n::format("Opened {}", &[&path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()]),
                    Err(error) => error,
                };
            }
        }
        if ui.add_enabled(has, egui::Button::new(crate::i18n::tr("Export CSV…"))).clicked() {
            procerion_ui::menu::close(ui);
            if let Some(path) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).set_file_name("scope.csv").save_file() {
                self.message = match crate::project_backup::write(&path, &self.csv()) {
                    Ok(()) => crate::i18n::tr("Recording saved.").into(),
                    Err(error) => error,
                };
            }
        }
        ui.separator();
        if ui
            .add_enabled(has, egui::Button::new(crate::i18n::tr("Keep as reference")))
            .on_hover_text(crate::i18n::tr("What is shown now is drawn faintly under the channels of the same name, to compare with"))
            .clicked()
        {
            procerion_ui::menu::close(ui);
            let name = crate::i18n::tr("Recording at").to_string() + " " + &crate::project_report::utc_date(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()));
            self.take_reference(name);
        }
        if ui.button(crate::i18n::tr("Open reference…")).clicked() {
            procerion_ui::menu::close(ui);
            if let Some(path) = rfd::FileDialog::new().add_filter(crate::i18n::tr("Procerion scope"), &["pscope", "json"]).pick_file() {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if let Err(error) = std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|text| self.reference_from_text(name, &text)) {
                    self.message = error;
                }
            }
        }
        if ui.add_enabled(self.reference.is_some(), egui::Button::new(crate::i18n::tr("Remove the reference"))).clicked() {
            procerion_ui::menu::close(ui);
            self.reference = None;
        }
        ui.separator();
        ui.checkbox(&mut self.show_events, crate::i18n::tr("Show events"))
            .on_hover_text(crate::i18n::tr("Writes, forces, releases, overruns, uploads, alarms and your own notes as marks on the time axis; right-click the plot to add a note"));
    }

    /// The trigger: off, normal or single, on which channel, which edge, the level, how much
    /// before it and how long a window.
    fn trigger_row(&mut self, ui: &mut egui::Ui) {
        let recording = self.recording();
        let channels: Vec<(String, bool)> = self.channels[..self.plc()].iter().map(|c| (c.path.clone(), c.kind == "BOOL")).collect();
        let auto_supported = self.auto_supported;
        let trigger = &mut self.trigger;
        ui.add_enabled_ui(!recording, |ui| {
            ui.horizontal_wrapped(|ui| {
                crate::scope_icons::glyph(ui, Glyph::Trigger);
                ui.label(egui::RichText::new(crate::i18n::tr("Trigger")).strong());
                for (mode, label, hint) in [
                    (TriggerMode::Off, "Off", "Every sample, as a stream"),
                    (TriggerMode::Normal, "Normal", "A window at every trigger; the runtime watches every sample"),
                    (TriggerMode::Single, "Single", "One window, then the recording ends"),
                ] {
                    ui.selectable_value(&mut trigger.mode, mode, crate::i18n::tr(label)).on_hover_text(crate::i18n::tr(hint));
                }
                if trigger.mode == TriggerMode::Off {
                    return;
                }
                if channels.is_empty() {
                    crate::theme::note(ui, crate::i18n::tr("The PLC triggers, so a trigger needs a channel from the PLC."));
                    return;
                }
                ui.separator();
                if auto_supported {
                    ui.selectable_value(&mut trigger.source, TriggerSource::Channel, crate::i18n::tr("Channel"))
                        .on_hover_text(crate::i18n::tr("When a channel crosses the level"));
                    ui.selectable_value(&mut trigger.source, TriggerSource::Overrun, crate::i18n::tr("Overrun"))
                        .on_hover_text(crate::i18n::tr("When the recorded task overruns its cycle: the window shows what came before and after"));
                } else {
                    trigger.source = TriggerSource::Channel;
                }
                trigger.channel = trigger.channel.min(channels.len().saturating_sub(1));
                if trigger.source == TriggerSource::Channel {
                let selected = channels.get(trigger.channel).map(|c| c.0.clone()).unwrap_or_else(|| crate::i18n::tr("(no channel)").into());
                egui::ComboBox::from_id_salt(("scope-trigger-channel", self.id)).selected_text(selected).show_ui(ui, |ui| {
                    for (index, (path, _)) in channels.iter().enumerate() {
                        ui.selectable_value(&mut trigger.channel, index, path);
                    }
                });
                for (edge, label, hint) in [(Edge::Rising, "↑", "Rising"), (Edge::Falling, "↓", "Falling"), (Edge::Both, "↕", "Both edges")] {
                    ui.selectable_value(&mut trigger.edge, edge, label).on_hover_text(crate::i18n::tr(hint));
                }
                let bool_channel = channels.get(trigger.channel).is_some_and(|c| c.1);
                ui.label(crate::i18n::tr("Level"));
                ui.add_enabled(!bool_channel, egui::DragValue::new(&mut trigger.level).speed(0.1))
                    .on_hover_text(crate::i18n::tr("Or drag the dashed T line in the plot"))
                    .on_disabled_hover_text(crate::i18n::tr("A BOOL triggers on its change (level 0.5)."));
                }
                ui.label(crate::i18n::tr("Before"));
                ui.add(egui::DragValue::new(&mut trigger.pre).range(0..=100).suffix(" %"))
                    .on_hover_text(crate::i18n::tr("How much of the window comes before the trigger"));
                ui.label(crate::i18n::tr("Window"));
                ui.add(egui::DragValue::new(&mut trigger.window).range(10..=MAX_SCOPE_READ).speed(10.))
                    .on_hover_text(crate::i18n::tr("Samples in a window: the task's period times this is its length"));
                if auto_supported {
                    ui.checkbox(&mut trigger.auto, crate::i18n::tr("Auto"))
                        .on_hover_text(crate::i18n::tr("A window also when nothing triggers for as long as one window, so the picture never stands still"));
                }
            });
        });
    }

    /// The black box's setup from what the scope records now: its channels, task and trigger.
    fn black_box_from_scope(&self) -> BlackBoxConfig {
        let trigger = (self.trigger.on_channel() && self.trigger.channel < self.plc()).then(|| BlackBoxTrigger {
            channel: self.trigger.channel as u32,
            edge: self.trigger.edge,
            level: if self.channels[self.trigger.channel].kind == "BOOL" { 0.5 } else { self.raw_level(self.trigger.channel, self.trigger.level) },
        });
        let old = self.black_box.as_ref();
        BlackBoxConfig {
            format: 1,
            channels: self.channels[..self.plc()].iter().map(|c| BlackBoxChannel { path: c.path.clone(), kind: c.kind.clone() }).collect(),
            task: self.task.clone(),
            every: self.every.max(1),
            window: old.map_or(2000, |b| b.window),
            pre: old.map_or(80, |b| b.pre),
            trigger,
            on_watchdog: old.is_none_or(|b| b.on_watchdog),
            on_alarm: old.is_some_and(|b| b.on_alarm),
            keep: old.map_or(20, |b| b.keep),
            min_interval_s: old.map_or(10, |b| b.min_interval_s),
        }
    }

    /// A recording saved on the PLC, shown from the moment it was saved for.
    fn open_recording(&mut self, recording: BlackBoxRecording) {
        if self.recording() {
            self.message = crate::i18n::tr("Stop the recording to open a black box recording.").into();
            return;
        }
        let channels = recording.channels.iter().map(|c| (c.path.clone(), c.kind.clone(), None)).collect();
        self.load(channels, recording.trigger_ns, recording.times_ns, recording.values, recording.events, (recording.task.clone(), recording.period_ns));
        self.triggered = true;
        self.show_level = false;
        self.windows = 0;
        self.lost = 0;
        self.cursors = [None, None];
        self.state = State::Stopped;
        self.follow = false;
        self.fit();
        self.message = crate::i18n::format(
            "Black box: {} · {} · task {}",
            &[&crate::project_report::utc_date(recording.saved_ms / 1000), &recording.reason, &recording.task],
        );
    }

    /// Shows samples that did not come from a running recording (a file, the black box):
    /// these channels, then the math channels kept from before unless `channels` has its own.
    fn load(&mut self, channels: Vec<(String, String, Option<Math>)>, origin: u64, times: Vec<u64>, values: Vec<Vec<f64>>, events: Vec<ScopeEvent>, source: (String, u64)) {
        let own_math = channels.iter().any(|c| c.2.is_some());
        let kept: Vec<Channel> = if own_math { Vec::new() } else { self.channels.drain(..).filter(|c| c.math.is_some()).collect() };
        let (recorded, math): (Vec<_>, Vec<_>) = channels.into_iter().partition(|c| c.2.is_none());
        self.channels = recorded.into_iter().chain(math).map(|(path, kind, math)| Channel { math, ..Channel::new(&path, &kind) }).collect();
        self.channels.extend(kept);
        self.origin = Some(origin);
        self.generation += 1;
        self.times = times.into_iter().collect();
        self.values = values.into_iter().map(|column| column.into_iter().collect()).collect();
        self.events = events;
        self.source = source;
        self.recording_id = None;
        self.math_editor = None;
        self.fresh_samples();
    }

    /// The samples as a file.
    fn file(&self) -> ScopeFile {
        let recorded = self.recorded();
        ScopeFile {
            format: 1,
            application: format!("Procerion Studio {}", env!("CARGO_PKG_VERSION")),
            saved_ms: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64),
            program: self.program.clone(),
            task: self.source.0.clone(),
            period_ns: self.source.1,
            origin_ns: self.origin.unwrap_or(0),
            triggered: self.triggered,
            channels: self
                .channels
                .iter()
                .map(|c| FileChannel { path: c.path.clone(), kind: c.kind.clone(), math: c.math.clone(), limits: c.limits, scale: c.scale.clone(), smoothing: c.smoothing, instrument: c.instrument.clone(), unit: c.unit.clone(), hidden: !c.visible })
                .collect(),
            times_ns: self.times.iter().copied().collect(),
            values: self.values.iter().zip(&self.channels).take(recorded).map(|(column, c)| c.raw.as_ref().unwrap_or(column).iter().copied().collect()).collect(),
            events: self.events.clone(),
        }
    }

    /// Opens a saved recording: a `.pscope` file, or a black box recording copied from a PLC.
    pub(crate) fn open_text(&mut self, text: &str) -> Result<(), String> {
        if self.recording() {
            return Err(crate::i18n::tr("Stop the recording to open a black box recording.").into());
        }
        let value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if value.get("origin_ns").is_some() {
            let file: ScopeFile = serde_json::from_value(value).map_err(|e| e.to_string())?;
            if file.format != 1 {
                return Err(crate::i18n::format("The file has format {}; this Studio knows 1.", &[&file.format.to_string()]));
            }
            let shown: Vec<_> = file.channels.iter().map(|c| (c.path.clone(), c.limits, c.scale.clone(), c.smoothing, c.instrument.clone(), c.unit.clone(), !c.hidden)).collect();
            let channels = file.channels.into_iter().map(|c| (c.path, c.kind, c.math)).collect();
            self.load(channels, file.origin_ns, file.times_ns, file.values, file.events, (file.task, file.period_ns));
            for (path, limits, scale, smoothing, instrument, unit, visible) in shown {
                if let Some(channel) = self.channels.iter_mut().find(|c| c.path == path) {
                    channel.limits = limits;
                    channel.scale = scale;
                    channel.smoothing = smoothing;
                    channel.instrument = instrument;
                    channel.unit = unit;
                    channel.visible = visible;
                }
            }
            self.apply_transforms();
            self.triggered = file.triggered;
            self.opened = Some((String::new(), Some(file.saved_ms)));
        } else {
            let recording: BlackBoxRecording = serde_json::from_value(value).map_err(|e| e.to_string())?;
            let channels = recording.channels.iter().map(|c| (c.path.clone(), c.kind.clone(), None)).collect();
            self.load(channels, recording.trigger_ns, recording.times_ns, recording.values, recording.events, (recording.task, recording.period_ns));
            self.triggered = true;
            self.opened = Some((crate::i18n::tr("Black box").to_owned(), None));
        }
        self.show_level = false;
        self.windows = 0;
        self.lost = 0;
        self.cursors = [None, None];
        self.state = State::Stopped;
        self.fit();
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn shown_channels(&self) -> Vec<(&str, bool)> {
        self.channels.iter().map(|c| (c.path.as_str(), c.visible)).collect()
    }

    /// The times in seconds, and each channel as it is shown: path, type, unit and values.
    #[allow(clippy::type_complexity)]
    pub(crate) fn columns(&self) -> (Vec<f64>, Vec<(String, String, String, Vec<f64>)>) {
        let times = self.times.iter().map(|&ns| self.seconds(ns)).collect();
        let channels = self.channels.iter().zip(&self.values).map(|(c, v)| (c.path.clone(), c.kind.clone(), c.shown_unit().to_owned(), v.iter().copied().collect())).collect();
        (times, channels)
    }

    /// The events: when in seconds, the kind and the text.
    pub(crate) fn recorded_events(&self) -> Vec<(f64, String, String)> {
        self.events.iter().map(|e| (self.seconds(e.time_ns), e.kind.clone(), e.text.clone())).collect()
    }

    /// What is shown now as a record to compare with others (records.rs).
    pub(crate) fn as_record(&self, name: &str) -> crate::records::Record {
        let times = self.times.iter().map(|&ns| self.seconds(ns)).collect();
        let channels = self
            .channels
            .iter()
            .zip(&self.values)
            .map(|(c, v)| (c.path.clone(), c.kind.clone(), c.shown_unit().to_owned(), v.iter().copied().collect()))
            .collect();
        let notes = self.events.iter().map(|e| (self.seconds(e.time_ns), event_name(&e.kind).to_owned(), e.text.clone())).collect();
        crate::records::from_scope(name, times, channels, notes)
    }

    /// Shows a relay's record as the recording: its waves in primary values, and the states that
    /// change.
    pub(crate) fn open_record(&mut self, record: &crate::records::Record) -> Result<(), String> {
        if self.recording() {
            return Err(crate::i18n::tr("Stop the recording first.").into());
        }
        let (mut channels, mut values) = (Vec::<(String, String, Option<Math>)>::new(), Vec::new());
        let mut add = |name: &str, kind: &str, column: Vec<f64>| {
            let path = (1..).map(|n| if n == 1 { name.to_owned() } else { format!("{name} ({n})") }).find(|p| !channels.iter().any(|c| c.0 == *p)).unwrap_or_default();
            channels.push((path, kind.to_owned(), None));
            values.push(column);
        };
        for wave in record.waves.iter().filter(|w| w.visible) {
            add(&wave.name, "REAL", wave.values.iter().map(|v| v * wave.to_primary).collect());
        }
        for state in record.states.iter().filter(|s| s.visible) {
            add(&state.name, "BOOL", state.values.iter().map(|v| f64::from(u8::from(*v))).collect());
        }
        if channels.is_empty() {
            return Err(crate::i18n::tr("The record shows no channels.").into());
        }
        let (start, _) = record.span();
        let times: Vec<u64> = record.times.iter().map(|t| ((t - start) * 1e9).round() as u64).collect();
        let origin = (-start * 1e9).round().max(0.) as u64;
        let period = times.get(1).copied().unwrap_or(0);
        self.load(channels, origin, times, values, Vec::new(), (record.name.clone(), period));
        for (channel, wave) in self.channels.iter_mut().zip(record.waves.iter().filter(|w| w.visible)) {
            channel.unit = wave.unit.clone();
        }
        self.triggered = true;
        self.show_level = false;
        self.windows = 0;
        self.lost = 0;
        self.cursors = [None, None];
        self.state = State::Stopped;
        self.opened = Some((record.file.clone(), None));
        self.fit();
        self.follow = false;
        Ok(())
    }

    /// What is shown now becomes the reference.
    fn take_reference(&mut self, name: String) {
        let times = self.times.iter().map(|&ns| self.seconds(ns)).collect();
        let columns = self.channels.iter().zip(&self.values).map(|(c, v)| (c.path.clone(), c.kind.clone(), v.iter().copied().collect())).collect();
        self.reference = Some(Reference { name, times, columns, shift: 0. });
    }

    /// A saved recording as the reference; what is shown stays.
    fn reference_from_text(&mut self, name: String, text: &str) -> Result<(), String> {
        let mut other = Scope::default();
        other.open_text(text)?;
        other.take_reference(name);
        self.reference = other.reference;
        Ok(())
    }

    /// The black box: its setup (sent with the next upload) and the recordings on the PLC.
    /// Opens the black box panel beside the plot (Studio 0.999.204: from the project tree and
    /// the alarm configuration).
    pub fn show_black_box(&mut self) {
        self.blackbox_panel = true;
    }

    pub fn black_box_shown(&self) -> bool {
        self.blackbox_panel
    }

    fn black_box_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new(crate::i18n::tr("Black box on the PLC")).strong());
        if !self.blackbox_supported {
            crate::theme::note(ui, crate::i18n::tr("Connect to Procerion runtime v0.27.0 or newer to see the recordings on the PLC."));
        }
        let mut enabled = self.black_box.is_some();
        if ui
            .checkbox(&mut enabled, crate::i18n::tr("Record a black box on the PLC"))
            .on_hover_text(crate::i18n::tr("Sent with the next upload: the PLC then records these channels all the time and keeps the windows it saves."))
            .changed()
        {
            self.black_box = if enabled { Some(self.black_box_from_scope()) } else { None };
        }
        if self.black_box.is_some()
            && ui
                .button(crate::i18n::tr("Take the scope's channels and trigger"))
                .on_hover_text(crate::i18n::tr("The channels, task and trigger above become the black box's"))
                .clicked()
        {
            self.black_box = Some(self.black_box_from_scope());
        }
        if let Some(config) = &mut self.black_box {
            let names: Vec<&str> = config.channels.iter().map(|c| c.path.as_str()).collect();
            crate::theme::note(ui, names.join(", "));
            let trigger = match config.trigger {
                Some(t) => crate::i18n::format(
                    "Saved when {} is {} {}",
                    &[config.channels.get(t.channel as usize).map_or("?", |c| c.path.as_str()), edge_text(t.edge), &format!("{}", t.level)],
                )
                .to_string(),
                None => crate::i18n::tr("Saved when asked (no trigger)").to_string(),
            };
            crate::theme::note(ui, trigger);
            egui::Grid::new(("blackbox-setup", self.id)).num_columns(2).show(ui, |ui| {
                ui.label(crate::i18n::tr("Window"));
                ui.add(egui::DragValue::new(&mut config.window).range(10..=MAX_SCOPE_READ).speed(10.).suffix(" samples"));
                ui.end_row();
                ui.label(crate::i18n::tr("Before"));
                ui.add(egui::DragValue::new(&mut config.pre).range(0..=100).suffix(" %"));
                ui.end_row();
                ui.label(crate::i18n::tr("Keep"));
                ui.add(egui::DragValue::new(&mut config.keep).range(1..=100).suffix(" recordings"));
                ui.end_row();
                ui.label(crate::i18n::tr("At most every"));
                ui.add(egui::DragValue::new(&mut config.min_interval_s).range(0..=3600).suffix(" s"))
                    .on_hover_text(crate::i18n::tr("For saves at the trigger and at alarms, to spare the PLC's flash; saves asked for and the watchdog's always go through"));
                ui.end_row();
            });
            ui.checkbox(&mut config.on_watchdog, crate::i18n::tr("Save when the watchdog stops the program"));
            ui.checkbox(&mut config.on_alarm, crate::i18n::tr("Save when an alarm comes"))
                .on_hover_text(crate::i18n::tr("Alarms of the alarm configuration (Procerion Runtime v0.45.0) and from the HMI gateway on the PLC (v0.30.0)"));
            crate::theme::note(ui, crate::i18n::tr("Changes reach the PLC with the next upload."));
        }
        ui.add_space(6.);
        ui.horizontal(|ui| {
            if ui.add_enabled(self.blackbox_supported, egui::Button::new(crate::i18n::tr("Refresh"))).clicked() {
                self.queued.push_back((BLACKBOX_LIST_METHOD, json!({})));
            }
            let configured = self.blackbox_list.as_ref().is_some_and(|l| l.configured);
            if ui
                .add_enabled(self.blackbox_supported && configured, egui::Button::new(crate::i18n::tr("Save now")))
                .on_hover_text(crate::i18n::tr("The PLC saves the window around now"))
                .on_disabled_hover_text(crate::i18n::tr("The running program has no black box; upload one with it"))
                .clicked()
            {
                self.queued.push_back((BLACKBOX_SAVE_METHOD, json!({})));
            }
        });
        let Some(list) = &self.blackbox_list else { return };
        if let Some(message) = &list.message {
            ui.colored_label(crate::theme::warning(), message);
        }
        if !list.configured {
            crate::theme::note(ui, crate::i18n::tr("The running program has no black box."));
        } else if list.suppressed > 0 {
            crate::theme::note(ui, crate::i18n::format("{} triggered saves left out (too soon after the last)", &[&list.suppressed.to_string()]));
        }
        if list.recordings.is_empty() {
            crate::theme::note(ui, crate::i18n::tr("No recordings saved on the PLC."));
        }
        let mut open = None;
        let mut delete = None;
        egui::Grid::new(("blackbox-list", self.id)).striped(true).show(ui, |ui| {
            for entry in &list.recordings {
                let when = crate::project_report::utc_date(entry.saved_ms / 1000);
                crate::theme::note(ui, when.trim_end_matches(" UTC")).on_hover_text("UTC");
                crate::theme::note(ui, &entry.reason).on_hover_text(crate::i18n::format(
                    "{} samples · {} kB",
                    &[&entry.samples.to_string(), &(entry.bytes / 1024).to_string()],
                ));
                if ui.small_button(crate::i18n::tr("Open")).clicked() {
                    open = Some(entry.id.clone());
                }
                if ui.small_button("×").on_hover_text(crate::i18n::tr("Delete it on the PLC")).clicked() {
                    delete = Some(entry.id.clone());
                }
                ui.end_row();
            }
        });
        if let Some(id) = open {
            self.queued.push_back((BLACKBOX_GET_METHOD, json!({"id": id})));
        }
        if let Some(id) = delete {
            self.queued.push_back((BLACKBOX_DELETE_METHOD, json!({"id": id})));
        }
    }

    /// «+ Math channel» and the editor: A, the operation, B, gain and offset.
/// The events that match the list's search and shown kinds, in time order (their indexes).
    fn listed_events(&self) -> Vec<usize> {
        let filter = self.event_filter.trim().to_lowercase();
        let mut listed: Vec<usize> = (0..self.events.len())
            .filter(|&i| {
                let event = &self.events[i];
                if self.hidden_kinds.contains(&event.kind) || (filter.is_empty() && !self.show_repeated && self.is_repeated(event)) {
                    return false;
                }
                filter.is_empty()
                    || event.text.to_lowercase().contains(&filter)
                    || event.kind.to_lowercase().contains(&filter)
                    || crate::i18n::tr(event_name(&event.kind)).to_lowercase().contains(&filter)
            })
            .collect();
        listed.sort_by_key(|&i| (self.events[i].time_ns, i));
        listed
    }

    /// The setup as a trace named `name` (0.999.192): the channels with their math and limits,
    /// the task, every how many runs, how many samples, the trigger and the view.
    pub fn trace(&self, name: &str) -> crate::scope_trace::Trace {
        use crate::scope_trace::{TraceChannel, TraceTrigger};
        let trigger = if self.trigger.mode == TriggerMode::Off {
            None
        } else {
            self.channels.get(self.trigger.channel).map(|channel| TraceTrigger {
                channel: channel.path.clone(),
                edge: self.trigger.edge,
                level: self.trigger.level,
                pre: self.trigger.pre,
                window: self.trigger.window,
                single: self.trigger.mode == TriggerMode::Single,
                overrun: self.trigger.source == TriggerSource::Overrun,
                auto: self.trigger.auto,
            })
        };
        crate::scope_trace::Trace {
            name: name.into(),
            task: self.task.clone(),
            every: self.every.max(1),
            buffer: self.buffer,
            mode: crate::scope_trace::mode_key(self.mode).into(),
            channels: self
                .channels
                .iter()
                .map(|c| TraceChannel { path: c.path.clone(), kind: c.kind.clone(), visible: c.visible, math: c.math.clone(), limits: c.limits, scale: c.scale.clone(), smoothing: c.smoothing, instrument: c.instrument.clone(), unit: c.unit.clone() })
                .collect(),
            trigger,
            view: self.view(),
        }
    }

    /// Sets the scope up from `trace`: the samples shown go, the channels the build does not have
    /// are left out (all are kept without a build), and the trace becomes the active one.
    pub fn apply_trace(&mut self, index: usize, artifact: Option<&crate::build::Artifact>) -> Result<(), String> {
        let Some(trace) = self.traces.get(index).cloned() else { return Err(crate::i18n::tr("The trace is gone.").into()) };
        if self.recording() {
            return Err(crate::i18n::tr("Stop the recording to open another trace.").into());
        }
        let known = |c: &crate::scope_trace::TraceChannel| c.math.is_some() || c.instrument.is_some() || artifact.is_none_or(|a| a.variables.iter().any(|v| v.path == c.path && v.kind == c.kind));
        let missing: Vec<&str> = trace.channels.iter().filter(|c| !known(c)).map(|c| c.path.as_str()).collect();
        let channel = |c: &crate::scope_trace::TraceChannel| Channel { visible: c.visible, math: c.math.clone(), limits: c.limits, scale: c.scale.clone(), smoothing: c.smoothing, instrument: c.instrument.clone(), unit: c.unit.clone(), ..Channel::new(&c.path, &c.kind) };
        let recorded = trace.channels.iter().filter(|c| c.math.is_none() && c.instrument.is_none() && known(c)).take(MAX_SCOPE_CHANNELS).map(channel);
        let measured = trace.channels.iter().filter(|c| c.math.is_none() && c.instrument.is_some()).map(channel);
        let math = trace.channels.iter().filter(|c| c.math.is_some()).take(MAX_MATH).map(channel);
        self.channels = recorded.chain(measured).chain(math).collect();
        self.state = State::Idle;
        self.times.clear();
        self.values.clear();
        self.events.clear();
        self.origin = None;
        self.lost = 0;
        self.follow = true;
        self.away = None;
        self.cursors = [None, None];
        self.recording_id = None;
        self.opened = None;
        self.started_ms = None;
        self.math_editor = None;
        self.note_editor = None;
        self.selected_event = None;
        self.triggered = false;
        self.windows = 0;
        self.windows_lost = 0;
        self.armed = None;
        self.show_level = false;
        self.xy_x = 0;
        self.spectrogram_channel = 0;
        self.revision += 1;
        self.task = trace.task.clone();
        self.every = trace.every.max(1);
        self.buffer = trace.buffer.clamp(10, plc_runtime_client::scope::MAX_SCOPE_SAMPLES);
        self.mode = crate::scope_trace::mode_of(&trace.mode);
        self.trigger = match trace.trigger.as_ref().and_then(|t| self.channels.iter().position(|c| c.path == t.channel && c.math.is_none() && c.instrument.is_none()).map(|i| (i, t))) {
            Some((channel, t)) => TriggerSettings { mode: if t.single { TriggerMode::Single } else { TriggerMode::Normal }, channel, edge: t.edge, level: t.level, pre: t.pre, window: t.window, source: if t.overrun { TriggerSource::Overrun } else { TriggerSource::Channel }, auto: t.auto },
            None => TriggerSettings { mode: TriggerMode::Off, ..self.trigger },
        };
        self.set_view(trace.view.clone());
        self.active_trace = Some(index);
        self.message = if missing.is_empty() {
            crate::i18n::format("Opened the trace {}.", &[&trace.name])
        } else {
            crate::i18n::format("Opened the trace {}; not in the build: {}", &[&trace.name, &missing.join(", ")])
        };
        Ok(())
    }

    /// Opens trace `index`, with what went wrong in the scope's message; whether it opened.
    pub fn open_trace(&mut self, index: usize, artifact: Option<&crate::build::Artifact>) -> bool {
        match self.apply_trace(index, artifact) {
            Ok(()) => true,
            Err(error) => {
                self.message = error;
                false
            }
        }
    }

    /// The active trace differs from the scope's setup.
    pub fn trace_changed(&self) -> bool {
        // Which view is in front is kept with the trace, but looking at another changes nothing.
        let setup = |mut trace: crate::scope_trace::Trace| {
            if let Some(view) = &mut trace.view {
                view.board = None;
            }
            trace.view = trace.view.filter(|view| *view != ScopeView::default());
            trace
        };
        self.active_trace.and_then(|i| self.traces.get(i)).is_some_and(|t| setup(t.clone()) != setup(self.trace(&t.name)))
    }

    /// A trace chosen in the bar, for the runtime panel to open with its build.
    pub fn take_trace_request(&mut self) -> Option<usize> {
        self.trace_request.take()
    }

    /// Forgets trace `index` (deleted in the tree); the active one follows.
    pub fn remove_trace(&mut self, index: usize) {
        if index >= self.traces.len() {
            return;
        }
        self.traces.remove(index);
        self.active_trace = match self.active_trace {
            Some(i) if i == index => None,
            Some(i) if i > index => Some(i - 1),
            other => other,
        };
    }

    /// A new trace from the scope's setup, made active; its index.
    pub fn new_trace(&mut self, name: &str) -> Result<usize, String> {
        crate::scope_trace::check_name(name, &self.traces, None)?;
        if self.traces.len() >= crate::scope_trace::MAX_TRACES {
            return Err(crate::i18n::format("At most {} traces.", &[&crate::scope_trace::MAX_TRACES.to_string()]));
        }
        self.traces.push(self.trace(name.trim()));
        self.active_trace = Some(self.traces.len() - 1);
        Ok(self.traces.len() - 1)
    }

    /// The bar over the toolbar: the trace the scope was set up from, another to open, saving
    /// the setup back, and the name of a new one.
    fn trace_bar(&mut self, ui: &mut egui::Ui) {
        if self.traces.is_empty() && self.trace_draft.is_none() {
            return;
        }
        let tr = crate::i18n::tr;
        ui.horizontal_wrapped(|ui| {
            crate::scope_icons::glyph(ui, Glyph::Folder);
            ui.label(tr("Trace"));
            let shown = self.active_trace.and_then(|i| self.traces.get(i)).map_or_else(|| tr("(none)").to_owned(), |t| t.name.clone());
            egui::ComboBox::from_id_salt(("scope-trace", self.id)).selected_text(shown).show_ui(ui, |ui| {
                if ui.selectable_label(self.active_trace.is_none(), tr("(none)")).on_hover_text(tr("The scope's setup is not saved to a trace")).clicked() {
                    self.active_trace = None;
                }
                for (index, trace) in self.traces.iter().enumerate() {
                    if ui.selectable_label(self.active_trace == Some(index), &trace.name).clicked() && self.active_trace != Some(index) {
                        self.trace_request = Some(index);
                    }
                }
            });
            if let Some(index) = self.active_trace.filter(|_| self.trace_changed()) {
                ui.colored_label(crate::theme::warning(), tr("● changed"));
                if ui.button(tr("Save to trace")).on_hover_text(tr("Writes the scope's channels, task, trigger and view to the trace")).clicked() {
                    let name = self.traces[index].name.clone();
                    self.traces[index] = self.trace(&name);
                }
                if ui.button(tr("Revert")).on_hover_text(tr("Sets the scope up from the trace again")).clicked() {
                    self.trace_request = Some(index);
                }
            }
            if let Some(mut name) = self.trace_draft.take() {
                ui.separator();
                ui.label(tr("New trace"));
                let field = ui.add(crate::theme::field(&mut name).desired_width(172.));
                let valid = crate::scope_trace::check_name(&name, &self.traces, None);
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let create = ui.add_enabled(valid.is_ok(), egui::Button::new(tr("Create"))).on_disabled_hover_text(valid.err().unwrap_or_default()).clicked();
                let cancel = ui.button(tr("Avbryt")).clicked();
                if (create || enter) && crate::scope_trace::check_name(&name, &self.traces, None).is_ok() {
                    match self.new_trace(&name) {
                        Ok(_) => self.message = crate::i18n::format("Saved the trace {}.", &[name.trim()]),
                        Err(error) => self.message = error,
                    }
                } else if !cancel {
                    self.trace_draft = Some(name);
                }
            }
        });
    }

    /// What the project keeps of the scope's view; none when it is the default.
    pub fn view(&self) -> Option<ScopeView> {
        let view = ScopeView {
            hidden_kinds: self.hidden_kinds.clone(),
            hide_events: !self.show_events,
            spectrogram_log: self.spectrogram_log,
            spectrogram_band: self.spectrogram_band,
            harmonic_u: self.harmonic_u.clone(),
            harmonic_i: self.harmonic_i.clone(),
            three_phase: self.three_phase,
            harmonic_u2: self.harmonic_more[0].0.clone(),
            harmonic_i2: self.harmonic_more[0].1.clone(),
            harmonic_u3: self.harmonic_more[1].0.clone(),
            harmonic_i3: self.harmonic_more[1].1.clone(),
            fft_bars: self.fft_bars,
            fft_limits: false,
            voltage_limits: self.voltage_limits.key().map(str::to_owned),
            current_limits: self.current_limits.key().map(str::to_owned),
            board: self.boards.active_name(),
        };
        (view != ScopeView::default()).then_some(view)
    }

    /// The view the project kept (none: the default).
    pub fn set_view(&mut self, view: Option<ScopeView>) {
        let view = view.unwrap_or_default();
        self.open_board(view.board.as_deref());
        self.hidden_kinds = view.hidden_kinds;
        self.show_events = !view.hide_events;
        self.spectrogram_log = view.spectrogram_log;
        self.spectrogram_band = view.spectrogram_band.filter(|(low, high)| low.is_finite() && high.is_finite() && high > low);
        self.harmonic_u = view.harmonic_u;
        self.harmonic_i = view.harmonic_i;
        self.three_phase = view.three_phase;
        self.harmonic_more = [(view.harmonic_u2, view.harmonic_i2), (view.harmonic_u3, view.harmonic_i3)];
        self.fft_bars = view.fft_bars;
        // A project from 0.999.159 to 163 kept EN 50160 as a yes or no.
        self.voltage_limits = match view.voltage_limits.as_deref() {
            Some(key) => VoltageLimits::from_key(key),
            None if view.fft_limits => VoltageLimits::En50160,
            None => VoltageLimits::None,
        };
        self.current_limits = view.current_limits.as_deref().map_or(CurrentLimits::None, CurrentLimits::from_key);
    }

    /// The events the plot shows: all with «Show events» on, but the kinds left out
    /// (0.999.146); none with it off.
    fn shown_events(&self) -> impl Iterator<Item = (usize, &ScopeEvent)> {
        self.events.iter().enumerate().filter(move |(_, e)| self.show_events && !self.hidden_kinds.contains(&e.kind))
    }

    /// Whether the event is one of the writes something makes over and over.
    fn is_repeated(&self, event: &ScopeEvent) -> bool {
        !self.repeated.1.is_empty() && written(event).is_some_and(|path| self.repeated.1.contains(path))
    }

    /// Finds them again when there are other events.
    fn find_repeated(&mut self) {
        if self.repeated.0 != self.events.len() {
            self.repeated = (self.events.len(), repeated_writes(&self.events));
        }
    }

    /// The kinds of the events, with how many of each, in the order of their marks.
    fn event_kinds(&self) -> Vec<(String, usize)> {
        const ORDER: [&str; 7] = ["write", "force", "release", "overrun", "upload", "alarm", "note"];
        let mut counts: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
        for event in &self.events {
            *counts.entry(event.kind.as_str()).or_default() += 1;
        }
        let rank = |kind: &str| ORDER.iter().position(|k| *k == kind).unwrap_or(ORDER.len());
        let mut kinds: Vec<(String, usize)> = counts.into_iter().map(|(kind, count)| (kind.to_owned(), count)).collect();
        kinds.sort_by_key(|(kind, _)| (rank(kind), kind.clone()));
        kinds
    }

    /// Shows event `index` in the middle of the plot, with the span kept, and marks it.
    fn jump_to_event(&mut self, index: usize) {
        let Some(event) = self.events.get(index) else { return };
        let (start, end) = self.time_view();
        let half = ((end - start) / 2.).max(1e-3);
        let t = self.seconds(event.time_ns);
        self.selected_event = Some((event.time_ns, event.kind.clone()));
        self.hidden_kinds.remove(&event.kind);
        self.view = (t - half, t + half);
        self.follow = false;
        self.mode = ViewMode::Time;
        self.show_events = true;
    }

    /// The listed event before (`forward` false) or after the middle of the view.
    fn neighbour_event(&self, forward: bool) -> Option<usize> {
        let (start, end) = self.time_view();
        let middle = (start + end) / 2.;
        let listed = self.listed_events();
        // A little slack, so the event in the middle (just jumped to) is not found again.
        let slack = (end - start) * 1e-6;
        if forward {
            listed.into_iter().find(|&i| self.seconds(self.events[i].time_ns) > middle + slack)
        } else {
            listed.into_iter().rev().find(|&i| self.seconds(self.events[i].time_ns) < middle - slack)
        }
    }

    /// The events as a list (0.999.143): search, previous and next, and a click shows one.
    pub(crate) fn events_ui(&mut self, ui: &mut egui::Ui, open: bool) {
        if self.events.is_empty() {
            return;
        }
        self.find_repeated();
        ui.separator();
        let mut jump = None;
        egui::CollapsingHeader::new(crate::i18n::format("Events ({})", &[&self.events.len().to_string()]))
            .id_salt(("scope-events", self.id))
            .default_open(open)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.small_button("◀").on_hover_text(crate::i18n::tr("The event before the middle of the plot")).clicked() {
                        jump = self.neighbour_event(false);
                    }
                    if ui.small_button("▶").on_hover_text(crate::i18n::tr("The event after the middle of the plot")).clicked() {
                        jump = self.neighbour_event(true);
                    }
                    ui.add(crate::theme::field(&mut self.event_filter).hint_text(crate::theme::hint(crate::i18n::tr("Search the events"))).desired_width(162.));
                });
                // The kinds there are, each shown or left out with a click (0.999.145).
                let kinds = self.event_kinds();
                ui.horizontal_wrapped(|ui| {
                    for (kind, count) in &kinds {
                        let (glyph, tint) = event_mark(kind);
                        let shown = !self.hidden_kinds.contains(kind);
                        let text = egui::RichText::new(format!("{glyph} {count}")).color(if shown { tint } else { crate::theme::muted() });
                        let hint = crate::i18n::format(if shown { "{}: click to leave out of the list and the plot" } else { "{}: click to show" }, &[crate::i18n::tr(event_name(kind))]);
                        if ui.selectable_label(shown, text).on_hover_text(hint).clicked() {
                            if shown {
                                self.hidden_kinds.insert(kind.clone());
                            } else {
                                self.hidden_kinds.remove(kind);
                            }
                        }
                    }
                    if !self.repeated.1.is_empty() && !self.hidden_kinds.contains("write") {
                        let count = self.events.iter().filter(|e| self.is_repeated(e)).count();
                        let names: Vec<&str> = self.repeated.1.iter().take(12).map(String::as_str).collect();
                        let hint = format!("{}\n{}{}", crate::i18n::tr("Repeated writes, from an extension, OPC UA or an HMI: click to list them too, or leave them out. A search finds them anyway."), names.join("\n"), if self.repeated.1.len() > names.len() { "\n…" } else { "" });
                        if ui.selectable_label(self.show_repeated, crate::i18n::format("Repeated {}", &[&count.to_string()])).on_hover_text(hint).clicked() {
                            self.show_repeated = !self.show_repeated;
                        }
                    }
                    if !self.hidden_kinds.is_empty() && ui.small_button(crate::i18n::tr("All")).clicked() {
                        self.hidden_kinds.clear();
                    }
                });
                let listed = self.listed_events();
                if listed.is_empty() {
                    crate::theme::note(ui, crate::i18n::tr("No event matches the search."));
                    return;
                }
                let span = self.extent().map_or(1., |(first, last)| last - first);
                egui::ScrollArea::vertical().id_salt(("scope-events-list", self.id)).max_height(220.).show_rows(ui, 18., listed.len(), |ui, rows| {
                    for &index in &listed[rows] {
                        let event = &self.events[index];
                        let (glyph, tint) = event_mark(&event.kind);
                        let selected = self.selected_event.as_ref().is_some_and(|(time_ns, kind)| *time_ns == event.time_ns && *kind == event.kind);
                        ui.horizontal(|ui| {
                            ui.colored_label(tint, glyph);
                            let line = format!("{}  {}", time_text(self.seconds(event.time_ns), span), event.text);
                            if ui
                                .selectable_label(selected, egui::RichText::new(line).monospace().small())
                                .on_hover_text(format!("{}: {}", crate::i18n::tr(event_name(&event.kind)), event.text))
                                .clicked()
                            {
                                jump = Some(index);
                            }
                        });
                    }
                });
            });
        if let Some(index) = jump {
            self.jump_to_event(index);
        }
    }

/// An alarm from Studio's own visu for the PLC's recordings, sent when the connection is
    /// free; `raised` asks a black box with `on_alarm` to save (Studio 0.999.144).
    pub fn queue_alarm_note(&mut self, text: &str, raised: bool) {
        let text = note_text(text);
        if text.is_empty() || self.queued.len() >= 64 {
            return;
        }
        let mut params = json!({"kind": plc_runtime_client::scope::EVENT_ALARM, "text": text});
        if raised {
            params["raised"] = true.into();
        }
        self.queued.push_back((SCOPE_NOTE_METHOD, params));
    }

    /// Adds a note at the sample taken at `time_ns`, or changes note `index`; an empty
    /// text removes it. False when there is no sample to put it at.
    fn set_note(&mut self, index: Option<usize>, time_ns: u64, text: &str) -> bool {
        let text = note_text(text);
        match index.filter(|&i| self.events.get(i).is_some_and(|e| e.kind == EVENT_NOTE)) {
            Some(i) if text.is_empty() => {
                self.events.remove(i);
            }
            Some(i) => self.events[i].text = text,
            None if text.is_empty() => return false,
            None => {
                let Some(row) = self.times.iter().position(|&ns| ns == time_ns) else { return false };
                // The sample's number in the recording, counted like the runtime's.
                let sample = match &self.state {
                    State::Recording { after, .. } => after.saturating_sub((self.times.len() - row) as u64),
                    _ => row as u64,
                };
                let at = self.events.partition_point(|e| e.time_ns <= time_ns);
                // To the PLC's scope recording and black box too, at the same sample (runtime
                // v0.31.0); a change or a removal stays in Studio.
                if let Some(recording) = self.recording_id.filter(|_| self.notes_supported) {
                    self.queued.push_back((SCOPE_NOTE_METHOD, json!({"kind": EVENT_NOTE, "text": text, "recording": recording, "time_ns": time_ns})));
                }
                self.events.insert(at, ScopeEvent { sample, time_ns, kind: EVENT_NOTE.into(), text });
            }
        }
        true
    }

    /// Opens the note editor for a new note at the sample nearest `t` (seconds).
    fn new_note(&mut self, t: f64) {
        if let Some(row) = self.nearest(t) {
            self.note_editor = Some(NoteEdit { index: None, time_ns: self.times[row], text: String::new() });
        }
    }

    /// The note being written, under the math channels.
    fn note_ui(&mut self, ui: &mut egui::Ui) {
        let reaches_plc = self.notes_supported && self.recording_id.is_some() && self.note_editor.as_ref().is_some_and(|e| e.index.is_none());
        let Some(edit) = &mut self.note_editor else { return };
        let mut done: Option<bool> = None;
        let mut remove = false;
        let at = time_text(self.origin.map_or(0., |o| (edit.time_ns as f64 - o as f64) / 1e9), 1.);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(egui::RichText::new(crate::i18n::format("Note at {}", &[&at])).strong());
            let field = ui.add(crate::theme::field(&mut edit.text).char_limit(plc_runtime_client::scope::MAX_NOTE_CHARS).hint_text(crate::theme::hint(crate::i18n::tr("What happened here"))).desired_width(252.));
            if !field.has_focus() && edit.text.is_empty() {
                field.request_focus();
            }
            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                done = Some(true);
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(!note_text(&edit.text).is_empty(), egui::Button::new(crate::i18n::tr("OK"))).clicked() {
                    done = Some(true);
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    done = Some(false);
                }
                if edit.index.is_some() && ui.button(crate::i18n::tr("Remove")).clicked() {
                    remove = true;
                }
            });
            crate::theme::note(ui, crate::i18n::tr(if reaches_plc {
                "Kept with the samples and saved with the recording; also noted in the PLC's recording and black box, where it cannot be changed."
            } else {
                "Kept with the samples and saved with the recording; it does not reach the PLC."
            }));
        });
        if remove {
            let edit = self.note_editor.take().unwrap();
            self.set_note(edit.index, edit.time_ns, "");
        } else if let Some(save) = done {
            let edit = self.note_editor.take().unwrap();
            if save {
                self.set_note(edit.index, edit.time_ns, &edit.text);
            }
        }
    }

    fn math_ui(&mut self, ui: &mut egui::Ui) {
        let sources: Vec<String> = self.channels.iter().filter(|c| c.math.is_none()).map(|c| c.path.clone()).collect();
        if self.math_editor.is_none() {
            let room = self.channels.len() - self.recorded() < MAX_MATH;
            if ui
                .add_enabled(!sources.is_empty() && room, IconButton::new(Glyph::Math, crate::i18n::tr("Math channel")))
                .on_hover_text(crate::i18n::tr("A channel worked out from others: A − B, A + B, A × B, A ÷ B, a scaled A or an expression"))
                .clicked()
            {
                let b = sources.get(1).or(sources.first()).cloned().unwrap_or_default();
                let op = if sources.len() > 1 { MathOp::Sub } else { MathOp::Scale };
                self.math_editor = Some((self.channels.len(), Math { a: sources[0].clone(), op, b, gain: 1., offset: 0., expr: String::new() }));
            }
            return;
        }
        let at = self.math_editor.as_ref().map_or(0, |e| e.0).min(self.channels.len());
        // An expression may use every channel before it, the math channels too.
        let names: Vec<String> = self.channels[..at].iter().map(|c| c.path.clone()).collect();
        let Some((_, math)) = &mut self.math_editor else { return };
        let mut done = None;
        let mut fine = true;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(egui::RichText::new(crate::i18n::tr("Math channel")).strong());
            egui::Grid::new(("scope-math", self.id)).num_columns(2).show(ui, |ui| {
                let pick = |ui: &mut egui::Ui, salt: &str, value: &mut String| {
                    egui::ComboBox::from_id_salt((salt, self.id)).selected_text(spelled(value)).width(160.).show_ui(ui, |ui| {
                        for source in &sources {
                            ui.selectable_value(value, source.clone(), spelled(source));
                        }
                    });
                };
                let op_name = |op: MathOp| match op {
                    MathOp::Scale => crate::i18n::tr("only A").to_string(),
                    MathOp::Expr => crate::i18n::tr("expression").to_string(),
                    op => format!("A {} B", op.symbol()),
                };
                ui.label(crate::i18n::tr("Operation"));
                let before = math.op;
                egui::ComboBox::from_id_salt(("scope-math-op", self.id)).selected_text(op_name(math.op)).width(160.).show_ui(ui, |ui| {
                    for op in MathOp::ALL {
                        ui.selectable_value(&mut math.op, op, op_name(op));
                    }
                });
                ui.end_row();
                if math.op != MathOp::Expr {
                    ui.label("A");
                    pick(ui, "scope-math-a", &mut math.a);
                    ui.end_row();
                }
                // From A op B to an expression: it starts as what was chosen.
                if math.op == MathOp::Expr && before != MathOp::Expr && math.expr.trim().is_empty() {
                    math.expr = expression_from(math, before);
                }
                if math.op == MathOp::Expr {
                    ui.label(crate::i18n::tr("Expression"));
                    ui.add(
                        egui::TextEdit::multiline(&mut math.expr)
                            .code_editor()
                            .desired_rows(2)
                            .desired_width(312.)
                            .hint_text(crate::theme::hint("(MAIN.A - MAIN.B) * 2")),
                    );
                    ui.end_row();
                    ui.label("");
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt(("scope-math-insert", self.id))
                            .selected_text(crate::i18n::tr("Insert a channel"))
                            .width(160.)
                            .show_ui(ui, |ui| {
                                for name in &names {
                                    if ui.selectable_label(false, name).clicked() {
                                        let text = crate::scope_expr::quoted(name);
                                        let space = if math.expr.is_empty() || math.expr.ends_with([' ', '(']) { "" } else { " " };
                                        math.expr = format!("{}{space}{text}", math.expr);
                                    }
                                }
                            });
                        ui.label("?").on_hover_text(expression_help());
                    });
                    ui.end_row();
                }
                if math.op == MathOp::Expr {
                    // No gain or offset: the expression has room for them.
                } else if math.op != MathOp::Scale {
                    ui.label("B");
                    pick(ui, "scope-math-b", &mut math.b);
                    ui.end_row();
                }
                if math.op != MathOp::Expr {
                    ui.label(crate::i18n::tr("Gain"));
                    ui.add(egui::DragValue::new(&mut math.gain).speed(0.01));
                    ui.end_row();
                    ui.label(crate::i18n::tr("Offset"));
                    ui.add(egui::DragValue::new(&mut math.offset).speed(0.1));
                    ui.end_row();
                }
            });
            if math.op == MathOp::Expr {
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                match crate::scope_expr::compile(&math.expr, &names) {
                    Ok(program) if program.boolean => {
                        crate::theme::note(ui, crate::i18n::tr("A comparison: drawn as a BOOL lane"));
                    }
                    Ok(_) => {}
                    Err(error) => {
                        fine = false;
                        ui.colored_label(crate::theme::error(), error);
                    }
                }
            } else {
                crate::theme::note(ui, math.label());
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(fine, egui::Button::new(crate::i18n::tr("OK"))).clicked() {
                    done = Some(true);
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    done = Some(false);
                }
            });
        });
        match done {
            Some(true) => {
                let (index, math) = self.math_editor.take().unwrap();
                self.set_math(index, math);
            }
            Some(false) => self.math_editor = None,
            None => {}
        }
    }

    pub(crate) fn legend(&mut self, ui: &mut egui::Ui) {
        let mut remove = None;
        let mut choice = ChannelChoice::default();
        let mut edit = None;
        self.channel_search(ui);
        self.instruments_ui(ui);
        // The analog channels, for «Power with».
        let analog: Vec<(usize, String)> = self.channels.iter().enumerate().filter(|(_, c)| c.kind != "BOOL").map(|(i, c)| (i, c.path.clone())).collect();
        let at = self.cursors[0].and_then(|t| self.nearest(t)).or(self.times.len().checked_sub(1));
        let at_time = self.cursors[0].or_else(|| at.map(|row| self.seconds(self.times[row])));
        if let Some(reference) = &mut self.reference {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(crate::i18n::tr("Reference")).strong()).on_hover_text(&reference.name);
                ui.add(egui::DragValue::new(&mut reference.shift).speed(0.01).suffix(" s"))
                    .on_hover_text(crate::i18n::tr("Moves the reference along the time axis"));
                if ui.small_button("×").on_hover_text(crate::i18n::tr("Remove the reference")).clicked() {
                    remove = Some(usize::MAX);
                }
            });
            crate::theme::note(ui, &reference.name);
            ui.separator();
        }
        if remove.take() == Some(usize::MAX) {
            self.reference = None;
        }
        for index in 0..self.channels.len() {
            let stats = self.statistics(index);
            let outside = self.outside_share(index);
            let value = at.and_then(|row| self.values.get(index)?.get(row).copied());
            let reference = self.reference.as_ref().and_then(|r| r.value_at(&self.channels[index].path, at_time?));
            let channel = &mut self.channels[index];
            let tint = color(index);
            let boolean = channel.kind == "BOOL";
            // A card per channel (0.999.162): a stripe of its colour, its name and kind, the value
            // at the cursor (or the newest) large, and min, max and mean in view under it.
            let frame = egui::Frame::new()
                .inner_margin(egui::Margin { left: 10, right: 4, top: 4, bottom: 5 })
                .corner_radius(4.)
                .fill(crate::theme::panel())
                .stroke(Stroke::new(1_f32, crate::theme::border().gamma_multiply(0.7)));
            let card = frame.show(ui, |ui| {
                // A little room on the right, clear of the scroll bar.
                ui.set_width((ui.available_width() - 6.).max(80.));
                ui.horizontal(|ui| {
                    let eye = if channel.visible { Glyph::Eye } else { Glyph::EyeOff };
                    if ui.add(IconButton::new(eye, "")).on_hover_text(crate::i18n::tr("Show or hide the channel in the plot")).clicked() {
                        channel.visible = !channel.visible;
                    }
                    // Room for the buttons; a long name is cut short.
                    let room = (ui.available_width() - if channel.math.is_some() { 114. } else { 76. }).max(50.);
                    ui.scope(|ui| {
                        ui.set_max_width(room);
                        ui.vertical(|ui| {
                            let name = ui
                                .add(egui::Label::new(egui::RichText::new(spelled(&channel.path)).strong()).truncate().sense(Sense::click()))
                                    .on_hover_text(format!("{}
        {}
        {}", spelled(&channel.path), channel.kind, crate::i18n::tr("Right click or the settings button: scale, smoothing, limits and analysis over time")));
                                procerion_ui::menu::context(&name, |ui| channel_menu(ui, index, channel, value, &analog, &mut choice));
                            let what = if channel.math.is_some() {
                                crate::i18n::format("{} · math channel", &[&channel.kind])
                            } else if let Some(shown) = channel.transform_text() {
                                format!("{} · {shown}", channel.kind)
                            } else {
                                channel.kind.clone()
                            };
                            ui.label(egui::RichText::new(what).small().color(crate::theme::muted()));
                        });
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        if ui.add(IconButton::new(Glyph::Remove, "")).on_hover_text(crate::i18n::tr("Remove the channel (not while recording)")).clicked() {
                            remove = Some(index);
                        }
                        // 0.999.206: the channel's menu behind a button, not only a right click.
                        crate::scope_icons::icon_menu(ui, Glyph::Settings, |ui| channel_menu(ui, index, channel, value, &analog, &mut choice))
                            .on_hover_text(crate::i18n::tr("Scale, smoothing, limits and analysis over time"));
                        if channel.math.is_some() && ui.add(IconButton::new(Glyph::Math, "")).on_hover_text(crate::i18n::tr("Change the math channel")).clicked() {
                            edit = Some(index);
                        }
                    });
                });
                let shown = value.map(|v| channel.text(v)).unwrap_or_else(|| "—".into());
                ui.label(egui::RichText::new(shown).size(20.).strong().color(if channel.visible { tint } else { crate::theme::muted() }));
                if let Some(v) = reference {
                    crate::theme::note(ui, format!("{} {}", crate::i18n::tr("reference"), channel.text(v)));
                }
                match outside {
                    Some(share) if share > 0. => {
                        ui.label(egui::RichText::new(crate::i18n::format("Outside the limits {} % of the time in view", &[&format!("{share:.1}")])).small().color(crate::theme::error()));
                    }
                    Some(_) => {
                        ui.label(egui::RichText::new(crate::i18n::tr("Within the limits")).small().color(crate::theme::muted()));
                    }
                    None => {}
                }
                if let Some((min, max, mean)) = stats {
                    let mean_text = if boolean { format!("{:.1} % TRUE", mean * 100.) } else if channel.shown_scale().is_some() { channel.text(mean) } else { channel.text_as("REAL", mean) };
                    ui.columns(3, |columns| {
                        for (column, (caption, text)) in columns.iter_mut().zip([
                            ("Min", channel.text(min)),
                            ("Max", channel.text(max)),
                            ("Mean", mean_text),
                        ]) {
                            column.label(egui::RichText::new(crate::i18n::tr(caption)).small().color(crate::theme::muted()));
                            column.add(egui::Label::new(egui::RichText::new(text).monospace()).truncate());
                        }
                    });
                }
            });
            let r = card.response.rect;
            let stripe = Rect::from_min_max(r.left_top(), egui::pos2(r.left() + 4., r.bottom()));
            ui.painter().rect_filled(stripe, egui::CornerRadius { nw: 4, sw: 4, ne: 0, se: 0 }, if channel.visible { tint } else { crate::theme::muted() });
            ui.add_space(3.);
        }
        if let Some(index) = remove {
            self.remove(index);
        }
        let ChannelChoice { over_time, transform, power } = choice;
        if let Some(index) = transform {
            self.apply_transform(index);
            self.recompute_math();
        }
        if let Some(index) = edit {
            self.math_editor = self.channels[index].math.clone().map(|math| (index, math));
        }
        if let Some((index, func)) = over_time {
            self.add_over_time(index, func);
        }
        if let Some((u, i)) = power {
            self.add_power(u, i);
        }
        self.math_ui(ui);
        self.note_ui(ui);
        self.events_ui(ui, false);
        // The cursors: time, the difference and each channel's values.
        if let (Some(a), Some(b)) = (self.cursors[0], self.cursors[1]) {
            ui.separator();
            let dt = b - a;
            ui.label(egui::RichText::new(crate::i18n::tr("Cursors")).strong());
            ui.monospace(format!("A {} · B {}", time_text(a, dt.abs()), time_text(b, dt.abs())));
            let frequency = if dt != 0. { format!(" · 1/Δt {:.3} Hz", 1. / dt.abs()) } else { String::new() };
            ui.monospace(format!("Δt {}{frequency}", time_text(dt, dt.abs())));
            let (ia, ib) = (self.nearest(a), self.nearest(b));
            egui::Grid::new(("scope-cursors", self.id)).striped(true).show(ui, |ui| {
                crate::theme::note(ui, "");
                crate::theme::note(ui, "A");
                crate::theme::note(ui, "B");
                crate::theme::note(ui, "Δ");
                ui.end_row();
                for (index, channel) in self.channels.iter().enumerate() {
                    let get = |row: Option<usize>| row.and_then(|r| self.values.get(index)?.get(r).copied()).unwrap_or(f64::NAN);
                    let (va, vb) = (get(ia), get(ib));
                    ui.colored_label(color(index), spelled(&channel.path));
                    ui.monospace(channel.text(va));
                    ui.monospace(channel.text(vb));
                    ui.monospace(if channel.kind == "BOOL" { String::new() } else { channel.text(vb - va) });
                    ui.end_row();
                }
            });
            self.cursor_stats(ui);
        }
        if self.mode == ViewMode::Fft {
            self.harmonics_ui(ui);
        }
    }

    /// Up to this order of harmonic.
    const HARMONICS: usize = 50;

    /// The voltage and current of `phase` (0: L1, as in single phase), while both are analog
    /// channels of the recording.
    fn phase_channels(&self, phase: usize) -> Option<(usize, usize)> {
        let find = |path: &Option<String>| self.channels.iter().position(|c| Some(&c.path) == path.as_ref() && c.kind != "BOOL");
        let (u, i) = match phase {
            0 => (&self.harmonic_u, &self.harmonic_i),
            p => {
                let pair = self.harmonic_more.get(p - 1)?;
                (&pair.0, &pair.1)
            }
        };
        Some((find(u)?, find(i)?))
    }

    /// The chosen voltage and current of L1 (or the single phase).
    #[cfg(test)]
    fn harmonic_channels(&self) -> Option<(usize, usize)> {
        self.phase_channels(0)
    }

    fn phases(&self) -> usize {
        if self.three_phase { 3 } else { 1 }
    }

    /// The power per harmonic of each phase, worked out again when the samples, the cursors or
    /// the choice change.
    fn update_phases(&mut self) -> &[Option<crate::scope_math::Harmonics>] {
        let range = self.analysis_range();
        let pairs: Vec<Option<(usize, usize)>> = (0..self.phases()).map(|p| self.phase_channels(p)).collect();
        let key = (self.revision, range.start, range.end, pairs.clone());
        if self.harmonics.as_ref().is_none_or(|(k, _)| *k != key) {
            let results = pairs
                .iter()
                .map(|pair| {
                    let (u, i) = (*pair)?;
                    if range.len() < 16 {
                        return None;
                    }
                    let first = self.seconds(self.times[range.start]);
                    let last = self.seconds(self.times[range.end - 1]);
                    let dt = (last - first) / (range.len() - 1) as f64;
                    let column = |c: usize| -> Vec<f64> { self.values.get(c).map(|v| v.range(range.clone()).copied().collect()).unwrap_or_default() };
                    crate::scope_math::harmonics(&column(u), &column(i), dt, Self::HARMONICS)
                })
                .collect();
            self.harmonics = Some((key, results));
        }
        self.harmonics.as_ref().map_or(&[], |(_, r)| r.as_slice())
    }

    #[cfg(test)]
    fn update_harmonics(&mut self) -> Option<&crate::scope_math::Harmonics> {
        self.update_phases().first()?.as_ref()
    }

    /// In the FFT view: a voltage and a current, or one of each per phase (0.999.157), and per
    /// harmonic their RMS values, the phase and the active and reactive power (0.999.155).
    fn harmonics_ui(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            crate::scope_icons::glyph(ui, Glyph::Harmonics);
            ui.label(egui::RichText::new(crate::i18n::tr("Harmonic power")).strong())
                .on_hover_text(crate::i18n::tr("Per harmonic of the voltage: RMS of voltage and current, the phase (positive: the current lags), active power P and reactive power Q, over whole periods"));
            ui.checkbox(&mut self.three_phase, crate::i18n::tr("Three-phase"))
                .on_hover_text(crate::i18n::tr("A voltage to neutral and a current for each of L1, L2 and L3, with the sums"));
        });
        let analog: Vec<String> = self.channels.iter().filter(|c| c.kind != "BOOL").map(|c| c.path.clone()).collect();
        let id = self.id;
        if self.three_phase {
            let [l2, l3] = &mut self.harmonic_more;
            let rows = [("L1", &mut self.harmonic_u, &mut self.harmonic_i), ("L2", &mut l2.0, &mut l2.1), ("L3", &mut l3.0, &mut l3.1)];
            for (n, (label, u, i)) in rows.into_iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(label);
                    channel_choice(ui, ("scope-harmonic-u", id, n), "U", u, &analog);
                    channel_choice(ui, ("scope-harmonic-i", id, n), "I", i, &analog);
                });
            }
        } else {
            ui.horizontal_wrapped(|ui| {
                channel_choice(ui, ("scope-harmonic-u", id, 0), "U", &mut self.harmonic_u, &analog);
                channel_choice(ui, ("scope-harmonic-i", id, 0), "I", &mut self.harmonic_i, &analog);
            });
        }
        let between = matches!(self.cursors, [Some(a), Some(b)] if a != b);
        let from = if between { crate::i18n::tr("between cursors A and B") } else { crate::i18n::tr("in view") };
        if (0..self.phases()).any(|p| self.phase_channels(p).is_none()) {
            crate::theme::note(ui, crate::i18n::tr(if self.three_phase { "Choose a voltage and a current for each phase" } else { "Choose a voltage and a current" }));
            return;
        }
        let results = self.update_phases().to_vec();
        if results.iter().any(Option::is_none) {
            crate::theme::note(ui, crate::i18n::format("Needs two periods of the voltage, 8 samples a period and no gaps, the samples {}", &[from]));
            return;
        }
        let phases: Vec<crate::scope_math::Harmonics> = results.into_iter().flatten().collect();
        crate::theme::note(ui, crate::i18n::format("{} Hz · {} periods · the samples {}", &[&significant(phases[0].fundamental), &phases[0].periods.to_string(), from]));
        let shown = if self.three_phase {
            let totals: Vec<crate::scope_math::Totals> = phases.iter().map(|h| h.totals()).collect();
            // Under a thousandth of the largest apparent power: 0.
            let scale = totals.iter().map(|t| t.s).fold(0., f64::max);
            let short = |v: f64| if v.abs() < 1e-3 * scale { "0".to_owned() } else { harmonic_text(v) };
            egui::Grid::new(("scope-phase-totals", id)).striped(true).spacing(egui::vec2(4., 2.)).show(ui, |ui| {
                for head in ["", "U", "I", "P", "Q", "S", "PF"] {
                    crate::theme::note(ui, head);
                }
                ui.end_row();
                for (label, t) in ["L1", "L2", "L3"].iter().zip(&totals) {
                    crate::theme::note(ui, *label);
                    ui.monospace(harmonic_text(t.u));
                    ui.monospace(harmonic_text(t.i));
                    for v in [t.p, t.q, t.s] {
                        ui.monospace(short(v));
                    }
                    ui.monospace(format!("{:.2}", t.pf));
                    ui.end_row();
                }
                let (p, q, s) = totals.iter().fold((0., 0., 0.), |(p, q, s), t| (p + t.p, q + t.q, s + t.s));
                ui.monospace("Σ");
                ui.label("");
                ui.label("");
                for v in [p, q, s] {
                    ui.monospace(short(v));
                }
                ui.monospace(if s > 0. { format!("{:.2}", p / s) } else { "—".to_owned() });
                ui.end_row();
            });
            let of = |f: fn(&crate::scope_math::Totals) -> f64| crate::scope_math::unbalance(&totals.iter().map(f).collect::<Vec<_>>()) * 100.;
            crate::theme::note(ui, format!("{} U {:.1} % · I {:.1} %", crate::i18n::tr("Unbalance"), of(|t| t.u), of(|t| t.i)))
                .on_hover_text(crate::i18n::tr("The largest departure of a phase's RMS from the mean of the three, over the mean"));
            ui.horizontal(|ui| {
                for (n, label) in ["L1", "L2", "L3", "Σ"].into_iter().enumerate() {
                    ui.selectable_value(&mut self.harmonic_shown, n, label);
                }
            });
            self.harmonic_shown.min(3)
        } else {
            0
        };
        if shown == 3 {
            sum_grid(ui, id, &phases);
        } else {
            harmonic_grid(ui, (id, shown), &phases[shown]);
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(h) = phases.get(shown) {
                crate::theme::note(ui, format!("THD U {:.2} % · THD I {:.2} %", h.thd_u * 100., h.thd_i * 100.));
            }
            if ui.small_button(crate::i18n::tr("Copy table")).on_hover_text(crate::i18n::tr("Every harmonic as tab-separated text, for a spreadsheet")).clicked() {
                ui.ctx().copy_text(if self.three_phase { phases_table(&phases) } else { harmonics_table(&phases[0]) });
            }
        });
    }

    /// Between the cursors: each channel's mean, RMS, extremes and frequency (0.999.140).
    fn cursor_stats(&mut self, ui: &mut egui::Ui) {
        self.update_stats();
        let Some((_, stats)) = &self.stats else { return };
        if stats.iter().all(Option::is_none) {
            return;
        }
        ui.add_space(4.);
        ui.label(egui::RichText::new(crate::i18n::tr("Between A and B")).strong());
        // A short block per channel: pairs of a name and a value, so it fits the side panel.
        let pair = |ui: &mut egui::Ui, name: &str, hint: &str, value: String| {
            let label = crate::theme::note(ui, crate::i18n::tr(name));
            if !hint.is_empty() {
                label.on_hover_text(crate::i18n::tr(hint));
            }
            ui.monospace(value);
        };
        for (index, channel) in self.channels.iter().enumerate() {
            let Some(Some(s)) = stats.get(index) else { continue };
            ui.colored_label(color(index), spelled(&channel.path));
            let amount = |v: f64| stat_text(&channel.kind, v);
            let frequency = s.frequency.map_or("—".to_owned(), |f| format!("{} Hz", significant(f)));
            let period = s.frequency.map_or("—".to_owned(), |f| time_text(1. / f, 1. / f));
            const FREQUENCY: &str = "Rising crossings of the mean per second, with a hysteresis of a tenth of the span; for a BOOL its rising edges";
            egui::Grid::new(("scope-stats", self.id, index)).num_columns(4).spacing(egui::vec2(8., 2.)).show(ui, |ui| {
                if let Some(high) = s.high {
                    pair(ui, "TRUE", "The share of the samples between the cursors that are TRUE", format!("{:.1} %", high * 100.));
                    pair(ui, "Frequency", FREQUENCY, frequency);
                    ui.end_row();
                    pair(ui, "Period", "", period);
                    ui.end_row();
                    return;
                }
                pair(ui, "Mean", "The mean of the samples between the cursors", amount(s.mean));
                pair(ui, "RMS", "The root mean square, the mean included", amount(s.rms));
                ui.end_row();
                pair(ui, "AC RMS", "The RMS around the mean: a sine of amplitude A gives A/√2", amount(s.ac_rms));
                pair(ui, "P-P", "Peak to peak: max − min", amount(s.max - s.min));
                ui.end_row();
                pair(ui, "Min", "", channel.text(s.min));
                pair(ui, "Max", "", channel.text(s.max));
                ui.end_row();
                pair(ui, "Frequency", FREQUENCY, frequency);
                pair(ui, "Period", "", period);
                ui.end_row();
            });
        }
    }

    fn plot(&mut self, ui: &mut egui::Ui, size: egui::Vec2) {
        self.plot_as(ui, size, self.mode);
    }

    pub(crate) fn plot_as(&mut self, ui: &mut egui::Ui, size: egui::Vec2, mode: ViewMode) {
        match mode {
            ViewMode::Time => self.plot_time(ui, size),
            ViewMode::Xy => self.plot_xy(ui, size),
            ViewMode::Fft => self.plot_fft(ui, size),
            ViewMode::Spectrogram => self.plot_spectrogram(ui, size),
        }
    }

    /// Adds a variable dragged here.
    pub(crate) fn take_signal(&mut self, signal: &crate::watch_trend::Signal) {
        if signal.program == self.program || self.program.is_empty() {
            if self.recording() {
                self.message = crate::i18n::tr("Stop the recording to change the channels.").into();
            } else {
                self.add(&signal.path, &signal.kind);
            }
        } else {
            self.message = crate::i18n::tr("This variable belongs to another build.").into();
        }
    }

    fn plot_time(&mut self, ui: &mut egui::Ui, size: egui::Vec2) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3., crate::theme::editor());
        // A variable dragged from Watch or the variable list.
        let dragged = crate::variable_drag::dragged(ui.ctx());
        if let Some(signal) = &dragged {
            crate::variable_drag::target(ui, rect, self.accepts(signal));
        }
        if let Some(signal) = response.dnd_release_payload::<crate::watch_trend::Signal>() {
            self.take_signal(&signal);
        }
        // Nothing chosen: what to do instead of an empty pair of axes (0.999.366).
        if self.channels.is_empty() && self.times.is_empty() {
            let center = rect.center() - egui::vec2(0., 24.);
            painter.circle_filled(center, 32., crate::theme::toolbar());
            crate::icons::paint_on(&painter, Rect::from_center_size(center, egui::vec2(28., 28.)), crate::icons::Icon::Trace);
            painter.text(center + egui::vec2(0., 46.), Align2::CENTER_TOP, crate::i18n::tr("No channels yet"), FontId::proportional(16.), crate::theme::text());
            let text = painter.layout(
                crate::i18n::tr("Search for a variable beside the plot, drag one here from Watch, or right-click it in a program. Then Record.").to_owned(),
                FontId::proportional(13.),
                crate::theme::muted(),
                (rect.width() - 40.).clamp(80., 420.),
            );
            painter.galley(center + egui::vec2(-text.size().x / 2., 72.), text, crate::theme::muted());
            return;
        }
        // Follow the newest samples; a triggered window is shown whole.
        self.view = self.time_view();
        self.find_repeated();
        let lanes: Vec<usize> = self.channels.iter().enumerate().filter(|(_, c)| c.visible && c.kind == "BOOL").map(|(i, _)| i).collect();
        let analog: Vec<usize> = self.channels.iter().enumerate().filter(|(_, c)| c.visible && c.kind != "BOOL").map(|(i, _)| i).collect();
        let area = Rect::from_min_max(rect.min + egui::vec2(LEFT, 8.), rect.max - egui::vec2(10., BOTTOM));
        let lanes_height = (lanes.len() as f32 * LANE).min(area.height() * 0.6);
        let lane = if lanes.is_empty() { 0. } else { lanes_height / lanes.len() as f32 };
        let plot = Rect::from_min_max(area.min, egui::pos2(area.max.x, area.max.y - lanes_height - if lanes.is_empty() { 0. } else { 6. }));
        let (start, end) = self.view;
        let span = (end - start).max(1e-6);
        let x_of = |t: f64| area.left() + ((t - start) / span) as f32 * area.width();
        let t_of = |x: f32| start + ((x - area.left()) / area.width()) as f64 * span;
        let muted = crate::theme::muted();
        let grid = Stroke::new(1_f32, crate::theme::border().gamma_multiply(0.6));
        let small = FontId::proportional(11.);
        // Time axis.
        for t in time_ticks(start, end, ((area.width() / 110.) as usize).max(2)) {
            let x = x_of(t);
            painter.line_segment([egui::pos2(x, area.top()), egui::pos2(x, area.bottom())], grid);
            painter.text(egui::pos2(x, area.bottom() + 3.), Align2::CENTER_TOP, axis_time(t, span), small.clone(), muted);
        }
        // The analog channels' scales.
        let factor = |channel: usize| self.channels.get(channel).map_or(1., |c| on_axis(&c.kind));
        let range = self.range(start, end);
        let limits = |channel: usize| {
            let values = &self.values[channel];
            // The channel's limit lines stay in view too (0.999.166).
            let lines = self.channels.get(channel).map(|c| [c.limits.low, c.limits.high]).unwrap_or_default().into_iter().flatten();
            range.clone().filter_map(|i| values.get(i).copied()).filter(|v| v.is_finite()).chain(lines).map(|v| v * factor(channel)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)))
        };
        let pad = |(lo, hi): (f64, f64)| {
            if !lo.is_finite() {
                (0., 1.)
            } else if hi - lo < 1e-12 {
                (lo - 1., hi + 1.)
            } else {
                let m = (hi - lo) * 0.05;
                (lo - m, hi + m)
            }
        };
        let shared = pad(analog.iter().filter(|&&c| c < self.values.len()).map(|&c| limits(c)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), (c, d)| (a.min(c), b.max(d))));
        let scale_of = |channel: usize| if self.separate && channel < self.values.len() { pad(limits(channel)) } else { shared };
        // The axis labels: the shared scale, or the first channel's.
        let axis = analog.first().map(|&c| scale_of(c)).unwrap_or(shared);
        if plot.height() > 20. {
            for v in ticks(axis.0, axis.1, ((plot.height() / 40.) as usize).max(2)) {
                let y = plot.bottom() - ((v - axis.0) / (axis.1 - axis.0)) as f32 * plot.height();
                painter.line_segment([egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)], grid);
                let label = if v.abs() >= 1e5 || (v != 0. && v.abs() < 1e-3) { format!("{v:.2e}") } else { format!("{}", (v * 1e6).round() / 1e6) };
                painter.text(egui::pos2(plot.left() - 4., y), Align2::RIGHT_CENTER, label, small.clone(), if self.separate { analog.first().map(|&c| color(c)).unwrap_or(muted) } else { muted });
            }
        }
        painter.rect_stroke(area, 0., Stroke::new(1_f32, crate::theme::border()), egui::StrokeKind::Inside);
        // The lines, a column of pixels at a time: first, lowest, highest and last value, so a
        // million samples draw as fast as a thousand and no peak is lost.
        let columns = area.width().max(1.) as usize;
        // The samples just outside the time in view give the lines their ends; none of it is
        // drawn over the axis.
        let curves = painter.with_clip_rect(area.expand(1.).intersect(painter.clip_rect()));
        let draw = |channel: usize, top: f32, bottom: f32, (lo, hi): (f64, f64), step: bool| {
            let Some(values) = self.values.get(channel) else { return };
            let factor = factor(channel);
            let y_of = |v: f64| bottom - ((v * factor - lo) / (hi - lo)).clamp(-0.05, 1.05) as f32 * (bottom - top);
            let mut points: Vec<Pos2> = Vec::new();
            let mut column: Option<(usize, f64, f64, f64, f64)> = None;
            let flush = |points: &mut Vec<Pos2>, (c, first, min, max, last): (usize, f64, f64, f64, f64)| {
                let x = area.left() + c as f32 * area.width() / columns as f32;
                for v in [first, min, max, last] {
                    points.push(egui::pos2(x, y_of(v)));
                }
            };
            let sparse = range.len() < columns;
            for i in range.clone() {
                let v = values[i];
                if !v.is_finite() {
                    continue;
                }
                let t = self.seconds(self.times[i]);
                if sparse {
                    let p = egui::pos2(x_of(t), y_of(v));
                    if step {
                        if let Some(last) = points.last().copied() {
                            points.push(egui::pos2(p.x, last.y));
                        }
                    }
                    points.push(p);
                    continue;
                }
                let c = (((t - start) / span) * columns as f64).clamp(-1., columns as f64) as isize;
                let c = c.max(0) as usize;
                match &mut column {
                    Some((current, _, min, max, last)) if *current == c => {
                        *min = min.min(v);
                        *max = max.max(v);
                        *last = v;
                    }
                    _ => {
                        if let Some(done) = column.take() {
                            flush(&mut points, done);
                        }
                        column = Some((c, v, v, v, v));
                    }
                }
            }
            if let Some(done) = column {
                flush(&mut points, done);
            }
            if points.len() > 1 {
                curves.add(egui::Shape::line(points, Stroke::new(1.6_f32, color(channel))));
            } else if let Some(p) = points.first() {
                curves.circle_filled(*p, 2., color(channel));
            }
        };
        // A smoothed channel's raw curve, scaled, faintly behind it (0.999.205).
        for &channel in &analog {
            let Some(c) = self.channels.get(channel) else { continue };
            let (Some(raw), Some(smoothing)) = (c.raw.as_ref(), c.shown_smoothing()) else { continue };
            if !smoothing.show_raw {
                continue;
            }
            let (lo, hi) = scale_of(channel);
            let scale = c.shown_scale();
            let samples = range.clone().filter_map(|i| Some((self.seconds(*self.times.get(i)?), raw.get(i).map(|&v| scale.map_or(v, |s| s.apply(v)))?)));
            let factor = factor(channel);
            let y_of = |v: f64| plot.bottom() - ((v * factor - lo) / (hi - lo)).clamp(-0.05, 1.05) as f32 * plot.height();
            let points = trace(samples, range.len(), area, start, span, y_of, false);
            if points.len() > 1 {
                curves.add(egui::Shape::line(points, Stroke::new(1_f32, color(channel).gamma_multiply(0.35))));
            }
        }
        for &channel in &analog {
            draw(channel, plot.top(), plot.bottom(), scale_of(channel), false);
        }
        // The limits as dashed lines in the channel's colour, named at the right.
        for &channel in &analog {
            let Some(c) = self.channels.get(channel) else { continue };
            let (lo, hi) = scale_of(channel);
            for (value, sign) in [(c.limits.high, "≤"), (c.limits.low, "≥")] {
                let Some(value) = value else { continue };
                let y = plot.bottom() - ((value * factor(channel) - lo) / (hi - lo)).clamp(0., 1.) as f32 * plot.height();
                painter.extend(egui::Shape::dashed_line(&[egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)], Stroke::new(1.2_f32, color(channel)), 7., 4.));
                painter.text(egui::pos2(plot.right() - 4., y - 2.), Align2::RIGHT_BOTTOM, format!("{sign} {}", if c.kind == "TIME" { c.text(value) } else { number_text(value) }), small.clone(), color(channel));
            }
        }
        for (k, &channel) in lanes.iter().enumerate() {
            let top = plot.bottom() + 6. + k as f32 * lane;
            painter.line_segment([egui::pos2(area.left(), top), egui::pos2(area.right(), top)], grid);
            painter.text(egui::pos2(area.left() - 4., top + lane / 2.), Align2::RIGHT_CENTER, lane_name(&spelled(&self.channels[channel].path)), small.clone(), color(channel));
            draw(channel, top + 4., top + lane - 3., (0., 1.), true);
        }
        // The reference, faint, under the channels of the same name.
        if let Some(reference) = &self.reference {
            let rows = |shift: f64| {
                let first = reference.times.partition_point(|&t| t + shift < start).saturating_sub(1);
                let last = (reference.times.partition_point(|&t| t + shift <= end) + 1).min(reference.times.len());
                first..last.max(first)
            };
            let range = rows(reference.shift);
            let faint = |channel: usize, top: f32, bottom: f32, (lo, hi): (f64, f64), step: bool| {
                let Some(values) = reference.column(&self.channels[channel].path) else { return };
                let samples = range.clone().filter_map(|i| Some((reference.times[i] + reference.shift, *values.get(i)?)));
                let factor = factor(channel);
                let y_of = |v: f64| bottom - ((v * factor - lo) / (hi - lo)).clamp(-0.05, 1.05) as f32 * (bottom - top);
                let points = trace(samples, range.len(), area, start, span, y_of, step);
                if points.len() > 1 {
                    curves.add(egui::Shape::line(points, Stroke::new(1.2_f32, color(channel).gamma_multiply(0.4))));
                }
            };
            for &channel in &analog {
                faint(channel, plot.top(), plot.bottom(), scale_of(channel), false);
            }
            for (k, &channel) in lanes.iter().enumerate() {
                let top = plot.bottom() + 6. + k as f32 * lane;
                faint(channel, top + 4., top + lane - 3., (0., 1.), true);
            }
        }
        // The runtime's events: a mark at the sample each belongs to, but the kinds left out. Writes
        // made over and over are only a tick at the top, and a crowd is one mark with its number,
        // so the curves are never covered.
        let is_selected = |event: &ScopeEvent| self.selected_event.as_ref().is_some_and(|(time_ns, kind)| *time_ns == event.time_ns && *kind == event.kind);
        let mut ticked: std::collections::HashSet<i32> = std::collections::HashSet::new();
        let mut marks: std::collections::BTreeMap<&str, Vec<f32>> = std::collections::BTreeMap::new();
        for (_, event) in self.shown_events() {
            let x = x_of(self.seconds(event.time_ns));
            if !area.x_range().contains(x) {
                continue;
            }
            let (glyph, tint) = event_mark(&event.kind);
            if is_selected(event) {
                // The event jumped to from the list: a solid line.
                painter.line_segment([egui::pos2(x, area.top() + 18.), egui::pos2(x, area.bottom())], Stroke::new(2_f32, tint));
                painter.text(egui::pos2(x, area.top() + 16.), Align2::CENTER_BOTTOM, glyph, FontId::proportional(11.), tint);
            } else if self.is_repeated(event) {
                if ticked.insert((x / 3.) as i32) {
                    painter.line_segment([egui::pos2(x, area.top()), egui::pos2(x, area.top() + 3.)], Stroke::new(1_f32, muted.gamma_multiply(0.7)));
                }
            } else {
                marks.entry(event.kind.as_str()).or_default().push(x);
            }
            // A note shows its text beside its mark, cut short.
            if event.kind == EVENT_NOTE {
                let short: String = event.text.chars().take(32).collect();
                let short = if event.text.chars().count() > 32 { format!("{short}…") } else { short };
                painter.text(egui::pos2(x + 8., area.top() + 16.), Align2::LEFT_BOTTOM, short, FontId::proportional(11.), tint);
            }
        }
        for (kind, xs) in marks {
            let (glyph, tint) = event_mark(kind);
            for (first, last, count) in crowds(xs.clone()) {
                if count > FEW {
                    let y = area.top() + 18.;
                    painter.line_segment([egui::pos2(first, y), egui::pos2(last, y)], Stroke::new(2_f32, tint));
                    painter.text(egui::pos2((first + last) / 2., area.top() + 16.), Align2::CENTER_BOTTOM, format!("{glyph} ×{count}"), FontId::proportional(11.), tint);
                    continue;
                }
                for &x in xs.iter().filter(|x| (first..=last).contains(*x)) {
                    for k in 0..((area.height() / 6.) as usize) {
                        let y = area.top() + 18. + k as f32 * 6.;
                        if y < area.bottom() {
                            painter.line_segment([egui::pos2(x, y), egui::pos2(x, (y + 2.).min(area.bottom()))], Stroke::new(1_f32, tint));
                        }
                    }
                    painter.text(egui::pos2(x, area.top() + 16.), Align2::CENTER_BOTTOM, glyph, FontId::proportional(11.), tint);
                }
            }
        }
        if self.times.is_empty() {
            painter.text(area.center(), Align2::CENTER_CENTER, crate::i18n::tr("No samples yet"), FontId::proportional(14.), muted);
        }
        // The trigger: its moment at t = 0 and its level on the channel's scale.
        if self.triggered && !self.times.is_empty() {
            let x = x_of(0.);
            let stroke = Stroke::new(1.2_f32, crate::theme::warning());
            if area.x_range().contains(x) {
                for k in 0..((area.height() / 8.) as usize) {
                    let y = area.top() + k as f32 * 8.;
                    painter.line_segment([egui::pos2(x, y), egui::pos2(x, (y + 4.).min(area.bottom()))], stroke);
                }
                painter.text(egui::pos2(x - 3., area.top() + 2.), Align2::RIGHT_TOP, "T", FontId::proportional(12.), crate::theme::warning());
            }
        }
        // The level: in a triggered recording on a channel, and while a channel trigger is set
        // up, when it can be dragged (0.999.244).
        let channel = self.trigger.channel;
        let setting_up = !self.recording() && self.trigger_supported && self.trigger.on_channel();
        let recorded = self.triggered && self.show_level && self.trigger.source == TriggerSource::Channel && !self.times.is_empty();
        let mut dragged_level = None;
        if (recorded || setting_up) && analog.contains(&channel) && plot.height() > 10. {
            let (lo, hi) = scale_of(channel);
            let y = plot.bottom() - ((self.trigger.level * factor(channel) - lo) / (hi - lo)) as f32 * plot.height();
            // Outside the scale the line waits at the edge, where it can be taken.
            let shown_y = y.clamp(plot.top(), plot.bottom());
            let mut width = 1.2_f32;
            if setting_up {
                let band = Rect::from_min_max(egui::pos2(plot.left(), shown_y - 5.), egui::pos2(plot.right(), shown_y + 5.));
                let handle = ui.interact(band, ui.scope_id().with(("scope-trigger-level", self.id)), Sense::drag());
                if handle.hovered() || handle.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                    width = 2.2;
                }
                if handle.dragged() {
                    if let Some(pointer) = handle.interact_pointer_pos() {
                        let share = f64::from((plot.bottom() - pointer.y.clamp(plot.top(), plot.bottom())) / plot.height());
                        dragged_level = Some(level_step((lo + share * (hi - lo)) / factor(channel), (hi - lo) / factor(channel)));
                    }
                }
                handle.on_hover_text(crate::i18n::tr("The trigger level: drag it up or down"));
            }
            let stroke = Stroke::new(width, crate::theme::warning());
            for k in 0..((area.width() / 10.) as usize) {
                let x = area.left() + k as f32 * 10.;
                painter.line_segment([egui::pos2(x, shown_y), egui::pos2((x + 5.).min(area.right()), shown_y)], stroke);
            }
            let label = if setting_up || y != shown_y { format!("T {}", dragged_level.unwrap_or(self.trigger.level)) } else { "T".to_owned() };
            painter.text(egui::pos2(area.right() - 3., shown_y - 2.), Align2::RIGHT_BOTTOM, label, FontId::proportional(12.), crate::theme::warning());
        }
        if let Some(level) = dragged_level {
            self.trigger.level = level;
        }
        // Cursors.
        for (index, cursor) in self.cursors.iter().enumerate() {
            if let Some(t) = cursor {
                let x = x_of(*t);
                if area.x_range().contains(x) {
                    let stroke = Stroke::new(1.5_f32, crate::theme::accent());
                    painter.line_segment([egui::pos2(x, area.top()), egui::pos2(x, area.bottom())], stroke);
                    painter.text(egui::pos2(x + 3., area.top() + 2.), Align2::LEFT_TOP, ["A", "B"][index], FontId::proportional(12.), crate::theme::accent());
                }
            }
        }
        // The mouse: wheel zooms around the pointer, shift+wheel pans, a drag pans (or moves a
        // cursor), a double click fits, a click places a cursor.
        if let Some(pointer) = response.hover_pos() {
            let (scroll, zoom) = ui.input(|i| (crate::theme::wheel(i), i.zoom_delta()));
            let t = t_of(pointer.x);
            let factor = if zoom != 1. { 1. / zoom as f64 } else if scroll.y != 0. && !ui.input(|i| i.modifiers.shift) { (-scroll.y as f64 * 0.0025).exp() } else { 1. };
            if factor != 1. {
                let new_span = (span * factor).clamp(1e-4, 1e7);
                let left = t - (t - start) * new_span / span;
                self.view = (left, left + new_span);
                self.follow = false;
            }
            let sideways = if ui.input(|i| i.modifiers.shift) { scroll.y + scroll.x } else { scroll.x };
            if sideways != 0. {
                let dt = -sideways as f64 / area.width() as f64 * span;
                self.view = (self.view.0 + dt, self.view.1 + dt);
                self.follow = false;
            }
            // Hover readout.
            if area.contains(pointer) && self.dragging_cursor.is_none() {
                painter.line_segment([egui::pos2(pointer.x, area.top()), egui::pos2(pointer.x, area.bottom())], Stroke::new(1_f32, muted.gamma_multiply(0.6)));
                if let Some(row) = self.nearest(t) {
                    let mut lines = vec![axis_time(self.seconds(self.times[row]), span)];
                    for (index, channel) in self.channels.iter().enumerate().filter(|(_, c)| c.visible) {
                        if let Some(v) = self.values.get(index).and_then(|c| c.get(row)) {
                            lines.push(format!("{}: {}", spelled(&channel.path), channel.text(*v)));
                        }
                    }
                    // The single events first, and not more than fit beside the pointer.
                    let mut near: Vec<&ScopeEvent> = self.shown_events().map(|(_, e)| e).filter(|e| (x_of(self.seconds(e.time_ns)) - pointer.x).abs() <= 4.).collect();
                    near.sort_by_key(|e| self.is_repeated(e));
                    lines.extend(near.iter().take(6).map(|event| format!("{} {}: {}", event_mark(&event.kind).0, crate::i18n::tr(event_name(&event.kind)), event.text)));
                    if near.len() > 6 {
                        lines.push(format!("+{}", near.len() - 6));
                    }
                    response.clone().on_hover_text_at_pointer(lines.join("\n"));
                }
            }
        }
        if response.drag_started() {
            let near = response.interact_pointer_pos().and_then(|p| {
                self.cursors.iter().position(|c| c.is_some_and(|t| (x_of(t) - p.x).abs() < 6.))
            });
            self.dragging_cursor = near;
        }
        if response.dragged() {
            match self.dragging_cursor {
                Some(index) => {
                    if let Some(p) = response.interact_pointer_pos() {
                        self.cursors[index] = Some(t_of(p.x));
                    }
                }
                None => {
                    let dt = -response.drag_delta().x as f64 / area.width() as f64 * span;
                    if dt != 0. {
                        self.view = (self.view.0 + dt, self.view.1 + dt);
                        self.follow = false;
                    }
                }
            }
        }
        if response.drag_stopped() {
            self.dragging_cursor = None;
        }
        if response.double_clicked() {
            self.fit();
        } else if response.clicked() {
            if let (Some(index), Some(p)) = (self.placing.take(), response.interact_pointer_pos()) {
                self.cursors[index] = Some(t_of(p.x));
            }
        }
        // A right click: a note there, or the one near it changed or removed (0.999.141).
        if response.secondary_clicked() {
            if let Some(p) = response.interact_pointer_pos() {
                let near = self
                    .shown_events()
                    .filter(|(_, e)| e.kind == EVENT_NOTE && (x_of(self.seconds(e.time_ns)) - p.x).abs() <= 5.)
                    .min_by(|a, b| (x_of(self.seconds(a.1.time_ns)) - p.x).abs().total_cmp(&(x_of(self.seconds(b.1.time_ns)) - p.x).abs()))
                    .map(|(i, _)| i);
                self.menu_at = Some((t_of(p.x), near));
            }
        }
        procerion_ui::menu::context(&response, |ui| {
            let Some((t, near)) = self.menu_at else {
                procerion_ui::menu::close(ui);
                return;
            };
            if ui.add_enabled(!self.times.is_empty(), egui::Button::new(crate::i18n::tr("Add a note here…"))).clicked() {
                self.new_note(t);
                self.show_events = true;
                self.hidden_kinds.remove(EVENT_NOTE);
                procerion_ui::menu::close(ui);
            }
            if let Some(index) = near {
                if ui.button(crate::i18n::tr("Change the note…")).clicked() {
                    if let Some(event) = self.events.get(index) {
                        self.note_editor = Some(NoteEdit { index: Some(index), time_ns: event.time_ns, text: event.text.clone() });
                    }
                    procerion_ui::menu::close(ui);
                }
                if ui.button(crate::i18n::tr("Remove the note")).clicked() {
                    if let Some(time_ns) = self.events.get(index).map(|e| e.time_ns) {
                        self.set_note(Some(index), time_ns, "");
                    }
                    procerion_ui::menu::close(ui);
                }
            }
        });
    }

    /// The time range in view: while following, the newest seconds or the whole window.
    fn time_view(&self) -> (f64, f64) {
        if !self.follow {
            return self.view;
        }
        match self.extent() {
            Some((first, last)) if self.triggered => (first, last.max(first + 1e-3)),
            Some((_, last)) => ((last - self.window).max(0.), last.max(self.window)),
            None => (0., self.window),
        }
    }

    /// The samples XY and FFT use: between the cursors when both are placed, else in view.
    // What the views of one's own need (scope_views.rs).
    pub(crate) fn id(&self) -> u64 {
        self.id
    }
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }
    pub(crate) fn tell(&mut self, text: String) {
        self.message = text;
    }
    /// The channel for `wanted` of a view template, added when the build has the variable.
    pub(crate) fn channel_for(&mut self, wanted: &str) -> Option<String> {
        use crate::scope_view_templates::counterpart;
        if let Some(path) = counterpart(wanted, self.channels.iter().filter(|c| c.kind != "BOOL").map(|c| c.path.as_str())) {
            return Some(path.to_owned());
        }
        let analog = self.variables.iter().filter(|(_, kind)| kind != "BOOL" && plottable(kind));
        let path = counterpart(wanted, analog.map(|(path, _)| path.as_str()))?.to_owned();
        let kind = self.variables.iter().find(|(p, _)| *p == path)?.1.clone();
        self.add(&path, &kind);
        self.channels.iter().any(|c| c.path == path).then_some(path)
    }
    pub(crate) fn has_samples(&self) -> bool {
        !self.times.is_empty()
    }
    /// What a reading is taken from: the newest `seconds` while recording, otherwise what lies
    /// between cursors A and B. Never the end of a recording that has stopped, which looks like
    /// now and is not.
    pub(crate) fn stretch(&self, seconds: f64) -> Result<Stretch, &'static str> {
        let live = self.recording();
        if live && self.triggered {
            return Err("Switch the trigger off to take readings while recording.");
        }
        let (Some((first, last)), [a, b]) = (self.extent(), self.cursors) else {
            return Err("Press Record to measure, or open a recording and place cursors A and B.");
        };
        let (start, end) = match (live, a, b) {
            (true, ..) => (last - seconds, last),
            (_, Some(a), Some(b)) if a != b => (a.min(b), a.max(b)),
            _ => return Err("Press Record to measure, or place cursors A and B around the part to use."),
        };
        let row = |t: f64| self.times.partition_point(|&ns| self.seconds(ns) < t);
        let rows = row(start)..self.times.partition_point(|&ns| self.seconds(ns) <= end);
        let covered = (end.min(last) - start.max(first)).max(0.);
        Ok(Stretch {
            full: !live || covered >= seconds * 0.95,
            seconds: covered,
            live,
            from: if live { String::new() } else { self.opened.as_ref().map(|(file, _)| file.clone()).unwrap_or_default() },
            rows: rows.start..rows.end.max(rows.start),
        })
    }
    /// The channels a reading can be taken from, with their units.
    pub(crate) fn measured_channels(&self) -> Vec<(String, String)> {
        self.channels.iter().filter(|c| c.kind != "BOOL" && c.kind != "TIME").map(|c| (c.path.clone(), c.shown_unit().to_owned())).collect()
    }
    pub(crate) fn has_events(&self) -> bool {
        !self.events.is_empty()
    }
    pub(crate) fn cursor_a(&self) -> Option<f64> {
        self.cursors[0]
    }
    pub(crate) fn place_cursor_a(&mut self, seconds: f64) {
        self.cursors[0] = Some(seconds);
    }
    /// The seconds in view while following; none while the user looks at another part.
    pub(crate) fn chosen_window(&self) -> Option<f64> {
        self.follow.then_some(self.window)
    }
    /// The time in view when the user goes from the plots or a view to a view with `seconds` of
    /// its own (none: as it is), or back to the plots.
    pub(crate) fn change_time(&mut self, from_plots: bool, to_plots: bool, seconds: Option<f64>) {
        let now = self.time_view();
        if to_plots {
            let Some(away) = self.away.take() else { return };
            self.window = away.window;
            if !self.follow {
                let unmoved = !away.follow && self.view == away.opened;
                let span = if away.follow { away.window } else { away.view.1 - away.view.0 };
                self.view = if unmoved { away.view } else { around(now, span) };
            }
            return;
        }
        if from_plots {
            self.away = Some(Away { window: self.window, follow: self.follow, view: now, opened: now });
        }
        let moved = self.away.as_ref().is_some_and(|away| away.opened != now);
        if let Some(seconds) = seconds.filter(|s| s.is_finite() && *s > 0.) {
            self.window = seconds;
            if !self.follow {
                // Around cursor A when it is in view: that is what the user looks at.
                let cursor = self.cursors[0].filter(|t| (now.0..=now.1).contains(t));
                self.view = around(cursor.map_or(now, |t| (t, t)), seconds);
            }
        }
        if let Some(away) = self.away.as_mut().filter(|_| !moved) {
            away.opened = self.view;
        }
    }
    /// The samples an analysis reads, at most `most`, and the moment cursor A stands at when it
    /// is the only one: then the samples around it, otherwise the newest.
    pub(crate) fn analysis_rows(&self, most: usize) -> (std::ops::Range<usize>, Option<f64>) {
        let rows = self.analysis_range();
        let at = match self.cursors {
            [Some(a), None] => rows.clone().find(|&row| self.seconds(self.times[row]) >= a).map(|row| (row, a)),
            _ => None,
        };
        let at_s = at.map(|(_, a)| a);
        if rows.len() <= most {
            return (rows, at_s);
        }
        let first = match at {
            Some((row, _)) => row.saturating_sub(most / 2).clamp(rows.start, rows.end - most),
            None => rows.end - most,
        };
        (first..first + most, at_s)
    }
    /// The recording and how its channels are worked out: what is counted up starts over when
    /// this changes.
    pub(crate) fn recording_stamp(&self, channels: impl Iterator<Item = usize>) -> String {
        let shown = channels.filter_map(|c| self.channels.get(c)).map(|c| format!("{} {:?} {:?} {:?}", c.path, c.math, c.scale, c.smoothing));
        std::iter::once(self.generation.to_string()).chain(shown).collect::<Vec<_>>().join("\n")
    }
    /// The samples after `last`, at most `most` from the oldest on.
    pub(crate) fn rows_after(&self, last: Option<u64>, most: usize) -> std::ops::Range<usize> {
        let first = last.map_or(0, |last| self.times.partition_point(|&ns| ns <= last));
        first..self.times.len().min(first + most)
    }
    pub(crate) fn time_ns(&self, row: usize) -> Option<u64> {
        self.times.get(row).copied()
    }
    pub(crate) fn seconds_in(&self, rows: std::ops::Range<usize>) -> Vec<f64> {
        rows.map(|row| self.seconds(self.times[row])).collect()
    }
    pub(crate) fn values_in(&self, channel: usize, rows: std::ops::Range<usize>) -> Vec<f64> {
        self.values.get(channel).map(|v| rows.map(|row| v.get(row).copied().unwrap_or(f64::NAN)).collect()).unwrap_or_default()
    }
    #[cfg(test)]
    pub(crate) fn look_for_test(&mut self, start: f64, end: f64) {
        self.view = (start, end);
        self.follow = false;
    }
    #[cfg(test)]
    pub(crate) fn time_for_test(&self) -> (f64, f64) {
        self.time_view()
    }
    #[cfg(test)]
    pub(crate) fn stop_for_test(&mut self) {
        self.state = State::Idle;
    }

    pub(crate) fn analysis_range(&self) -> std::ops::Range<usize> {
        let (start, end) = match self.cursors {
            [Some(a), Some(b)] if a != b => (a.min(b), a.max(b)),
            _ => self.time_view(),
        };
        let first = self.times.partition_point(|&ns| self.seconds(ns) < start);
        let last = self.times.partition_point(|&ns| self.seconds(ns) <= end);
        first..last.max(first)
    }

    /// The visible analog channels.
    fn analog(&self) -> Vec<usize> {
        self.channels.iter().enumerate().filter(|(_, c)| c.visible && c.kind != "BOOL").map(|(i, _)| i).collect()
    }

    /// The XY view's X channel and the FFT's settings, under the toolbar.
    pub(crate) fn mode_row(&mut self, ui: &mut egui::Ui, mode: ViewMode) {
        let between = matches!(self.cursors, [Some(a), Some(b)] if a != b);
        let from = if between { crate::i18n::tr("between cursors A and B") } else { crate::i18n::tr("in view") };
        match mode {
            ViewMode::Time => {}
            ViewMode::Xy => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new("XY").strong());
                    ui.label("X");
                    let analog = self.analog();
                    let selected = self.channels.get(self.xy_x).map(|c| spelled(&c.path)).unwrap_or_default();
                    egui::ComboBox::from_id_salt(("scope-xy", self.id)).selected_text(selected).show_ui(ui, |ui| {
                        for index in analog {
                            ui.selectable_value(&mut self.xy_x, index, spelled(&self.channels[index].path));
                        }
                    });
                    crate::theme::note(ui, crate::i18n::format("Y: the other visible channels, the samples {}", &[from]));
                });
            }
            ViewMode::Fft => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new("FFT").strong());
                    ui.checkbox(&mut self.fft_db, "dB");
                    if ui
                        .add(IconButton::new(Glyph::Harmonics, crate::i18n::tr("Harmonics as bars")).selected(self.fft_bars))
                        .on_hover_text(crate::i18n::tr("The harmonics of the voltage and current chosen under «Harmonic power», as bars in % of the fundamental"))
                        .clicked()
                    {
                        self.fft_bars = !self.fft_bars;
                    }
                    if self.fft_bars {
                        crate::scope_icons::glyph(ui, Glyph::Limit);
                        egui::ComboBox::from_id_salt(("scope-voltage-limits", self.id))
                            .selected_text(format!("U: {}", crate::i18n::tr(self.voltage_limits.name())))
                            .show_ui(ui, |ui| {
                                for limits in VoltageLimits::ALL {
                                    ui.selectable_value(&mut self.voltage_limits, limits, crate::i18n::tr(limits.name()));
                                }
                            })
                            .response
                            .on_hover_text(crate::i18n::tr("Limits for the voltage harmonics, as marks over the voltage bars: EN 50160 (the supply) or IEC 61000-2-2 (compatibility levels in public low-voltage networks). Both judge long means, so this is a snapshot."));
                        egui::ComboBox::from_id_salt(("scope-current-limits", self.id))
                            .selected_text(format!("I: {}", crate::i18n::tr(self.current_limits.name())))
                            .show_ui(ui, |ui| {
                                for limits in CurrentLimits::ALL {
                                    ui.selectable_value(&mut self.current_limits, limits, crate::i18n::tr(limits.name()));
                                }
                            })
                            .response
                            .on_hover_text(crate::i18n::tr("Limits for the current harmonics of one piece of equipment up to 16 A a phase, IEC 61000-3-2: class A and B in amperes, C (lighting) in % of the fundamental, D (PCs and TVs up to 600 W) per watt of the active power. The current channel must be in amperes."));
                    }
                    if let Some(spectra) = self.spectra.as_ref().filter(|_| !self.fft_bars) {
                        crate::theme::note(ui, crate::i18n::format(
                            "Hann window · {} samples {} · Δf {} Hz",
                            &[&spectra.samples.to_string(), from, &significant(spectra.df)],
                        ));
                    }
                    if self.fft_view.is_some() && ui.small_button(crate::i18n::tr("Fit")).clicked() {
                        self.fft_view = None;
                    }
                });
            }
            ViewMode::Spectrogram => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(crate::i18n::tr("Spectrogram")).strong());
                    let channel = self.spectrogram_source();
                    let selected = channel.and_then(|c| self.channels.get(c)).map(|c| spelled(&c.path)).unwrap_or_default();
                    egui::ComboBox::from_id_salt(("scope-spectrogram", self.id)).selected_text(selected).show_ui(ui, |ui| {
                        for index in self.analog() {
                            ui.selectable_value(&mut self.spectrogram_channel, index, spelled(&self.channels[index].path));
                        }
                    });
                    egui::ComboBox::from_id_salt(("scope-spectrogram-size", self.id))
                        .selected_text(crate::i18n::format("{} samples", &[&self.spectrogram_size.to_string()]))
                        .show_ui(ui, |ui| {
                            for size in SPECTROGRAM_SIZES {
                                ui.selectable_value(&mut self.spectrogram_size, size, crate::i18n::format("{} samples", &[&size.to_string()]));
                            }
                        })
                        .response
                        .on_hover_text(crate::i18n::tr("Samples per spectrum: more give finer frequencies, fewer finer times"));
                    egui::ComboBox::from_id_salt(("scope-spectrogram-range", self.id)).selected_text(format!("{} dB", self.spectrogram_range)).show_ui(ui, |ui| {
                        for range in SPECTROGRAM_RANGES {
                            ui.selectable_value(&mut self.spectrogram_range, range, format!("{range} dB"));
                        }
                    });
                    ui.checkbox(&mut self.spectrogram_log, crate::i18n::tr("Log f"))
                        .on_hover_text(crate::i18n::tr("A logarithmic frequency axis. Shift + wheel, or the wheel over the frequency axis, zooms the frequencies; drag up or down to move them."));
                    if let Some((low, high)) = self.spectrogram_band {
                        if ui.small_button(crate::i18n::tr("All frequencies")).on_hover_text(format!("{} – {} Hz", significant(low), significant(high))).clicked() {
                            self.spectrogram_band = None;
                        }
                    }
                    if let Some((data, step)) = self.spectrogram.as_ref().and_then(|s| Some((s.data.as_ref()?, s.step))) {
                        crate::theme::note(ui, crate::i18n::format("Hann window · Δf {} Hz · Δt {} · {}", &[&significant(data.df), &time_text(step, step), from]));
                    }
                });
            }
        }
    }

    fn plot_xy(&mut self, ui: &mut egui::Ui, size: egui::Vec2) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3., crate::theme::editor());
        let muted = crate::theme::muted();
        let analog = self.analog();
        if analog.len() < 2 {
            painter.text(rect.center(), Align2::CENTER_CENTER, crate::i18n::tr("XY needs two visible analog channels"), FontId::proportional(14.), muted);
            return;
        }
        if !analog.contains(&self.xy_x) {
            self.xy_x = analog[0];
        }
        let x = self.xy_x;
        let ys: Vec<usize> = analog.into_iter().filter(|&c| c != x).collect();
        let range = self.analysis_range();
        let limits = |channels: &[usize]| {
            channels.iter().filter_map(|&c| self.values.get(c)).flat_map(|column| range.clone().filter_map(move |i| column.get(i).copied())).filter(|v| v.is_finite()).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)))
        };
        let (x_lo, x_hi) = padded(limits(&[x]));
        let (y_lo, y_hi) = padded(limits(&ys));
        let area = Rect::from_min_max(rect.min + egui::vec2(LEFT, 8.), rect.max - egui::vec2(10., BOTTOM));
        let x_of = |v: f64| area.left() + ((v - x_lo) / (x_hi - x_lo)) as f32 * area.width();
        let y_of = |v: f64| area.bottom() - ((v - y_lo) / (y_hi - y_lo)) as f32 * area.height();
        let grid = Stroke::new(1_f32, crate::theme::border().gamma_multiply(0.6));
        for v in ticks(x_lo, x_hi, ((area.width() / 110.) as usize).max(2)) {
            painter.line_segment([egui::pos2(x_of(v), area.top()), egui::pos2(x_of(v), area.bottom())], grid);
            painter.text(egui::pos2(x_of(v), area.bottom() + 3.), Align2::CENTER_TOP, number_text(v), FontId::proportional(11.), muted);
        }
        value_axis(&painter, area, (y_lo, y_hi), muted);
        painter.rect_stroke(area, 0., Stroke::new(1_f32, crate::theme::border()), egui::StrokeKind::Inside);
        painter.text(egui::pos2(area.right() - 4., area.bottom() - 4.), Align2::RIGHT_BOTTOM, format!("X: {}", spelled(&self.channels[x].path)), FontId::proportional(12.), color(x));
        // Every sample while few, else every n-th: the shape stays, the drawing stays quick.
        let stride = (range.len() / 20_000).max(1);
        for &y in &ys {
            let (Some(xs), Some(column)) = (self.values.get(x), self.values.get(y)) else { continue };
            let points: Vec<Pos2> = range
                .clone()
                .step_by(stride)
                .filter_map(|i| {
                    let (a, b) = (*xs.get(i)?, *column.get(i)?);
                    (a.is_finite() && b.is_finite()).then(|| egui::pos2(x_of(a), y_of(b)))
                })
                .collect();
            if points.len() > 1 {
                painter.add(egui::Shape::line(points, Stroke::new(1.3_f32, color(y))));
            }
            // Where it ends: the newest sample.
            if let Some(i) = range.clone().last() {
                if let (Some(a), Some(b)) = (xs.get(i).filter(|v| v.is_finite()), column.get(i).filter(|v| v.is_finite())) {
                    painter.circle_filled(egui::pos2(x_of(*a), y_of(*b)), 3.5, color(y));
                }
            }
        }
        if range.is_empty() {
            painter.text(area.center(), Align2::CENTER_CENTER, crate::i18n::tr("No samples yet"), FontId::proportional(14.), muted);
        }
        if let Some(pointer) = response.hover_pos().filter(|p| area.contains(*p)) {
            let vx = x_lo + ((pointer.x - area.left()) / area.width()) as f64 * (x_hi - x_lo);
            let vy = y_lo + ((area.bottom() - pointer.y) / area.height()) as f64 * (y_hi - y_lo);
            response.on_hover_text_at_pointer(format!("X {}
Y {}", number_text(vx), number_text(vy)));
        }
    }

    /// The spectra of the visible analog channels, worked out again when the samples change.
    /// Each channel's stats between the cursors, worked out again when anything they depend
    /// on changes.
    fn update_stats(&mut self) {
        let range = self.analysis_range();
        let key = (self.revision, range.start, range.end, self.channels.len());
        if self.stats.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        let times: Vec<f64> = self.times.range(range.clone()).map(|&ns| self.seconds(ns)).collect();
        let stats = (0..self.channels.len())
            .map(|channel| {
                let column: Vec<f64> = self.values.get(channel)?.range(range.clone()).copied().collect();
                crate::scope_math::stats(&times, &column, self.channels[channel].kind == "BOOL")
            })
            .collect();
        self.stats = Some((key, stats));
    }

    fn update_spectra(&mut self) {
        let range = self.analysis_range();
        let analog = self.analog();
        let key = (self.revision, range.start, range.end, analog.clone());
        if self.spectra.as_ref().is_some_and(|s| s.key == key) {
            return;
        }
        let mut spectra = Spectra { key, df: 0., samples: 0, channels: Vec::new() };
        if range.len() >= 16 {
            let first = self.seconds(self.times[range.start]);
            let last = self.seconds(self.times[range.end - 1]);
            let dt = (last - first) / (range.len() - 1) as f64;
            for channel in analog {
                let Some(column) = self.values.get(channel) else { continue };
                let values: Vec<f64> = range.clone().filter_map(|i| column.get(i).copied()).collect();
                if let Some((df, amplitudes)) = crate::scope_math::spectrum(&values, dt) {
                    spectra.df = df;
                    spectra.samples = (amplitudes.len() - 1) * 2;
                    spectra.channels.push((channel, amplitudes));
                }
            }
        }
        self.spectra = Some(spectra);
    }

    /// The phase whose harmonics the bars show: the one in the table, L1 for the sum.
    fn bar_phase(&self) -> usize {
        if self.three_phase && self.harmonic_shown < 3 { self.harmonic_shown } else { 0 }
    }

    /// The harmonics as bars (0.999.158): voltage and current side by side per order, in % of
    /// their fundamental; the scale follows the harmonics, so the fundamental is cut off.
    fn plot_harmonic_bars(&mut self, ui: &mut egui::Ui, size: egui::Vec2) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3., crate::theme::editor());
        let muted = crate::theme::muted();
        let phase = self.bar_phase();
        let channels = self.phase_channels(phase);
        let result = if channels.is_some() { self.update_phases().get(phase).cloned().flatten() } else { None };
        let (Some((u, i)), Some(h)) = (channels, result) else {
            let text = if channels.is_none() { "Choose a voltage and a current under «Harmonic power»" } else { "Needs two periods of the voltage, 8 samples a period and no gaps" };
            painter.text(rect.center(), Align2::CENTER_CENTER, crate::i18n::tr(text), FontId::proportional(14.), muted);
            return;
        };
        let (bars, hi) = harmonic_bars(&h);
        let (voltage, current) = (self.voltage_limits, self.current_limits);
        let totals = h.totals();
        let i1 = h.list.first().map_or(0., |f| f.i);
        let u_limit = |order: usize| voltage.limit(order).filter(|_| order > 1);
        let i_limit = |order: usize| current.share(order, i1, totals.p, totals.pf).filter(|_| order > 1);
        // With the limits, the scale has room for them too.
        let hi = bars.iter().flat_map(|b| [u_limit(b.0), i_limit(b.0)]).flatten().fold(hi, |top, l| top.max(l * 1.15)).min(105.);
        let (over_u, over_i) = (over_limits(&bars, false, u_limit), over_limits(&bars, true, i_limit));
        let area = Rect::from_min_max(rect.min + egui::vec2(LEFT, 8.), rect.max - egui::vec2(10., BOTTOM));
        value_axis(&painter, area, (0., hi), muted);
        painter.rect_stroke(area, 0., Stroke::new(1_f32, crate::theme::border()), egui::StrokeKind::Inside);
        let slot = area.width() / bars.len().max(1) as f32;
        let y_of = |v: f64| area.bottom() - (v / hi).clamp(0., 1.) as f32 * area.height();
        // Every order labelled while there is room, else every other.
        let every = if slot < 18. { 2 } else { 1 };
        for (k, (order, u_share, i_share)) in bars.iter().enumerate() {
            let left = area.left() + slot * k as f32;
            for (n, (share, channel)) in [(*u_share, u), (*i_share, i)].into_iter().enumerate() {
                let x0 = left + slot * (0.15 + 0.35 * n as f32);
                let bar = Rect::from_min_max(egui::pos2(x0, y_of(share)), egui::pos2(x0 + slot * 0.33, area.bottom()));
                painter.rect_filled(bar, 1., color(channel));
                if [&over_u, &over_i][n].contains(order) {
                    painter.rect_stroke(bar.expand(1.), 1., Stroke::new(2_f32, crate::theme::error()), egui::StrokeKind::Outside);
                }
            }
            // The limits as marks across their bars.
            for (n, limit) in [u_limit(*order), i_limit(*order)].into_iter().enumerate() {
                if let Some(limit) = limit {
                    let y = y_of(limit);
                    let x0 = left + slot * (0.1 + 0.35 * n as f32);
                    painter.line_segment([egui::pos2(x0, y), egui::pos2(x0 + slot * 0.43, y)], Stroke::new(2_f32, crate::theme::warning()));
                }
            }
            if order % every == 0 || *order == 1 {
                painter.text(egui::pos2(left + slot / 2., area.bottom() + 3.), Align2::CENTER_TOP, order.to_string(), FontId::proportional(11.), muted);
            }
            // The fundamental reaches past the top: marked, not drawn to scale.
            if *order == 1 && hi < 100. {
                let mark = Rect::from_center_size(egui::pos2(left + slot / 2., area.top() + 22.), egui::vec2(44., 16.));
                painter.rect_filled(mark, 3., crate::theme::editor());
                painter.text(mark.center(), Align2::CENTER_CENTER, "100 %", FontId::proportional(11.), crate::theme::text());
            }
        }
        let legend = [(u, h.thd_u), (i, h.thd_i)];
        for (n, (channel, thd)) in legend.into_iter().enumerate() {
            let mut text = format!("{}: THD {:.2} %", spelled(&self.channels[channel].path), thd * 100.);
            let mut tint = color(channel);
            if let Some(limit) = voltage.thd().filter(|_| n == 0) {
                text += &format!(" (≤ {limit} %)");
                if thd * 100. > limit {
                    tint = crate::theme::error();
                }
            }
            painter.text(egui::pos2(area.right() - 6., area.top() + 4. + 15. * n as f32), Align2::RIGHT_TOP, text, FontId::proportional(12.), tint);
        }
        let status = [
            (voltage != VoltageLimits::None, voltage.name(), &over_u, "{}: every voltage harmonic within its limit", "{}: voltage over the limit at {}"),
            (current != CurrentLimits::None, current.name(), &over_i, "{}: every current harmonic within its limit", "{}: current over the limit at {}"),
        ];
        for (n, (on, name, over, within, beyond)) in status.into_iter().filter(|s| s.0).enumerate() {
            let text = if over.is_empty() {
                crate::i18n::format(within, &[name])
            } else {
                crate::i18n::format(beyond, &[name, &over.iter().map(|o| o.to_string()).collect::<Vec<_>>().join(", ")])
            };
            let tint = if over.is_empty() || !on { muted } else { crate::theme::error() };
            painter.text(egui::pos2(area.right() - 6., area.top() + 50. + 14. * n as f32), Align2::RIGHT_TOP, text, FontId::proportional(11.), tint);
        }
        painter.text(egui::pos2(area.right() - 6., area.top() + 34.), Align2::RIGHT_TOP, crate::i18n::tr("% of the fundamental"), FontId::proportional(11.), muted);
        if let Some(pointer) = response.hover_pos().filter(|p| area.contains(*p)) {
            let k = (((pointer.x - area.left()) / slot) as usize).min(bars.len().saturating_sub(1));
            if let (Some((order, u_share, i_share)), Some(x)) = (bars.get(k), h.list.get(k)) {
                let lines = [
                    format!("{} · {} Hz", order, significant(*order as f64 * h.fundamental)),
                    format!("U {:.2} % · {}", u_share, significant(x.u)),
                    format!("I {:.2} % · {}", i_share, significant(x.i)),
                    format!("P {} · Q {}", significant(x.p), significant(x.q)),
                    u_limit(*order).map_or(String::new(), |l| format!("{} U ≤ {:.2} %", voltage.name(), l)),
                    current.amps(*order, i1, totals.p, totals.pf).filter(|_| *order > 1).map_or(String::new(), |a| format!("{} I ≤ {} A", current.name(), significant(a))),
                ];
                response.on_hover_text_at_pointer(lines.join("\n"));
            }
        }
    }

    fn plot_fft(&mut self, ui: &mut egui::Ui, size: egui::Vec2) {
        if self.fft_bars {
            self.plot_harmonic_bars(ui, size);
            return;
        }
        self.update_spectra();
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3., crate::theme::editor());
        let muted = crate::theme::muted();
        let Some(spectra) = self.spectra.as_ref().filter(|s| !s.channels.is_empty()) else {
            painter.text(rect.center(), Align2::CENTER_CENTER, crate::i18n::tr("FFT needs at least 16 samples of a visible analog channel"), FontId::proportional(14.), muted);
            return;
        };
        let df = spectra.df;
        let bins = spectra.channels[0].1.len();
        let top = df * (bins - 1) as f64;
        let (start, end) = self.fft_view.unwrap_or((0., top));
        let span = (end - start).max(1e-9);
        let area = Rect::from_min_max(rect.min + egui::vec2(LEFT, 8.), rect.max - egui::vec2(10., BOTTOM));
        let shown = |amplitude: f64| if self.fft_db { 20. * amplitude.max(1e-12).log10() } else { amplitude };
        let in_view = (start / df).floor().max(0.) as usize..((end / df).ceil() as usize + 1).min(bins);
        let highest = spectra.channels.iter().flat_map(|(_, a)| a[in_view.clone()].iter().copied()).map(shown).fold(f64::NEG_INFINITY, f64::max);
        let (lo, hi) = if self.fft_db { (highest - 100., highest + 5.) } else { (0., highest.max(1e-12) * 1.05) };
        let grid = Stroke::new(1_f32, crate::theme::border().gamma_multiply(0.6));
        let x_of = |f: f64| area.left() + ((f - start) / span) as f32 * area.width();
        for f in ticks(start, end, ((area.width() / 110.) as usize).max(2)) {
            painter.line_segment([egui::pos2(x_of(f), area.top()), egui::pos2(x_of(f), area.bottom())], grid);
            painter.text(egui::pos2(x_of(f), area.bottom() + 3.), Align2::CENTER_TOP, format!("{} Hz", number_text(f)), FontId::proportional(11.), muted);
        }
        value_axis(&painter, area, (lo, hi), muted);
        painter.rect_stroke(area, 0., Stroke::new(1_f32, crate::theme::border()), egui::StrokeKind::Inside);
        let y_of = |v: f64| area.bottom() - ((v - lo) / (hi - lo)).clamp(-0.02, 1.02) as f32 * area.height();
        let mut peaks = Vec::new();
        for (channel, amplitudes) in &spectra.channels {
            let samples = in_view.clone().map(|k| (k as f64 * df, shown(amplitudes[k])));
            let points = trace(samples, in_view.len(), area, start, span, y_of, false);
            if points.len() > 1 {
                painter.add(egui::Shape::line(points, Stroke::new(1.4_f32, color(*channel))));
            }
            if let Some((bin, amplitude)) = crate::scope_math::peak(amplitudes) {
                peaks.push((*channel, bin as f64 * df, amplitude));
            }
        }
        for (k, (channel, frequency, amplitude)) in peaks.iter().enumerate() {
            let text = format!("{}: {} Hz · {}", spelled(&self.channels[*channel].path), significant(*frequency), significant(*amplitude));
            painter.text(egui::pos2(area.right() - 6., area.top() + 4. + k as f32 * 15.), Align2::RIGHT_TOP, text, FontId::proportional(12.), color(*channel));
        }
        if let Some(pointer) = response.hover_pos().filter(|p| area.contains(*p)) {
            let f = start + ((pointer.x - area.left()) / area.width()) as f64 * span;
            painter.line_segment([egui::pos2(pointer.x, area.top()), egui::pos2(pointer.x, area.bottom())], Stroke::new(1_f32, muted.gamma_multiply(0.6)));
            let bin = ((f / df).round().max(0.) as usize).min(bins - 1);
            let mut lines = vec![format!("{} Hz", significant(bin as f64 * df))];
            for (channel, amplitudes) in &spectra.channels {
                lines.push(format!("{}: {}{}", spelled(&self.channels[*channel].path), significant(shown(amplitudes[bin])), if self.fft_db { " dB" } else { "" }));
            }
            response.clone().on_hover_text_at_pointer(lines.join("
"));
            // The wheel zooms around the pointer, a drag pans, a double click fits.
            let scroll = ui.input(|i| crate::theme::wheel(i).y);
            if scroll != 0. {
                let new_span = (span * (-scroll as f64 * 0.0025).exp()).clamp(df * 4., top.max(df * 4.));
                let left = (f - (f - start) * new_span / span).max(0.);
                self.fft_view = Some((left, left + new_span));
            }
        }
        if response.dragged() {
            let delta = -response.drag_delta().x as f64 / area.width() as f64 * span;
            if delta != 0. {
                let left = (start + delta).clamp(0., (top - span).max(0.));
                self.fft_view = Some((left, left + span));
            }
        }
        if response.double_clicked() {
            self.fft_view = None;
        }
    }

    /// The spectrogram's channel: the one chosen while it is a visible analog one, else the first.
    fn spectrogram_source(&self) -> Option<usize> {
        let analog = self.analog();
        analog.contains(&self.spectrogram_channel).then_some(self.spectrogram_channel).or(analog.first().copied())
    }

    /// The frequencies the spectrogram shows for spectra of `df` Hz per bin up to `nyquist`:
    /// the band chosen, within what there is (from the first bin when logarithmic), else all.
    fn spectrogram_axis(&self, df: f64, nyquist: f64) -> FreqAxis {
        let log = self.spectrogram_log;
        let floor = if log { df } else { 0. };
        let (low, high) = self.spectrogram_band.unwrap_or((floor, nyquist));
        let (low, high) = (low.max(floor), high.min(nyquist));
        if high - low >= 2. * df { FreqAxis { low, high, log } } else { FreqAxis { low: floor, high: nyquist, log } }
    }

    /// Shows the frequencies from `low` to `high` (units of `axis`), kept within what there is
    /// and at least two bins wide; all of them again: no band.
    fn set_band(&mut self, axis: FreqAxis, low: f64, high: f64, df: f64, nyquist: f64) {
        let floor = if axis.log { df } else { 0. };
        let (low, high) = (axis.frequency(low).max(floor), axis.frequency(high).min(nyquist));
        if high - low < 2. * df || high.is_nan() || low.is_nan() {
            return;
        }
        self.spectrogram_band = if low <= floor * (1. + 1e-9) + 1e-12 && high >= nyquist * (1. - 1e-9) { None } else { Some((low, high)) };
    }

    /// Zooms the frequencies by `factor` (under 1: in) around `at` (a unit of `axis`).
    fn zoom_frequencies(&mut self, axis: FreqAxis, at: f64, factor: f64, df: f64, nyquist: f64) {
        self.set_band(axis, at - at * factor, at + (1. - at) * factor, df, nyquist);
    }

    /// Moves the frequencies by `by` (units of `axis`, up positive), stopping at the ends.
    fn pan_frequencies(&mut self, axis: FreqAxis, by: f64, df: f64, nyquist: f64) {
        let floor = if axis.log { df } else { 0. };
        let by = by.clamp(axis.unit(floor), axis.unit(nyquist) - 1.);
        if by != 0. {
            self.set_band(axis, by, 1. + by, df, nyquist);
        }
    }

    /// The spectrogram of the samples in view, or between the cursors when both are placed
    /// (0.999.154), worked out again when anything it depends on changes; at most `columns`
    /// spectra, drawn `height` pixels high.
    fn update_spectrogram(&mut self, ctx: &egui::Context, columns: usize, height: usize) {
        let range = self.analysis_range();
        let Some(channel) = self.spectrogram_source() else {
            self.spectrogram = None;
            return;
        };
        let key = SpectrogramKey {
            revision: self.revision,
            rows: (range.start, range.end),
            channel,
            size: self.spectrogram_size,
            columns,
            height,
            range: self.spectrogram_range.to_bits(),
            band: self.spectrogram_band.map(|(l, h)| (l.to_bits(), h.to_bits())),
            log: self.spectrogram_log,
        };
        if self.spectrogram.as_ref().is_some_and(|s| s.key == key) {
            return;
        }
        let axis = FreqAxis { low: 0., high: 1., log: false };
        let mut view = SpectrogramView { key, axis, start: 0., step: 0., data: None, top: 0., texture: None };
        if range.len() >= 2 {
            let first = self.seconds(self.times[range.start]);
            let last = self.seconds(self.times[range.end - 1]);
            let dt = (last - first) / (range.len() - 1) as f64;
            let values: Vec<f64> = self.values.get(channel).map(|c| c.range(range.clone()).copied().collect()).unwrap_or_default();
            if let Some(data) = crate::scope_math::spectrogram(&values, dt, self.spectrogram_size, columns) {
                view.start = first + (data.size as f64 / 2.) * dt;
                view.step = data.hop as f64 * dt;
                let db = |a: f64| 20. * a.max(1e-12).log10();
                view.top = data.columns.iter().flatten().copied().map(db).fold(f64::NEG_INFINITY, f64::max);
                view.axis = self.spectrogram_axis(data.df, data.df * (data.size / 2) as f64);
                // One pixel row per row on screen, the highest frequency at the top: the place
                // between two bins, whose levels in dB are blended.
                let height = height.max(2);
                let places: Vec<f64> = (0..height).map(|r| view.axis.frequency(1. - (r as f64 + 0.5) / height as f64) / data.df).collect();
                let width = data.columns.len();
                let mut pixels = vec![Color32::TRANSPARENT; width * height];
                for (x, column) in data.columns.iter().enumerate() {
                    let Some(&last) = column.last() else { continue };
                    for (r, place) in places.iter().enumerate() {
                        let below = place.floor().max(0.) as usize;
                        let a0 = column.get(below).copied().unwrap_or(last);
                        let a1 = column.get(below + 1).copied().unwrap_or(a0);
                        let level = db(a0) + (db(a1) - db(a0)) * (place - below as f64).clamp(0., 1.);
                        pixels[r * width + x] = heat((level - (view.top - self.spectrogram_range)) / self.spectrogram_range);
                    }
                }
                let image = egui::ColorImage::new([width, height], pixels);
                view.texture = Some(ctx.load_texture(format!("scope-spectrogram-{}", self.id), image, egui::TextureOptions::LINEAR));
                view.data = Some(data);
            }
        }
        self.spectrogram = Some(view);
    }

    fn plot_spectrogram(&mut self, ui: &mut egui::Ui, size: egui::Vec2) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3., crate::theme::editor());
        let muted = crate::theme::muted();
        // Room on the right for the colour scale.
        let area = Rect::from_min_max(rect.min + egui::vec2(LEFT, 8.), rect.max - egui::vec2(58., BOTTOM));
        let (start, end) = self.time_view();
        let span = (end - start).max(1e-9);
        // Between the cursors: at most a spectrum per pixel they are apart.
        let wide = match self.cursors {
            [Some(a), Some(b)] if a != b => (a - b).abs() / span * area.width() as f64,
            _ => area.width() as f64,
        };
        self.update_spectrogram(ui.ctx(), (wide as usize).clamp(16, 1600), (area.height() as usize).clamp(32, 1200));
        let x_of = |t: f64| area.left() + ((t - start) / span) as f32 * area.width();
        let t_of = |x: f32| start + ((x - area.left()) / area.width()) as f64 * span;
        let Some((view, data, texture)) = self.spectrogram.as_ref().and_then(|s| Some((s, s.data.as_ref()?, s.texture.as_ref()?))) else {
            let between = matches!(self.cursors, [Some(a), Some(b)] if a != b);
            let from = if between { crate::i18n::tr("between cursors A and B") } else { crate::i18n::tr("in view") };
            let text = crate::i18n::format("The spectrogram needs a visible analog channel with at least {} samples {}", &[&self.spectrogram_size.to_string(), from]);
            painter.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(14.), muted);
            return;
        };
        let top_f = data.df * (data.size / 2) as f64;
        let (axis, df) = (view.axis, data.df);
        // Each spectrum drawn over its own step, centred on its samples' middle.
        let left = view.start - view.step / 2.;
        let right = view.start + view.step * (data.columns.len() as f64 - 0.5);
        let image = Rect::from_min_max(egui::pos2(x_of(left), area.top()), egui::pos2(x_of(right), area.bottom()));
        painter.with_clip_rect(area).image(texture.id(), image, Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(1., 1.)), Color32::WHITE);
        let grid = Stroke::new(1_f32, crate::theme::border().gamma_multiply(0.6));
        for t in time_ticks(start, end, ((area.width() / 110.) as usize).max(2)) {
            painter.text(egui::pos2(x_of(t), area.bottom() + 3.), Align2::CENTER_TOP, axis_time(t, span), FontId::proportional(11.), muted);
        }
        let y_of = |f: f64| area.bottom() - axis.unit(f) as f32 * area.height();
        // None at the very bottom: it would sit on the first time.
        for f in axis.ticks(((area.height() / 40.) as usize).max(2)).into_iter().filter(|f| y_of(*f) < area.bottom() - 6.) {
            painter.line_segment([egui::pos2(area.left() - 3., y_of(f)), egui::pos2(area.left(), y_of(f))], grid);
            painter.text(egui::pos2(area.left() - 5., y_of(f)), Align2::RIGHT_CENTER, format!("{} Hz", number_text(f)), FontId::proportional(11.), muted);
        }
        painter.rect_stroke(area, 0., Stroke::new(1_f32, crate::theme::border()), egui::StrokeKind::Inside);
        // The colour scale: the top level down to the range below it.
        let bar = Rect::from_min_max(egui::pos2(area.right() + 8., area.top()), egui::pos2(area.right() + 18., area.bottom()));
        let steps = 48;
        for i in 0..steps {
            let y0 = bar.top() + bar.height() * i as f32 / steps as f32;
            let y1 = bar.top() + bar.height() * (i + 1) as f32 / steps as f32;
            painter.rect_filled(Rect::from_min_max(egui::pos2(bar.left(), y0), egui::pos2(bar.right(), y1 + 0.5)), 0., heat(1. - i as f64 / (steps - 1) as f64));
        }
        let small = FontId::proportional(10.);
        painter.text(egui::pos2(bar.right() + 3., bar.top()), Align2::LEFT_TOP, format!("{:.0}", view.top), small.clone(), muted);
        painter.text(egui::pos2(bar.right() + 3., bar.bottom()), Align2::LEFT_BOTTOM, format!("{:.0}", view.top - self.spectrogram_range), small.clone(), muted);
        painter.text(egui::pos2(bar.right() + 3., bar.center().y), Align2::LEFT_CENTER, "dB", small, muted);
        for (index, cursor) in self.cursors.iter().enumerate() {
            if let Some(t) = cursor.filter(|t| area.x_range().contains(x_of(*t))) {
                let stroke = Stroke::new(1.5_f32, crate::theme::accent());
                painter.line_segment([egui::pos2(x_of(t), area.top()), egui::pos2(x_of(t), area.bottom())], stroke);
                painter.text(egui::pos2(x_of(t) + 3., area.top() + 2.), Align2::LEFT_TOP, ["A", "B"][index], FontId::proportional(12.), crate::theme::accent());
            }
        }
        // The pointer: time, frequency and level; the wheel zooms the time, a drag pans it, a
        // double click fits, as in y(t).
        if let Some(pointer) = response.hover_pos().filter(|p| area.contains(*p)) {
            let t = t_of(pointer.x);
            let f = axis.frequency((area.bottom() - pointer.y) as f64 / area.height() as f64);
            let column = ((t - view.start) / view.step).round();
            let bin = (f / data.df).round() as usize;
            let level = (column >= 0.).then(|| data.columns.get(column as usize)?.get(bin).copied()).flatten();
            let mut lines = vec![time_text(t, span), format!("{} Hz", significant(bin as f64 * data.df))];
            if let Some(a) = level {
                lines.push(format!("{} dB · {}", significant(20. * a.max(1e-12).log10()), significant(a)));
            }
            response.clone().on_hover_text_at_pointer(lines.join("\n"));
            let (scroll, shift) = ui.input(|i| ({ let turned = crate::theme::wheel(i); turned.x + turned.y }, i.modifiers.shift));
            if scroll != 0. && shift {
                let at = (area.bottom() - pointer.y) as f64 / area.height() as f64;
                self.zoom_frequencies(axis, at, (-scroll as f64 * 0.0025).exp(), df, top_f);
            } else if scroll != 0. {
                let new_span = (span * (-scroll as f64 * 0.0025).exp()).clamp(1e-4, 1e7);
                let left = t - (t - start) * new_span / span;
                self.view = (left, left + new_span);
                self.follow = false;
            }
        }
        // The wheel over the frequency axis zooms the frequencies.
        if let Some(pointer) = response.hover_pos().filter(|p| p.x < area.left() && area.y_range().contains(p.y)) {
            let scroll = ui.input(|i| crate::theme::wheel(i).y);
            if scroll != 0. {
                let at = (area.bottom() - pointer.y) as f64 / area.height() as f64;
                self.zoom_frequencies(axis, at, (-scroll as f64 * 0.0025).exp(), df, top_f);
            }
        }
        if response.dragged() {
            let delta = response.drag_delta();
            let dt = -delta.x as f64 / area.width() as f64 * span;
            if dt != 0. {
                self.view = (start + dt, end + dt);
                self.follow = false;
            }
            // Up and down move the frequencies, when not all are shown.
            if delta.y != 0. && self.spectrogram_band.is_some() {
                self.pan_frequencies(axis, delta.y as f64 / area.height() as f64, df, top_f);
            }
        }
        if response.double_clicked() {
            self.fit();
            self.spectrogram_band = None;
        }
    }

    /// The scope in its own window, after «Pop out».
    pub fn window(&mut self, ctx: &egui::Context, label: &str, tasks: &[String], connected: bool) {
        if !self.popout {
            return;
        }
        let mut open = true;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of(("scope", self.id)),
            egui::ViewportBuilder::default()
                .with_icon(procerion_ui::icon())
                .with_title(format!("Procerion · Scope · {label}"))
                .with_inner_size([1200., 720.])
                .with_min_inner_size([700., 420.]),
            |ui, class| {
                if ui.input(|i| i.viewport().close_requested()) {
                    open = false;
                }
                if class == egui::ViewportClass::EmbeddedWindow {
                    self.show(ui, tasks, connected, true);
                } else {
                    egui::CentralPanel::default().show(ui, |ui| self.show(ui, tasks, connected, true));
                }
            },
        );
        self.popout = open;
    }

    /// Feeds a block as the runtime would, for tests and previews.
    #[cfg(test)]
    pub(crate) fn feed_for_test(&mut self, data: ScopeData) {
        if self.values.len() != self.channels.len() {
            self.values = vec![VecDeque::new(); self.channels.len()];
        }
        self.state = State::Recording { id: data.recording, after: 0, task: "Fast".into(), period_ns: 10_000_000 };
        self.append(data);
    }
}

/// A build with a REAL, an INT and a BOOL, for previews.
#[cfg(test)]
pub(crate) fn tests_artifact() -> crate::build::Artifact {
    let variable = |path: &str, kind: &str| crate::build::Variable { array: 0, element: 0, path: path.into(), kind: kind.into(), size: 4, address: None };
    crate::build::Artifact {
        runtime_io: None,
        task: Default::default(),
        source: String::new(),
        zip: String::new(),
        sha256: String::new(),
        md5: "preview".into(),
        variables: vec![variable("MAIN.SPEED", "REAL"), variable("MAIN.LEVEL", "INT"), variable("MAIN.RUN", "BOOL")],
        log: String::new(),
        target: None,
        retained: None,
        services: Vec::new(),
    }
}

/// `count` samples every 5 ms: a sine, a ramp and a BOOL that toggles every 250 ms.
#[cfg(test)]
pub(crate) fn tests_block(count: u64) -> ScopeData {
    let times: Vec<u64> = (0..count).map(|i| i * 5_000_000).collect();
    ScopeData {
        recording: 1,
        first: 0,
        values: vec![
            times.iter().map(|&t| 50. * (t as f64 / 1e9 * std::f64::consts::TAU).sin() + 50.).collect(),
            times.iter().map(|&t| ((t / 5_000_000) % 120) as f64 - 20.).collect(),
            times.iter().map(|&t| ((t / 250_000_000) % 2) as f64).collect(),
        ],
        times_ns: times,
        next: count,
        lost: 0,
        running: true,
        message: None,
        ..Default::default()
    }
}

#[cfg(test)]
impl Scope {
    /// A control loop beside an extension that writes four times a second (0.999.362).
    pub(crate) fn busy_for_test(&mut self) {
        for (path, kind) in [("PID.SETPOINT", "REAL"), ("PID.MEASURED", "REAL"), ("PID.OUTPUT", "REAL"), ("PID.TI", "TIME")] {
            self.add(path, kind);
        }
        let times_ns: Vec<u64> = (0..3000).map(|n| n * 100_000_000).collect();
        let since = |n: usize| (n % 1200) as f64 / 10.;
        let high = |n: usize| (n / 1200).is_multiple_of(2);
        let away = |n: usize| (-since(n) / 15.).exp() * 4.;
        let column = |of: &dyn Fn(usize) -> f64| (0..3000).map(of).collect();
        let events = (0..1200)
            .map(|n| (n * 250_000_000, "MAIN.EV1_POWER := 1.4"))
            .chain([(60_000_000_000, "PID.KP := 8"), (61_000_000_000, "PID.TI := 12000000000"), (200_000_000_000, "PID.KP := 6")])
            .chain((0..9).map(|n| (240_000_000_000 + n * 900_000_000, "PID.OUTPUT := 40")))
            .map(|(time_ns, text)| ScopeEvent { sample: time_ns / 100_000_000, time_ns, kind: "write".into(), text: text.into() })
            .collect();
        self.feed_for_test(ScopeData {
            recording: 1,
            values: vec![
                column(&|n| if high(n) { 22. } else { 18. }),
                column(&|n| if high(n) { 22. - away(n) } else { 18. + away(n) }),
                column(&|n| if high(n) { 50. + 3. * away(n) } else { 30. - 3. * away(n) }),
                column(&|n| if n < 610 { 20e9 } else { 12e9 }),
            ],
            times_ns,
            next: 3000,
            running: true,
            events,
            ..Default::default()
        });
        self.window = 300.;
    }
}

impl Scope {
    /// A triggered window as the runtime sends it: `tests_block` around the sine rising
    /// through 50 at 1 s, 25 % before it.
    #[cfg(test)]
    pub(crate) fn trigger_for_test(&mut self) {
        self.trigger = TriggerSettings { mode: TriggerMode::Normal, channel: 0, edge: Edge::Rising, level: 50., pre: 25, window: 400, ..TriggerSettings::default() };
        self.trigger_supported = true;
        self.triggered = true;
        self.windows = 2;
        let mut data = tests_block(400);
        data.trigger_ns = Some(500_000_000);
        data.frame = Some(3);
        data.armed = Some(true);
        self.state = State::Recording { id: 1, after: 2, task: "Fast".into(), period_ns: 5_000_000 };
        self.append(data);
    }

    /// A CO2 sensor on an analog input as in the lab (0.999.205): steps of 8 with ±1 step of
    /// noise and a dip every 3.5 s, shown in ppm with a median of 1 s.
    #[cfg(test)]
    pub(crate) fn smoothed_for_test(&mut self) {
        use crate::scope_filter::{Filter, Scale, Smoothing};
        let rows = 6000u64;
        self.channels = vec![Channel {
            path: "R1_S9_AI1".into(),
            kind: "INT".into(),
            visible: true,
            math: None,
            memory: Default::default(),
            limits: Limits::default(),
            scale: Some(Scale { raw_low: 0., raw_high: 32760., low: 0., high: 2000., unit: "ppm".into() }),
            smoothing: Some(Smoothing { filter: Filter::Median, seconds: 1., show_raw: true }),
            instrument: None, unit: String::new(), raw: None,
        }];
        self.origin = Some(0);
        self.times = (0..rows).map(|i| i * 10_000_000).collect();
        let column = (0..rows).map(|i| {
            let level = if i < 1500 { 14296. } else if i < 3800 { 14256. } else { 14216. };
            let noise = if (i * 7919) % 13 < 3 { 8. } else { 0. };
            let dip = if i % 350 < 25 { -40. } else { 0. };
            level + noise + dip
        });
        self.values = vec![column.collect()];
        self.source = ("POU_MPBUS".into(), 10_000_000);
        self.state = State::Stopped;
        self.fresh_samples();
        self.fit();
    }

    /// The black box panel open, set up from the scope, with three recordings on the PLC.
    #[cfg(test)]
    pub(crate) fn black_box_for_test(&mut self) {
        self.trigger = TriggerSettings { mode: TriggerMode::Normal, channel: 2, edge: Edge::Rising, ..TriggerSettings::default() };
        self.black_box = Some(self.black_box_from_scope());
        self.blackbox_supported = true;
        self.blackbox_panel = true;
        self.blackbox_list = Some(serde_json::from_value(json!({
            "configured": true, "task": "Fast", "suppressed": 2,
            "recordings": [
                {"id": "bb-1764756930000-watchdog-2000", "saved_ms": 1764756930000u64, "reason": "watchdog", "samples": 2000, "bytes": 80000},
                {"id": "bb-1764750000000-trigger-2000", "saved_ms": 1764750000000u64, "reason": "trigger", "samples": 2000, "bytes": 80000},
                {"id": "bb-1764740000000-request-2000", "saved_ms": 1764740000000u64, "reason": "request", "samples": 2000, "bytes": 80000},
            ],
        })).unwrap());
    }

    /// Phase 4 in a preview: a math channel, events, a reference, and the view.
    #[cfg(test)]
    pub(crate) fn phase_four_for_test(&mut self, mode: ViewMode) {
        self.set_math(self.channels.len(), Math { a: "MAIN.SPEED".into(), op: MathOp::Sub, b: "MAIN.LEVEL".into(), gain: 1., offset: 0., expr: String::new() });
        let event = |sample: u64, kind: &str, text: &str| ScopeEvent { sample, time_ns: sample * 5_000_000, kind: kind.into(), text: text.into() };
        self.events = vec![event(60, "force", "MAIN.LEVEL := 10"), event(150, "release", "MAIN.LEVEL"), event(260, "overrun", "Fast: 7.20 ms > 5.00 ms"), event(330, "write", "MAIN.RUN := TRUE"), event(210, "note", "Valve opened by hand")];
        self.note_editor = Some(NoteEdit { index: Some(4), time_ns: 1_050_000_000, text: "Valve opened by hand".into() });
        let mut reference = Scope::default();
        reference.channels = vec![Channel { path: "MAIN.SPEED".into(), kind: "REAL".into(), visible: true, math: None, memory: Default::default(), limits: Limits::default(), scale: None, smoothing: None, raw: None, instrument: None, unit: String::new() }];
        reference.times = (0..400u64).map(|i| i * 5_000_000).collect();
        reference.values = vec![reference.times.iter().map(|&t| 45. * (t as f64 / 1e9 * std::f64::consts::TAU + 0.4).sin() + 50.).collect()];
        reference.origin = Some(0);
        reference.take_reference("speed-before.pscope".into());
        self.reference = reference.reference;
        self.mode = mode;
        self.follow = false;
        self.fit();
    }

    /// A 10 Hz voltage with 5 % fifth harmonic on MAIN.SPEED and a current lagging 30° with a
    /// third on MAIN.LEVEL, chosen for the power per harmonic in the FFT view (0.999.155).
    #[cfg(test)]
    pub(crate) fn harmonics_for_test(&mut self) {
        let wave = |t: f64, rms: f64, h: f64, lag: f64| rms * 2_f64.sqrt() * (std::f64::consts::TAU * 10. * h * t - lag.to_radians()).sin();
        let times: Vec<f64> = self.times.iter().map(|ns| self.seconds(*ns)).collect();
        self.values[0] = times.iter().map(|t| wave(*t, 230., 1., 0.) + wave(*t, 11.5, 5., 0.)).collect();
        self.values[1] = times.iter().map(|t| wave(*t, 10., 1., 30.) + wave(*t, 3., 3., -20.)).collect();
        self.recompute_math();
        (self.harmonic_u, self.harmonic_i) = (Some("MAIN.SPEED".into()), Some("MAIN.LEVEL".into()));
        self.mode = ViewMode::Fft;
        self.follow = false;
        self.fit();
    }

    /// The harmonics as bars in the FFT view (0.999.158), with EN 50160's limits (0.999.159).
    #[cfg(test)]
    pub(crate) fn fft_bars_for_test(&mut self) {
        self.fft_bars = true;
        self.voltage_limits = VoltageLimits::En50160;
        self.current_limits = CurrentLimits::A;
    }

    /// Three phases at 10 Hz as math channels, 120° apart: currents of 10, 8 and 12 A lagging
    /// 30°, 30° and 0° (0.999.157).
    #[cfg(test)]
    pub(crate) fn three_phase_for_test(&mut self) {
        let mut paths = Vec::new();
        for (n, (rms, lag)) in [(10., 30.), (8., 30.), (12., 0.)].into_iter().enumerate() {
            let shift = format!("{} * pi / 3", 2 * n);
            for (amplitude, extra) in [(230., 0.), (rms, lag)] {
                let expr = format!("{amplitude} * sqrt(2) * sin(2 * pi * 10 * t - {shift} - {})", f64::to_radians(extra));
                let math = Math { a: String::new(), op: MathOp::Expr, b: String::new(), gain: 1., offset: 0., expr };
                paths.push(math.label());
                self.set_math(self.channels.len(), math);
            }
        }
        self.harmonic_u = Some(paths[0].clone());
        self.harmonic_i = Some(paths[1].clone());
        self.harmonic_more = [(Some(paths[2].clone()), Some(paths[3].clone())), (Some(paths[4].clone()), Some(paths[5].clone()))];
        self.three_phase = true;
        self.mode = ViewMode::Fft;
        self.follow = false;
        self.fit();
    }

    /// Expression channels (0.999.148): a BOOL lane from a comparison, and the editor open
    /// on a new one.
    #[cfg(test)]
    pub(crate) fn expressions_for_test(&mut self) {
        self.phase_four_for_test(ViewMode::Time);
        self.note_editor = None;
        let formula = |expr: &str| Math { a: String::new(), op: MathOp::Expr, b: String::new(), gain: 1., offset: 0., expr: expr.into() };
        self.set_math(self.channels.len(), formula("MAIN.SPEED > 60 and not MAIN.RUN"));
        // 0.999.149: the speed's AC RMS over the last half second.
        self.cursors = [Some(0.5), Some(1.0)];
        self.add_over_time(0, "std");
        self.cursors = [None, None];
        self.math_editor = Some((self.channels.len(), formula("lowpass(der(MAIN.SPEED), 0.05) / 10")));
        // 0.999.166: an upper limit on the speed.
        self.channels[0].limits.high = Some(90.);
    }

    /// The spectrogram on a logarithmic axis from 20 to 100 Hz (0.999.153).
    #[cfg(test)]
    pub(crate) fn spectrogram_log_for_test(&mut self) {
        self.spectrogram_log = true;
        self.spectrogram_band = Some((20., 100.));
    }

    /// A spectrogram of a sweep from 5 to 80 Hz on MAIN.SPEED, with a steady 60 Hz under it
    /// (0.999.150).
    #[cfg(test)]
    pub(crate) fn spectrogram_for_test(&mut self) {
        let times: Vec<f64> = self.times.iter().map(|ns| self.seconds(*ns)).collect();
        let end = times.last().copied().unwrap_or(1.).max(1e-3);
        self.values[0] = times.iter().map(|t| {
            let phase = std::f64::consts::TAU * (5. * t + 75. / (2. * end) * t * t);
            50. + 20. * phase.sin() + 4. * (std::f64::consts::TAU * 60. * t).sin()
        }).collect();
        self.revision += 1;
        self.spectrogram_size = 128;
        self.mode = ViewMode::Spectrogram;
        self.follow = false;
        self.fit();
    }

    #[cfg(test)]
    pub(crate) fn queued_for_test(&self) -> Vec<(&'static str, Value)> {
        self.queued.iter().cloned().collect()
    }

    #[cfg(test)]
    pub(crate) fn set_cursors_for_test(&mut self, a: f64, b: f64) {
        self.cursors = [Some(a), Some(b)];
        self.follow = false;
        self.fit();
    }
}

/// `value` rounded to a step that suits a scale `span` wide: about a 200th of it, 1, 2 or 5
/// times a power of ten.
fn level_step(value: f64, span: f64) -> f64 {
    if !(span.is_finite() && span > 0.) || !value.is_finite() {
        return value;
    }
    let raw = span / 200.;
    let power = 10f64.powf(raw.log10().floor());
    let step = [1., 2., 5., 10.].into_iter().map(|m| m * power).find(|s| *s >= raw).unwrap_or(raw);
    let rounded = (value / step).round() * step;
    // No 0.30000000000000004: as many decimals as the step has.
    let decimals = (-step.log10().floor()).max(0.) as i32;
    let factor = 10f64.powi(decimals);
    (rounded * factor).round() / factor
}

#[cfg(test)]
mod tests {
    use super::*;

    fn artifact() -> crate::build::Artifact {
        let variable = |path: &str, kind: &str| crate::build::Variable { array: 0, element: 0, path: path.into(), kind: kind.into(), size: 4, address: None };
        crate::build::Artifact {
            runtime_io: None,
            task: Default::default(),
            source: String::new(),
            zip: String::new(),
            sha256: String::new(),
            md5: "build1".into(),
            variables: vec![variable("MAIN.SPEED", "REAL"), variable("MAIN.RUN", "BOOL"), variable("MAIN.NAME", "STRING")],
            log: String::new(),
            target: None,
            retained: None,
            services: Vec::new(),
        }
    }

    fn block(recording: u64, first: u64, count: u64, running: bool) -> Value {
        let times: Vec<u64> = (first..first + count).map(|i| 1_000_000_000 + i * 10_000_000).collect();
        json!({
            "recording": recording, "first": first, "times_ns": times,
            "values": [(first..first + count).map(|i| i as f64 * 0.5).collect::<Vec<_>>(), (first..first + count).map(|i| (i % 2) as f64).collect::<Vec<_>>()],
            "next": first + count, "lost": 0, "running": running,
        })
    }

    #[test]
    fn a_recording_starts_reads_in_blocks_and_ends() {
        let mut scope = Scope::default();
        let artifact = artifact();
        scope.configure(Some(&artifact));
        assert!(scope.request(Some(&artifact), Instant::now()).is_none(), "nothing to do yet");
        scope.add("MAIN.SPEED", "REAL");
        scope.add("MAIN.RUN", "BOOL");
        scope.add("MAIN.NAME", "STRING");
        assert_eq!(scope.channels.len(), 2, "STRING is not recorded");
        scope.task = Some("Fast".into());
        scope.start_requested = true;
        let (method, params) = scope.request(Some(&artifact), Instant::now()).unwrap();
        assert_eq!(method, SCOPE_START_METHOD);
        assert_eq!(params["channels"].as_array().unwrap().len(), 2);
        assert_eq!((params["task"].as_str(), params["program"].as_str()), (Some("Fast"), Some("build1")));
        assert!(scope.request(Some(&artifact), Instant::now()).is_none(), "one request at a time");
        scope.receive(SCOPE_START_METHOD, Ok(json!({"recording": 7, "task": "Fast", "period_ns": 10_000_000, "every": 1, "samples": 1000})));
        assert!(scope.recording());
        // Reads ask from where the last one ended, at most every 200 ms.
        let now = Instant::now();
        let (method, params) = scope.request(Some(&artifact), now).unwrap();
        assert_eq!((method, params["after"].as_u64()), (SCOPE_READ_METHOD, Some(0)));
        scope.receive(SCOPE_READ_METHOD, Ok(block(7, 0, 50, true)));
        assert!(scope.request(Some(&artifact), now + Duration::from_millis(50)).is_none());
        let (_, params) = scope.request(Some(&artifact), now + Duration::from_millis(250)).unwrap();
        assert_eq!(params["after"].as_u64(), Some(50));
        scope.receive(SCOPE_READ_METHOD, Ok(block(7, 50, 50, true)));
        assert_eq!(scope.samples(), 100);
        // The time axis starts at the first sample, a sample every 10 ms.
        assert_eq!(scope.extent(), Some((0., 0.99)));
        assert_eq!(scope.nearest(0.333), Some(33));
        let (min, max, mean) = scope.statistics(0).unwrap();
        assert!(min <= 45. && max >= 49. && mean > 0., "{min} {max} {mean}");
        // Stop: the next read drains what is left and says it ended.
        scope.stop_requested = true;
        let (method, _) = scope.request(Some(&artifact), now + Duration::from_millis(300)).unwrap();
        assert_eq!(method, SCOPE_STOP_METHOD);
        scope.receive(SCOPE_STOP_METHOD, Ok(json!({})));
        let (method, _) = scope.request(Some(&artifact), now + Duration::from_millis(310)).unwrap();
        assert_eq!(method, SCOPE_READ_METHOD, "read at once after the stop");
        scope.receive(SCOPE_READ_METHOD, Ok(block(7, 100, 3, false)));
        assert!(!scope.recording());
        assert_eq!(scope.samples(), 103);
        let csv = scope.csv();
        assert!(csv.starts_with("seconds,\"MAIN.SPEED\",\"MAIN.RUN\"\r\n0.000000000,0,0\r\n0.010000000,0.5,1\r\n"), "{}", &csv[..80]);
        // A new build keeps the channels it still has and ends a recording.
        let mut other = artifact.clone();
        other.md5 = "build2".into();
        other.variables.remove(1);
        scope.configure(Some(&other));
        assert_eq!(scope.channels.len(), 1);
    }

    /// Studio 0.999.138: a build with every channel leaves the recording running (the runtime
    /// records through the upload); the upload and alarms come as events.
    #[test]
    fn repeated_writes_and_times_leave_the_curves_to_be_seen() {
        let write = |s: f64, path: &str| ScopeEvent { sample: 0, time_ns: (s * 1e9) as u64, kind: "write".into(), text: format!("{path} := 1") };
        let mut events: Vec<ScopeEvent> = (0..100).map(|n| write(n as f64 * 0.25, "MAIN.EV1_POWER")).collect();
        events.push(write(12., "MAIN.KP"));
        // Written often in all, but hours apart.
        events.extend((0..30).map(|n| write(n as f64 * 3600., "MAIN.NIGHT")));
        assert_eq!(repeated_writes(&events).into_iter().collect::<Vec<_>>(), ["MAIN.EV1_POWER"]);

        let mut scope = Scope { events, ..Scope::default() };
        scope.events.truncate(101);
        scope.find_repeated();
        assert_eq!(scope.listed_events(), [100], "the one made by hand");
        scope.event_filter = "ev1".into();
        assert_eq!(scope.listed_events().len(), 100, "a search finds the others");
        scope.event_filter.clear();
        scope.show_repeated = true;
        assert_eq!(scope.listed_events().len(), 101);

        assert_eq!(crowds(vec![100., 3., 10., 20., 200.]), [(3., 20., 3), (100., 100., 1), (200., 200., 1)]);
        assert_eq!((12e9 * on_axis("TIME"), on_axis("REAL")), (12., 1.));
    }

    #[test]
    fn a_recording_goes_on_through_a_build_that_has_its_channels() {
        let mut scope = Scope::default();
        let artifact = artifact();
        scope.configure(Some(&artifact));
        scope.add("MAIN.SPEED", "REAL");
        scope.add("MAIN.RUN", "BOOL");
        scope.start_requested = true;
        scope.request(Some(&artifact), Instant::now()).unwrap();
        scope.receive(SCOPE_START_METHOD, Ok(json!({"recording": 7, "task": "Fast", "period_ns": 10_000_000, "every": 1, "samples": 1000})));
        let mut rebuilt = artifact.clone();
        rebuilt.md5 = "build2".into();
        scope.configure(Some(&rebuilt));
        assert!(scope.recording(), "{}", scope.message);
        let mut events = block(7, 0, 20, true);
        events["events"] = json!([
            {"sample": 12, "time_ns": 1_120_000_000u64, "kind": "upload", "text": "new program build2ab"},
            {"sample": 15, "time_ns": 1_150_000_000u64, "kind": "alarm", "text": "raised: Zone 1 high"},
        ]);
        let (method, _) = scope.request(Some(&rebuilt), Instant::now()).unwrap();
        assert_eq!(method, SCOPE_READ_METHOD);
        scope.receive(SCOPE_READ_METHOD, Ok(events));
        let kinds: Vec<&str> = scope.events.iter().map(|e| e.kind.as_str()).collect();
        assert_eq!(kinds, ["upload", "alarm"]);
        assert_eq!(event_mark("upload").0, "U");
        assert_eq!(event_mark("alarm").0, "A");
        // A build without one of them ends it.
        let mut fewer = rebuilt.clone();
        fewer.md5 = "build3".into();
        fewer.variables.retain(|v| v.path != "MAIN.RUN");
        scope.configure(Some(&fewer));
        assert!(!scope.recording());
    }

    #[test]
    fn a_triggered_recording_shows_each_window_from_its_trigger() {
        let mut scope = Scope::default();
        let artifact = artifact();
        scope.configure(Some(&artifact));
        scope.add("MAIN.SPEED", "REAL");
        scope.add("MAIN.RUN", "BOOL");
        scope.trigger = TriggerSettings { mode: TriggerMode::Normal, channel: 1, edge: Edge::Falling, level: 7., pre: 30, window: 400, ..TriggerSettings::default() };
        // Without the capability no trigger goes out (an older runtime would stream instead).
        scope.start_requested = true;
        let (_, params) = scope.request(Some(&artifact), Instant::now()).unwrap();
        assert!(params.get("trigger").is_none());
        scope.receive(SCOPE_START_METHOD, Err("x".into()));
        scope.trigger_supported = true;
        scope.start_requested = true;
        let (_, params) = scope.request(Some(&artifact), Instant::now()).unwrap();
        assert_eq!(params["trigger"], json!({"channel": 1, "edge": "falling", "level": 0.5, "pre": 30, "window": 400, "single": false}), "a BOOL triggers at 0.5");
        scope.receive(SCOPE_START_METHOD, Ok(json!({"recording": 2, "task": "Fast", "period_ns": 10_000_000, "every": 1, "samples": 1000})));
        // Waiting: nothing to show yet, and the status says what it waits for.
        let now = Instant::now();
        let (_, params) = scope.request(Some(&artifact), now).unwrap();
        assert_eq!(params["after"].as_u64(), Some(0));
        scope.receive(SCOPE_READ_METHOD, Ok(json!({"recording": 2, "first": 0, "times_ns": [], "values": [[], []], "next": 0, "lost": 0, "running": true, "armed": true})));
        assert_eq!(scope.samples(), 0);
        // A window: t = 0 at the trigger, earlier samples negative; the next asks after it.
        let window = |frame: u64, start: u64| json!({
            "recording": 2, "first": start, "times_ns": [start * 10_000_000, (start + 1) * 10_000_000, (start + 2) * 10_000_000],
            "values": [[1.0, 2.0, 3.0], [1.0, 0.0, 0.0]], "next": frame, "lost": 0, "running": true,
            "trigger_ns": (start + 1) * 10_000_000, "frame": frame, "armed": true,
        });
        scope.receive(SCOPE_READ_METHOD, Ok(window(1, 100)));
        assert_eq!(scope.extent(), Some((-0.01, 0.01)));
        assert_eq!(scope.samples(), 3);
        let (_, params) = scope.request(Some(&artifact), now + Duration::from_millis(250)).unwrap();
        assert_eq!(params["after"].as_u64(), Some(1));
        // The next window replaces it; two windows were dropped before it.
        let mut third = window(4, 300);
        third["lost"] = json!(2);
        scope.receive(SCOPE_READ_METHOD, Ok(third));
        assert_eq!((scope.samples(), scope.windows, scope.windows_lost), (3, 2, 2));
        assert_eq!(scope.seconds(scope.times[0]), -0.01);
        // Single: after its window the recording has ended.
        let mut last = window(5, 500);
        last["running"] = json!(false);
        scope.receive(SCOPE_READ_METHOD, Ok(last));
        assert!(!scope.recording());
    }

    /// Studio 0.999.244, runtime v0.61.0: auto and a trigger on overruns go out only to a
    /// runtime that takes them, and the status says why a window came.
    #[test]
    fn auto_and_overrun_triggers_go_to_a_runtime_that_takes_them() {
        let mut scope = Scope::default();
        let artifact = artifact();
        scope.configure(Some(&artifact));
        scope.add("MAIN.SPEED", "REAL");
        scope.trigger = TriggerSettings { mode: TriggerMode::Normal, source: TriggerSource::Overrun, auto: true, window: 100, ..TriggerSettings::default() };
        scope.trigger_supported = true;
        scope.start_requested = true;
        let (_, params) = scope.request(Some(&artifact), Instant::now()).unwrap();
        assert!(params["trigger"].get("source").is_none() && params["trigger"].get("auto").is_none(), "an older runtime would trigger on the channel");
        scope.receive(SCOPE_START_METHOD, Err("x".into()));
        scope.auto_supported = true;
        scope.start_requested = true;
        let (_, params) = scope.request(Some(&artifact), Instant::now()).unwrap();
        assert_eq!(params["trigger"]["source"], json!("overrun"));
        assert_eq!(params["trigger"]["auto"], json!(true));
        let parsed: plc_runtime_client::scope::ScopeTrigger = serde_json::from_value(params["trigger"].clone()).unwrap();
        assert!(parsed.auto && parsed.source == TriggerSource::Overrun);
        scope.receive(SCOPE_START_METHOD, Ok(json!({"recording": 3, "task": "Fast", "period_ns": 10_000_000, "every": 1, "samples": 1000})));
        scope.receive(SCOPE_READ_METHOD, Ok(json!({
            "recording": 3, "first": 5, "times_ns": [50_000_000, 60_000_000], "values": [[1.0, 2.0]], "next": 1, "lost": 0,
            "running": true, "trigger_ns": 50_000_000, "frame": 1, "armed": true, "reason": "auto",
        })));
        assert_eq!(scope.frame_reason.as_deref(), Some("auto"));
        // An overrun trigger is no channel trigger for the black box.
        assert!(scope.black_box_from_scope().trigger.is_none());
        // Kept in a trace.
        let trace = scope.trace("Overruns");
        let kept = trace.trigger.clone().unwrap();
        assert!(kept.overrun && kept.auto);
    }

    #[test]
    fn the_level_is_rounded_to_a_step_that_suits_the_scale() {
        assert_eq!(level_step(0.30000000000000004, 1.), 0.3);
        assert_eq!(level_step(12.3456, 100.), 12.5);
        assert_eq!(level_step(1234.5, 20_000.), 1200.);
        assert_eq!(level_step(-0.01234, 0.1), -0.0125);
    }

    /// Studio 0.999.244: while a channel trigger is set up, its level is a dashed line in the
    /// plot that can be dragged.
    #[test]
    fn the_trigger_level_is_dragged_in_the_plot() {
        let mut scope = Scope::default();
        let artifact = artifact();
        scope.configure(Some(&artifact));
        scope.add("MAIN.SPEED", "REAL");
        scope.trigger_supported = true;
        scope.trigger = TriggerSettings { mode: TriggerMode::Normal, level: 0.5, ..TriggerSettings::default() };
        let ctx = egui::Context::default();
        let size = egui::vec2(600., 300.);
        let origin = std::cell::Cell::new(egui::Pos2::ZERO);
        let frame = |scope: &mut Scope, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 500.))), events, ..Default::default() };
            let _ = procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    origin.set(ui.cursor().min);
                    scope.plot_time(ui, size);
                });
            });
        };
        frame(&mut scope, Vec::new());
        let origin = origin.get();
        // No samples: the scale is 0 to 1, so 0.5 is in the middle of the plot.
        let (top, bottom) = (origin.y + 8., origin.y + size.y - BOTTOM);
        let at = egui::pos2(origin.x + 300., (top + bottom) / 2.);
        let to = egui::pos2(at.x, at.y - (bottom - top) * 0.2);
        let press = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(&mut scope, vec![egui::Event::PointerMoved(at)]);
        frame(&mut scope, vec![press(at, true)]);
        frame(&mut scope, vec![egui::Event::PointerMoved(egui::pos2(at.x, at.y - 10.))]);
        frame(&mut scope, vec![egui::Event::PointerMoved(to)]);
        frame(&mut scope, vec![press(to, false)]);
        assert!((scope.trigger.level - 0.7).abs() < 0.011, "{}", scope.trigger.level);
        // While recording it cannot be moved (the runtime has the level it started with).
        let level = scope.trigger.level;
        scope.state = State::Recording { id: 1, after: 0, task: "Fast".into(), period_ns: 10_000_000 };
        let now = egui::pos2(at.x, at.y - (bottom - top) * 0.2);
        frame(&mut scope, vec![egui::Event::PointerMoved(now)]);
        frame(&mut scope, vec![press(now, true)]);
        frame(&mut scope, vec![egui::Event::PointerMoved(egui::pos2(now.x, now.y + 60.))]);
        frame(&mut scope, vec![press(egui::pos2(now.x, now.y + 60.), false)]);
        assert_eq!(scope.trigger.level, level);
    }

    #[test]
    fn the_black_box_takes_the_scope_setup_and_opens_what_the_plc_saved() {
        let mut scope = Scope::default();
        let artifact = artifact();
        scope.configure(Some(&artifact));
        scope.add("MAIN.SPEED", "REAL");
        scope.add("MAIN.RUN", "BOOL");
        scope.task = Some("Fast".into());
        scope.trigger = TriggerSettings { mode: TriggerMode::Normal, channel: 1, edge: Edge::Rising, level: 7., pre: 30, window: 400, ..TriggerSettings::default() };
        // The setup comes from the scope: its channels, task and trigger (a BOOL at 0.5).
        let config = scope.black_box_from_scope();
        assert_eq!(config.channels.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["MAIN.SPEED", "MAIN.RUN"]);
        assert_eq!((config.task.as_deref(), config.window, config.pre, config.keep), (Some("Fast"), 2000, 80, 20));
        assert_eq!(config.trigger, Some(BlackBoxTrigger { channel: 1, edge: Edge::Rising, level: 0.5 }));
        assert!(config.check().is_ok());
        // Alarm saves (runtime v0.30.0) are off until asked for, written only when on, and kept
        // when the setup is taken again from the scope.
        assert!(!config.on_alarm && !serde_json::to_string(&config).unwrap().contains("on_alarm"));
        scope.black_box = Some(BlackBoxConfig { on_alarm: true, ..config.clone() });
        let again = scope.black_box_from_scope();
        assert!(again.on_alarm && serde_json::to_string(&again).unwrap().contains("\"on_alarm\":true"));
        scope.black_box = None;
        // Requests go first, one at a time, and their answers leave the recording alone.
        scope.queued.push_back((BLACKBOX_LIST_METHOD, json!({})));
        let now = Instant::now();
        let (method, _) = scope.request(Some(&artifact), now).unwrap();
        assert_eq!(method, BLACKBOX_LIST_METHOD);
        scope.receive(BLACKBOX_LIST_METHOD, Ok(json!({"configured": true, "recordings": [{"id": "bb-1733220000000-watchdog-3", "saved_ms": 1733220000000u64, "reason": "watchdog: overloaded", "samples": 3, "bytes": 200}]})));
        assert_eq!(scope.blackbox_list.as_ref().unwrap().recordings.len(), 1);
        scope.receive(BLACKBOX_GET_METHOD, Err("gone".into()));
        assert_eq!(scope.state, State::Idle, "an error of the black box is no recording's");
        // A save: the list is asked for again a little later.
        scope.receive(BLACKBOX_SAVE_METHOD, Ok(json!({})));
        assert!(scope.request(Some(&artifact), Instant::now()).is_none());
        let (method, _) = scope.request(Some(&artifact), Instant::now() + Duration::from_secs(2)).unwrap();
        assert_eq!(method, BLACKBOX_LIST_METHOD);
        scope.receive(BLACKBOX_LIST_METHOD, Ok(json!({"configured": true, "recordings": []})));
        // Opened: its channels and values, from the moment it was saved for.
        scope.receive(BLACKBOX_GET_METHOD, Ok(json!({
            "format": 1, "id": "bb-1733220000000-watchdog-3", "saved_ms": 1733220000000u64, "reason": "watchdog: overloaded",
            "program": "build1", "task": "Fast", "period_ns": 10_000_000, "channels": [{"path": "MAIN.COUNT", "type": "DINT"}],
            "trigger_ns": 30_000_000, "times_ns": [10_000_000, 20_000_000, 30_000_000], "values": [[1.0, 2.0, null]],
        })));
        assert_eq!(scope.channels.len(), 1);
        assert_eq!(scope.extent(), Some((-0.02, 0.)));
        assert!(scope.values[0][2].is_nan());
        assert!(scope.message.contains("watchdog: overloaded") && scope.message.contains("2024-12-03"), "{}", scope.message);
        assert!(!scope.show_level);
    }

    #[test]
    fn the_black_box_goes_into_the_package_only_for_a_runtime_that_keeps_one() {
        let mut panel = crate::runtime::RuntimePanel::default();
        assert_eq!(panel.black_box_file_for_test(), Ok(None));
        panel.scope.configure(Some(&artifact()));
        panel.scope.add("MAIN.SPEED", "REAL");
        panel.scope.black_box = Some(panel.scope.black_box_from_scope());
        // Not for another runtime's package.
        assert_eq!(panel.black_box_file_for_test(), Ok(None));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
        let catalog = plc_catalog::RuntimeCatalog::discover(&root);
        panel.select(catalog.packages.iter().find(|p| p.id == "org.procerion.runtime").unwrap().clone());
        let (name, text) = panel.black_box_file_for_test().unwrap().unwrap();
        assert_eq!(name, "blackbox.json");
        assert_eq!(BlackBoxConfig::parse(&text).unwrap(), panel.scope.black_box.clone().unwrap());
        // A connected runtime without the black box gets none, and the build says why.
        let mut old: plc_runtime_client::Snapshot = serde_json::from_value(json!({
            "version": "procerion-runtime 0.26.0", "state": "RUNNING", "test_server": false,
            "capabilities": {"status": true, "start_stop": true, "deploy": true, "debug": false},
        }))
        .unwrap();
        panel.snapshot = Some(old.clone());
        assert!(panel.black_box_file_for_test().unwrap_err().contains("v0.27.0"));
        old.capabilities.blackbox = true;
        panel.snapshot = Some(old);
        assert!(panel.black_box_file_for_test().unwrap().is_some());
    }

    fn scope_with(count: u64) -> Scope {
        let mut scope = Scope::default();
        scope.configure(Some(&tests_artifact()));
        for (path, kind) in [("MAIN.SPEED", "REAL"), ("MAIN.LEVEL", "INT"), ("MAIN.RUN", "BOOL")] {
            scope.add(path, kind);
        }
        scope.feed_for_test(tests_block(count));
        scope
    }

    fn difference() -> Math {
        Math { a: "MAIN.SPEED".into(), op: MathOp::Sub, b: "MAIN.LEVEL".into(), gain: 2., offset: 1., expr: String::new() }
    }

    #[test]
    fn math_channels_follow_the_samples_and_are_never_recorded() {
        let mut scope = scope_with(100);
        scope.set_math(scope.channels.len(), difference());
        assert_eq!(scope.channels[3].path, "2 · (MAIN.SPEED − MAIN.LEVEL) + 1");
        let expect = |scope: &Scope, row: usize| 2. * (scope.values[0][row] - scope.values[1][row]) + 1.;
        assert_eq!(scope.values[3].len(), 100);
        assert_eq!(scope.values[3][42], expect(&scope, 42));
        // New blocks: the math channel grows with them, the same as working it out again.
        let mut block = tests_block(150);
        block.first = 100;
        block.times_ns.drain(..100);
        for column in &mut block.values {
            column.drain(..100);
        }
        scope.feed_for_test(block);
        assert_eq!(scope.values[3].len(), 150);
        assert_eq!(scope.values[3][120], expect(&scope, 120));
        let grown: Vec<f64> = scope.values[3].iter().copied().collect();
        scope.recompute_math();
        assert_eq!(grown, scope.values[3].iter().copied().collect::<Vec<_>>());
        // A recorded channel added later goes before the math channels, and only those are
        // asked for.
        scope.state = State::Idle;
        scope.channels.remove(2);
        scope.values.remove(2);
        scope.add("MAIN.RUN", "BOOL");
        assert_eq!(scope.channels.iter().map(|c| c.math.is_some()).collect::<Vec<_>>(), [false, false, false, true]);
        assert!(scope.values[2].iter().all(|v| v.is_nan()) && scope.values[3][120] == expect(&scope, 120));
        scope.start_requested = true;
        let artifact = tests_artifact();
        let (_, start) = scope.request(Some(&artifact), Instant::now()).unwrap();
        assert_eq!(start["channels"].as_array().unwrap().len(), 3);
        assert!(scope.black_box_from_scope().channels.iter().all(|c| c.path.starts_with("MAIN.")));
        assert_eq!(scope.black_box_from_scope().channels.len(), 3);
        // Without its source a math channel has no values.
        scope.state = State::Idle;
        scope.remove(1);
        assert!(scope.values[2].iter().all(|v| v.is_nan()));
    }

    fn formula(expr: &str) -> Math {
        Math { a: String::new(), op: MathOp::Expr, b: String::new(), gain: 1., offset: 0., expr: expr.into() }
    }

    /// Studio 0.999.148: math channels with an expression, those with memory too, grow with the
    /// samples the same as worked out again; a comparison is a BOOL lane; saved in the file.
    #[test]
    fn expression_channels_follow_the_samples_with_their_memory() {
        let mut scope = scope_with(100);
        scope.set_math(3, formula("integ(MAIN.SPEED) + der(MAIN.LEVEL) * 0"));
        scope.set_math(4, formula("MAIN.SPEED > 50 and not MAIN.RUN"));
        scope.set_math(5, formula("2 * {integ(MAIN.SPEED) + der(MAIN.LEVEL) * 0}"));
        scope.add_over_time(2, "freq");
        scope.add_over_time(1, "std");
        assert_eq!(scope.channels[7].path, "std(MAIN.LEVEL, 1)");
        assert_eq!(scope.channels.iter().map(|c| c.kind.as_str()).collect::<Vec<_>>(), ["REAL", "INT", "BOOL", "LREAL", "BOOL", "LREAL", "LREAL", "LREAL"]);
        assert_eq!(scope.channels[4].path, "MAIN.SPEED > 50 and not MAIN.RUN");
        // Every 5 ms: the trapezoid sum of the speed so far.
        let speed: Vec<f64> = scope.values[0].iter().copied().collect();
        let sum: f64 = speed.windows(2).take(41).map(|w| (w[0] + w[1]) / 2. * 0.005).sum();
        assert!((scope.values[3][41] - sum).abs() < 1e-9, "{} {sum}", scope.values[3][41]);
        assert!(scope.values[3][0].is_nan() && scope.values[5][41] == 2. * scope.values[3][41], "on another math channel");
        // der() has no value at the first sample, so neither has the sum.
        let row = 10;
        assert_eq!(scope.values[4][row], f64::from(u8::from(speed[row] > 50. && scope.values[2][row] == 0.)));
        let mut block = tests_block(250);
        block.first = 100;
        block.times_ns.drain(..100);
        for column in &mut block.values {
            column.drain(..100);
        }
        scope.feed_for_test(block);
        // Missing values as bits, so they compare.
        let bits = |scope: &Scope| -> Vec<Vec<u64>> { scope.values[3..].iter().map(|c| c.iter().map(|v| v.to_bits()).collect()).collect() };
        let grown = bits(&scope);
        scope.recompute_math();
        assert_eq!(grown, bits(&scope), "the memory goes on from block to block");
        // MAIN.RUN's frequency has a value at every sample (the numbers: scope_expr's tests).
        assert!(scope.values[6].iter().all(|v| v.is_finite()));
        // The window follows the cursors.
        scope.cursors = [Some(0.25), Some(0.75)];
        scope.add_over_time(0, "rms");
        assert_eq!(scope.channels[8].path, "rms(MAIN.SPEED, 0.5)");
        // 0.999.160: the distortion over time takes no window.
        scope.add_over_time(0, "thd");
        assert_eq!(scope.channels[9].path, "thd(MAIN.SPEED)");
        scope.remove(9);
        scope.add_over_time(0, "pst");
        assert_eq!(scope.channels[9].path, "pst(MAIN.SPEED)");
        scope.remove(9);
        // 0.999.151: power and power factor, the speed as voltage and the level as current.
        scope.add_power(0, 1);
        assert_eq!(scope.channels[9].path, "power(MAIN.SPEED, MAIN.LEVEL, 0.5)");
        assert_eq!(scope.channels[10].path, "pf(MAIN.SPEED, MAIN.LEVEL, 0.5)");
        assert!(scope.values[10].iter().filter(|v| v.is_finite()).all(|v| (-1. ..=1.).contains(v)));
        assert!(scope.values[9].iter().any(|v| v.is_finite()));
        scope.remove(10);
        scope.remove(9);
        // A mistake or a removed source gives no values, not a crash.
        scope.set_math(3, formula("MAIN.NOPE + 1"));
        assert!(scope.values[3].iter().all(|v| v.is_nan()));
        // Saved in the file and opened with it.
        let text = serde_json::to_string(&scope.file()).unwrap();
        assert!(text.contains("\"op\":\"expr\""), "{text:.300}");
        let mut opened = Scope::default();
        opened.open_text(&text).unwrap();
        assert_eq!(opened.channels[4].kind, "BOOL");
        assert_eq!(opened.values[4], scope.values[4]);
        // From A op B to an expression: the same values.
        let mut math = difference();
        assert_eq!(expression_from(&math, MathOp::Sub), "2 * (MAIN.SPEED - MAIN.LEVEL) + 1");
        math.expr = expression_from(&math, MathOp::Sub);
        let before: Vec<f64> = { scope.set_math(3, difference()); scope.values[3].iter().copied().collect() };
        math.op = MathOp::Expr;
        scope.set_math(3, math);
        assert_eq!(before, scope.values[3].iter().copied().collect::<Vec<_>>());
        // A long lane name keeps its end.
        assert_eq!(lane_name("MAIN.RUN"), "MAIN.RUN");
        assert_eq!(lane_name("MAIN.SPEED > 60 and not MAIN.RUN"), "…MAIN.RUN");
    }

    /// Studio 0.999.155: power per harmonic in the FFT view, of the chosen voltage and current,
    /// in view or between the cursors, kept while nothing changes.
    #[test]
    fn the_fft_view_gives_power_per_harmonic() {
        let mut scope = scope_with(400);
        assert!(scope.update_harmonics().is_none(), "nothing chosen");
        scope.harmonics_for_test();
        let h = scope.update_harmonics().unwrap().clone();
        assert!((h.fundamental - 10.).abs() < 0.01 && h.periods == 19, "{} {}", h.fundamental, h.periods);
        assert!((h.list[0].phase - 30.).abs() < 0.5 && (h.list[4].u - 11.5).abs() < 0.1 && (h.list[2].i - 3.).abs() < 0.05);
        // Every 5 ms: up to 90 Hz, the ninth.
        assert_eq!(h.list.len(), 9);
        let key = scope.harmonics.as_ref().unwrap().0.clone();
        scope.update_harmonics();
        assert_eq!(scope.harmonics.as_ref().unwrap().0, key, "kept");
        // Between the cursors: fewer periods.
        scope.cursors = [Some(0.2), Some(0.75)];
        assert_eq!(scope.update_harmonics().unwrap().periods, 5);
        // A BOOL or a gap gives none, not a crash.
        scope.values[1][80] = f64::NAN;
        scope.revision += 1;
        assert!(scope.update_harmonics().is_none());
        scope.harmonic_i = None;
        assert!(scope.update_harmonics().is_none());
        // 0.999.156: the table as text for a spreadsheet: a heading, nine harmonics, the sum and
        // the two distortions.
        let text = harmonics_table(&h);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 13);
        assert_eq!(lines[0].split('\t').collect::<Vec<_>>(), ["n", "Hz", "U", "I", "phase", "P", "Q"]);
        let first: Vec<f64> = lines[1].split('\t').map(|v| v.parse().unwrap()).collect();
        assert!(first[0] == 1. && (first[4] - 30.).abs() < 0.5 && (first[5] - h.list[0].p).abs() < 1e-9);
        let thd: f64 = lines[12].strip_prefix("THD I\t").unwrap().parse().unwrap();
        assert!((thd - 0.3).abs() < 1e-3, "{}", lines[12]);
        // The choice goes with the path: a channel not in the recording is none.
        scope.harmonic_i = Some("MAIN.LEVEL".into());
        assert_eq!(scope.harmonic_channels(), Some((0, 1)));
        scope.harmonic_u = Some("MAIN.GONE".into());
        assert!(scope.harmonic_channels().is_none());
        // A BOOL is no choice.
        scope.harmonic_u = Some("MAIN.RUN".into());
        assert!(scope.harmonic_channels().is_none());
    }

    /// Studio 0.999.166: limits per channel: in the scale, the share outside, saved in the file,
    /// and the usual ones with the shortcuts.
    /// Studio 0.999.205: a channel shown in a unit and smoothed, block by block as it comes; the
    /// file keeps the raw values, and switched off the raw values are back.
    #[test]
    fn a_channel_is_shown_scaled_and_smoothed_and_kept_raw() {
        use crate::scope_filter::{Filter, Scale, Smoothing};
        let mut scope = Scope::default();
        scope.add("MAIN.SPEED", "REAL");
        scope.add("MAIN.RUN", "BOOL");
        let scale = Scale { raw_low: 0., raw_high: 200., low: 0., high: 10., unit: "bar".into() };
        scope.channels[0].scale = Some(scale.clone());
        scope.channels[0].smoothing = Some(Smoothing { filter: Filter::Median, seconds: 0.05, show_raw: true });
        // 100 with a spike of one sample every half second.
        let data = |first: u64, count: u64| -> ScopeData {
            let mut block = block(1, first, count, true);
            block["values"][0] = json!((first..first + count).map(|i| if i % 50 == 25 { 1000. } else { 100. }).collect::<Vec<f64>>());
            serde_json::from_value(block).unwrap()
        };
        scope.feed_for_test(data(0, 60));
        scope.feed_for_test(data(60, 140));
        let shown: Vec<f64> = scope.values[0].iter().copied().collect();
        assert_eq!(shown.len(), 200);
        assert!(shown.iter().all(|&v| v == 5.), "the spikes gone, in bar: {shown:?}");
        // One raw step is 0.05 bar: two decimals.
        assert_eq!(scope.channels[0].text(5.), "5.00 bar");
        assert_eq!(scope.values[1][1], 1., "the BOOL as it was");
        // The trigger level is typed in bar and sent raw.
        assert_eq!(scope.raw_level(0, 5.), 100.);
        assert_eq!(scope.raw_level(1, 0.5), 0.5);
        // The file keeps the raw values and opens as shown.
        let text = serde_json::to_string(&scope.file()).unwrap();
        assert!(text.contains("1000.0") && text.contains("\"unit\":\"bar\""), "{text:.300}");
        let mut opened = Scope::default();
        opened.open_text(&text).unwrap();
        assert_eq!(opened.values[0].iter().copied().collect::<Vec<_>>(), shown);
        // Switched off one at a time: scaled spikes, then the raw values.
        scope.channels[0].smoothing = None;
        scope.apply_transform(0);
        assert_eq!((scope.values[0][24], scope.values[0][25]), (5., 50.));
        scope.channels[0].scale = None;
        scope.apply_transform(0);
        assert_eq!(scope.values[0][25], 1000.);
        assert!(scope.channels[0].raw.is_none());
        // A math channel works on what is shown.
        scope.channels[0].scale = Some(scale);
        scope.apply_transform(0);
        scope.set_math(2, Math { a: String::new(), op: MathOp::Expr, b: String::new(), gain: 1., offset: 0., expr: format!("{} * 2", crate::scope_expr::quoted("MAIN.SPEED")) });
        assert_eq!(scope.values[2][24], 10.);
    }

    #[test]
    fn channels_have_limits() {
        let mut scope = scope_with(400);
        scope.fit();
        assert_eq!(scope.outside_share(0), None, "no limits");
        // MAIN.SPEED is a sine from 0 to 100 around 50: over 75 a third of the time.
        scope.channels[0].limits.high = Some(75.);
        let share = scope.outside_share(0).unwrap();
        assert!((share - 33.3).abs() < 2., "{share}");
        scope.channels[0].limits.low = Some(25.);
        let share = scope.outside_share(0).unwrap();
        assert!((share - 66.7).abs() < 3., "{share}");
        scope.channels[0].limits = Limits { low: Some(-1.), high: Some(101.) };
        assert_eq!(scope.outside_share(0), Some(0.));
        // Saved with the recording and opened again.
        let text = serde_json::to_string(&scope.file()).unwrap();
        assert!(text.contains("\"limits\":{\"low\":-1.0,\"high\":101.0}"), "{text:.400}");
        assert!(!text.contains("\"limits\":{}"), "none written without limits");
        let mut opened = Scope::default();
        opened.open_text(&text).unwrap();
        assert_eq!(opened.channels[0].limits, scope.channels[0].limits);
        // The shortcuts bring THD ≤ 8 % and Pst ≤ 1.
        scope.add_over_time(0, "thd");
        assert_eq!(scope.channels.last().unwrap().limits.high, Some(8.));
        scope.add_over_time(0, "pst");
        assert_eq!(scope.channels.last().unwrap().limits.high, Some(1.));
        scope.add_over_time(0, "rms");
        assert!(scope.channels.last().unwrap().limits.is_none());
    }

    /// Studio 0.999.163: the timeline jumps keeping the span; the information panel names the
    /// task, the rate, the samples and what was lost, and the file a recording came from.
    #[test]
    fn the_timeline_and_the_information_panel() {
        assert_eq!(timeline_jump((2., 4.), 10.), (9., 11.));
        let mut scope = scope_with(400);
        let rows = scope.info_rows();
        let get = |rows: &[(&str, String)], name: &str| rows.iter().find(|r| r.0 == name).map(|r| r.1.clone());
        assert_eq!(get(&rows, "State").as_deref(), Some("Recording"));
        assert_eq!(get(&rows, "Samples").as_deref(), Some("400"));
        assert!(get(&rows, "Duration").is_some_and(|d| d.contains("1.99") || d.contains("1995")), "{rows:?}");
        assert!(get(&rows, "Lost").is_some_and(|l| l.starts_with("0 ")));
        // Saved and opened again: the file and when it was saved.
        let text = serde_json::to_string(&scope.file()).unwrap();
        let mut opened = Scope::default();
        opened.open_text(&text).unwrap();
        let rows = opened.info_rows();
        assert_eq!(get(&rows, "State").as_deref(), Some("Stopped"));
        assert!(get(&rows, "Saved").is_some_and(|s| s.ends_with(" UTC") && !s.ends_with("UTC UTC")) && get(&rows, "File").is_some());
        // Every 5 ms: 200 Hz, from the samples.
        assert_eq!(get(&rows, "Sample period").as_deref(), Some("5 ms · 200.0 Hz"), "{rows:?}");
        assert_eq!(get(&rows, "Memory").as_deref(), Some("13 kB"));
        scope.lost = 100;
        assert!(get(&scope.info_rows(), "Lost").is_some_and(|l| l == "100 (20.000 %)"));
    }

    /// Studio 0.999.162: a toolbar group that does not fit what is left of the row starts a
    /// new one, from its width in the frame before.
    #[test]
    fn toolbar_groups_start_a_row_when_they_do_not_fit() {
        let ctx = egui::Context::default();
        let mut widths = [0_f32; 2];
        let mut rects = Vec::new();
        for _ in 0..2 {
            rects.clear();
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::pos2(0., 0.), egui::vec2(300., 200.))), ..Default::default() };
            let _ = procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (n, width) in widths.iter_mut().enumerate() {
                            toolbar_group(ui, width, "Group", n == 0, |ui| {
                                rects.push(ui.add_sized([180., 20.], egui::Button::new("x")).rect);
                            });
                        }
                    });
                });
            });
        }
        assert!(widths[0] >= 180. && rects[1].top() > rects[0].bottom(), "{widths:?} {rects:?}");
    }

    /// Studio 0.999.158: the harmonics as bars, in % of the fundamental, of the phase in the
    /// table; kept in the project.
    #[test]
    fn the_harmonics_can_be_drawn_as_bars() {
        let mut scope = scope_with(400);
        scope.harmonics_for_test();
        let h = scope.update_phases()[0].clone().unwrap();
        let (bars, top) = harmonic_bars(&h);
        assert_eq!(bars.len(), 9);
        assert!(bars[0].1 == 100. && bars[0].2 == 100.);
        // 5 % fifth harmonic in the voltage, 30 % third in the current: the scale over 30 %.
        assert!((bars[4].1 - 5.).abs() < 0.05 && (bars[2].2 - 30.).abs() < 0.5, "{bars:?}");
        assert!((top - 30. * 1.15).abs() < 0.6, "{top}");
        // The phase shown: the one in the table, L1 for the sum.
        scope.three_phase = true;
        scope.harmonic_shown = 2;
        assert_eq!(scope.bar_phase(), 2);
        scope.harmonic_shown = 3;
        assert_eq!(scope.bar_phase(), 0);
        scope.fft_bars = true;
        assert!(scope.view().unwrap().fft_bars);
        // 0.999.159: EN 50160's limits; a seventh of 6 % is over its 5 %.
        assert_eq!((en50160(1), en50160(5), en50160(15), en50160(24), en50160(26)), (None, Some(6.), Some(0.5), Some(0.5), None));
        assert!(over_limits(&bars, false, en50160).is_empty(), "5 % fifth is within 6 %");
        assert_eq!(over_limits(&[(1, 100., 100.), (5, 5.9, 0.), (7, 6., 50.), (9, 1.4, 0.)], false, en50160), vec![7]);
        // A project from 0.999.159 keeps EN 50160.
        let mut old = Scope::default();
        old.set_view(Some(ScopeView { fft_limits: true, ..Default::default() }));
        assert_eq!(old.voltage_limits, VoltageLimits::En50160);
        // 0.999.164: IEC 61000-2-2 and IEC 61000-3-2, kept in the project.
        let near = |got: Option<f64>, want: f64| assert!(got.is_some_and(|g| (g - want).abs() < 1e-3), "{got:?} {want}");
        near(iec61000_2_2(5), 6.);
        near(iec61000_2_2(17), 2.);
        near(iec61000_2_2(25), 2.27 * 17. / 25. - 0.27);
        near(iec61000_2_2(15), 0.4);
        near(iec61000_2_2(27), 0.2);
        near(iec61000_2_2(20), 0.375);
        assert_eq!((iec61000_2_2(1), iec61000_2_2(51)), (None, None));
        near(class_a_amps(3), 2.30);
        near(class_a_amps(21), 0.15 * 15. / 21.);
        near(class_a_amps(10), 0.184);
        near(CurrentLimits::B.amps(3, 10., 0., 1.), 3.45);
        // Class C: 30 · λ % of the fundamental for the third; class D: 3.4 mA a watt.
        near(CurrentLimits::C.share(3, 0.5, 100., 0.9), 27.);
        near(CurrentLimits::D.amps(3, 0.5, 100., 0.9), 0.34);
        near(CurrentLimits::D.amps(3, 5., 1000., 0.9), 2.30);
        assert_eq!(CurrentLimits::D.amps(3, 1., 0., 1.), None);
        // 10 A of fundamental with 3 A third (30 %): over class A's 2.30 A (23 %).
        assert_eq!(over_limits(&bars, true, |o| CurrentLimits::A.share(o, 10., 2000., 0.87).filter(|_| o > 1)), vec![3]);
        scope.voltage_limits = VoltageLimits::Iec61000_2_2;
        scope.current_limits = CurrentLimits::D;
        let view = scope.view().unwrap();
        assert_eq!((view.voltage_limits.as_deref(), view.current_limits.as_deref(), view.fft_limits), (Some("iec61000-2-2"), Some("d"), false));
        let mut other = Scope::default();
        other.set_view(Some(view));
        assert_eq!((other.voltage_limits, other.current_limits), (VoltageLimits::Iec61000_2_2, CurrentLimits::D));
        // Only the fundamental: at least 1 %.
        let mut pure = h.clone();
        for x in pure.list.iter_mut().skip(1) {
            (x.u, x.i) = (0., 0.);
        }
        assert_eq!(harmonic_bars(&pure).1, 1.);
    }

    /// Studio 0.999.157: three phases, each with its totals, the sums and the unbalance, kept in
    /// the project.
    #[test]
    fn three_phases_give_their_power_and_the_sums() {
        let mut scope = scope_with(400);
        scope.three_phase_for_test();
        let phases: Vec<crate::scope_math::Harmonics> = scope.update_phases().iter().map(|h| h.clone().unwrap()).collect();
        assert_eq!(phases.len(), 3);
        let totals: Vec<crate::scope_math::Totals> = phases.iter().map(|h| h.totals()).collect();
        let near = |got: f64, want: f64, tolerance: f64| assert!((got - want).abs() < tolerance, "{got} {want}");
        near(totals[0].p, 2300. * 30_f64.to_radians().cos(), 3.);
        near(totals[1].q, 920., 3.);
        near(totals[2].p, 2760., 3.);
        near(totals[2].q, 0., 3.);
        near(totals.iter().map(|t| t.s).sum(), 6900., 8.);
        near(crate::scope_math::unbalance(&totals.iter().map(|t| t.i).collect::<Vec<_>>()), 0.2, 2e-3);
        // Each phase finds its own 10 Hz, 120° on.
        assert!(phases.iter().all(|h| (h.fundamental - 10.).abs() < 0.01));
        // The sums per harmonic and the table for a spreadsheet.
        let sums = phase_sums(&phases);
        near(sums[0].1, totals.iter().map(|t| t.p).sum(), 1e-6);
        let text = phases_table(&phases);
        assert!(text.starts_with("phase\tU\tI\tP\tQ\tS\tPF\nL1\t") && text.contains("\nsum\t") && text.contains("\nL3\nn\tHz"), "{text:.400}");
        // One phase missing: no sums.
        scope.harmonic_more[1].1 = None;
        assert!(scope.phase_channels(2).is_none() && scope.update_phases()[2].is_none());
        // Kept in the project.
        let view = scope.view().unwrap();
        assert!(view.three_phase && view.harmonic_u2.is_some() && view.harmonic_i3.is_none());
        let mut other = Scope::default();
        other.set_view(Some(view));
        assert!(other.three_phase && other.harmonic_more[0].1 == scope.harmonic_more[0].1);
        // Single phase again: only L1.
        scope.three_phase = false;
        assert_eq!(scope.update_phases().len(), 1);
    }

    /// Studio 0.999.150: the spectrogram of the samples in view, of the chosen analog channel,
    /// kept while nothing changes.
    #[test]
    fn the_spectrogram_shows_one_channel_over_time() {
        let ctx = egui::Context::default();
        let mut scope = scope_with(2000);
        scope.spectrogram_for_test();
        assert_eq!(scope.spectrogram_source(), Some(0));
        scope.update_spectrogram(&ctx, 400, 200);
        let view = scope.spectrogram.as_ref().unwrap();
        let data = view.data.as_ref().unwrap();
        assert!(view.texture.is_some() && data.columns.len() <= 400 && data.size == 128);
        // Every 5 ms: the first spectrum's middle after 64 samples.
        assert!((view.start - 64. * 0.005).abs() < 1e-9 && (view.step - data.hop as f64 * 0.005).abs() < 1e-9);
        // The sweep climbs; the steady 60 Hz stays.
        let peak = |c: &Vec<f64>| crate::scope_math::peak(c).unwrap().0 as f64 * data.df;
        assert!(peak(&data.columns[0]) < 15. && peak(data.columns.last().unwrap()) > 65., "{} {}", peak(&data.columns[0]), peak(data.columns.last().unwrap()));
        let bin60 = (60. / data.df).round() as usize;
        assert!(data.columns.iter().all(|c| c[bin60] > 1.), "the steady tone in every column");
        // Kept while nothing changes; another channel is worked out again; a BOOL is no choice.
        let key = view.key;
        scope.update_spectrogram(&ctx, 400, 200);
        assert_eq!(scope.spectrogram.as_ref().unwrap().key, key);
        scope.spectrogram_channel = 1;
        scope.update_spectrogram(&ctx, 400, 200);
        assert_eq!(scope.spectrogram.as_ref().unwrap().key.channel, 1);
        scope.spectrogram_channel = 0;
        scope.spectrogram_channel = 2;
        assert_eq!(scope.spectrogram_source(), Some(0), "not the BOOL");
        // Too few samples in view: nothing to draw.
        // 0.999.153: a band of frequencies and a logarithmic axis.
        // Every 5 ms, 128 samples: 1.5625 Hz per bin up to 100 Hz.
        let (df, nyquist) = (100. / 64., 100.);
        let full = scope.spectrogram_axis(df, nyquist);
        assert_eq!(full, FreqAxis { low: 0., high: 100., log: false }, "every 5 ms: up to 100 Hz");
        // Zooming in around 60 Hz keeps it in place.
        scope.zoom_frequencies(full, 0.6, 0.5, df, nyquist);
        let zoomed = scope.spectrogram_axis(df, nyquist);
        assert!((zoomed.low - 30.).abs() < 1e-9 && (zoomed.high - 80.).abs() < 1e-9, "{zoomed:?}");
        assert!((zoomed.unit(60.) - 0.6).abs() < 1e-9);
        // Moving stops at the top; zooming out to all of it is no band.
        scope.pan_frequencies(zoomed, 5., df, nyquist);
        let top = scope.spectrogram_axis(df, nyquist);
        assert!((top.high - 100.).abs() < 1e-9 && (top.low - 50.).abs() < 1e-9, "{top:?}");
        scope.zoom_frequencies(top, 0.5, 10., df, nyquist);
        assert_eq!(scope.spectrogram_band, None);
        // Not narrower than two bins.
        scope.zoom_frequencies(full, 0.5, 1e-6, df, nyquist);
        assert_eq!(scope.spectrogram_band, None);
        // Logarithmic: from the first bin, decades marked; a band is drawn in its picture.
        scope.spectrogram_log = true;
        let log = scope.spectrogram_axis(df, nyquist);
        assert!(log.log && (log.low - df).abs() < 1e-9 && (log.frequency(log.unit(20.)) - 20.).abs() < 1e-9);
        assert!((log.unit((df * 100.).sqrt()) - 0.5).abs() < 1e-9, "the middle of a log axis");
        let marks = log.ticks(5);
        assert!(marks.contains(&2.) && marks.contains(&10.) && marks.contains(&50.) && !marks.contains(&200.), "{marks:?}");
        scope.spectrogram_band = Some((40., 80.));
        scope.update_spectrogram(&ctx, 400, 200);
        let view = scope.spectrogram.as_ref().unwrap();
        assert!(view.key.log && view.axis.low == 40. && view.axis.high == 80.);
        assert!(view.texture.as_ref().is_some_and(|t| t.resolution() == [view.data.as_ref().unwrap().columns.len(), 200]), "one pixel row per row on screen");
        scope.spectrogram_band = None;
        scope.spectrogram_log = false;
        // 0.999.154: between the cursors only, from A to B.
        scope.cursors = [Some(7.), Some(3.)];
        scope.update_spectrogram(&ctx, 100, 200);
        let view = scope.spectrogram.as_ref().unwrap();
        let data = view.data.as_ref().unwrap();
        assert_eq!(view.key.rows, (scope.analysis_range().start, scope.analysis_range().end));
        assert!((view.start - (3. + 64. * 0.005)).abs() < 0.006, "{}", view.start);
        let end = view.start + view.step * (data.columns.len() as f64 - 1.) + 64. * 0.005;
        assert!(end <= 7.006 && end > 6.5 && data.columns.len() <= 100, "{end}");
        // The sweep at 3 to 7 s of 10 s: 5 + 75 · 0.3 = 27.5 Hz to 57.5 Hz.
        // The loudest away from the steady 60 Hz.
        let first = data.columns[0].iter().enumerate().filter(|(i, _)| (*i as f64 * data.df - 60.).abs() > 6.).max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0 as f64 * data.df;
        assert!((first - 28.).abs() < 5., "{first}");
        scope.cursors = [None, None];
        scope.view = (0., 0.1);
        scope.update_spectrogram(&ctx, 400, 200);
        assert!(scope.spectrogram.as_ref().unwrap().data.is_none());
        // The colours run from dark to light.
        assert_eq!(heat(0.), Color32::from_rgb(0, 0, 4));
        assert_eq!(heat(1.), Color32::from_rgb(252, 253, 191));
        assert_eq!(heat(f64::NAN), heat(-1.));
    }

    #[test]
    fn a_triggered_window_brings_its_events_and_math() {
        let mut scope = Scope::default();
        scope.configure(Some(&artifact()));
        scope.add("MAIN.SPEED", "REAL");
        scope.add("MAIN.RUN", "BOOL");
        scope.set_math(2, Math { a: "MAIN.SPEED".into(), op: MathOp::Scale, b: String::new(), gain: 10., offset: 0., expr: String::new() });
        scope.triggered = true;
        scope.state = State::Recording { id: 1, after: 0, task: "Fast".into(), period_ns: 10_000_000 };
        let mut data = serde_json::from_value::<ScopeData>(block(1, 0, 4, true)).unwrap();
        data.trigger_ns = Some(1_010_000_000);
        data.events = vec![ScopeEvent { sample: 2, time_ns: 1_020_000_000, kind: "force".into(), text: "MAIN.RUN := TRUE".into() }];
        scope.append(data);
        assert_eq!(scope.values[2].iter().copied().collect::<Vec<_>>(), [0., 5., 10., 15.]);
        assert_eq!(scope.events.len(), 1);
        assert_eq!(scope.seconds(scope.events[0].time_ns), 0.01);
    }

    /// Studio 0.999.141: notes of one's own at a sample, in time order among the runtime's
    /// events, changed, removed, and saved with the recording.
    #[test]
    fn own_notes_sit_at_a_sample_and_are_saved_with_the_recording() {
        let mut scope = scope_with(200);
        scope.events = vec![ScopeEvent { sample: 100, time_ns: 500_000_000, kind: "write".into(), text: "MAIN.LEVEL := 3".into() }];
        // At the sample nearest the click: 0.3 s is sample 60 (every 5 ms).
        scope.new_note(0.3012);
        let edit = scope.note_editor.clone().unwrap();
        assert_eq!((edit.index, edit.time_ns), (None, 300_000_000));
        assert!(!scope.set_note(None, edit.time_ns, "   "), "an empty note is none");
        assert!(scope.set_note(None, edit.time_ns, "Valve\nopened by hand"));
        assert!(scope.set_note(None, 700_000_000, &"x".repeat(300)));
        let kinds: Vec<(&str, u64)> = scope.events.iter().map(|e| (e.kind.as_str(), e.time_ns)).collect();
        assert_eq!(kinds, [("note", 300_000_000), ("write", 500_000_000), ("note", 700_000_000)], "in time order");
        assert_eq!(scope.events[0].text, "Valve opened by hand", "one line");
        assert_eq!(scope.events[2].text.chars().count(), 200);
        assert!(!scope.set_note(None, 1, "between samples"), "only at a sample");
        // Changed and removed; a runtime event is never touched.
        scope.set_note(Some(0), 0, "Valve opened");
        assert_eq!(scope.events[0].text, "Valve opened");
        scope.set_note(Some(1), 0, "");
        assert_eq!(scope.events.len(), 3, "the write stays");
        scope.set_note(Some(2), 0, "");
        assert_eq!(scope.events.len(), 2);
        // Saved and opened with the recording.
        let text = serde_json::to_string(&scope.file()).unwrap();
        let mut opened = Scope::default();
        opened.open_text(&text).unwrap();
        assert_eq!(opened.events.iter().filter(|e| e.kind == EVENT_NOTE).map(|e| e.text.as_str()).collect::<Vec<_>>(), ["Valve opened"]);
        assert_eq!(event_mark("note").0, "N");
        assert_eq!(event_name("note"), "Note");
    }

    /// Studio 0.999.142: a new note on samples from the PLC's scope recording goes there too,
    /// at the same sample; a change, a removal or a note on a file stays in Studio.
    #[test]
    fn a_new_note_reaches_the_plc_at_its_sample() {
        let artifact = artifact();
        let mut scope = Scope::default();
        scope.configure(Some(&artifact));
        scope.add("MAIN.SPEED", "REAL");
        scope.start_requested = true;
        let now = Instant::now();
        scope.request(Some(&artifact), now).unwrap();
        scope.receive(SCOPE_START_METHOD, Ok(json!({"recording": 7, "task": "Fast", "period_ns": 10_000_000, "every": 1, "samples": 1000})));
        scope.receive(SCOPE_READ_METHOD, Ok(json!({"recording": 7, "first": 0, "times_ns": [10, 20, 30], "values": [[1.0, 2.0, 3.0]], "next": 3, "lost": 0, "running": true})));
        // A runtime before v0.31.0: the note stays in Studio.
        assert!(scope.set_note(None, 20, "first"));
        assert!(scope.queued.is_empty());
        scope.notes_supported = true;
        assert!(scope.set_note(None, 30, "valve opened"));
        let (method, params) = scope.queued.pop_back().unwrap();
        assert_eq!(method, SCOPE_NOTE_METHOD);
        assert_eq!(params, json!({"kind": "note", "text": "valve opened", "recording": 7, "time_ns": 30}));
        assert!(serde_json::from_value::<plc_runtime_client::scope::ScopeNote>(params).is_ok_and(|n| plc_runtime_client::scope::validate_note(&n).is_ok()));
        // Changed or removed: only here.
        scope.set_note(Some(1), 0, "valve opened by hand");
        scope.set_note(Some(0), 0, "");
        assert!(scope.queued.is_empty());
        // The answer: a failure says so, the recording goes on.
        scope.receive(SCOPE_NOTE_METHOD, Ok(json!(null)));
        assert!(scope.recording() && scope.message.is_empty());
        scope.receive(SCOPE_NOTE_METHOD, Err("That scope recording is gone".into()));
        assert!(scope.recording() && scope.message.contains("That scope recording is gone"), "{}", scope.message);
        // Samples from a file are from no recording on the PLC.
        scope.receive(SCOPE_STOP_METHOD, Ok(json!(null)));
        scope.state = State::Stopped;
        let text = serde_json::to_string(&scope.file()).unwrap();
        scope.open_text(&text).unwrap();
        scope.set_note(None, 10, "on the file");
        assert!(scope.queued.is_empty());
    }

    /// Studio 0.999.143: the events as a list in time order, searched, and a click or previous
    /// and next shows one in the middle of the plot with the span kept.
    #[test]
    fn the_events_list_jumps_to_an_event() {
        let mut scope = scope_with(400);
        let event = |sample: u64, kind: &str, text: &str| ScopeEvent { sample, time_ns: sample * 5_000_000, kind: kind.into(), text: text.into() };
        scope.events = vec![event(300, "write", "MAIN.LEVEL := 3"), event(60, "force", "MAIN.RUN := TRUE"), event(150, "note", "Valve opened by hand"), event(200, "alarm", "raised: Tank high")];
        assert_eq!(scope.listed_events(), [1, 2, 3, 0], "in time order");
        scope.event_filter = "VALVE".into();
        assert_eq!(scope.listed_events(), [2], "the text, any case");
        scope.event_filter = "alarm".into();
        assert_eq!(scope.listed_events(), [3], "the kind");
        scope.event_filter.clear();
        // A click: the event in the middle, the span kept, following stopped, marked.
        scope.follow = false;
        scope.view = (0., 0.4);
        scope.jump_to_event(3);
        assert!((scope.view.0 - 0.8).abs() < 1e-9 && (scope.view.1 - 1.2).abs() < 1e-9, "{:?}", scope.view);
        assert_eq!(scope.selected_event, Some((1_000_000_000, "alarm".to_owned())));
        // Previous and next from the middle.
        assert_eq!(scope.neighbour_event(true), Some(0));
        assert_eq!(scope.neighbour_event(false), Some(2));
        scope.jump_to_event(1);
        assert_eq!(scope.neighbour_event(false), None, "none before the first");
        scope.mode = ViewMode::Fft;
        scope.follow = true;
        scope.jump_to_event(0);
        assert!(!scope.follow && scope.mode == ViewMode::Time, "a jump shows the time view");
        // Searched: previous and next skip what does not match.
        scope.event_filter = "MAIN".into();
        scope.jump_to_event(1);
        assert_eq!(scope.neighbour_event(true), Some(0), "the note and the alarm are passed over");
        // Kinds (0.999.145): counted in the order of their marks, and left out of the list and of
        // previous and next.
        scope.event_filter.clear();
        assert_eq!(scope.event_kinds(), [("write".to_owned(), 1), ("force".to_owned(), 1), ("alarm".to_owned(), 1), ("note".to_owned(), 1)]);
        scope.hidden_kinds.insert("force".into());
        scope.hidden_kinds.insert("note".into());
        assert_eq!(scope.listed_events(), [3, 0]);
        scope.jump_to_event(3);
        assert_eq!(scope.neighbour_event(false), None, "the note and the force are left out");
        assert_eq!(scope.neighbour_event(true), Some(0));
        assert_eq!(scope.event_kinds().len(), 4, "a hidden kind can still be shown again");
        // The plot leaves them out too (0.999.146), and shows none with «Show events» off.
        let shown: Vec<usize> = scope.shown_events().map(|(i, _)| i).collect();
        assert_eq!(shown, [0, 3]);
        scope.show_events = false;
        assert_eq!(scope.shown_events().count(), 0);
        scope.show_events = true;
        // Jumping to a kind left out shows it again.
        scope.jump_to_event(1);
        assert!(!scope.hidden_kinds.contains("force"));
        // Kept in the project (0.999.147): only what differs from the default.
        assert_eq!(scope.view(), Some(ScopeView { hidden_kinds: ["note".to_owned()].into(), ..Default::default() }));
        scope.hidden_kinds.clear();
        assert_eq!(scope.view(), None);
        scope.show_events = false;
        let kept = scope.view();
        let mut other = Scope::default();
        other.set_view(kept.clone());
        assert!(!other.show_events && other.hidden_kinds.is_empty());
        other.set_view(None);
        assert!(other.show_events);
        assert_eq!(toml::to_string(&ScopeView::default()).unwrap(), "", "nothing written for the default");
        assert_eq!(toml::from_str::<ScopeView>("hidden_kinds = [\"write\"]").unwrap().hidden_kinds.len(), 1);
        // 0.999.156: the spectrogram's axis and band, and the voltage and current, too.
        let scope = Scope {
            spectrogram_log: true,
            spectrogram_band: Some((20., 80.)),
            harmonic_u: Some("MAIN.U".into()),
            harmonic_i: Some("MAIN.I".into()),
            ..Default::default()
        };
        let text = toml::to_string(&scope.view().unwrap()).unwrap();
        assert!(text.contains("spectrogram_log = true") && text.contains("harmonic_u = \"MAIN.U\"") && !text.contains("hidden_kinds"), "{text}");
        let mut other = Scope::default();
        other.set_view(Some(toml::from_str(&text).unwrap()));
        assert!(other.spectrogram_log && other.spectrogram_band == Some((20., 80.)) && other.harmonic_i.as_deref() == Some("MAIN.I"));
        other.set_view(Some(ScopeView { spectrogram_band: Some((80., 20.)), ..Default::default() }));
        assert_eq!(other.spectrogram_band, None, "a band upside down is none");
    }

    #[test]
    fn a_recording_is_saved_and_opened_with_its_math_and_events() {
        let mut scope = scope_with(200);
        scope.set_math(scope.channels.len(), difference());
        scope.events = vec![ScopeEvent { sample: 7, time_ns: 35_000_000, kind: "write".into(), text: "MAIN.LEVEL := 3".into() }];
        scope.source = ("Fast".into(), 5_000_000);
        let text = serde_json::to_string(&scope.file()).unwrap();
        assert!(text.contains("\"math\"") && text.contains("\"origin_ns\""), "{}", &text[..200]);
        let mut opened = Scope::default();
        opened.open_text(&text).unwrap();
        assert_eq!(opened.channels.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), scope.channels.iter().map(|c| c.path.as_str()).collect::<Vec<_>>());
        assert_eq!(opened.times, scope.times);
        for (a, b) in opened.values.iter().zip(&scope.values) {
            assert_eq!(a, b);
        }
        assert_eq!((opened.events.len(), opened.source.0.as_str(), opened.state.clone()), (1, "Fast", State::Stopped));
        // A black box recording copied from the PLC opens too, with t = 0 at its moment.
        let saved = json!({"format": 1, "id": "bb-1-request-3", "saved_ms": 1, "reason": "request", "program": "abc", "task": "Fast",
            "period_ns": 10000000, "channels": [{"path": "MAIN.COUNT", "type": "DINT"}], "trigger_ns": 20, "times_ns": [10, 20, 30], "values": [[1.0, null, 3.0]]});
        opened.open_text(&saved.to_string()).unwrap();
        assert_eq!(opened.seconds(opened.times[0]), -1e-8);
        assert!(opened.values[0][1].is_nan());
        assert_eq!(opened.channels.last().unwrap().path, "2 · (MAIN.SPEED − MAIN.LEVEL) + 1", "math channels stay");
        assert!(opened.open_text("{\"format\": 2, \"origin_ns\": 0, \"application\": \"x\", \"saved_ms\": 0, \"channels\": [], \"times_ns\": [], \"values\": []}").is_err());
    }

    #[test]
    fn a_reference_is_compared_by_name_and_can_be_moved() {
        let mut scope = scope_with(200);
        scope.take_reference("before".into());
        let reference = scope.reference.as_mut().unwrap();
        assert_eq!(reference.value_at("MAIN.LEVEL", 0.5), Some(80.), "sample 100 of the ramp");
        reference.shift = 0.1;
        assert_eq!(reference.value_at("MAIN.LEVEL", 0.5), Some(60.));
        assert_eq!(reference.value_at("MAIN.OTHER", 0.5), None);
    }

    /// Studio 0.999.140: between the cursors each channel has its mean, RMS and frequency.
    #[test]
    fn the_cursors_give_rms_and_frequency_between_them() {
        let mut scope = scope_with(4000);
        scope.update_stats();
        // Without both cursors: what is in view (the whole recording here, it follows).
        assert!(scope.stats.is_some());
        scope.cursors = [Some(2.9), Some(0.9)];
        scope.update_stats();
        let (key, stats) = scope.stats.clone().unwrap();
        assert_eq!((key.1, key.2), (180, 581), "B before A is the same stretch");
        // SPEED: a 1 Hz sine of amplitude 50 on 50.
        let speed = stats[0].clone().unwrap();
        assert!((speed.mean - 50.).abs() < 0.5 && (speed.ac_rms - 50. / 2_f64.sqrt()).abs() < 0.5, "{speed:?}");
        assert!((speed.frequency.unwrap() - 1.).abs() < 0.01, "{speed:?}");
        // LEVEL: a sawtooth of 120 samples (0.6 s) from -20 to 99.
        let level = stats[1].clone().unwrap();
        assert_eq!((level.min, level.max), (-20., 99.));
        assert!((level.frequency.unwrap() - 1. / 0.6).abs() < 0.01, "{level:?}");
        // RUN: a BOOL that changes every 250 ms, high half the time.
        let run = stats[2].clone().unwrap();
        assert!((run.high.unwrap() - 0.5).abs() < 0.01 && (run.frequency.unwrap() - 2.).abs() < 0.01, "{run:?}");
        // Kept while nothing changes; worked out again for a math channel.
        scope.update_stats();
        assert_eq!(scope.stats.as_ref().unwrap().0, key);
        scope.set_math(scope.channels.len(), difference());
        scope.update_stats();
        assert_eq!(scope.stats.as_ref().unwrap().1.len(), 4);
        assert_eq!(stat_text("TIME", 2_500_000.), "2.500 ms");
        assert_eq!(stat_text("REAL", f64::NAN), "—");
    }

    #[test]
    fn the_spectrum_finds_the_sine_and_xy_uses_the_cursors() {
        let mut scope = scope_with(4000);
        scope.mode = ViewMode::Fft;
        scope.follow = false;
        scope.fit();
        scope.update_spectra();
        let spectra = scope.spectra.as_ref().unwrap();
        assert_eq!(spectra.samples, 2048);
        let (_, amplitudes) = spectra.channels.iter().find(|(c, _)| *c == 0).unwrap();
        let (bin, amplitude) = crate::scope_math::peak(amplitudes).unwrap();
        assert!((bin as f64 * spectra.df - 1.).abs() <= spectra.df, "the 1 Hz sine");
        assert!((amplitude - 50.).abs() < 10., "{amplitude}");
        assert!(!spectra.channels.iter().any(|(c, _)| *c == 2), "not the BOOL");
        // Kept while nothing changes; between the cursors when both are placed.
        let key = spectra.key.clone();
        scope.update_spectra();
        assert_eq!(scope.spectra.as_ref().unwrap().key, key);
        scope.cursors = [Some(1.), Some(2.)];
        assert_eq!(scope.analysis_range(), 200..401);
    }

    #[test]
    fn ticks_are_round_and_times_read_well() {
        assert_eq!(ticks(0., 10., 5), [0., 2., 4., 6., 8., 10.]);
        assert_eq!(ticks(-0.3, 0.3, 3), [-0.2, 0., 0.2]);
        assert_eq!(time_text(0.25, 1.), "250 ms");
        assert_eq!(time_text(3.25, 10.), "3.2 s");
        assert_eq!(time_ticks(0., 7200., 5), [0., 1800., 3600., 5400., 7200.]);
        assert_eq!(time_ticks(-0.3, 0.3, 3), ticks(-0.3, 0.3, 3));
        assert_eq!([axis_time(3900., 7200.), axis_time(-90., 300.), axis_time(90000., 200000.), axis_time(5., 10.)], ["1:05:00", "-1:30", "1 d 1:00", "5.0 s"]);
        assert_eq!(value_text("BOOL", 1.), "TRUE");
        assert_eq!(value_text("TIME", 1_500_000.), "1.5 ms");
    }

    #[test]
    fn the_scope_draws_lanes_cursors_and_a_million_samples() {
        let mut scope = Scope::default();
        scope.configure(Some(&artifact()));
        scope.add("MAIN.SPEED", "REAL");
        scope.add("MAIN.RUN", "BOOL");
        let count = 200_000u64;
        scope.feed_for_test(serde_json::from_value(block(1, 0, count, true)).unwrap());
        scope.cursors = [Some(0.5), Some(1.0)];
        let ctx = egui::Context::default();
        let started = Instant::now();
        let mut texts = String::new();
        for _ in 0..4 {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1400., 800.))), ..Default::default() };
            let output = procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["Fast".into()], true, false));
            });
            texts.clear();
            fn collect(shape: &egui::Shape, out: &mut String) {
                match shape {
                    egui::Shape::Text(t) => {
                        out.push_str(&t.galley.job.text);
                        out.push('\n');
                    }
                    egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
                    _ => {}
                }
            }
            output.shapes.iter().for_each(|s| collect(&s.shape, &mut texts));
        }
        assert!(started.elapsed() < Duration::from_secs(5), "drawing 200 000 samples took {:?}", started.elapsed());
        for expected in ["MAIN.SPEED", "MAIN.RUN", "Δt 500 ms · 1/Δt 2.000 Hz", "A", "B"] {
            assert!(texts.contains(expected), "missing {expected:?} in:\n{texts}");
        }
    }
}
