// SPDX-License-Identifier: MIT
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

pub const FORMAT: u32 = 1;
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
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Samples {
    /// The channel's name in the scope.
    pub name: String,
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
    pub inputs: Vec<Input>,
    #[serde(default)]
    pub settings: Vec<Setting>,
    pub panels: Vec<PanelInfo>,
    /// Ready-made views, offered when the user adds one.
    #[serde(default)]
    pub views: Vec<View>,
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
    /// How many seconds the scope shows in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    pub layout: Layout,
}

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
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub name: String,
    pub color: u32,
    #[serde(default)]
    pub dashed: bool,
    #[serde(deserialize_with = "numbers")]
    pub x: Vec<f64>,
    #[serde(deserialize_with = "numbers")]
    pub y: Vec<f64>,
}

/// Single numbers, shown large.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Values {
    pub values: Vec<ValueCard>,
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
        if self.format != FORMAT {
            return Err(format!("Unknown format {} of the analysis", self.format));
        }
        if self.inputs.is_empty() || self.inputs.len() > MAX_INPUTS || self.panels.len() > MAX_PANELS || self.settings.len() > MAX_INPUTS || self.views.len() > 32 {
            return Err("The analysis describes too few or too many inputs, settings, panels or views.".into());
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
        let fits = self.panels.len() <= MAX_PANELS
            && self.panels.values().all(|panel| match panel {
                Panel::Phasors(p) => p.vectors.len() <= MAX_ITEMS && p.scales.len() <= 16,
                Panel::Table(t) => t.rows.len() <= MAX_ITEMS && t.columns.len() <= 64 && t.rows.iter().all(|r| r.cells.len() <= t.columns.len()),
                Panel::Bars(b) => b.categories.len() <= MAX_ITEMS && b.series.len() <= 32,
                Panel::Lines(l) => l.lines.len() <= 64 && l.lines.iter().all(|l| l.x.len() == l.y.len() && l.x.len() <= MAX_POINTS),
                Panel::Values(v) => v.values.len() <= MAX_ITEMS,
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
                    seconds: Some(1.),
                    layout: Layout::stacked(0.7, Layout::tabs(["scope.time"]), Layout::tabs(["mean"])),
                }],
                ..Default::default()
            }
        }
        fn analyse(&mut self, request: &Analyse) -> Result<Report, String> {
            let x = request.inputs.get("x").ok_or("X has no channel")?;
            let known: Vec<f64> = x.values.iter().copied().filter(|v| v.is_finite()).collect();
            let mean = known.iter().sum::<f64>() / known.len() as f64;
            let card = ValueCard { name: x.name.clone(), text: format!("{mean}"), ..Default::default() };
            Ok(Report { panels: [("mean".to_owned(), Panel::Values(Values { values: vec![card] }))].into(), ..Default::default() })
        }
    }

    #[test]
    fn an_analysis_describes_itself_and_answers_line_by_line() {
        let samples = Samples { name: "A".into(), values: vec![1., f64::NAN, 3.] };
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
    fn a_view_names_each_panel_once_and_only_panels_there_are() {
        let good = Layout::beside(0.4, Layout::tabs(["a", "b"]), Layout::stacked(0.5, Layout::tabs(["c"]), Layout::tabs(["scope.time"])));
        good.check().unwrap();
        assert_eq!(good.all(), ["a", "b", "c", "scope.time"]);
        assert_eq!(good.renamed(&|p| format!("t:{p}")).all()[0], "t:a");
        assert!(Layout::beside(0.4, Layout::tabs(["a"]), Layout::tabs(["a"])).check().is_err());
        assert!(Layout::beside(1.4, Layout::tabs(["a"]), Layout::tabs(["b"])).check().is_err());
        assert!(Layout { parts: vec![Layout::tabs(["a"])], share: Some(0.5), ..Default::default() }.check().is_err());
        let mut description = Mean.describe("en");
        description.views[0].layout = Layout::tabs(["other"]);
        assert!(description.check().unwrap_err().contains("other"));
        description.views.clear();
        description.panels.push(PanelInfo { id: "mean".into(), name: "Again".into() });
        assert!(description.check().is_err());
    }
}
