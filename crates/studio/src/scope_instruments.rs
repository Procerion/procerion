//! Measuring instruments in the scope (Studio 0.999.371): a tool of an extension
//! (`scope = "instrument"`, `plc_runtime_client::instrument`) runs beside Studio per instrument
//! and sends samples by itself; its channels stand between the PLC's and the math channels, and
//! everything in the scope works on them. Without channels of the PLC no runtime is needed.
//!
//! The scope has one time per row for all channels, but the PLC and each instrument measure at
//! their own times. The fastest source gives the rows ([`Join`]); the others have in each row the
//! value they measured last, and none when that is too old. A row waits until the others cannot
//! have anything older on the way.
//!
//! Three clocks meet: the tool's stands to this computer's by the time its messages arrive
//! ([`ToolClock`]), the PLC's by when a read was sent and answered ([`PlcClock`]). How far the
//! PLC's and the instruments' times may be apart is shown with the recording.
use super::{Channel, Scope, State};
use crate::i18n::{format, tr};
use crate::scope_analysis::Installed;
use crate::scope_icons::{Glyph, IconButton};
use eframe::egui;
use plc_runtime_client::instrument::{
    self, table_rows, table_text, Choice, Column, Connect, Connected, Describe, Description,
    Message, Request, Setting, SettingKind, Start,
};
use plc_runtime_client::scope::{ScopeData, ScopeStarted, MAX_SCOPE_READ};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, OnceLock};
use std::time::{Duration, Instant};

/// At most this many instruments per PLC, and channels from them all in the scope.
const MAX_INSTRUMENTS: usize = 8;
const MAX_INSTRUMENT_CHANNELS: usize = 32;
/// How long an instrument may take to answer.
const TIMEOUT: Duration = Duration::from_secs(15);
/// How long to wait before a lost instrument is tried again.
const RETRY: Duration = Duration::from_secs(5);
const MS: i64 = 1_000_000;
const SECOND: i64 = 1000 * MS;
/// How long samples are kept beside the recording: enough for the rows still waiting, and for a
/// triggered window from the PLC.
const KEEP: i64 = 20 * SECOND;
const KEEP_TRIGGERED: i64 = 180 * SECOND;

/// This computer's clock in nanoseconds; it never goes back.
fn pc_ns(at: Instant) -> i64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    let epoch = *EPOCH.get_or_init(|| at);
    match at.checked_duration_since(epoch) {
        Some(after) => after.as_nanos() as i64,
        None => -((epoch - at).as_nanos() as i64),
    }
}

/// An instrument as the project keeps it. Plain values come before the table (TOML).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub name: String,
    /// `<package>/<tool>`.
    pub tool: String,
    /// Seconds between two samples; none: the instrument's own standard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period_s: Option<f64>,
    /// The settings changed from their standard.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub settings: BTreeMap<String, String>,
}

/// Samples of one source on this computer's clock.
#[derive(Default)]
struct Source {
    times: VecDeque<i64>,
    columns: Vec<VecDeque<f64>>,
    period: i64,
    /// How long after it was taken a sample may arrive.
    latency: i64,
    uncertainty: i64,
    alive: bool,
}

impl Source {
    fn begin(columns: usize, period: i64) -> Self {
        Self {
            columns: vec![VecDeque::new(); columns],
            period,
            alive: true,
            ..Default::default()
        }
    }

    fn push(&mut self, times: impl Iterator<Item = i64>, values: &[Vec<f64>], arrived: i64) {
        let mut first = None;
        for (row, t) in times.enumerate() {
            if self.times.back().is_some_and(|last| t <= *last) {
                continue;
            }
            first.get_or_insert(t);
            self.times.push_back(t);
            for (column, values) in self.columns.iter_mut().zip(values) {
                column.push_back(values.get(row).copied().unwrap_or(f64::NAN));
            }
        }
        if let Some(first) = first {
            // The slowest of late, forgotten little by little.
            self.latency = (self.latency - self.latency / 50)
                .max(arrived - first)
                .clamp(0, 5 * SECOND);
        }
    }

    /// Nothing measured before `t` can still be on its way.
    fn settled(&self, t: i64, now: i64) -> bool {
        !self.alive
            || self.times.back().is_some_and(|last| *last >= t)
            || now - t > self.latency + 150 * MS
    }

    /// What it had measured at `t`; NaN when that is too long ago.
    fn held(&self, column: usize, t: i64) -> f64 {
        let Some(row) = self.times.partition_point(|at| *at <= t).checked_sub(1) else {
            return f64::NAN;
        };
        if t - self.times[row] > 3 * self.period + SECOND / 2 {
            return f64::NAN;
        }
        self.columns
            .get(column)
            .and_then(|c| c.get(row))
            .copied()
            .unwrap_or(f64::NAN)
    }

    fn forget(&mut self, before: i64) {
        let old = self.times.partition_point(|t| *t < before);
        self.times.drain(..old);
        for column in &mut self.columns {
            column.drain(..old.min(column.len()));
        }
    }
}

/// How the tool's clock stands to this computer's: a message arrives after it was written, so
/// the shortest way of late is the best guess. After the first messages the guess moves slowly,
/// so a waveform has no steps where two messages meet.
#[derive(Default)]
struct ToolClock {
    seen: VecDeque<(i64, i64)>,
    applied: Option<i64>,
}

impl ToolClock {
    /// The offset for a message written at `written` that came at `arrived`, and whether the
    /// clock was set anew, so older samples stand wrong.
    fn offset(&mut self, written: i64, arrived: i64) -> (i64, bool) {
        self.seen.push_back((arrived, arrived - written));
        while self
            .seen
            .front()
            .is_some_and(|(at, _)| arrived - at > 60 * SECOND)
        {
            self.seen.pop_front();
        }
        let best = self
            .seen
            .iter()
            .map(|(_, offset)| *offset)
            .min()
            .unwrap_or(0);
        let (offset, anew) = match self.applied {
            Some(applied) if self.seen.len() > 5 && (best - applied).abs() < 50 * MS => {
                (applied + (best - applied).clamp(-20_000, 20_000), false)
            }
            Some(applied) => (best, best != applied),
            None => (best, false),
        };
        self.applied = Some(offset);
        (offset, anew)
    }

    /// Enough has come for the guess to move slowly from now on; an instrument that sends
    /// seldom is not waited for, a step of a part of a millisecond is nothing to it.
    fn ready(&self, now: i64) -> bool {
        self.seen.len() > 5 || self.seen.front().is_some_and(|(at, _)| now - at > 600 * MS)
    }
}

/// How the PLC's clock stands to this computer's (this computer's = the PLC's + offset). Every
/// answer sets two bounds: its newest sample was taken before the answer came, and the next one
/// was not yet taken when the question was sent.
#[derive(Default)]
struct PlcClock {
    bounds: VecDeque<(i64, Option<i64>, i64)>,
    applied: Option<(i64, i64)>,
}

impl PlcClock {
    fn add(&mut self, low: Option<i64>, high: i64, now: i64) {
        self.bounds.push_back((now, low, high));
        while self
            .bounds
            .front()
            .is_some_and(|(at, ..)| now - at > 60 * SECOND)
        {
            self.bounds.pop_front();
        }
        let (best, _) = self.estimate();
        let offset = match self.applied {
            // One millisecond per second: a drift is followed, and the rows keep their order.
            Some((offset, at)) if self.bounds.len() > 3 && (best - offset).abs() < 50 * MS => {
                let step = ((now - at) / 1000).max(0);
                offset + (best - offset).clamp(-step, step)
            }
            _ => best,
        };
        self.applied = Some((offset, now));
    }

    /// The middle of what all bounds allow, and half the room between them.
    fn estimate(&self) -> (i64, Option<i64>) {
        let high = self.bounds.iter().map(|b| b.2).min().unwrap_or(0);
        match self.bounds.iter().filter_map(|b| b.1).max() {
            Some(low) if low <= high => (low + (high - low) / 2, Some((high - low) / 2)),
            // The clocks have drifted apart since the oldest: the newest answer alone.
            Some(_) => match self.bounds.back() {
                Some((_, Some(low), high)) => {
                    (low + (high - low) / 2, Some(((high - low) / 2).max(0)))
                }
                _ => (high, None),
            },
            None => (high, None),
        }
    }

    fn ready(&self) -> bool {
        self.bounds.len() >= 3
    }
    fn offset(&self) -> i64 {
        self.applied.map_or(0, |a| a.0)
    }
}

/// The tool's process, with a thread for each way.
struct Runner {
    requests: mpsc::Sender<Request>,
    messages: mpsc::Receiver<(Instant, Result<Message, String>)>,
    child: Child,
}

impl Drop for Runner {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Runner {
    fn start(tool: &Installed, ctx: &egui::Context) -> Result<Self, String> {
        let program = tool.program.clone()?;
        let mut command = Command::new(&program);
        command
            .args(&tool.arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command.spawn().map_err(|e| {
            format(
                "Could not start {}: {}",
                &[&program.display().to_string(), &e.to_string()],
            )
        })?;
        let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(tr("The instrument's program has no input or output.").into());
        };
        let (requests, inbox) = mpsc::channel::<Request>();
        std::thread::spawn(move || {
            for request in inbox {
                let Ok(mut line) = serde_json::to_vec(&request) else {
                    return;
                };
                line.push(b'\n');
                if stdin.write_all(&line).and_then(|()| stdin.flush()).is_err() {
                    return;
                }
            }
        });
        // With a limit: while nobody takes the messages, the tool waits instead of the memory
        // filling up.
        let (outbox, messages) = mpsc::sync_channel(256);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut stdout = BufReader::new(stdout);
            loop {
                let message = read_message(&mut stdout);
                let failed = message.is_err();
                if outbox.send((Instant::now(), message)).is_err() || failed {
                    return ctx.request_repaint();
                }
                ctx.request_repaint_after(Duration::from_millis(30));
            }
        });
        Ok(Self {
            requests,
            messages,
            child,
        })
    }
}

fn read_message(stdout: &mut impl BufRead) -> Result<Message, String> {
    let mut line = Vec::new();
    let ended = || tr("The instrument's program ended.").to_owned();
    stdout
        .by_ref()
        .take(instrument::MAX_LINE_BYTES as u64)
        .read_until(b'\n', &mut line)
        .map_err(|_| ended())?;
    if line.last() != Some(&b'\n') {
        return Err(if line.len() < instrument::MAX_LINE_BYTES {
            ended()
        } else {
            tr("The instrument sent too much at once.").into()
        });
    }
    serde_json::from_slice(&line).map_err(|e| {
        format(
            "The instrument sent something Studio cannot read: {}",
            &[&e.to_string()],
        )
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Phase {
    /// No program, or one that only described itself.
    #[default]
    Idle,
    Connecting,
    Measuring,
}

/// An instrument of the scope, with its program while it is used.
#[derive(Default)]
pub struct Live {
    pub config: Config,
    runner: Option<Runner>,
    description: Option<Description>,
    connected: Option<Connected>,
    phase: Phase,
    /// The user wants it connected: a lost one is tried again.
    wanted: bool,
    /// The settings it was connected with.
    used: BTreeMap<String, String>,
    asked: Option<Instant>,
    retry: Option<Instant>,
    /// The program would not start or ended: not again before the user asks.
    given_up: bool,
    /// Added just now: its channels go into the scope when it answers the first time.
    fresh: bool,
    problem: String,
    source: Source,
    clock: ToolClock,
}

impl Live {
    fn new(config: Config) -> Self {
        Self {
            config,
            ..Default::default()
        }
    }

    fn setting(&self, id: &str) -> Option<String> {
        let setting = self
            .description
            .as_ref()?
            .settings
            .iter()
            .find(|s| s.id == id)?;
        Some(
            self.config
                .settings
                .get(id)
                .unwrap_or(&setting.standard)
                .clone(),
        )
    }

    /// A setting that depends on another is shown while that one says so.
    fn is_shown(&self, setting: &Setting) -> bool {
        setting.shown_when.as_ref().is_none_or(|when| {
            self.setting(&when.setting)
                .is_some_and(|value| when.values.contains(&value))
        })
    }

    fn all_settings(&self) -> BTreeMap<String, String> {
        let settings = self.description.iter().flat_map(|d| &d.settings);
        settings
            .filter_map(|s| Some((s.id.clone(), self.setting(&s.id)?)))
            .collect()
    }

    fn period(&self) -> Option<f64> {
        let connected = self.connected.as_ref()?;
        Some(
            self.config
                .period_s
                .filter(|p| connected.periods_s.contains(p))
                .unwrap_or(connected.period_s),
        )
    }

    fn column(&self, id: &str) -> Option<usize> {
        self.connected
            .as_ref()?
            .channels
            .iter()
            .position(|c| c.id == id)
    }

    fn send(&mut self, request: Request) {
        if let Some(runner) = &self.runner {
            // A program that ended says so by its other end.
            let _ = runner.requests.send(request);
        }
    }

    fn connect(&mut self) {
        self.wanted = true;
        self.given_up = false;
        self.retry = None;
        self.problem.clear();
        self.lost();
        if self.description.is_some() && self.runner.is_some() {
            self.used = self.all_settings();
            self.phase = Phase::Connecting;
            self.asked = Some(Instant::now());
            self.send(Request::Connect(Connect {
                settings: self.used.clone(),
            }));
        }
    }

    fn disconnect(&mut self) {
        self.lost();
        self.wanted = false;
        self.retry = None;
        self.runner = None;
        self.asked = None;
        self.problem.clear();
    }

    fn lost(&mut self) {
        self.phase = Phase::Idle;
        self.source.alive = false;
    }

    /// Asks for all its channels, from now on.
    fn measure(&mut self) {
        let (Some(period_s), Some(connected)) = (self.period(), &self.connected) else {
            return;
        };
        let channels: Vec<String> = connected.channels.iter().map(|c| c.id.clone()).collect();
        self.source = Source::begin(channels.len(), (period_s * 1e9) as i64);
        self.clock = Default::default();
        self.phase = Phase::Measuring;
        self.asked = None;
        self.send(Request::Start(Start { channels, period_s }));
    }

    /// The contact is gone, or was never made: tries again when it had been there.
    fn failed(&mut self, why: String, program_ended: bool) {
        let had =
            self.phase == Phase::Measuring || self.retry.is_some() || self.connected.is_some();
        self.problem = why;
        self.asked = None;
        self.lost();
        if program_ended {
            self.runner = None;
        }
        if self.wanted && had {
            self.retry = Some(Instant::now() + RETRY);
        } else {
            self.wanted = false;
            self.given_up = program_ended;
        }
    }

    /// Starts and connects what is wanted, and takes what has come.
    fn tick(&mut self, ctx: &egui::Context, tools: &[Installed], shown: bool) {
        let now = Instant::now();
        if self.retry.is_some_and(|at| now >= at) {
            // `retry` stays until it answers, so another failure tries again.
            self.retry = Some(now + TIMEOUT + RETRY);
            if self.runner.is_some() {
                self.phase = Phase::Connecting;
                self.asked = Some(now);
                self.send(Request::Connect(Connect {
                    settings: self.used.clone(),
                }));
            } else {
                self.start(ctx, tools);
            }
        } else if self.runner.is_none()
            && self.retry.is_none()
            && !self.given_up
            && (self.wanted || shown)
        {
            self.start(ctx, tools);
        }
        if let Some(at) = self.retry {
            ctx.request_repaint_after(at.saturating_duration_since(now));
        }
        while let Some(received) = self
            .runner
            .as_ref()
            .and_then(|r| r.messages.try_recv().ok())
        {
            match received {
                (at, Ok(message)) => self.take(message, pc_ns(at)),
                (_, Err(why)) => self.failed(why, true),
            }
        }
        if self
            .asked
            .is_some_and(|at| now.duration_since(at) > TIMEOUT)
        {
            self.failed(
                format(
                    "The instrument did not answer within {} s.",
                    &[&TIMEOUT.as_secs().to_string()],
                ),
                true,
            );
        }
        if self.asked.is_some() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn start(&mut self, ctx: &egui::Context, tools: &[Installed]) {
        let started = tools
            .iter()
            .find(|t| t.key == self.config.tool)
            .ok_or_else(|| {
                format(
                    "The extension for this instrument is not installed: {}",
                    &[&self.config.tool],
                )
            })
            .and_then(|tool| Runner::start(tool, ctx));
        match started {
            Ok(runner) => {
                self.runner = Some(runner);
                self.asked = Some(Instant::now());
                self.send(Request::Describe(Describe {
                    format: instrument::FORMAT,
                    language: crate::i18n::code().into(),
                }));
            }
            Err(why) => self.failed(why, true),
        }
    }

    fn take(&mut self, message: Message, arrived: i64) {
        match message {
            Message::Description(description) => {
                self.asked = None;
                match description.check() {
                    Ok(()) => {
                        self.description = Some(description);
                        if self.wanted {
                            let retry = self.retry;
                            self.connect();
                            self.retry = retry;
                        }
                    }
                    Err(why) => self.failed(why, true),
                }
            }
            Message::Connected(connected) => match connected.check() {
                Ok(()) => {
                    self.connected = Some(connected);
                    self.retry = None;
                    self.problem.clear();
                    self.measure();
                }
                Err(why) => self.failed(why, true),
            },
            Message::Samples(samples) => {
                // Those from before a new start have other channels or another period.
                if self.phase != Phase::Measuring {
                    return;
                }
                if let Err(why) = samples.check(self.source.columns.len()) {
                    return self.failed(why, true);
                }
                let ns = |s: f64| (s * 1e9) as i64;
                let (offset, anew) = self.clock.offset(ns(samples.now_s), arrived);
                if anew {
                    self.source.forget(i64::MAX);
                }
                self.source.uncertainty = ns(samples.uncertainty_s);
                self.source.push(
                    samples.times_s.iter().map(|t| ns(*t) + offset),
                    &samples.values,
                    arrived,
                );
            }
            Message::Stopped => {}
            Message::Error(why) => self.failed(why, false),
        }
    }

    /// The newest value of a channel.
    fn newest(&self, column: usize) -> Option<f64> {
        self.source
            .columns
            .get(column)
            .filter(|_| self.phase == Phase::Measuring)?
            .back()
            .copied()
    }

    fn state(&self) -> (&'static str, egui::Color32) {
        match self.phase {
            Phase::Measuring => (tr("Measuring"), crate::theme::success()),
            _ if self.retry.is_some() => (tr("Lost, trying again"), crate::theme::error()),
            _ if self.wanted => (tr("Connecting…"), crate::theme::warning()),
            _ if !self.problem.is_empty() => (tr("Not connected"), crate::theme::error()),
            _ => (tr("Not connected"), crate::theme::muted()),
        }
    }
}

/// The instruments of a PLC's scope.
#[derive(Default)]
pub struct Instruments {
    pub list: Vec<Live>,
    tools: Option<(Instant, &'static str, Vec<Installed>)>,
    /// The one whose settings are open.
    open: Option<usize>,
    /// Its name while it is written.
    draft: Option<String>,
    /// Puts the rows together while a recording has instruments.
    join: Option<Join>,
    /// How far the PLC's and the instruments' times may be apart in what is shown (ns); the
    /// inner none: not known.
    apart: Option<Option<i64>>,
}

impl Instruments {
    pub fn configs(&self) -> Vec<Config> {
        self.list.iter().map(|live| live.config.clone()).collect()
    }
    pub fn set(&mut self, configs: Vec<Config>) {
        *self = Self {
            list: configs
                .into_iter()
                .take(MAX_INSTRUMENTS)
                .map(Live::new)
                .collect(),
            ..Default::default()
        };
    }

    fn tools(&mut self) -> &[Installed] {
        let language = crate::i18n::code();
        if !self
            .tools
            .as_ref()
            .is_some_and(|(at, l, _)| *l == language && at.elapsed() < Duration::from_secs(5))
        {
            self.tools = Some((
                Instant::now(),
                language,
                crate::scope_analysis::installed_instruments(),
            ));
        }
        &self.tools.as_ref().expect("set above").2
    }

    fn position(&self, name: &str) -> Option<usize> {
        self.list.iter().position(|live| live.config.name == name)
    }

    fn free_name(&self) -> String {
        (1..)
            .map(|n| format!("{}{n}", tr("Instrument")))
            .find(|name| self.position(name).is_none())
            .unwrap_or_default()
    }
}

/// Why `name` cannot be an instrument's name; `taken` says what else has it.
fn choice_box(
    ui: &mut egui::Ui,
    id: impl egui::AsIdSalt,
    width: f32,
    choices: &[Choice],
    value: &mut String,
) {
    let shown = choices
        .iter()
        .find(|c| c.value == *value)
        .map_or(value.as_str(), |c| c.name.as_str())
        .to_owned();
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .truncate()
        .selected_text(shown)
        .show_ui(ui, |ui| {
            for choice in choices {
                ui.selectable_value(value, choice.value.clone(), &choice.name);
            }
        });
}

/// The rows of a table setting: a field or a choice per cell, and a button for another row.
fn table(ui: &mut egui::Ui, setting: &Setting, columns: &[Column], value: &mut String) {
    let mut rows = table_rows(value, columns.len());
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(&setting.name).strong());
        if ui
            .add_enabled(
                rows.len() < instrument::MAX_ROWS,
                egui::Button::new(tr("+ Row")),
            )
            .clicked()
        {
            rows.push(columns.iter().map(|c| c.standard.clone()).collect());
        }
    });
    if !setting.hint.is_empty() {
        crate::theme::note(ui, setting.hint.as_str());
    }
    // A question is long, a unit is short: the last text column gets the room of three.
    let width = |n: usize| match (&columns[n].choices[..], columns.len()) {
        ([], 1..=3) if n + 1 == columns.len() => 230.,
        ([], _) if n == 0 => 120.,
        ([], _) => 58.,
        _ => 150.,
    };
    let mut removed = None;
    if !rows.is_empty() {
        egui::ScrollArea::vertical()
            .id_salt(&setting.id)
            .max_height(230.)
            .show(ui, |ui| {
                egui::Grid::new(("instrument-table", &setting.id))
                    .spacing([6., 5.])
                    .show(ui, |ui| {
                        for (n, column) in columns.iter().enumerate() {
                            // The heading holds the width the fields get.
                            ui.vertical(|ui| {
                                ui.set_min_width(width(n));
                                let label = crate::theme::column(ui, &column.name);
                                if !column.hint.is_empty() {
                                    label.on_hover_text(&column.hint);
                                }
                            });
                        }
                        ui.end_row();
                        for (at, row) in rows.iter_mut().enumerate() {
                            for (n, column) in columns.iter().enumerate() {
                                if column.choices.is_empty() {
                                    let field = crate::theme::field(&mut row[n]);
                                    let field = ui.add(field.desired_width(width(n)));
                                    if !column.hint.is_empty() {
                                        field.on_hover_text(&column.hint);
                                    }
                                } else {
                                    let id = ("cell", at, n);
                                    choice_box(ui, id, width(n), &column.choices, &mut row[n]);
                                }
                            }
                            if ui.button("×").on_hover_text(tr("Remove the row")).clicked() {
                                removed = Some(at);
                            }
                            ui.end_row();
                        }
                    });
            });
    }
    if let Some(at) = removed {
        rows.remove(at);
    }
    *value = table_text(&rows);
}

fn name_problem(name: &str, taken: bool) -> Option<&'static str> {
    if name.is_empty()
        || name.chars().count() > 40
        || name.trim() != name
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | ' '))
    {
        return Some(tr("A name has 1 to 40 letters, digits, spaces, - and _."));
    }
    taken.then(|| tr("Something else has this name."))
}

/// Puts the PLC's and the instruments' samples together to rows.
struct Join {
    /// The instrument that gives the rows while it measures; none: the PLC.
    master: Option<String>,
    /// Without the PLC.
    local: bool,
    began: i64,
    clock: PlcClock,
    /// The PLC's samples on this computer's clock, and each one's own time.
    plc: Source,
    stamps: VecDeque<u64>,
    /// Blocks that came before the clock was known.
    early: Vec<(ScopeData, i64)>,
    /// A triggered window waiting for the instruments.
    window: Option<ScopeData>,
    /// When the last read without a window was sent.
    without: Option<i64>,
    /// Told to the scope with the next rows.
    news: ScopeData,
    ended: bool,
    /// The last row, on this computer's clock and on the scope's axis.
    done: i64,
    last_ns: Option<u64>,
}

/// Where a channel's values come from.
#[derive(Clone, Copy)]
enum From {
    Plc(usize),
    Instrument(usize, usize),
    Nowhere,
}

impl Join {
    /// An answer of the PLC to a read sent at `sent`.
    fn take(&mut self, data: ScopeData, sent: i64, now: i64, triggered: bool) {
        self.ended |= !data.running;
        self.news.running = data.running;
        self.news.lost += data.lost;
        self.news.armed = data.armed;
        self.news.message = data.message.clone().or(self.news.message.take());
        let newest = data.times_ns.last().map(|t| *t as i64);
        let period = self.plc.period;
        if triggered {
            if let (Some(last), true) = (newest, data.trigger_ns.is_some()) {
                // The window was not ready at the read before, unless that brought another one.
                self.clock.add(
                    self.without.take().map(|sent| sent - last - period),
                    now - last,
                    now,
                );
                self.window = Some(data);
            } else {
                self.without = Some(sent);
            }
            return;
        }
        self.news.events.extend(data.events.iter().cloned());
        let Some(last) = newest else { return };
        // A full answer has more behind it, so its last sample is not the newest.
        let whole = data.running && data.times_ns.len() < MAX_SCOPE_READ as usize && period > 0;
        self.clock
            .add(whole.then_some(sent - last - period), now - last, now);
        self.early.push((data, now));
        if self.clock.ready() || self.ended {
            let offset = self.clock.offset();
            for (block, arrived) in self.early.drain(..) {
                let before = self.plc.times.back().copied().unwrap_or(i64::MIN);
                self.plc.push(
                    block.times_ns.iter().map(|t| *t as i64 + offset),
                    &block.values,
                    arrived,
                );
                // One stamp per sample that was taken.
                let kept = block
                    .times_ns
                    .iter()
                    .filter(|t| **t as i64 + offset > before);
                self.stamps.extend(kept);
            }
        }
    }

    fn forget(&mut self, before: i64) {
        self.plc.forget(before);
        let extra = self.stamps.len() - self.plc.times.len().min(self.stamps.len());
        self.stamps.drain(..extra);
    }
}

impl Scope {
    /// How many channels are the PLC's: the first ones, before the instruments'.
    pub(super) fn plc(&self) -> usize {
        self.channels
            .iter()
            .take_while(|c| c.math.is_none() && c.instrument.is_none())
            .count()
    }

    /// The recording has no channels from the PLC and needs no runtime.
    pub(super) fn local(&self) -> bool {
        self.instruments
            .join
            .as_ref()
            .is_some_and(|join| join.local)
    }

    /// A recording can start without a runtime: only instruments, and one of them measures.
    pub(super) fn can_record_alone(&self) -> bool {
        self.plc() == 0
            && self
                .instrument_sources()
                .iter()
                .any(|i| self.instruments.list[*i].phase == Phase::Measuring)
    }

    /// The instruments that have channels here.
    fn instrument_sources(&self) -> Vec<usize> {
        let mut found: Vec<usize> = self
            .channels
            .iter()
            .filter_map(|c| self.instruments.position(c.instrument.as_deref()?))
            .collect();
        found.sort_unstable();
        found.dedup();
        found
    }

    /// Every frame, also while the scope is not shown.
    pub fn instruments_tick(&mut self, ctx: &egui::Context) {
        if self.instruments.list.is_empty() {
            return;
        }
        let open = self.instruments.open;
        let tools = if self
            .instruments
            .list
            .iter()
            .enumerate()
            .any(|(i, live)| live.runner.is_none() && (live.wanted || open == Some(i)))
        {
            self.instruments.tools().to_vec()
        } else {
            Vec::new()
        };
        for (index, live) in self.instruments.list.iter_mut().enumerate() {
            live.tick(ctx, &tools, open == Some(index));
        }
        for index in 0..self.instruments.list.len() {
            if self.instruments.list[index].fresh
                && self.instruments.list[index].connected.is_some()
            {
                self.instruments.list[index].fresh = false;
                self.add_all_from(index);
            }
        }
        let now = pc_ns(Instant::now());
        // A recording that starts while a clock is still being found, would have a step in it.
        let finding = self.can_record_alone()
            && self.instrument_sources().iter().any(|i| {
                let live = &self.instruments.list[*i];
                live.phase == Phase::Measuring && !live.clock.ready(now)
            });
        if self.start_requested
            && self.plc() == 0
            && self.instruments.join.is_none()
            && !self.recording()
            && !finding
        {
            self.start_requested = false;
            self.start_alone(now);
        }
        if self.local() && std::mem::take(&mut self.stop_requested) {
            if let Some(join) = &mut self.instruments.join {
                join.ended = true;
                join.news.running = false;
            }
        }
        self.join_rows(now);
        let keep = if self.triggered && self.recording() {
            KEEP_TRIGGERED
        } else {
            KEEP
        };
        for live in &mut self.instruments.list {
            live.source.forget(now - keep);
        }
    }

    fn start_alone(&mut self, now: i64) {
        if !self.can_record_alone() {
            self.message = tr("Connect an instrument and tick its channels first.").into();
            return;
        }
        self.triggered = false;
        self.show_level = false;
        self.frame_reason = None;
        self.begin(ScopeStarted {
            recording: 0,
            task: String::new(),
            period_ns: 0,
            every: 1,
            samples: 0,
        });
        self.recording_id = None;
        self.begin_join(0, true, now);
    }

    /// Called when a recording has started with the PLC (`plc_period`, 0 when it is not even),
    /// or without it.
    pub(super) fn begin_join(&mut self, plc_period: u64, local: bool, now: i64) {
        self.instruments.join = None;
        self.instruments.apart = None;
        let used = self.instrument_sources();
        if self.recorded() == self.plc() {
            return;
        }
        let plc_period = plc_period as i64;
        let fastest = used
            .iter()
            .map(|i| &self.instruments.list[*i])
            .filter(|live| live.phase == Phase::Measuring)
            .min_by_key(|live| live.source.period);
        let master = fastest.filter(|live| {
            local || (!self.triggered && (plc_period == 0 || live.source.period < plc_period))
        });
        if let Some(live) = master {
            self.source = (live.config.name.clone(), live.source.period as u64);
        }
        let master = master.map(|live| live.config.name.clone());
        self.instruments.join = Some(Join {
            // The first samples of the PLC may be a little older than the answer that it started.
            done: if master.is_some() {
                now
            } else {
                now - 2 * SECOND
            },
            master,
            local,
            began: now,
            clock: Default::default(),
            plc: Source::begin(self.plc(), plc_period),
            stamps: VecDeque::new(),
            early: Vec::new(),
            window: None,
            without: None,
            news: ScopeData {
                running: true,
                ..Default::default()
            },
            ended: false,
            last_ns: None,
        });
    }

    pub(super) fn begin_join_now(&mut self, plc_period: u64) {
        self.begin_join(plc_period, false, pc_ns(Instant::now()));
    }

    /// Samples from the PLC: straight into the scope, or to be put together with the
    /// instruments'.
    pub(super) fn take_samples(&mut self, data: ScopeData, sent: Option<Instant>) {
        let now = pc_ns(Instant::now());
        self.take_samples_at(data, sent.map_or(now, pc_ns), now);
    }

    fn take_samples_at(&mut self, data: ScopeData, sent: i64, now: i64) {
        if self.instruments.join.is_none() {
            return self.append(data);
        }
        if let State::Recording { after, .. } = &mut self.state {
            *after = data.next;
        }
        // Two windows close together: the first does not wait any longer.
        if data.trigger_ns.is_some() {
            self.join_window(now, true);
        }
        let triggered = self.triggered;
        if let Some(join) = &mut self.instruments.join {
            join.take(data, sent, now, triggered);
        }
        self.join_rows(now);
    }

    /// Where each recorded channel's values come from.
    fn origins(&self) -> Vec<From> {
        let plc = self.plc();
        self.channels[..self.recorded()]
            .iter()
            .enumerate()
            .map(|(index, channel)| {
                let Some(name) = channel.instrument.as_deref() else {
                    return if index < plc {
                        From::Plc(index)
                    } else {
                        From::Nowhere
                    };
                };
                let live = self.instruments.position(name);
                let column = live.and_then(|i| {
                    self.instruments.list[i].column(channel.path.get(name.len() + 1..)?)
                });
                live.zip(column).map_or(From::Nowhere, |(live, column)| {
                    From::Instrument(live, column)
                })
            })
            .collect()
    }

    /// Gives the scope the rows that are complete.
    fn join_rows(&mut self, now: i64) {
        if !self.recording() {
            self.instruments.join = None;
            return;
        }
        if self.triggered {
            let ended = self
                .instruments
                .join
                .as_ref()
                .is_some_and(|join| join.ended);
            return self.join_window(now, ended);
        }
        let Some(mut join) = self.instruments.join.take() else {
            return;
        };
        let origins = self.origins();
        let list = &self.instruments.list;
        // While the master is gone, the PLC's samples are the rows.
        let master = join
            .master
            .as_deref()
            .and_then(|name| self.instruments.position(name))
            .filter(|i| list[*i].source.alive || join.local);
        let source = master.map_or(&join.plc, |i| &list[i].source);
        let mut others: Vec<&Source> = self
            .instrument_sources()
            .into_iter()
            .filter(|i| master != Some(*i))
            .map(|i| &list[i].source)
            .collect();
        if master.is_some() && !join.local {
            others.push(&join.plc);
        }
        let ready = join.local || join.clock.ready() || join.ended;
        let offset = if join.local {
            join.began
        } else {
            join.clock.offset()
        };
        let mut news = std::mem::replace(
            &mut join.news,
            ScopeData {
                running: true,
                ..Default::default()
            },
        );
        news.values = vec![Vec::new(); origins.len()];
        let first = source.times.partition_point(|t| *t <= join.done);
        for row in first..source.times.len() {
            let t = source.times[row];
            if !ready || !(join.ended || others.iter().all(|other| other.settled(t, now))) {
                break;
            }
            join.done = t;
            // The PLC's rows keep its own times.
            let ns = if master.is_none() {
                join.stamps.get(row).copied()
            } else {
                u64::try_from(t - offset).ok()
            };
            let Some(ns) = ns.filter(|ns| join.last_ns.is_none_or(|last| *ns > last)) else {
                continue;
            };
            join.last_ns = Some(ns);
            news.times_ns.push(ns);
            for (column, from) in news.values.iter_mut().zip(&origins) {
                column.push(match *from {
                    From::Plc(i) if master.is_none() => join.plc.columns[i][row],
                    From::Plc(i) => join.plc.held(i, t),
                    From::Instrument(i, c) if master == Some(i) => list[i].source.columns[c][row],
                    From::Instrument(i, c) => list[i].source.held(c, t),
                    From::Nowhere => f64::NAN,
                });
            }
        }
        if !join.local {
            self.instruments.apart = Some(self.apart(&join));
        }
        let ended = join.ended;
        let before = now - KEEP;
        join.forget(before);
        if ended {
            self.instruments.join = None;
        } else {
            self.instruments.join = Some(join);
            if news.times_ns.is_empty() && news.events.is_empty() && news.lost == 0 {
                // The armed state and a message come along with the next rows.
                return;
            }
        }
        self.add_rows(news);
    }

    /// How far apart the clocks may be: what is not known of the PLC's, and the most any
    /// instrument says of its own.
    fn apart(&self, join: &Join) -> Option<i64> {
        let theirs = self
            .instrument_sources()
            .into_iter()
            .map(|i| self.instruments.list[i].source.uncertainty)
            .max()
            .unwrap_or(0);
        Some(join.clock.estimate().1? + theirs)
    }

    /// A triggered window with the instruments' values, once they have come (`flush`: at once).
    fn join_window(&mut self, now: i64, flush: bool) {
        let Some(mut join) = self.instruments.join.take() else {
            return;
        };
        let offset = join.clock.offset();
        let sources = self.instrument_sources();
        let complete = |window: &ScopeData| {
            let last = window.times_ns.last().map_or(0, |t| *t as i64) + offset;
            sources
                .iter()
                .all(|i| self.instruments.list[*i].source.settled(last, now))
        };
        let window = if flush || join.window.as_ref().is_some_and(complete) {
            join.window.take()
        } else {
            None
        };
        let (armed, ended) = (join.news.armed, join.ended);
        if window.is_some() {
            self.instruments.apart = Some(self.apart(&join));
        }
        if !ended {
            self.instruments.join = Some(join);
        }
        if let Some(mut window) = window {
            for from in self.origins().into_iter().skip(self.plc()) {
                window.values.push(match from {
                    From::Instrument(i, column) => window
                        .times_ns
                        .iter()
                        .map(|t| {
                            self.instruments.list[i]
                                .source
                                .held(column, *t as i64 + offset)
                        })
                        .collect(),
                    _ => vec![f64::NAN; window.times_ns.len()],
                });
            }
            window.running = !ended;
            window.armed = armed;
            self.add_rows(window);
        } else if ended {
            self.add_rows(ScopeData {
                running: false,
                armed,
                ..Default::default()
            });
        } else {
            self.armed = armed;
        }
    }

    fn add_rows(&mut self, mut data: ScopeData) {
        if let State::Recording { after, .. } = &self.state {
            data.next = *after;
        }
        self.append(data);
    }

    /// Rows about the instruments for the recording information.
    pub(super) fn instrument_info(&self) -> Option<(&'static str, String)> {
        let apart = self.instruments.apart?;
        Some((
            "PLC and instrument apart",
            match apart {
                Some(ns) => format(
                    "up to {} ms",
                    &[&super::significant((ns as f64 / 1e6).max(0.1))],
                ),
                None => tr("not known").to_owned(),
            },
        ))
    }

    fn add_all_from(&mut self, index: usize) {
        let count = self.instruments.list[index]
            .connected
            .as_ref()
            .map_or(0, |c| c.channels.len());
        for column in 0..count.min(8) {
            self.add_from(index, column);
        }
    }

    /// Adds a channel of an instrument, after the PLC's.
    fn add_from(&mut self, index: usize, column: usize) {
        let live = &self.instruments.list[index];
        let Some(from) = live.connected.as_ref().and_then(|c| c.channels.get(column)) else {
            return;
        };
        let path = format!("{}.{}", live.config.name, from.id);
        if self.recording() || self.channels.iter().any(|c| c.path == path) {
            return;
        }
        let at = self.recorded();
        if at - self.plc() >= MAX_INSTRUMENT_CHANNELS {
            self.message = format(
                "A recording has at most {} channels from instruments.",
                &[&MAX_INSTRUMENT_CHANNELS.to_string()],
            );
            return;
        }
        let kind = if from.on_off { "BOOL" } else { "REAL" };
        let channel = Channel {
            instrument: Some(live.config.name.clone()),
            unit: from.unit.clone(),
            ..Channel::new(&path, kind)
        };
        self.insert(at, channel);
    }

    /// The instruments over the channels: their state, and their channels to tick.
    pub(super) fn instruments_ui(&mut self, ui: &mut egui::Ui) {
        let recording = self.recording();
        let mut add = None;
        ui.horizontal(|ui| {
            if !self.instruments.list.is_empty() {
                ui.label(egui::RichText::new(tr("Instruments")).strong());
            }
            ui.add_enabled_ui(!recording && self.instruments.list.len() < MAX_INSTRUMENTS, |ui| {
                procerion_ui::menu::button(ui, tr("+ Instrument"), |ui| {
                    let tools = self.instruments.tools();
                    for tool in tools {
                        if ui.button(&tool.name).on_hover_text(&tool.description).clicked() {
                            add = Some(tool.key.clone());
                            procerion_ui::menu::close(ui);
                        }
                    }
                    if tools.is_empty() {
                        ui.set_max_width(280.);
                        ui.label(tr("No extension for instruments is installed. They are on the page Extensions, under Scope and analysis."));
                    }
                })
                .response
                .on_hover_text(tr("Measurements from an instrument as channels, beside the PLC's or alone"));
            });
        });
        if let Some(tool) = add {
            let name = self.instruments.free_name();
            self.instruments.list.push(Live {
                fresh: true,
                ..Live::new(Config {
                    name,
                    tool,
                    ..Default::default()
                })
            });
            self.instruments.open = Some(self.instruments.list.len() - 1);
        }
        let (mut remove, mut toggle) = (None, None);
        for index in 0..self.instruments.list.len() {
            let live = &mut self.instruments.list[index];
            let frame = egui::Frame::new()
                .inner_margin(egui::Margin {
                    left: 8,
                    right: 4,
                    top: 4,
                    bottom: 5,
                })
                .corner_radius(4.)
                .stroke(egui::Stroke::new(
                    1_f32,
                    crate::theme::border().gamma_multiply(0.7),
                ));
            frame.show(ui, |ui| {
                ui.set_width((ui.available_width() - 6.).max(80.));
                let (state, tint) = live.state();
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("●").color(tint))
                        .on_hover_text(state);
                    let room = (ui.available_width() - 76.).max(40.);
                    ui.scope(|ui| {
                        ui.set_max_width(room);
                        ui.vertical(|ui| {
                            ui.add(
                                egui::Label::new(egui::RichText::new(&live.config.name).strong())
                                    .truncate(),
                            );
                            let identity = live
                                .connected
                                .as_ref()
                                .filter(|_| live.phase == Phase::Measuring)
                                .map_or(state, |c| c.identity.as_str());
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(identity)
                                        .small()
                                        .color(crate::theme::muted()),
                                )
                                .truncate(),
                            )
                            .on_hover_text(identity);
                        });
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        if ui
                            .add_enabled(!recording, IconButton::new(Glyph::Remove, ""))
                            .on_hover_text(tr("Remove the instrument and its channels"))
                            .clicked()
                        {
                            remove = Some(index);
                        }
                        if ui
                            .add(
                                IconButton::new(Glyph::Settings, "")
                                    .selected(self.instruments.open == Some(index)),
                            )
                            .on_hover_text(tr("Address, settings and how often it measures"))
                            .clicked()
                        {
                            self.instruments.open = if self.instruments.open == Some(index) {
                                None
                            } else {
                                Some(index)
                            };
                        }
                    });
                });
                if !live.problem.is_empty() {
                    ui.label(
                        egui::RichText::new(&live.problem)
                            .small()
                            .color(crate::theme::error()),
                    );
                }
                if !live.wanted {
                    if ui.button(tr("Connect")).clicked() {
                        live.connect();
                    }
                    return;
                }
                for (column, channel) in live
                    .connected
                    .iter()
                    .flat_map(|c| c.channels.iter().enumerate())
                {
                    let path = format!("{}.{}", live.config.name, channel.id);
                    let mut chosen = self.channels.iter().any(|c| c.path == path);
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(!recording, |ui| {
                            if ui.checkbox(&mut chosen, "").on_hover_text(&path).changed() {
                                toggle = Some((index, column, path.clone(), chosen));
                            }
                        });
                        let value = live.newest(column).filter(|v| v.is_finite()).map_or_else(
                            || "—".to_owned(),
                            |v| super::value_text(if channel.on_off { "BOOL" } else { "REAL" }, v),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(&channel.unit)
                                    .small()
                                    .color(crate::theme::muted()),
                            );
                            ui.monospace(value);
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&channel.name).small(),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                        });
                    });
                }
            });
            ui.add_space(3.);
        }
        if let Some((index, column, path, chosen)) = toggle {
            if chosen {
                self.add_from(index, column);
            } else if let Some(at) = self.channels.iter().position(|c| c.path == path) {
                self.remove(at);
            }
        }
        if let Some(index) = remove {
            let name = self.instruments.list.remove(index).config.name;
            self.instruments.open = None;
            while let Some(at) = self
                .channels
                .iter()
                .position(|c| c.instrument.as_deref() == Some(name.as_str()))
            {
                self.remove(at);
            }
        }
        self.instrument_window(ui.ctx());
        if !self.instruments.list.is_empty() {
            ui.separator();
        }
    }

    /// The settings of the instrument chosen.
    fn instrument_window(&mut self, ctx: &egui::Context) {
        let recording = self.recording();
        let Some(index) = self
            .instruments
            .open
            .filter(|i| *i < self.instruments.list.len())
        else {
            return;
        };
        let old = self.instruments.list[index].config.name.clone();
        let mut name = self.instruments.draft.take().unwrap_or_else(|| old.clone());
        let mut writing = false;
        let mut open = true;
        let tool = self.instruments.list[index].config.tool.clone();
        let title = self
            .instruments
            .tools()
            .iter()
            .find(|t| t.key == tool)
            .map_or_else(|| tr("Instrument").to_owned(), |t| t.name.clone());
        egui::Window::new(title).id(egui::Id::unique(("instrument", self.id))).open(&mut open).collapsible(false).resizable(false).default_width(380.).show(ctx, |ui| {
            let live = &mut self.instruments.list[index];
            egui::Grid::new("instrument-settings").num_columns(2).spacing([10., 7.]).show(ui, |ui| {
                ui.label(tr("Name"));
                writing = ui
                    .add_enabled(!recording, crate::theme::field(&mut name).desired_width(232.))
                    .on_hover_text(tr("The channels are called <name>.<channel>, for example in a math channel."))
                    .has_focus();
                ui.end_row();
                for setting in live.description.iter().flat_map(|d| &d.settings) {
                    if matches!(setting.kind, SettingKind::Table(_)) || !live.is_shown(setting) {
                        continue;
                    }
                    let label = ui.label(&setting.name);
                    if !setting.hint.is_empty() {
                        label.on_hover_text(&setting.hint);
                    }
                    let mut value = live.config.settings.get(&setting.id).unwrap_or(&setting.standard).clone();
                    ui.add_enabled_ui(!recording, |ui| match &setting.kind {
                        SettingKind::Text => {
                            ui.add(crate::theme::field(&mut value).desired_width(232.).hint_text(crate::theme::hint(&setting.hint)));
                        }
                        SettingKind::Number(low, high) => {
                            let mut number = value.parse::<f64>().unwrap_or(*low);
                            if ui.add(egui::DragValue::new(&mut number).range(*low..=*high).speed((high - low) / 500.)).on_hover_text(&setting.hint).changed() {
                                value = number.to_string();
                            }
                        }
                        SettingKind::Choice(choices) => choice_box(ui, &setting.id, 230., choices, &mut value),
                        SettingKind::Table(_) => {}
                    });
                    if value == setting.standard {
                        live.config.settings.remove(&setting.id);
                    } else {
                        live.config.settings.insert(setting.id.clone(), value);
                    }
                    ui.end_row();
                }
                if let Some(period) = live.period() {
                    ui.label(tr("Measures every"));
                    let mut chosen = period;
                    ui.add_enabled_ui(!recording, |ui| {
                        egui::ComboBox::from_id_salt("instrument-period").selected_text(super::time_text(period, period)).show_ui(ui, |ui| {
                            for choice in live.connected.iter().flat_map(|c| &c.periods_s) {
                                ui.selectable_value(&mut chosen, *choice, super::time_text(*choice, *choice));
                            }
                        });
                    });
                    ui.end_row();
                    if chosen != period {
                        live.config.period_s = Some(chosen);
                        if live.phase == Phase::Measuring {
                            live.measure();
                        }
                    }
                }
            });
            for setting in live.description.iter().flat_map(|d| &d.settings) {
                let SettingKind::Table(columns) = &setting.kind else { continue };
                if !live.is_shown(setting) {
                    continue;
                }
                let mut value = live.config.settings.get(&setting.id).unwrap_or(&setting.standard).clone();
                ui.add_space(6.);
                ui.add_enabled_ui(!recording, |ui| table(ui, setting, columns, &mut value));
                if value == setting.standard {
                    live.config.settings.remove(&setting.id);
                } else {
                    live.config.settings.insert(setting.id.clone(), value);
                }
            }
            let (state, tint) = live.state();
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("●").color(tint));
                ui.label(live.connected.as_ref().filter(|_| live.phase == Phase::Measuring).map_or(state, |c| c.identity.as_str()));
            });
            if !live.problem.is_empty() {
                ui.add(egui::Label::new(egui::RichText::new(&live.problem).color(crate::theme::error())).wrap());
            }
            ui.add_space(4.);
            crate::page::dialog_buttons(ui, |ui| {
                let changed = live.wanted && live.description.is_some() && live.all_settings() != live.used;
                if !live.wanted || changed {
                    let label = tr(if live.wanted { "Connect again" } else { "Connect" });
                    if crate::page::primary(ui, !recording && (live.description.is_some() || live.given_up), label).clicked() {
                        live.connect();
                    }
                }
                if live.wanted && ui.add_enabled(!recording, egui::Button::new(tr("Disconnect"))).clicked() {
                    live.disconnect();
                }
            });
        });
        if !open {
            self.instruments.open = None;
        }
        if open && writing {
            self.instruments.draft = Some(name);
        } else if name != old {
            self.rename_instrument(index, &name);
        }
    }

    /// Gives an instrument another name, and its channels with it.
    fn rename_instrument(&mut self, index: usize, name: &str) {
        let old = self.instruments.list[index].config.name.clone();
        let prefix = format!("{name}.").to_uppercase();
        let taken =
            self.instruments.list.iter().enumerate().any(|(i, live)| {
                i != index && live.config.name.to_uppercase() == name.to_uppercase()
            }) || self
                .variables
                .iter()
                .any(|(path, _)| path.to_uppercase().starts_with(&prefix));
        // An expression names its channels; it would lose them.
        if self
            .channels
            .iter()
            .any(|c| c.math.is_some() && c.path.contains(&old))
        {
            self.message =
                tr("Remove the math channels that use the instrument before you rename it.").into();
            return;
        }
        if let Some(problem) = name_problem(name, taken) {
            self.message = problem.into();
            return;
        }
        for channel in &mut self.channels {
            if channel.instrument.as_deref() == Some(old.as_str()) {
                channel.path = format!("{name}{}", &channel.path[old.len()..]);
                channel.instrument = Some(name.to_owned());
            }
        }
        self.instruments.list[index].config.name = name.to_owned();
        self.message.clear();
    }
}

#[cfg(test)]
impl Scope {
    /// The simulated air meter of the installed package, connected with its channels.
    pub(crate) fn connect_simulated_for_test(&mut self) {
        self.instruments.set(vec![Config {
            name: "Air".into(),
            tool: "org.procerion.instruments/simulated".into(),
            period_s: Some(0.1),
            ..Default::default()
        }]);
        self.instruments.list[0].fresh = true;
        self.instruments.list[0].connect();
    }
    /// The settings window as it is with the simulated instrument, for the previews.
    pub(crate) fn instrument_settings_for_test(&mut self) {
        let live = &mut self.instruments.list[0];
        live.description = Some(Description {
            format: instrument::FORMAT,
            settings: vec![
                Setting {
                    id: "model".into(),
                    name: "Instrument".into(),
                    standard: "air".into(),
                    kind: SettingKind::Choice(vec![Choice {
                        value: "air".into(),
                        name: "Air meter (temperature, humidity, pressure, airflow)".into(),
                    }]),
                    ..Default::default()
                },
                Setting {
                    id: "address".into(),
                    name: "Address".into(),
                    hint: "192.168.10.20".into(),
                    ..Default::default()
                },
                Setting {
                    id: "noise".into(),
                    name: "Noise".into(),
                    standard: "1".into(),
                    kind: SettingKind::Number(0., 20.),
                    ..Default::default()
                },
                Setting {
                    id: "values".into(),
                    name: "Values".into(),
                    hint: "The registers stand in the meter's manual".into(),
                    standard: "Power\tkW\treal\t52\t0.001\nEnergy\tkWh\treal\t72\t1".into(),
                    kind: SettingKind::Table(
                        ["Name", "Unit", "Format", "Address", "Factor"]
                            .map(|name| Column {
                                name: name.into(),
                                standard: if name == "Format" { "real" } else { "" }.into(),
                                choices: (name == "Format")
                                    .then(|| Choice {
                                        value: "real".into(),
                                        name: "REAL (32 bits)".into(),
                                    })
                                    .into_iter()
                                    .collect(),
                                ..Default::default()
                            })
                            .into(),
                    ),
                    ..Default::default()
                },
                Setting {
                    id: "hidden".into(),
                    name: "Hidden".into(),
                    shown_when: Some(instrument::ShownWhen {
                        setting: "model".into(),
                        values: vec!["other".into()],
                    }),
                    ..Default::default()
                },
            ],
        });
        self.instruments.open = Some(0);
    }
    /// Two and a half seconds of the PLC's sine beside an air meter, put together, for the
    /// previews.
    pub(crate) fn joined_preview_for_test(&mut self) {
        self.instrument_for_test("Air", 0.1);
        self.begin(ScopeStarted {
            recording: 1,
            task: "Fast".into(),
            period_ns: 5_000_000,
            every: 1,
            samples: 1000,
        });
        self.begin_join(5_000_000, false, 0);
        let block = super::tests_block(500);
        for t in 0..26_i64 {
            let samples = instrument::Samples {
                now_s: t as f64 / 10.,
                times_s: vec![t as f64 / 10.],
                values: vec![vec![20. + t as f64], vec![60. - t as f64]],
                uncertainty_s: 0.002,
            };
            self.instruments.list[0].take(Message::Samples(samples), t * 100 * MS);
        }
        let part = |from: usize, to: usize| ScopeData {
            recording: 1,
            times_ns: block.times_ns[from..to].to_vec(),
            values: block.values[..self.plc()]
                .iter()
                .map(|c| c[from..to].to_vec())
                .collect(),
            running: true,
            ..Default::default()
        };
        let parts: Vec<ScopeData> = (0..5).map(|i| part(i * 100, (i + 1) * 100)).collect();
        for data in parts {
            let last = *data.times_ns.last().unwrap() as i64;
            self.take_samples_at(data, last + MS, last + 4 * MS);
        }
        self.join_rows(3 * SECOND);
        self.instruments.join = None;
        self.state = State::Stopped;
        self.fit();
    }
    pub(crate) fn start_for_test(&mut self) {
        self.start_requested = true;
    }
    /// The rows, how many of them have the instrument's first channel, and how far apart the
    /// clocks may be (ms).
    pub(crate) fn joined_for_test(&self) -> (usize, usize, f64) {
        let filled = self
            .values
            .get(self.plc())
            .map_or(0, |c| c.iter().filter(|v| v.is_finite()).count());
        (
            self.times.len(),
            filled,
            self.instruments
                .apart
                .flatten()
                .map_or(-1., |ns| ns as f64 / 1e6),
        )
    }

    /// An air meter that measures, with its channels in the scope, for tests and previews.
    pub(crate) fn instrument_for_test(&mut self, name: &str, period_s: f64) {
        use plc_runtime_client::instrument::Channel as Measured;
        let channel = |id: &str, name: &str, unit: &str| Measured {
            id: id.into(),
            name: name.into(),
            unit: unit.into(),
            on_off: false,
        };
        let mut live = Live::new(Config {
            name: name.into(),
            tool: "org.example/air".into(),
            ..Default::default()
        });
        live.wanted = true;
        live.description = Some(Description {
            format: instrument::FORMAT,
            settings: Vec::new(),
        });
        live.take(
            Message::Connected(Connected {
                identity: "Example, Air 3, 1234".into(),
                channels: vec![
                    channel("Temperature", "Air temperature", "°C"),
                    channel("Airflow", "Airflow", "m³/h"),
                ],
                periods_s: vec![period_s],
                period_s,
            }),
            0,
        );
        self.instruments.list.push(live);
        self.add_all_from(self.instruments.list.len() - 1);
    }

    /// Gives instrument `index` a sample at each of `times` (ns), at the value of its time in
    /// seconds and ten times that.
    pub(crate) fn measure_for_test(&mut self, index: usize, times: &[i64]) {
        for t in times {
            let s = *t as f64 / 1e9;
            let samples = instrument::Samples {
                now_s: s + 0.001,
                times_s: vec![s],
                values: vec![vec![s], vec![10. * s]],
                uncertainty_s: 0.002,
            };
            self.instruments.list[index].take(Message::Samples(samples), t + 2 * MS);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope() -> Scope {
        let mut scope = Scope::default();
        scope.configure(Some(&super::super::tests_artifact()));
        scope
    }

    /// The PLC's answer with samples every `period` ms from `first` to `last` ms: the PLC's time in s.
    fn answer(period: u64, first: u64, last: u64) -> ScopeData {
        let times: Vec<u64> = (first..=last)
            .step_by(period as usize)
            .map(|ms| ms * 1_000_000)
            .collect();
        ScopeData {
            recording: 1,
            values: vec![times.iter().map(|t| *t as f64 / 1e9).collect()],
            next: last,
            times_ns: times,
            running: true,
            ..Default::default()
        }
    }

    fn started(scope: &mut Scope, period_ms: u64, now: i64) {
        scope.begin(ScopeStarted {
            recording: 1,
            task: "Fast".into(),
            period_ns: period_ms * 1_000_000,
            every: 1,
            samples: 1000,
        });
        scope.begin_join(period_ms * 1_000_000, false, now);
    }

    #[test]
    fn instruments_alone_need_no_plc() {
        let mut scope = Scope::default();
        assert!(!scope.can_record_alone());
        scope.instrument_for_test("Air", 0.1);
        assert_eq!(
            scope
                .channels
                .iter()
                .map(|c| c.path.as_str())
                .collect::<Vec<_>>(),
            ["Air.Temperature", "Air.Airflow"]
        );
        assert!(scope.can_record_alone() && scope.plc() == 0);
        scope.start_alone(0);
        assert!(scope.recording() && scope.local());
        // The runtime is asked for nothing.
        assert!(scope.request(None, Instant::now()).is_none());
        let times: Vec<i64> = (1..=20).map(|i| i * 100 * MS).collect();
        scope.measure_for_test(0, &times);
        scope.join_rows(2 * SECOND + 10 * MS);
        assert_eq!(scope.times.len(), 20);
        assert!(scope.values[1]
            .iter()
            .zip(&scope.values[0])
            .all(|(b, a)| (b - 10. * a).abs() < 1e-9));
        assert!(
            scope
                .times
                .iter()
                .zip(&times)
                .all(|(row, t)| (*row as i64 - t).abs() < 2 * MS),
            "{:?}",
            scope.times
        );
        assert!(scope.channels[0].text(21.5).ends_with("°C"));
        // Stopped, saved and opened again: the channels are still an instrument's.
        scope.stop_requested = true;
        scope.instruments_tick(&egui::Context::default());
        assert!(!scope.recording() && !scope.local());
        let text = serde_json::to_string(&scope.file()).unwrap();
        let mut other = Scope::default();
        other.open_text(&text).unwrap();
        assert_eq!((other.plc(), other.recorded()), (0, 2));
        assert_eq!(
            (
                other.channels[1].instrument.as_deref(),
                other.channels[1].unit.as_str()
            ),
            (Some("Air"), "m³/h")
        );
    }

    #[test]
    fn a_slow_instrument_stands_beside_every_sample_of_the_plc() {
        let mut scope = scope();
        scope.instrument_for_test("Air", 0.5);
        scope.add("MAIN.SPEED", "REAL");
        assert_eq!(
            (scope.plc(), scope.recorded(), scope.channel_count()),
            (1, 3, 3)
        );
        assert_eq!(
            scope.channels[0].path, "MAIN.SPEED",
            "the PLC's channels come first"
        );
        // The PLC's clock is 100 s behind this computer's.
        let apart = 100 * SECOND;
        started(&mut scope, 10, apart);
        for step in 0..10_i64 {
            let now = apart + (step + 1) * 200 * MS;
            scope.measure_for_test(
                0,
                &(step * 200..(step + 1) * 200)
                    .filter(|ms| ms % 500 == 0)
                    .map(|ms| apart + ms * MS)
                    .collect::<Vec<_>>(),
            );
            // Asked 4 ms and answered 2 ms after the newest sample.
            let data = answer(10, step as u64 * 200, step as u64 * 200 + 190);
            scope.take_samples_at(data, now - 6 * MS, now - 8 * MS + 2 * MS);
            scope.join_rows(now);
        }
        assert!(scope.times.len() > 150, "{}", scope.times.len());
        assert!(
            scope
                .times
                .iter()
                .zip(0_u64..)
                .all(|(t, i)| *t == i * 10 * 1_000_000),
            "the PLC's own times"
        );
        // Each row has what the instrument measured last: 100.0 s, 100.5 s, …
        for (row, value) in scope.values[1].iter().enumerate() {
            let expected = 100. + (row * 10 / 500) as f64 * 0.5;
            // Where a row stands right at a measurement, the clocks decide.
            assert!(
                (value - expected).abs() < 1e-3 || row % 50 < 2 || row % 50 == 49,
                "{row}: {value} {expected}"
            );
        }
        // The bounds leave some milliseconds, and the instrument says 2 ms of its own.
        let apart = scope.instruments.apart.flatten().unwrap();
        assert!((2 * MS..20 * MS).contains(&apart), "{apart}");
        assert!(scope.instrument_info().is_some());
        // It loses its contact: the PLC goes on, and the old value is not held for ever.
        scope.instruments.list[0].failed("Gone".into(), false);
        assert!(scope.instruments.list[0].retry.is_some());
        let base = 100 * SECOND;
        for step in 10..30_i64 {
            let now = base + (step + 1) * 200 * MS;
            scope.take_samples_at(
                answer(10, step as u64 * 200, step as u64 * 200 + 190),
                now - 6 * MS,
                now - 6 * MS,
            );
        }
        assert!(
            scope.times.len() > 580
                && scope.values[1].back().unwrap().is_nan()
                && scope.values[0].back().unwrap().is_finite()
        );
    }

    #[test]
    fn a_fast_instrument_gives_the_rows_and_the_plc_is_held() {
        let mut scope = scope();
        scope.add("MAIN.SPEED", "REAL");
        scope.instrument_for_test("Power", 0.001);
        let apart = 50 * SECOND;
        started(&mut scope, 10, apart);
        assert_eq!(scope.source.0, "Power");
        for step in 0..5_i64 {
            let now = apart + (step + 1) * 200 * MS;
            scope.measure_for_test(
                0,
                &(step * 200..(step + 1) * 200)
                    .map(|ms| apart + ms * MS)
                    .collect::<Vec<_>>(),
            );
            scope.take_samples_at(
                answer(10, step as u64 * 200, step as u64 * 200 + 190),
                now - 9 * MS,
                now - 9 * MS,
            );
            scope.join_rows(now);
        }
        assert!(scope.times.len() > 700, "{}", scope.times.len());
        let times: Vec<u64> = scope.times.iter().copied().collect();
        assert!(times
            .windows(2)
            .all(|t| t[1] > t[0] && t[1] - t[0] < 3 * MS as u64));
        // The row's time is the PLC's: its held value is at most a sample and the clocks older.
        for (t, value) in times.iter().zip(&scope.values[0]).skip(30) {
            let behind = *t as f64 / 1e9 - value;
            assert!((-0.012..0.022).contains(&behind), "{t} {value}");
        }
        // Without the instrument the PLC's own samples are the rows.
        let rows = scope.times.len();
        scope.instruments.list[0].failed("Gone".into(), false);
        for step in 5..8_i64 {
            let now = apart + (step + 1) * 200 * MS;
            scope.take_samples_at(
                answer(10, step as u64 * 200, step as u64 * 200 + 190),
                now - 9 * MS,
                now - 9 * MS,
            );
        }
        assert!(scope.times.len() > rows + 50 && *scope.times.back().unwrap() == 1_590_000_000);
    }

    #[test]
    fn a_triggered_window_waits_for_the_instrument() {
        let mut scope = scope();
        scope.add("MAIN.SPEED", "REAL");
        scope.instrument_for_test("Air", 0.1);
        scope.triggered = true;
        started(&mut scope, 10, 0);
        scope.measure_for_test(0, &(0..10).map(|i| i * 100 * MS).collect::<Vec<_>>());
        let empty = || ScopeData {
            recording: 1,
            running: true,
            armed: Some(true),
            ..Default::default()
        };
        scope.take_samples_at(empty(), 900 * MS, 905 * MS);
        assert_eq!(scope.armed, Some(true));
        // The window's last sample is at 1.0 s, taken between the two reads.
        let window = ScopeData {
            trigger_ns: Some(500_000_000),
            ..answer(10, 0, 1000)
        };
        scope.take_samples_at(window, 1005 * MS, 1010 * MS);
        assert_eq!(
            scope.times.len(),
            0,
            "the instrument's last samples are not here yet"
        );
        scope.measure_for_test(0, &[1000 * MS, 1100 * MS]);
        scope.join_rows(1105 * MS);
        assert_eq!((scope.times.len(), scope.windows), (101, 1));
        assert!(
            (scope.values[1][50] - 0.5).abs() < 0.11,
            "{}",
            scope.values[1][50]
        );
        assert!(scope.recording());
    }

    #[test]
    fn the_clocks_find_the_offset_without_steps() {
        let mut tool = ToolClock::default();
        // Sent every 100 ms; the way takes 1 to 9 ms.
        let mut last = 0;
        for i in 0..200_i64 {
            let written = i * 100 * MS;
            let (offset, anew) = tool.offset(written, written + 7 * SECOND + (1 + i * 7 % 9) * MS);
            assert!(!anew || i < 6);
            if i >= 6 {
                assert!((offset - last).abs() <= 20_000);
            }
            last = offset;
        }
        assert!((last - 7 * SECOND - MS).abs() < MS / 2, "{last}");
        let mut plc = PlcClock::default();
        for i in 0..50_i64 {
            let taken = i * 200 * MS + 3 * MS;
            // The newest sample is up to 10 ms old when it is answered.
            let age = (i * 3 % 10) * MS;
            let answered = taken + age;
            plc.add(
                Some(answered - 2 * MS - (taken - 5 * SECOND) - 10 * MS),
                answered + 2 * MS - (taken - 5 * SECOND),
                answered,
            );
        }
        let (offset, half) = plc.estimate();
        assert!(
            (offset - 5 * SECOND).abs() <= half.unwrap() && half.unwrap() < 4 * MS,
            "{offset} {half:?}"
        );
    }

    #[test]
    fn an_instrument_is_named_kept_and_removed() {
        let mut scope = scope();
        scope.instrument_for_test("Air", 0.5);
        scope.rename_instrument(0, "MAIN");
        assert_eq!(
            scope.instruments.list[0].config.name, "Air",
            "the program has that name"
        );
        scope.rename_instrument(0, "Duct 1");
        assert_eq!(scope.channels[0].path, "Duct 1.Temperature");
        assert!(
            name_problem("a.b", false).is_some()
                && name_problem("", false).is_some()
                && name_problem("Luft_1", false).is_none()
        );
        // It is kept in the trace, and needs no build.
        let trace = scope.trace("T");
        scope.traces.push(trace);
        scope.channels.clear();
        scope.open_trace(0, Some(&super::super::tests_artifact()));
        assert_eq!((scope.plc(), scope.recorded()), (0, 2));
        let configs = scope.instruments.configs();
        let text = toml::to_string(&configs[0]).unwrap();
        assert_eq!(toml::from_str::<Config>(&text).unwrap(), configs[0]);
        // Read from the project, nothing is connected by itself.
        scope.instruments.set(configs);
        assert!(!scope.instruments.list[0].wanted && !scope.can_record_alone());
    }

    #[test]
    fn an_answer_that_does_not_fit_ends_the_program() {
        let mut scope = Scope::default();
        scope.instrument_for_test("Air", 0.5);
        let live = &mut scope.instruments.list[0];
        live.take(
            Message::Samples(instrument::Samples {
                times_s: vec![1.],
                values: vec![vec![1.]],
                ..Default::default()
            }),
            0,
        );
        assert!(!live.problem.is_empty() && live.phase == Phase::Idle && live.retry.is_some());
        assert!(read_message(&mut "{\"stopped\"".as_bytes()).is_err());
        assert!(read_message(&mut "hello\n".as_bytes()).is_err());
        assert_eq!(
            read_message(&mut "\"stopped\"\n".as_bytes()).unwrap(),
            Message::Stopped
        );
    }

    /// The simulated instrument as installed: `scripts/build-instruments-extension.ps1` first,
    /// and `PROCERION_PACKAGES` = the repository's packages.
    #[test]
    #[ignore = "needs the built package org.procerion.instruments"]
    fn the_simulated_instrument_is_recorded_through_its_program() {
        let ctx = egui::Context::default();
        let mut scope = Scope::default();
        let tool = "org.procerion.instruments/simulated";
        assert!(
            scope.instruments.tools().iter().any(|t| t.key == tool),
            "{:?}",
            scope.instruments.tools()
        );
        scope.instruments.set(vec![Config {
            name: "Net".into(),
            tool: tool.into(),
            period_s: Some(0.001),
            settings: [
                ("model".to_owned(), "power".to_owned()),
                ("noise".to_owned(), "0".to_owned()),
            ]
            .into(),
        }]);
        scope.instruments.list[0].fresh = true;
        scope.instruments.list[0].connect();
        let until = |scope: &mut Scope, what: &str, done: &dyn Fn(&Scope) -> bool| {
            let since = Instant::now();
            while !done(scope) {
                assert!(
                    since.elapsed() < Duration::from_secs(10),
                    "{what}: {}",
                    scope.instruments.list[0].problem
                );
                scope.instruments_tick(&ctx);
                std::thread::sleep(Duration::from_millis(15));
            }
        };
        until(&mut scope, "connect", &|s| {
            s.recorded() == 6 && s.can_record_alone()
        });
        scope.start_requested = true;
        until(&mut scope, "record", &|s| s.samples() >= 2000);
        scope.stop_requested = true;
        until(&mut scope, "stop", &|s| !s.recording());
        // A waveform without steps: 230 V, and samples a millisecond apart.
        let times: Vec<u64> = scope.times.iter().copied().collect();
        let uneven: Vec<_> = times
            .windows(2)
            .map(|t| t[1] - t[0])
            .enumerate()
            .filter(|(_, gap)| !(900_000..1_100_000).contains(gap))
            .collect();
        assert!(uneven.is_empty(), "{uneven:?}");
        let rms = (scope.values[0]
            .iter()
            .take(2000)
            .map(|v| v * v)
            .sum::<f64>()
            / 2000.)
            .sqrt();
        assert!((rms - 230.05).abs() < 0.2, "{rms}");
        // The contact is lost, and comes back by itself.
        let live = &mut scope.instruments.list[0];
        live.config
            .settings
            .insert("lost_after".into(), "0.5".into());
        live.connect();
        until(&mut scope, "lost", &|s| {
            s.instruments.list[0].retry.is_some()
        });
        until(&mut scope, "back", &|s| {
            s.instruments.list[0].phase == Phase::Measuring
        });
        scope.instruments.list[0].disconnect();
        assert!(scope.instruments.list[0].runner.is_none());
    }

    /// A multimeter on this computer, asked through the package's own program with the user's
    /// table of questions.
    #[test]
    #[ignore = "needs the built package org.procerion.instruments"]
    fn a_scpi_instrument_is_recorded_through_its_program() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut output = stream.try_clone().unwrap();
                for line in BufReader::new(stream).lines().map_while(Result::ok) {
                    let answer = match line.as_str() {
                        "*IDN?" => "Example,DMM,1",
                        "MEAS:ALL?" => "230.5,10.25",
                        _ => continue,
                    };
                    if writeln!(output, "{answer}").is_err() {
                        break;
                    }
                }
            }
        });
        let ctx = egui::Context::default();
        let mut scope = Scope::default();
        let rows = [["U", "V"], ["I", "A"]]
            .map(|r| vec![r[0].to_owned(), r[1].to_owned(), "MEAS:ALL?".to_owned()]);
        let given = [
            ("address", address),
            ("what", "own".to_owned()),
            ("questions", table_text(&rows)),
        ];
        scope.instruments.set(vec![Config {
            name: "DMM".into(),
            tool: "org.procerion.instruments/scpi".into(),
            period_s: Some(0.05),
            settings: given.map(|(k, v)| (k.to_owned(), v)).into(),
        }]);
        scope.instruments.list[0].fresh = true;
        scope.instruments.list[0].connect();
        let since = Instant::now();
        while scope.samples() < 20 {
            assert!(
                since.elapsed() < Duration::from_secs(20),
                "{}",
                scope.instruments.list[0].problem
            );
            scope.start_requested = scope.can_record_alone() && !scope.recording();
            scope.instruments_tick(&ctx);
            std::thread::sleep(Duration::from_millis(15));
        }
        assert_eq!(scope.channels[1].path, "DMM.I");
        assert_eq!(scope.channels[1].unit, "A");
        assert_eq!((scope.values[0][5], scope.values[1][5]), (230.5, 10.25));
    }
}
