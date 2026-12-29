// SPDX-License-Identifier: MIT OR Apache-2.0
//! Measuring instruments for the scope (Studio 0.999.371): a tool of a package with
//! `scope = "instrument"` (`[[tools]]` in package.toml) talks to an instrument, and Studio shows
//! its measurements as channels in the scope, beside the PLC's or alone. The tool has no window:
//! Studio starts one process per instrument, writes one JSON object per line to its stdin
//! ([`Request`]) and reads one per line from its stdout ([`Message`]).
//!
//! 1. [`Request::Describe`] → [`Message::Description`]: the settings, such as an address.
//! 2. [`Request::Connect`] → [`Message::Connected`]: who answered, and what it measures.
//! 3. [`Request::Start`]: from then on [`Message::Samples`] come by themselves until
//!    [`Request::Stop`] (→ [`Message::Stopped`]), or [`Message::Error`] when the contact is lost.
//!
//! An instrument is only read: the contract has nothing that sets an output or a range.
//! The times are the tool's own clock ([`Clock`]); `now_s` in each message tells Studio how that
//! clock stands to its own. The tool ends when its stdin closes. [`serve`] is the whole program
//! around an [`Instrument`].

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::time::{Duration, Instant};

/// Format 2 (Studio 0.999.372) has tables and settings that depend on another.
pub const FORMAT: u32 = 2;
/// The longest line either way.
pub const MAX_LINE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_CHANNELS: usize = 64;
/// The most samples of each channel in one message.
pub const MAX_BLOCK: usize = 100_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    Describe(Describe),
    Connect(Connect),
    Start(Start),
    Stop,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Describe {
    pub format: u32,
    /// The language of the names and texts, for example `nb`; English when it has no other.
    pub language: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Connect {
    /// The settings by id, those the user has not changed with their standard value.
    pub settings: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Start {
    /// The channels to measure, by id; the samples come in this order.
    pub channels: Vec<String>,
    /// One of the periods in [`Connected::periods_s`].
    pub period_s: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Message {
    Description(Description),
    Connected(Connected),
    Samples(Samples),
    Stopped,
    /// The last request failed, or the contact with the instrument was lost: a sentence for the
    /// user. Studio may ask to connect again.
    Error(String),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Description {
    pub format: u32,
    #[serde(default)]
    pub settings: Vec<Setting>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Setting {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hint: String,
    #[serde(default)]
    pub standard: String,
    #[serde(default)]
    pub kind: SettingKind,
    /// Shown only while another setting has one of these values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown_when: Option<ShownWhen>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownWhen {
    pub setting: String,
    pub values: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingKind {
    #[default]
    Text,
    /// A number between two.
    Number(f64, f64),
    /// One of these.
    Choice(Vec<Choice>),
    /// Rows the user adds, such as the values to ask for. The setting's value is their text:
    /// [`table_rows`].
    Table(Vec<Column>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Column {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hint: String,
    /// What a new row begins with.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub standard: String,
    /// What it can be; anything when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
}

/// The most rows of a table.
pub const MAX_ROWS: usize = 64;

/// The rows of a table's value: a line each, with a tab between the cells. Every row has
/// `columns` cells.
pub fn table_rows(text: &str, columns: usize) -> Vec<Vec<String>> {
    text.lines()
        .filter(|line| !line.is_empty())
        .take(MAX_ROWS)
        .map(|line| {
            let mut cells: Vec<String> = line.split('\t').map(str::to_owned).collect();
            cells.resize(columns, String::new());
            cells
        })
        .collect()
}

pub fn table_text(rows: &[Vec<String>]) -> String {
    let clean = |cell: &String| cell.replace(['\t', '\n', '\r'], " ");
    let row = |row: &Vec<String>| row.iter().map(clean).collect::<Vec<_>>().join("\t");
    rows.iter().map(row).collect::<Vec<_>>().join("\n")
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub value: String,
    pub name: String,
}

/// The instrument that answered.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Connected {
    /// Maker, model, serial number and so on, as it tells them.
    pub identity: String,
    pub channels: Vec<Channel>,
    /// The seconds between two samples it can be asked for, rising.
    pub periods_s: Vec<f64>,
    /// The one to begin with.
    pub period_s: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    /// Letters, digits and `_`: the channel's name in the scope is `<instrument>.<id>`. The same
    /// whatever the language, and best one an analysis knows (`UL1`, `Temperature`).
    pub id: String,
    /// What it measures, in the language asked for.
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
    /// On or off instead of a number.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_off: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Samples {
    /// The tool's clock when the message was written. [`serve`] fills it in.
    #[serde(default)]
    pub now_s: f64,
    /// When each sample was taken, on the same clock, rising from message to message.
    pub times_s: Vec<f64>,
    /// Per channel asked for, a value per time; NaN (`null` on the line) where there is none.
    #[serde(deserialize_with = "crate::scope::nullable")]
    pub values: Vec<Vec<f64>>,
    /// How far the times may be off, such as half the time a question and its answer took.
    #[serde(default)]
    pub uncertainty_s: f64,
}

fn identifier(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn distinct<'a>(ids: impl Iterator<Item = &'a str>) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    ids.into_iter()
        .all(|id| identifier(id) && seen.insert(id.to_ascii_uppercase()))
}

impl Description {
    pub fn check(&self) -> Result<(), String> {
        if !(1..=FORMAT).contains(&self.format) {
            return Err(procerion_i18n::format(
                "The instrument has format {}; this Studio knows {}.",
                &[&self.format.to_string(), &FORMAT.to_string()],
            ));
        }
        let sound = |s: &Setting| match &s.kind {
            SettingKind::Text => true,
            SettingKind::Number(low, high) => low <= high && s.standard.parse::<f64>().is_ok(),
            SettingKind::Choice(choices) => choices.iter().any(|c| c.value == s.standard),
            SettingKind::Table(columns) => {
                let known = |c: &Column| {
                    c.choices.is_empty() || c.choices.iter().any(|x| x.value == c.standard)
                };
                (1..=12).contains(&columns.len()) && columns.iter().all(known)
            }
        };
        let depends = |s: &Setting| {
            s.shown_when.as_ref().is_none_or(|w| {
                self.settings
                    .iter()
                    .any(|o| o.id == w.setting && o.id != s.id)
            })
        };
        if self.settings.len() > 64
            || !distinct(self.settings.iter().map(|s| s.id.as_str()))
            || !self.settings.iter().all(|s| sound(s) && depends(s))
        {
            return Err(
                procerion_i18n::tr("The instrument describes its settings wrongly.").into(),
            );
        }
        Ok(())
    }
}

impl Connected {
    pub fn check(&self) -> Result<(), String> {
        let periods = &self.periods_s;
        if self.channels.is_empty()
            || self.channels.len() > MAX_CHANNELS
            || !distinct(self.channels.iter().map(|c| c.id.as_str()))
            || !periods.iter().all(|p| (1e-7..=86_400.).contains(p))
            || !periods.windows(2).all(|p| p[0] < p[1])
            || !periods.contains(&self.period_s)
        {
            return Err(
                procerion_i18n::tr("The instrument describes its channels wrongly.").into(),
            );
        }
        Ok(())
    }
}

impl Samples {
    /// Whether they fit `channels` channels and stand in order.
    pub fn check(&self, channels: usize) -> Result<(), String> {
        let rows = self.times_s.len();
        if rows > MAX_BLOCK
            || !self.now_s.is_finite()
            || !(self.uncertainty_s >= 0. && self.uncertainty_s.is_finite())
            || !self.times_s.iter().all(|t| t.is_finite())
            || !self.times_s.windows(2).all(|t| t[0] < t[1])
            || self.values.len() != channels
            || self.values.iter().any(|v| v.len() != rows)
        {
            return Err(procerion_i18n::tr(
                "The instrument sent samples that do not fit its channels.",
            )
            .into());
        }
        Ok(())
    }
}

/// The tool's clock: seconds since it started, never set back.
#[derive(Clone, Copy, Debug)]
pub struct Clock(Instant);

impl Default for Clock {
    fn default() -> Self {
        Self(Instant::now())
    }
}

impl Clock {
    pub fn now_s(&self) -> f64 {
        self.0.elapsed().as_secs_f64()
    }
    /// Sleeps until `at_s`, but no longer than `most`; whether `at_s` has come.
    pub fn sleep_until(&self, at_s: f64, most: Duration) -> bool {
        let left = at_s - self.now_s();
        if left > 0. {
            std::thread::sleep(Duration::from_secs_f64(left).min(most));
        }
        self.now_s() >= at_s
    }
}

/// An instrument, for [`serve`].
pub trait Instrument {
    /// Its settings, in the language asked for.
    fn describe(&mut self, language: &str) -> Description;
    /// Finds the instrument with the settings and asks what it is. An earlier connection ends.
    fn connect(&mut self, settings: &BTreeMap<String, String>) -> Result<Connected, String>;
    fn start(&mut self, start: &Start, clock: &Clock) -> Result<(), String>;
    /// The next samples; none when nothing has come within about a tenth of a second, so a
    /// request is not kept waiting. An error ends the measuring.
    fn read(&mut self, clock: &Clock) -> Result<Option<Samples>, String>;
    fn stop(&mut self) {}
}

/// Answers Studio's requests and sends the samples until the input closes:
/// `serve(&mut MyInstrument, stdin(), stdout().lock())` is a whole tool. Write nothing else to
/// stdout; stderr is free.
pub fn serve(
    instrument: &mut impl Instrument,
    input: impl Read + Send + 'static,
    mut output: impl Write,
) -> std::io::Result<()> {
    let (sender, requests) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(input).lines() {
            let Ok(line) = line else { return };
            if !line.trim().is_empty()
                && sender.send(serde_json::from_str::<Request>(&line)).is_err()
            {
                return;
            }
        }
    });
    let clock = Clock::default();
    let mut running = false;
    let mut write = |message: Message| {
        serde_json::to_writer(&mut output, &message)?;
        output.write_all(b"\n")?;
        output.flush()
    };
    loop {
        // While it measures, the requests are looked at between two reads.
        let request = if running {
            match requests.try_recv() {
                Ok(request) => Some(request),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    instrument.stop();
                    return Ok(());
                }
            }
        } else {
            match requests.recv() {
                Ok(request) => Some(request),
                Err(_) => return Ok(()),
            }
        };
        let Some(request) = request else {
            match instrument.read(&clock) {
                Ok(None) => {}
                Ok(Some(samples)) => write(Message::Samples(Samples {
                    now_s: clock.now_s(),
                    ..samples
                }))?,
                Err(text) => {
                    running = false;
                    instrument.stop();
                    write(Message::Error(text))?;
                }
            }
            continue;
        };
        match request {
            Ok(Request::Describe(describe)) => write(Message::Description(
                instrument.describe(&describe.language),
            ))?,
            Ok(Request::Connect(connect)) => {
                if std::mem::take(&mut running) {
                    instrument.stop();
                }
                write(
                    instrument
                        .connect(&connect.settings)
                        .map_or_else(Message::Error, Message::Connected),
                )?;
            }
            Ok(Request::Start(start)) => {
                if std::mem::take(&mut running) {
                    instrument.stop();
                }
                match instrument.start(&start, &clock) {
                    Ok(()) => running = true,
                    Err(text) => write(Message::Error(text))?,
                }
            }
            Ok(Request::Stop) => {
                if std::mem::take(&mut running) {
                    instrument.stop();
                }
                write(Message::Stopped)?;
            }
            Err(error) => write(Message::Error(error.to_string()))?,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Counts up, and loses contact at three.
    #[derive(Default)]
    struct Counter(f64);

    impl Instrument for Counter {
        fn describe(&mut self, _: &str) -> Description {
            Description {
                format: FORMAT,
                settings: vec![Setting {
                    id: "address".into(),
                    name: "Address".into(),
                    ..Default::default()
                }],
            }
        }
        fn connect(&mut self, settings: &BTreeMap<String, String>) -> Result<Connected, String> {
            if settings["address"].is_empty() {
                return Err("No address".into());
            }
            Ok(Connected {
                identity: "Counter".into(),
                channels: vec![Channel {
                    id: "N".into(),
                    ..Default::default()
                }],
                periods_s: vec![0.1],
                period_s: 0.1,
            })
        }
        fn start(&mut self, _: &Start, _: &Clock) -> Result<(), String> {
            self.0 = 0.;
            Ok(())
        }
        fn read(&mut self, _: &Clock) -> Result<Option<Samples>, String> {
            self.0 += 1.;
            if self.0 > 3. {
                return Err("Lost".into());
            }
            Ok(Some(Samples {
                times_s: vec![self.0],
                values: vec![vec![if self.0 == 2. { f64::NAN } else { self.0 }]],
                ..Default::default()
            }))
        }
    }

    /// An input that stays open until everything has been read from the tool.
    struct Slow(std::io::Cursor<Vec<u8>>);
    impl Read for Slow {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.read(buffer)?;
            if n == 0 {
                std::thread::sleep(Duration::from_millis(100));
            }
            Ok(n)
        }
    }

    #[test]
    fn an_instrument_is_described_connected_and_sends_its_samples() {
        let connect = |address: &str| {
            Request::Connect(Connect {
                settings: [("address".to_owned(), address.to_owned())].into(),
            })
        };
        let requests = [
            Request::Describe(Describe {
                format: FORMAT,
                language: "nb".into(),
            }),
            connect(""),
            connect("1"),
            Request::Start(Start {
                channels: vec!["N".into()],
                period_s: 0.1,
            }),
        ];
        let input: Vec<u8> = requests
            .iter()
            .flat_map(|r| [serde_json::to_vec(r).unwrap(), b"\n".to_vec()].concat())
            .collect();
        let mut output = Vec::new();
        serve(
            &mut Counter::default(),
            Slow(std::io::Cursor::new(input)),
            &mut output,
        )
        .unwrap();
        let messages: Vec<Message> = output
            .split(|b| *b == b'\n')
            .filter(|l| !l.is_empty())
            .map(|l| serde_json::from_slice(l).unwrap())
            .collect();
        let [Message::Description(description), Message::Error(first), Message::Connected(connected), Message::Samples(a), Message::Samples(b), Message::Samples(c), Message::Error(last)] =
            messages.as_slice()
        else {
            panic!("{messages:?}")
        };
        description.check().unwrap();
        connected.check().unwrap();
        assert_eq!((first.as_str(), last.as_str()), ("No address", "Lost"));
        a.check(1).unwrap();
        assert!(b.values[0][0].is_nan() && c.values[0][0] == 3.);
        assert!(a.now_s >= 0. && a.now_s <= c.now_s);
        assert!(a.check(2).is_err());
    }

    #[test]
    fn what_does_not_fit_is_refused() {
        let good = Connected {
            identity: String::new(),
            channels: vec![Channel {
                id: "UL1".into(),
                ..Default::default()
            }],
            periods_s: vec![0.1, 1.],
            period_s: 1.,
        };
        good.check().unwrap();
        assert!(Connected {
            period_s: 2.,
            ..good.clone()
        }
        .check()
        .is_err());
        assert!(Connected {
            periods_s: vec![1., 0.1],
            ..good.clone()
        }
        .check()
        .is_err());
        assert!(Connected {
            channels: vec![Channel {
                id: "a.b".into(),
                ..Default::default()
            }],
            ..good.clone()
        }
        .check()
        .is_err());
        assert!(Connected {
            channels: vec![],
            ..good
        }
        .check()
        .is_err());
        let number = Setting {
            id: "n".into(),
            standard: "x".into(),
            kind: SettingKind::Number(0., 1.),
            ..Default::default()
        };
        assert!(Description {
            format: FORMAT,
            settings: vec![number]
        }
        .check()
        .is_err());
        assert!(Description {
            format: FORMAT + 1,
            settings: vec![]
        }
        .check()
        .is_err());
        let back = Samples {
            times_s: vec![1., 1.],
            values: vec![vec![0., 0.]],
            ..Default::default()
        };
        assert!(back.check(1).is_err());
    }

    #[test]
    fn a_table_is_a_line_per_row() {
        let rows = vec![
            vec!["Power".to_owned(), "k\tW".into()],
            vec![String::new(), String::new()],
        ];
        let text = table_text(&rows);
        assert_eq!(text, "Power\tk W\n\t");
        assert_eq!(table_rows(&text, 2)[1], ["", ""]);
        assert_eq!(table_rows("a", 3), [["a", "", ""]]);
        let mut description = Description {
            format: 2,
            settings: vec![Setting {
                id: "values".into(),
                kind: SettingKind::Table(vec![Column::default()]),
                shown_when: Some(ShownWhen {
                    setting: "model".into(),
                    values: vec!["own".into()],
                }),
                ..Default::default()
            }],
        };
        assert!(description.check().is_err(), "there is no model");
        description.settings[0].shown_when = None;
        description.check().unwrap();
        let text = serde_json::to_string(&description).unwrap();
        assert_eq!(
            serde_json::from_str::<Description>(&text).unwrap(),
            description
        );
    }
}
