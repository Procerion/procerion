// SPDX-License-Identifier: MIT OR Apache-2.0
//! Scope analyses (Studio 0.999.357): a tool of a package with `scope = "analysis"`
//! (`[[tools]]` in package.toml) works out something from the samples of the scope, and Studio
//! draws it. The tool has no window: Studio starts it, writes one JSON object per line to its
//! stdin ([`Request`]) and reads one per line from its stdout ([`Answer`]).
//!
//! - [`Request::Describe`]: what the analysis takes (inputs and settings) and gives (panels),
//!   and the views it suggests.
//! - [`Request::Analyse`]: the samples of the chosen channels; the answer has the panels'
//!   contents. A panel is data (a phasor diagram, a table, bars, lines, values or a text), so it
//!   follows Studio's theme and the user can place it anywhere in a view.
//!
//! Studio sends one request at a time and the newest samples when the answer has come, so a
//! slow analysis only updates more rarely. The tool ends when its stdin closes.
//! [`serve`] is the whole program around an [`Analysis`].

use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use std::io::{BufRead, Write};

/// 2 (Studio 0.999.359): the plane, a second axis and values on lines, buttons beside values, and
/// every new sample once ([`Fresh`]). 3 (Studio 0.999.361): the chart, and bands and flags on
/// lines. Studio still takes analyses of format 1 and 2; one that uses nothing new may keep the
/// lower number, so an older Studio takes it too.
pub const FORMAT: u32 = 3;
/// The most samples of each channel in a request.
pub const MAX_SAMPLES: u32 = 100_000;
/// The longest line either way.
pub const MAX_LINE_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_INPUTS: usize = 32;
pub const MAX_PANELS: usize = 64;
/// The most vectors, rows, bars or values in a panel, and points in a line.
pub const MAX_ITEMS: usize = 1000;
pub const MAX_POINTS: usize = 20_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    Describe(Describe),
    Analyse(Analyse),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Describe {
    pub format: u32,
    /// The language of the names and texts, for example `nb`; English when it has no other.
    pub language: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Analyse {
    /// Given back in the answer.
    pub id: u64,
    pub language: String,
    /// The settings by id, those the user has not changed with their standard value.
    #[serde(default)]
    pub settings: BTreeMap<String, String>,
    /// The time of cursor A in seconds, when it is placed: the moment to look at. Otherwise the
    /// newest samples.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_s: Option<f64>,
    /// Each sample's time in seconds, rising.
    pub times_s: Vec<f64>,
    /// The channels by input id; an input without a channel is not here.
    pub inputs: BTreeMap<String, Samples>,
    /// When the description asks for it: what has been recorded since the last request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fresh: Option<Fresh>,
    /// The [`Action`] the user pressed since the last request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
}

/// The samples of a recording in order and each only once, whatever is in view: for what is
/// counted up, such as energy. A long recording comes in several requests. Samples the scope no
/// longer had show as a jump in the times.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fresh {
    /// Another recording, or other channels: count from the start.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub restart: bool,
    pub times_s: Vec<f64>,
    pub inputs: BTreeMap<String, Samples>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Samples {
    /// The channel's name in the scope.
    pub name: String,
    /// The variable's IEC type, such as `REAL`; empty from a Studio before format 3. A `TIME`
    /// comes in nanoseconds.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// A value per time; NaN (`null` on the line) where there is none.
    #[serde(deserialize_with = "numbers")]
    pub values: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Description(Description),
    Report(Report),
    Error {
        #[serde(default)]
        id: u64,
        text: String,
    },
}

/// What an analysis takes and gives, in the language asked for.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Description {
    pub format: u32,
    /// The most samples it wants of each channel (0: [`MAX_SAMPLES`]).
    #[serde(default)]
    pub max_samples: u32,
    /// It wants every sample once, in [`Analyse::fresh`].
    #[serde(default)]
    pub fresh: bool,
    /// The field of work its views belong to in the menu, such as power systems (Studio
    /// 0.999.361); an older Studio ignores it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<Field>,
    pub inputs: Vec<Input>,
    #[serde(default)]
    pub settings: Vec<Setting>,
    pub panels: Vec<PanelInfo>,
    /// Ready-made views, offered when the user adds one.
    #[serde(default)]
    pub views: Vec<View>,
}

/// A field of work: the views of every package with the same id stand together.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Input {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub hint: String,
    /// Nothing is worked out before this input has a channel.
    #[serde(default)]
    pub required: bool,
    /// Usual names of the variable, in lower case with letters and digits only (`ul1`): Studio
    /// proposes the channel whose name, or its end after a `_` or `.`, is one of them.
    #[serde(default)]
    pub usual_names: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Setting {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub hint: String,
    pub standard: String,
    /// The values to choose from; none: a number.
    #[serde(default)]
    pub choices: Vec<Choice>,
    /// The range of a number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<(f64, f64)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub value: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelInfo {
    pub id: String,
    pub name: String,
}

/// A view an analysis suggests.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub id: String,
    pub name: String,
    /// The icon before the name in the menu, one of [`ICONS`]; another gives a plain one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// What it shows, in a sentence.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hint: String,
    /// How many seconds the scope shows in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    pub layout: Layout,
}

/// The icons Studio draws for [`View::icon`].
pub const ICONS: [&str; 16] = [
    "trend", "bars", "xy", "phasors", "energy", "plane", "step", "gauge", "thermometer", "fan", "airflow", "drop", "snowflake", "curve", "gear", "events",
];

/// Where the panels stand: a group of tabs (`panels`), or two parts beside or under each other.
/// A panel is the analysis' own id, or one of the scope's: `scope.time`, `scope.xy`, `scope.fft`,
/// `scope.spectrogram`, `scope.channels` and `scope.events`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub panels: Vec<String>,
    /// Which of `panels` is in front.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub front: u32,
    /// The first part's share of a split.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<f64>,
    /// The parts stand under each other instead of beside.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stacked: bool,
    /// None, or two.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Layout>,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

impl Layout {
    pub fn tabs<S: Into<String>>(panels: impl IntoIterator<Item = S>) -> Self {
        Self { panels: panels.into_iter().map(Into::into).collect(), ..Default::default() }
    }
    /// `first` with `share` of the width, `second` to its right.
    pub fn beside(share: f64, first: Layout, second: Layout) -> Self {
        Self { share: Some(share), parts: vec![first, second], ..Default::default() }
    }
    /// `first` with `share` of the height, `second` under it.
    pub fn stacked(share: f64, first: Layout, second: Layout) -> Self {
        Self { stacked: true, ..Self::beside(share, first, second) }
    }
    /// Every panel, from the first part on.
    pub fn all(&self) -> Vec<&str> {
        if self.parts.is_empty() {
            self.panels.iter().map(String::as_str).collect()
        } else {
            self.parts.iter().flat_map(Layout::all).collect()
        }
    }
    /// The layout with each panel's name changed.
    pub fn renamed(&self, name: &impl Fn(&str) -> String) -> Self {
        Self {
            panels: self.panels.iter().map(|p| name(p)).collect(),
            parts: self.parts.iter().map(|p| p.renamed(name)).collect(),
            ..self.clone()
        }
    }
    /// Whether it can be shown: not too deep, two parts or none, no panel twice.
    pub fn check(&self) -> Result<(), String> {
        fn level(layout: &Layout, depth: usize) -> bool {
            depth <= 12
                && match layout.parts.as_slice() {
                    [] => (layout.front as usize) < layout.panels.len().max(1),
                    [a, b] => {
                        layout.panels.is_empty()
                            && layout.share.is_some_and(|s| s > 0. && s < 1.)
                            && level(a, depth + 1)
                            && level(b, depth + 1)
                    }
                    _ => false,
                }
        }
        let mut all = self.all();
        all.sort_unstable();
        if !level(self, 0) || all.len() > MAX_PANELS || all.windows(2).any(|w| w[0] == w[1]) {
            return Err("The layout of a view is not valid.".into());
        }
        Ok(())
    }
}

/// The panels' contents by panel id; one that is missing has nothing to show now.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub id: u64,
    /// What the user should know about the result, for example why something is missing.
    #[serde(default)]
    pub message: String,
    pub panels: BTreeMap<String, Panel>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Panel {
    Phasors(Phasors),
    Table(Table),
    Bars(Bars),
    Lines(Lines),
    Values(Values),
    Plane(Plane),
    Chart(Chart),
    Text { text: String },
}

/// Vectors in the complex plane, 0° to the right and positive angles counter-clockwise.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Phasors {
    /// Each vector is drawn on one of these; the rings are those of the first.
    pub scales: Vec<Scale>,
    pub vectors: Vec<Vector>,
    /// The vectors with their values in a corner.
    #[serde(default)]
    pub legend: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Scale {
    pub name: String,
    pub unit: String,
    /// The value at the outer ring; 0 or less: chosen by Studio from the vectors.
    #[serde(default)]
    pub full: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vector {
    pub name: String,
    #[serde(deserialize_with = "number")]
    pub size: f64,
    #[serde(deserialize_with = "number")]
    pub angle_deg: f64,
    #[serde(default)]
    pub scale: u32,
    /// One of Studio's channel colours, from 0.
    pub color: u32,
    #[serde(default)]
    pub dashed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Table {
    /// The first column names the row; the others stand to the right.
    pub columns: Vec<String>,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Row {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u32>,
    pub cells: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bars {
    pub unit: String,
    pub categories: Vec<String>,
    pub series: Vec<Series>,
    /// A limit per category, drawn as a line over its bars; NaN where there is none.
    #[serde(default, deserialize_with = "numbers")]
    pub limits: Vec<f64>,
}

/// A value per category of [`Bars`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Series {
    pub name: String,
    pub color: u32,
    #[serde(deserialize_with = "numbers")]
    pub values: Vec<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lines {
    /// What the axes show, for example `U [V]`.
    #[serde(default)]
    pub x_name: String,
    #[serde(default)]
    pub y_name: String,
    /// x is seconds on the scope's time axis: Studio writes it as such and shows cursor A.
    #[serde(default)]
    pub time: bool,
    /// The axis always has 0.
    #[serde(default)]
    pub from_zero: bool,
    /// The axis covers at least this much, so noise on a steady value stays small.
    #[serde(default)]
    pub least: f64,
    /// An axis to the right, for the lines with `right`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<Axis>,
    pub lines: Vec<Line>,
    /// Drawn behind the lines, such as a tolerance around a setpoint.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bands: Vec<Band>,
    /// Upright lines with a name at the top, such as when a peak was.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flags: Vec<Flag>,
}

/// A part of the plot of [`Lines`], after the axis to the left.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Band {
    #[serde(default)]
    pub name: String,
    pub color: u32,
    /// From and to; none: all the way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<[f64; 2]>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Flag {
    pub text: String,
    pub color: u32,
    pub x: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Axis {
    pub name: String,
    #[serde(default)]
    pub from_zero: bool,
    #[serde(default)]
    pub least: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub name: String,
    pub color: u32,
    #[serde(default)]
    pub dashed: bool,
    /// Drawn after the axis to the right.
    #[serde(default)]
    pub right: bool,
    /// Its value now, with the unit, shown after the name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    #[serde(deserialize_with = "numbers")]
    pub x: Vec<f64>,
    #[serde(deserialize_with = "numbers")]
    pub y: Vec<f64>,
}

/// Areas, paths and marks in a plane with the same scale both ways, such as R and X.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Plane {
    #[serde(default)]
    pub x_name: String,
    #[serde(default)]
    pub y_name: String,
    /// Without axes and grid: a figure.
    #[serde(default)]
    pub bare: bool,
    /// Left, right, bottom and top; otherwise everything in it, and 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<[f64; 4]>,
    #[serde(default)]
    pub areas: Vec<Area>,
    #[serde(default)]
    pub paths: Vec<Path>,
    #[serde(default)]
    pub marks: Vec<Mark>,
}

/// A convex area by its corners.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub name: String,
    pub color: u32,
    /// Only its edge, dashed.
    #[serde(default)]
    pub dashed: bool,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Path {
    pub name: String,
    pub color: u32,
    /// Written beside its middle.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// An arrow at its end.
    #[serde(default)]
    pub arrow: bool,
    #[serde(deserialize_with = "numbers")]
    pub x: Vec<f64>,
    #[serde(deserialize_with = "numbers")]
    pub y: Vec<f64>,
    /// When each point was, in seconds on the scope's time axis: a click on the path places
    /// cursor A there. None, or one per point.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub times_s: Vec<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    /// Beside the mark, one or more lines.
    #[serde(default)]
    pub text: String,
    pub color: u32,
    /// A ring instead of a dot: the moment looked at.
    #[serde(default)]
    pub ring: bool,
    /// The text alone.
    #[serde(default)]
    pub bare: bool,
    #[serde(deserialize_with = "number")]
    pub x: f64,
    #[serde(deserialize_with = "number")]
    pub y: f64,
}

/// A diagram with an axis of its own each way: a family of curves with the points measured, such
/// as a pump's curves, moist air or a refrigerant's pressure and enthalpy.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Chart {
    pub x: ChartAxis,
    pub y: ChartAxis,
    /// The y axis stands to the right.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub y_right: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<Area>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curves: Vec<Curve>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Mark>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChartAxis {
    pub name: String,
    /// From and to; none: everything in the chart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<[f64; 2]>,
    /// Logarithmic; what is 0 or less is not shown.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub log: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Curve {
    pub name: String,
    /// None: thin and grey without a legend, for the lines of the diagram itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dashed: bool,
    /// Its points alone, without a line between them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dots: bool,
    /// An arrow at its end.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub arrow: bool,
    /// Written at its end, such as `80 %`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(deserialize_with = "numbers")]
    pub x: Vec<f64>,
    #[serde(deserialize_with = "numbers")]
    pub y: Vec<f64>,
    /// As in [`Path`]: a click places cursor A.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub times_s: Vec<f64>,
}

/// Single numbers, shown large.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Values {
    pub values: Vec<ValueCard>,
    /// Buttons under the numbers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<Action>,
}

/// A button; pressed, the next request has its id in [`Analyse::action`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub hint: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ValueCard {
    pub name: String,
    /// With its unit.
    pub text: String,
    #[serde(default)]
    pub level: Level,
    #[serde(default)]
    pub hint: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    #[default]
    Normal,
    Good,
    Warning,
    Error,
}

impl Description {
    /// Whether Studio can use it: known format, sound ids, views that name panels there are.
    pub fn check(&self) -> Result<(), String> {
        if !(1..=FORMAT).contains(&self.format) {
            return Err(format!("Unknown format {} of the analysis", self.format));
        }
        if self.inputs.is_empty() || self.inputs.len() > MAX_INPUTS || self.panels.len() > MAX_PANELS || self.settings.len() > MAX_INPUTS || self.views.len() > 32 {
            return Err("The analysis describes too few or too many inputs, settings, panels or views.".into());
        }
        if let Some(field) = &self.field {
            unique(std::iter::once(field.id.as_str()))?;
        }
        unique(self.inputs.iter().map(|i| i.id.as_str()))?;
        unique(self.settings.iter().map(|s| s.id.as_str()))?;
        unique(self.panels.iter().map(|p| p.id.as_str()))?;
        unique(self.views.iter().map(|v| v.id.as_str()))?;
        for view in &self.views {
            view.layout.check()?;
            if let Some(panel) = view.layout.all().into_iter().find(|p| !p.starts_with("scope.") && !self.panels.iter().any(|i| i.id == *p)) {
                return Err(format!("The view {} has a panel the analysis does not give: {panel}", view.id));
            }
        }
        Ok(())
    }
}

fn unique<'a>(ids: impl Iterator<Item = &'a str>) -> Result<(), String> {
    let mut seen = std::collections::BTreeSet::new();
    for id in ids {
        let sound = !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'));
        if !sound || !seen.insert(id) {
            return Err(format!("An id of the analysis is not valid or used twice: {id}"));
        }
    }
    Ok(())
}

impl Report {
    /// Whether the contents are small enough to draw.
    pub fn check(&self) -> Result<(), String> {
        let sound = |r: &[f64; 2]| r[0].is_finite() && r[1].is_finite() && r[0] <= r[1];
        let whole = |a: &Area| a.x.len() == a.y.len() && (3..=MAX_ITEMS).contains(&a.x.len()) && a.x.iter().chain(&a.y).all(|v| v.is_finite());
        let fits = self.panels.len() <= MAX_PANELS
            && self.panels.values().all(|panel| match panel {
                Panel::Phasors(p) => p.vectors.len() <= MAX_ITEMS && p.scales.len() <= 16,
                Panel::Table(t) => t.rows.len() <= MAX_ITEMS && t.columns.len() <= 64 && t.rows.iter().all(|r| r.cells.len() <= t.columns.len()),
                Panel::Bars(b) => b.categories.len() <= MAX_ITEMS && b.series.len() <= 32,
                Panel::Lines(l) => {
                    l.lines.len() <= 64
                        && l.lines.iter().all(|l| l.x.len() == l.y.len() && l.x.len() <= MAX_POINTS)
                        && l.bands.len() <= 64
                        && l.bands.iter().flat_map(|b| b.x.iter().chain(&b.y)).all(&sound)
                        && l.flags.len() <= 64
                        && l.flags.iter().all(|f| f.x.is_finite())
                }
                Panel::Chart(c) => {
                    c.areas.len() <= 64
                        && c.areas.iter().all(whole)
                        && c.curves.len() <= 256
                        && c.curves.iter().all(|l| l.x.len() == l.y.len() && l.x.len() <= MAX_POINTS && (l.times_s.is_empty() || l.times_s.len() == l.x.len()))
                        && c.marks.len() <= MAX_ITEMS
                        && [&c.x, &c.y].iter().all(|a| a.range.as_ref().is_none_or(|r| sound(r) && r[0] < r[1] && (!a.log || r[0] > 0.)))
                }
                Panel::Values(v) => v.values.len() <= MAX_ITEMS && v.actions.len() <= 16,
                Panel::Plane(p) => {
                    p.areas.len() <= 64
                        && p.paths.len() <= 64
                        && p.marks.len() <= MAX_ITEMS
                        && p.range.is_none_or(|[a, b, c, d]| [a, b, c, d].iter().all(|v| v.is_finite()) && a <= b && c <= d)
                        && p.areas.iter().all(whole)
                        && p.paths.iter().all(|l| l.x.len() == l.y.len() && l.x.len() <= MAX_POINTS && (l.times_s.is_empty() || l.times_s.len() == l.x.len()))
                }
                Panel::Text { text } => text.len() <= 64 * 1024,
            });
        fits.then_some(()).ok_or_else(|| "The analysis gave a panel that is too large or not whole.".into())
    }
}

fn numbers<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<f64>, D::Error> {
    Ok(Vec::<Option<f64>>::deserialize(deserializer)?.into_iter().map(|v| v.unwrap_or(f64::NAN)).collect())
}

fn number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(deserializer)?.unwrap_or(f64::NAN))
}

/// An analysis, for [`serve`].
pub trait Analysis {
    fn describe(&mut self, language: &str) -> Description;
    /// The panels for these samples, or one sentence on why there are none.
    fn analyse(&mut self, request: &Analyse) -> Result<Report, String>;
}

/// Answers Studio's requests until the input closes: `serve(&mut MyAnalysis, stdin().lock(),
/// stdout().lock())` is a whole tool. Write nothing else to stdout; stderr is free.
pub fn serve(analysis: &mut impl Analysis, input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let answer = match serde_json::from_str::<Request>(&line) {
            Ok(Request::Describe(request)) => Answer::Description(analysis.describe(&request.language)),
            Ok(Request::Analyse(request)) => match analysis.analyse(&request) {
                Ok(report) => Answer::Report(Report { id: request.id, ..report }),
                Err(text) => Answer::Error { id: request.id, text },
            },
            Err(error) => Answer::Error { id: 0, text: error.to_string() },
        };
        serde_json::to_writer(&mut output, &answer)?;
        output.write_all(b"\n")?;
        output.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Mean;

    impl Analysis for Mean {
        fn describe(&mut self, _: &str) -> Description {
            Description {
                format: FORMAT,
                inputs: vec![Input { id: "x".into(), name: "X".into(), required: true, ..Default::default() }],
                panels: vec![PanelInfo { id: "mean".into(), name: "Mean".into() }],
                views: vec![View {
                    id: "mean".into(),
                    name: "Mean".into(),
                    icon: "bars".into(),
                    seconds: Some(1.),
                    layout: Layout::stacked(0.7, Layout::tabs(["scope.time"]), Layout::tabs(["mean"])),
                    ..Default::default()
                }],
                ..Default::default()
            }
        }
        fn analyse(&mut self, request: &Analyse) -> Result<Report, String> {
            let x = request.inputs.get("x").ok_or("X has no channel")?;
            let known: Vec<f64> = x.values.iter().copied().filter(|v| v.is_finite()).collect();
            let mean = known.iter().sum::<f64>() / known.len() as f64;
            let card = ValueCard { name: x.name.clone(), text: format!("{mean}"), ..Default::default() };
            Ok(Report { panels: [("mean".to_owned(), Panel::Values(Values { values: vec![card], ..Default::default() }))].into(), ..Default::default() })
        }
    }

    #[test]
    fn an_analysis_describes_itself_and_answers_line_by_line() {
        let samples = Samples { name: "A".into(), kind: "REAL".into(), values: vec![1., f64::NAN, 3.] };
        let requests = [
            Request::Describe(Describe { format: FORMAT, language: "nb".into() }),
            Request::Analyse(Analyse { id: 7, times_s: vec![0., 1., 2.], inputs: [("x".to_owned(), samples)].into(), ..Default::default() }),
            Request::Analyse(Analyse { id: 8, ..Default::default() }),
        ];
        let mut input: String = requests.iter().map(|r| serde_json::to_string(r).unwrap() + "\n").collect();
        input += "nonsense\n";
        let mut output = Vec::new();
        serve(&mut Mean, input.as_bytes(), &mut output).unwrap();
        let answers: Vec<Answer> = String::from_utf8(output).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        let Answer::Description(description) = &answers[0] else { panic!("{answers:?}") };
        description.check().unwrap();
        let Answer::Report(report) = &answers[1] else { panic!("{answers:?}") };
        report.check().unwrap();
        assert_eq!(report.id, 7);
        assert!(matches!(&report.panels["mean"], Panel::Values(v) if v.values[0].text == "2"));
        assert_eq!(answers[2], Answer::Error { id: 8, text: "X has no channel".into() });
        assert!(matches!(answers[3], Answer::Error { id: 0, .. }));
    }

    #[test]
    fn a_chart_and_the_flags_on_lines_are_checked() {
        let check = |panel: Panel| {
            let report = Report { panels: [("x".to_owned(), panel)].into(), ..Default::default() };
            // As it comes over the line: a missing number is null.
            let text = serde_json::to_string(&report).unwrap();
            serde_json::from_str::<Report>(&text).unwrap().check()
        };
        let axis = |range: Option<[f64; 2]>, log: bool| ChartAxis { name: "p".into(), range, log };
        let curve = Curve { name: "80 %".into(), x: vec![0., f64::NAN, 2.], y: vec![1., 2., 3.], ..Default::default() };
        let chart = |y: ChartAxis, curves: Vec<Curve>| Panel::Chart(Chart { x: axis(None, false), y, curves, ..Default::default() });
        check(chart(axis(Some([0.1, 100.]), true), vec![curve.clone()])).unwrap();
        assert!(check(chart(axis(Some([0., 100.]), true), vec![])).is_err(), "no logarithm of 0");
        assert!(check(chart(axis(Some([5., 5.]), false), vec![])).is_err());
        assert!(check(chart(axis(None, false), vec![Curve { times_s: vec![1.], ..curve }])).is_err());
        let lines = |band: [f64; 2]| Panel::Lines(Lines { bands: vec![Band { y: Some(band), ..Default::default() }], flags: vec![Flag::default()], ..Default::default() });
        check(lines([1., 2.])).unwrap();
        assert!(check(lines([2., 1.])).is_err());
        let mut description = Mean.describe("en");
        description.field = Some(Field { id: "Power systems".into(), name: "Power systems".into() });
        assert!(description.check().is_err(), "an id is lower case without spaces");
    }

    #[test]
    fn a_view_names_each_panel_once_and_only_panels_there_are() {
        let good = Layout::beside(0.4, Layout::tabs(["a", "b"]), Layout::stacked(0.5, Layout::tabs(["c"]), Layout::tabs(["scope.time"])));
        good.check().unwrap();
        assert_eq!(good.all(), ["a", "b", "c", "scope.time"]);
        assert_eq!(good.renamed(&|p| format!("t:{p}")).all()[0], "t:a");
        assert!(Layout::beside(0.4, Layout::tabs(["a"]), Layout::tabs(["a"])).check().is_err());
        assert!(Layout::beside(1.4, Layout::tabs(["a"]), Layout::tabs(["b"])).check().is_err());
        assert!(Layout { parts: vec![Layout::tabs(["a"])], share: Some(0.5), ..Default::default() }.check().is_err());
        let mut description = Mean.describe("en");
        description.format = 1;
        description.check().unwrap();
        description.format = FORMAT + 1;
        assert!(description.check().is_err());
        description.format = FORMAT;
        description.views[0].layout = Layout::tabs(["other"]);
        assert!(description.check().unwrap_err().contains("other"));
        description.views.clear();
        description.panels.push(PanelInfo { id: "mean".into(), name: "Again".into() });
        assert!(description.check().is_err());
    }
}
