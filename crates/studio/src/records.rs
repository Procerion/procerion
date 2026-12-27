//! Records to compare in the scope (Studio 0.999.358): COMTRADE records of protection relays and
//! fault recorders, saved scope recordings and the recording shown now, on one time axis. The
//! clocks, the triggers or the waveforms line them up, and every change becomes one list of
//! events. Drawn by `records_ui`.
use crate::comtrade::{self, Comtrade};
use crate::i18n::{format, tr};
use std::path::Path;

pub const MAX_RECORDS: usize = 8;
/// The most events a record gives; a chattering contact would drown the rest.
const MAX_EVENTS: usize = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Quantity {
    Voltage,
    Current,
    Other,
}

#[derive(Clone, Debug)]
pub struct Wave {
    pub name: String,
    pub quantity: Quantity,
    /// 1 to 3, when the record tells the phase.
    pub phase: Option<u8>,
    /// The unit without its prefix; the values are in it.
    pub unit: String,
    pub values: Vec<f64>,
    pub to_primary: f64,
    pub visible: bool,
}

#[derive(Clone, Debug)]
pub struct State {
    pub name: String,
    pub normal: bool,
    pub values: Vec<bool>,
    pub visible: bool,
}

/// How sure the clock of a record is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Clock {
    /// No clock at all: a recording of the scope.
    None,
    /// A clock, and nothing about how it is set.
    Unknown,
    Locked,
    /// Not locked, right within so many seconds.
    Within(f64),
    Failed,
}

#[derive(Clone, Debug)]
pub struct Record {
    /// The device, or the file.
    pub name: String,
    pub file: String,
    pub format: String,
    pub frequency: f64,
    pub rates: Vec<f64>,
    /// Seconds from the trigger.
    pub times: Vec<f64>,
    /// The trigger in nanoseconds since 1970; UTC when `zone` is known.
    pub trigger_ns: Option<i64>,
    pub zone: Option<i32>,
    pub clock: Clock,
    pub waves: Vec<Wave>,
    pub states: Vec<State>,
    /// What the scope noted: seconds, kind and text.
    pub notes: Vec<(f64, String, String)>,
    pub missing: usize,
    /// Seconds it is moved on the common axis.
    pub offset: f64,
}

impl Record {
    pub fn span(&self) -> (f64, f64) {
        (self.times.first().copied().unwrap_or(0.), self.times.last().copied().unwrap_or(0.))
    }
    /// The sample nearest to `t` on the common axis, when it lies within the record.
    pub fn row_at(&self, t: f64) -> Option<usize> {
        let t = t - self.offset;
        let (start, end) = self.span();
        if t < start - 1e-9 || t > end + 1e-9 {
            return None;
        }
        let after = self.times.partition_point(|v| *v < t);
        Some(if after > 0 && self.times.get(after).is_none_or(|v| v - t > t - self.times[after - 1]) { after - 1 } else { after })
    }
    /// Its clock at `t` on the common axis, in nanoseconds since 1970.
    pub fn clock_at(&self, t: f64) -> Option<i64> {
        Some(self.trigger_ns? + ((t - self.offset) * 1e9).round() as i64)
    }
}

/// What a channel's name or phase says: `VA`, `U_L1`, `I2`, `IL3`.
fn meaning(name: &str) -> (Quantity, Option<u8>) {
    let last = name.rsplit('.').next().unwrap_or(name);
    let word: String = last.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
    let quantity = match word.chars().next() {
        Some('u' | 'v') => Quantity::Voltage,
        Some('i') => Quantity::Current,
        _ => return (Quantity::Other, None),
    };
    match phase(&word[1..]) {
        Some(phase) => (quantity, Some(phase)),
        None => (Quantity::Other, None),
    }
}

fn phase(text: &str) -> Option<u8> {
    let text: String = text.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
    let text = text.strip_suffix('n').unwrap_or(&text);
    match text.strip_prefix('l').unwrap_or(text) {
        "1" | "a" | "r" => Some(1),
        "2" | "b" | "s" => Some(2),
        "3" | "c" | "t" => Some(3),
        _ => None,
    }
}

/// The unit without its prefix, and what the prefix is worth.
fn unit(text: &str) -> (&str, f64) {
    if text.eq_ignore_ascii_case("none") || text == "-" {
        return ("", 1.);
    }
    for unit in ["V", "A", "W", "VA", "var", "Hz"] {
        if text == unit {
            return (text, 1.);
        }
        if let Some(prefix) = text.strip_suffix(unit) {
            match prefix {
                "k" | "K" => return (&text[prefix.len()..], 1e3),
                "M" => return (&text[prefix.len()..], 1e6),
                "m" => return (&text[prefix.len()..], 1e-3),
                _ => {}
            }
        }
    }
    (text, 1.)
}

/// Shows the voltages and currents with a phase (else the first six), and the states that change.
fn choose(record: &mut Record) {
    let known = record.waves.iter().any(|w| w.phase.is_some());
    for (n, wave) in record.waves.iter_mut().enumerate() {
        wave.visible = if known { wave.phase.is_some() } else { n < 6 };
    }
    let mut room = 16;
    for state in &mut record.states {
        state.visible = room > 0 && state.values.windows(2).any(|w| w[0] != w[1]);
        room -= usize::from(state.visible);
    }
}

pub fn from_comtrade(c: Comtrade, file: &str) -> Record {
    let trigger = match (c.start_ns, c.trigger_ns) {
        (Some(start), Some(trigger)) => (trigger - start) as f64 / 1e9,
        _ => 0.,
    };
    // A trigger far outside the samples is a clock that was set wrong: the first sample counts.
    let inside = trigger >= 0. && trigger <= c.times.last().copied().unwrap_or(0.);
    let trigger = if inside { trigger } else { 0. };
    let waves = c
        .analog
        .into_iter()
        .map(|a| {
            let (base, factor) = unit(&a.unit);
            let quantity = match base {
                "V" => Quantity::Voltage,
                "A" => Quantity::Current,
                _ => Quantity::Other,
            };
            let (guess, by_name) = meaning(&a.name);
            let phase = phase(&a.phase).or(by_name);
            let quantity = if base.is_empty() { guess } else { quantity };
            Wave {
                name: a.name,
                quantity,
                phase: phase.filter(|_| quantity != Quantity::Other),
                unit: base.to_owned(),
                values: a.values.into_iter().map(|v| v * factor).collect(),
                to_primary: a.to_primary,
                visible: false,
            }
        })
        .collect();
    let mut record = Record {
        name: [&c.device, &c.station].into_iter().find(|n| !n.is_empty()).map_or(file, |n| n).to_owned(),
        file: file.to_owned(),
        format: format!("COMTRADE {} · {}", c.revision, c.data),
        frequency: c.frequency,
        rates: c.rates.iter().map(|r| r.0).collect(),
        times: c.times.iter().map(|t| t - trigger).collect(),
        trigger_ns: if inside { c.trigger_ns.or(c.start_ns) } else { c.start_ns },
        zone: c.zone,
        clock: match c.quality {
            _ if c.start_ns.is_none() => Clock::None,
            None => Clock::Unknown,
            Some(0) => Clock::Locked,
            Some(q @ 1..=11) => Clock::Within(10_f64.powi(i32::from(q) - 10)),
            Some(_) => Clock::Failed,
        },
        waves,
        states: c.digital.into_iter().map(|d| State { name: d.name, normal: d.normal, values: d.values, visible: false }).collect(),
        notes: Vec::new(),
        missing: c.missing,
        offset: 0.,
    };
    choose(&mut record);
    record
}

/// What the scope holds as a record: seconds from its zero, and each channel's path, type, unit
/// and values.
pub fn from_scope(name: &str, times: Vec<f64>, channels: Vec<(String, String, String, Vec<f64>)>, notes: Vec<(f64, String, String)>) -> Record {
    let (mut waves, mut states) = (Vec::new(), Vec::new());
    for (path, kind, channel_unit, values) in channels {
        if kind == "BOOL" {
            states.push(State { name: path, normal: false, values: values.iter().map(|v| *v >= 0.5).collect(), visible: false });
            continue;
        }
        let (base, factor) = unit(&channel_unit);
        let (guess, phase) = meaning(&path);
        let quantity = match base {
            "V" => Quantity::Voltage,
            "A" => Quantity::Current,
            "" => guess,
            _ => Quantity::Other,
        };
        let unit = match (base, quantity) {
            ("", Quantity::Voltage) => "V",
            ("", Quantity::Current) => "A",
            _ => base,
        };
        let phase = phase.filter(|_| quantity != Quantity::Other);
        waves.push(Wave { name: path, quantity, phase, unit: unit.to_owned(), values: values.into_iter().map(|v| v * factor).collect(), to_primary: 1., visible: false });
    }
    let missing = waves.iter().map(|w| w.values.iter().filter(|v| v.is_nan()).count()).sum();
    let mut rates = Vec::new();
    if let (Some(first), Some(last)) = (times.first(), times.last()) {
        if last > first {
            rates.push((times.len() - 1) as f64 / (last - first));
        }
    }
    let mut record = Record {
        name: name.to_owned(),
        file: name.to_owned(),
        format: tr("Scope recording").to_owned(),
        frequency: 0.,
        rates,
        times,
        trigger_ns: None,
        zone: None,
        clock: Clock::None,
        waves,
        states,
        notes,
        missing,
        offset: 0.,
    };
    choose(&mut record);
    record
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Trigger,
    Clock,
    Waveform,
    ByHand,
}

impl Align {
    pub const ALL: [Self; 4] = [Self::Trigger, Self::Clock, Self::Waveform, Self::ByHand];
    pub fn label(self) -> &'static str {
        tr(match self {
            Self::Trigger => "By the triggers",
            Self::Clock => "By the clocks",
            Self::Waveform => "By the waveforms",
            Self::ByHand => "By hand",
        })
    }
}

/// An entry of the list of events.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// Seconds on the common axis.
    pub t: f64,
    pub record: usize,
    pub name: String,
    pub detail: String,
    /// A state that leaves its normal position, or a limit passed.
    pub active: bool,
}

#[derive(Default)]
pub struct Records {
    pub list: Vec<Record>,
    pub align: Option<Align>,
    /// What the alignment found, or could not do.
    pub note: String,
    pub primary: bool,
    /// Events for a period's RMS under so many % of a voltage before the fault, and over so many
    /// % of a current; 0: none.
    pub dip: f64,
    pub over: f64,
    pub events: Vec<Event>,
    pub view: (f64, f64),
    /// The moment shown as 0.
    pub zero: f64,
    pub marker: Option<f64>,
    pub selected: Option<usize>,
    pub filter: String,
    pub message: String,
}

impl Records {
    pub fn new() -> Self {
        Self { primary: true, dip: 70., over: 200., view: (0., 1.), ..Default::default() }
    }

    pub fn add(&mut self, mut record: Record) -> Result<(), String> {
        if self.list.len() >= MAX_RECORDS {
            return Err(format("At most {} records can be compared at a time.", &[&MAX_RECORDS.to_string()]));
        }
        if record.times.is_empty() {
            return Err(tr("The record has no samples.").into());
        }
        let base = record.name.clone();
        let mut n = 2;
        while self.list.iter().any(|r| r.name == record.name) {
            record.name = format!("{base} ({n})");
            n += 1;
        }
        self.list.push(record);
        // Clocks when every record has one, else the triggers.
        let clocks = self.list.iter().all(|r| r.trigger_ns.is_some());
        let align = match self.align {
            Some(Align::ByHand) => Align::ByHand,
            Some(Align::Waveform) => Align::Waveform,
            _ if clocks => Align::Clock,
            _ => Align::Trigger,
        };
        self.align(align);
        // Records from different days on the clock tell nothing beside each other.
        if align == Align::Clock && !self.overlapping() {
            self.align(Align::Trigger);
            self.note = tr("The clocks put the records at different times, so the triggers line them up.").into();
        }
        self.fit();
        Ok(())
    }

    pub fn remove(&mut self, index: usize) {
        self.list.remove(index);
        self.selected = None;
        if let Some(first) = self.list.first_mut() {
            // The first record is the axis; the others keep their place beside it.
            let moved = std::mem::take(&mut first.offset);
            for record in self.list.iter_mut().skip(1) {
                record.offset -= moved;
            }
        }
        self.find_events();
        self.fit();
    }

    fn overlapping(&self) -> bool {
        let Some(first) = self.list.first() else { return true };
        let (start, end) = first.span();
        self.list.iter().all(|r| r.span().0 + r.offset <= end && r.span().1 + r.offset >= start)
    }

    /// Everything in view.
    pub fn fit(&mut self) {
        let (start, end) = self.list.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(s, e), r| (s.min(r.span().0 + r.offset), e.max(r.span().1 + r.offset)));
        if end > start {
            self.view = (start, end);
        }
    }

    /// Lines the records up with the first one.
    pub fn align(&mut self, align: Align) {
        self.align = Some(align);
        self.note.clear();
        let Some((first, rest)) = self.list.split_first_mut() else { return };
        first.offset = 0.;
        let mut notes = Vec::new();
        for record in rest {
            match align {
                Align::ByHand => {}
                Align::Trigger => record.offset = 0.,
                Align::Clock => match (utc(first), utc(record)) {
                    (Some(a), Some(b)) => {
                        record.offset = (b - a) as f64 / 1e9;
                        if first.zone.is_some() != record.zone.is_some() {
                            notes.push(format("{}: only one of the clocks tells its time zone.", &[&record.name]));
                        }
                    }
                    _ => {
                        record.offset = 0.;
                        notes.push(format("{} has no clock; its trigger is at 0.", &[&record.name]));
                    }
                },
                Align::Waveform => match correlate(first, record) {
                    Some((offset, likeness)) => {
                        record.offset = offset;
                        notes.push(format("{}: {} ms, {} % alike.", &[&record.name, &format!("{:+.3}", offset * 1e3), &format!("{:.1}", likeness * 100.)]));
                        if likeness < 0.8 {
                            notes.push(tr("The waveforms are not much alike: check the result.").into());
                        }
                    }
                    None => notes.push(format("{} has no voltages or currents of the same phases to compare.", &[&record.name])),
                },
            }
        }
        self.note = notes.join(" ");
        self.find_events();
    }

    /// Every change in every record, in the order of the common axis.
    pub fn find_events(&mut self) {
        let mut events = Vec::new();
        for (index, record) in self.list.iter().enumerate() {
            let from = events.len();
            let mut add = |t: f64, name: String, detail: String, active: bool| events.push(Event { t: t + record.offset, record: index, name, detail, active });
            if record.span().0 < 0. {
                add(0., tr("Trigger").into(), tr("The recorder's own trigger").into(), false);
            }
            for state in &record.states {
                for (n, pair) in state.values.windows(2).enumerate().filter(|(_, w)| w[0] != w[1]) {
                    let to = if pair[1] { "0 → 1" } else { "1 → 0" };
                    add(record.times[n + 1], state.name.clone(), to.into(), pair[1] != state.normal);
                }
            }
            for (t, kind, text) in &record.notes {
                add(*t, tr(kind).into(), text.clone(), kind == "Alarm" || kind == "Overrun");
            }
            for wave in record.waves.iter().filter(|w| w.phase.is_some()) {
                let (limit, under) = match wave.quantity {
                    Quantity::Voltage => (self.dip, true),
                    _ => (self.over, false),
                };
                for (t, share, passed) in passes(record, wave, limit / 100., under) {
                    let name = match (under, passed) {
                        (true, true) => tr("Voltage dip"),
                        (true, false) => tr("Voltage back"),
                        (false, true) => tr("Overcurrent"),
                        (false, false) => tr("Current back"),
                    };
                    add(t, format!("{name} {}", wave.name), format("RMS {} % of before", &[&format!("{:.0}", share * 100.)]), passed);
                }
            }
            if events.len() - from > MAX_EVENTS {
                events[from..].sort_by(|a, b| a.t.total_cmp(&b.t));
                events.truncate(from + MAX_EVENTS);
            }
        }
        events.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.record.cmp(&b.record)));
        self.events = events;
        self.selected = None;
    }

    pub fn shown_events(&self) -> Vec<usize> {
        let words: Vec<String> = self.filter.split_whitespace().map(str::to_lowercase).collect();
        let fits = |e: &Event| {
            let text = format!("{} {} {}", self.list[e.record].name, e.name, e.detail).to_lowercase();
            words.iter().all(|w| text.contains(w))
        };
        (0..self.events.len()).filter(|n| fits(&self.events[*n])).collect()
    }

    /// The list as a file for a spreadsheet.
    pub fn csv(&self) -> String {
        let quoted = |t: &str| format!("\"{}\"", t.replace('"', "\"\""));
        let mut out = format!("{};{};{};{};{};{}\r\n", "#", tr("Clock"), tr("Relative [ms]"), tr("Source"), tr("What"), tr("Details"));
        for (n, e) in self.shown_events().into_iter().map(|n| &self.events[n]).enumerate() {
            let record = &self.list[e.record];
            let clock = record.clock_at(e.t).map(|ns| clock_text(ns, record.zone)).unwrap_or_default();
            out += &format!("{};{clock};{:.3};{};{};{}\r\n", n + 1, (e.t - self.zero) * 1e3, quoted(&record.name), quoted(&e.name), quoted(&e.detail));
        }
        out
    }
}

/// The trigger in UTC, or as written when the zone is not known.
fn utc(record: &Record) -> Option<i64> {
    Some(record.trigger_ns? - i64::from(record.zone.unwrap_or(0)) * 60_000_000_000)
}

/// `2025-01-28 14:23:16.482731`, in UTC when the zone is known.
pub fn clock_text(ns: i64, zone: Option<i32>) -> String {
    let us = (ns - i64::from(zone.unwrap_or(0)) * 60_000_000_000).max(0) / 1000;
    let date = crate::project_report::utc_date((us / 1_000_000) as u64);
    format!("{}.{:06}", date.trim_end_matches(" UTC").trim_end_matches('Z').replace('T', " "), us % 1_000_000)
}

/// Where a period's RMS passes `limit` times that of the record's first period, back with 5 %
/// to spare: the time, the share, and whether it passed or came back.
fn passes(record: &Record, wave: &Wave, limit: f64, under: bool) -> Vec<(f64, f64, bool)> {
    let period = 1. / if record.frequency > 0. { record.frequency } else { 50. };
    let times = &record.times;
    let mut out = Vec::new();
    if limit <= 0. || times.len() < 8 {
        return out;
    }
    let mean = times.partition_point(|t| *t < times[0] + period);
    // Too few samples in a period, or values that already are RMS.
    if mean < 8 || mean >= times.len() {
        return out;
    }
    let mut squares = 0.;
    let mut from = 0;
    let mut before = None;
    let mut passed = false;
    for (n, time) in times.iter().enumerate() {
        let square = |n: usize| Some(wave.values[n]).filter(|v| v.is_finite()).map_or(0., |v| v * v);
        squares += square(n);
        while n - from >= mean {
            squares -= square(from);
            from += 1;
        }
        if n + 1 < mean {
            continue;
        }
        let rms = (squares.max(0.) / mean as f64).sqrt();
        let Some(before) = before else {
            before = Some(rms).filter(|r| *r > 0.);
            if before.is_none() {
                return out;
            }
            continue;
        };
        let share: f64 = rms / before;
        let beyond = |limit: f64| if under { share < limit } else { share > limit };
        let back = if under { limit * 1.05 } else { limit * 0.95 };
        if passed != beyond(if passed { back } else { limit }) {
            passed = !passed;
            out.push((*time, share, passed));
        }
    }
    out
}

/// A wave on an even grid, for quick reading between the samples.
struct Even {
    start: f64,
    step: f64,
    values: Vec<f64>,
}

impl Even {
    fn new(record: &Record, wave: &Wave, step: f64) -> Self {
        let (start, end) = record.span();
        let count = ((end - start) / step) as usize + 1;
        let mut at = 0;
        let read = |t: f64, at: &mut usize| {
            while *at + 2 < record.times.len() && record.times[*at + 1] < t {
                *at += 1;
            }
            let (a, b) = (record.times[*at], record.times[(*at + 1).min(record.times.len() - 1)]);
            let (x, y) = (wave.values[*at], wave.values[(*at + 1).min(wave.values.len() - 1)]);
            let v = if b > a { x + (y - x) * ((t - a) / (b - a)).clamp(0., 1.) } else { x };
            if v.is_finite() { v } else { 0. }
        };
        Self { start, step, values: (0..count).map(|n| read(start + n as f64 * step, &mut at)).collect() }
    }
    /// The value at `t`, 0 outside.
    fn at(&self, t: f64) -> Option<f64> {
        let x = (t - self.start) / self.step;
        let n = x.floor();
        if n < 0. || n as usize + 1 >= self.values.len() {
            return None;
        }
        let (a, b) = (self.values[n as usize], self.values[n as usize + 1]);
        Some(a + (b - a) * (x - n))
    }
    /// What changed since a period earlier: the fault without the steady network, so one period
    /// is not taken for another.
    fn changes(&self, period: f64) -> Self {
        let values = (0..self.values.len()).map(|n| self.values[n] - self.at(self.start + n as f64 * self.step - period).unwrap_or(self.values[n])).collect();
        Self { start: self.start, step: self.step, values }
    }
    fn energy(&self) -> f64 {
        self.values.iter().map(|v| v * v).sum::<f64>()
    }
}

/// How far `b` is to be moved for its waveforms to fall on those of `a`, and how alike they then
/// are (1: the same shape).
pub fn correlate(a: &Record, b: &Record) -> Option<(f64, f64)> {
    let period = 1. / [a.frequency, b.frequency].into_iter().find(|f| *f > 0.).unwrap_or(50.);
    let step_of = |r: &Record| (r.span().1 - r.span().0) / (r.times.len().max(2) - 1) as f64;
    let step = step_of(a).min(step_of(b)).clamp(1e-5, period / 16.);
    let mut raw = Vec::new();
    for wave in a.waves.iter().filter(|w| w.phase.is_some()) {
        if let Some(other) = b.waves.iter().find(|w| w.phase == wave.phase && w.quantity == wave.quantity) {
            raw.push((Even::new(a, wave, step), Even::new(b, other, step)));
        }
        if raw.len() == 6 {
            break;
        }
    }
    if raw.is_empty() || step_of(a) > period / 8. || step_of(b) > period / 8. {
        return None;
    }
    let changed: Vec<(Even, Even)> = raw.iter().map(|(x, y)| (x.changes(period), y.changes(period))).collect();
    let share = |pick: fn(&(Even, Even)) -> &Even| changed.iter().map(|p| pick(p).energy()).sum::<f64>() / raw.iter().map(|p| pick(p).energy()).sum::<f64>().max(1e-30);
    // A fault in both: the change is unmistakable. Else the steady waves, within half a period.
    let fault = share(|p| &p.0) > 0.01 && share(|p| &p.1) > 0.01;
    let pairs = if fault { &changed } else { &raw };
    // The samples of `a` around its trigger, or all of them, at most 3000.
    let (start, end) = a.span();
    let (from, to) = if fault { (start.max(-0.25), end.min(0.75)) } else { (start, end) };
    let count = (((to - from) / step) as usize).clamp(16, 3000);
    let grid: Vec<f64> = (0..count).map(|n| from + (to - from) * n as f64 / count as f64).collect();
    let alike = |pairs: &[(Even, Even)], offset: f64| {
        let (mut score, mut weight, mut used) = (0., 0., 0);
        for (x, y) in pairs {
            let (mut xy, mut xx, mut yy) = (0., 0., 0.);
            for t in &grid {
                if let (Some(p), Some(q)) = (x.at(*t), y.at(*t - offset)) {
                    xy += p * q;
                    xx += p * p;
                    yy += q * q;
                    used += 1;
                }
            }
            // A phase counts as much as it holds, so noise in a sound phase does not blur it.
            let power = x.energy().sqrt();
            let unit = if xx > 0. && yy > 0. { xy / (xx * yy).sqrt() } else { 0. };
            score += unit * power;
            weight += power;
        }
        if used * 2 < grid.len() * pairs.len() || weight <= 0. { -1. } else { score / weight }
    };
    let guess = match (utc(a), utc(b)) {
        (Some(x), Some(y)) if ((y - x) as f64 / 1e9).abs() < 1. => (y - x) as f64 / 1e9,
        _ => 0.,
    };
    let reach = if fault { 0.5 } else { period / 2. };
    let mut stride = period / 40.;
    let steps = (reach / stride).ceil() as i32;
    let best = |pairs: &[(Even, Even)], middle: f64, stride: f64, steps: i32| {
        (-steps..=steps).map(|n| middle + f64::from(n) * stride).map(|o| (o, alike(pairs, o))).fold((middle, f64::NEG_INFINITY), |best, now| if now.1 > best.1 { now } else { best })
    };
    let mut found = best(pairs, guess, stride, steps);
    // The whole waves settle it: a sudden change is only as sharp as the slower sampling.
    while stride > 1e-6 {
        stride /= 4.;
        found = best(&raw, found.0, stride, 8);
    }
    (found.1 > 0.).then_some(found)
}

/// The record in `path`: COMTRADE. A scope recording is read by the scope.
pub fn read_comtrade(path: &Path) -> Result<Record, String> {
    let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(from_comtrade(comtrade::read(path)?, &file))
}

/// Two relays' records of one fault in phase 2, the second 0.21 ms later on the clock, for
/// previews and tests.
#[cfg(test)]
pub(crate) fn two_relays() -> [Record; 2] {
    use std::f64::consts::TAU;
    let make = |name: &str, rate: f64, late_ns: i64, scale: f64| {
        let count = (0.3 * rate) as usize;
        let times: Vec<f64> = (0..count).map(|n| n as f64 / rate).collect();
        // The network's own time: the fault comes 0.1 s after the first sample of relay A.
        let network = |t: f64| t + late_ns as f64 / 1e9 - 0.1;
        let voltage = |p: usize| {
            times.iter().map(|t| { let t = network(*t); let u = 11.547 * 2_f64.sqrt() * (TAU * 50. * t - TAU / 3. * p as f64).sin(); u * scale * if p == 1 && t > 0. { 0.5 } else { 1. } }).collect::<Vec<_>>()
        };
        let current = |p: usize| {
            times.iter().map(|t| { let t = network(*t); let i = 0.42 * 2_f64.sqrt() * (TAU * 50. * t - TAU / 3. * p as f64 - 0.4).sin(); scale * if p == 1 && t > 0. && t < 0.09 { i * 9. + 3. * (-t / 0.04).exp() } else { i } }).collect::<Vec<_>>()
        };
        let state = |from: f64, to: f64| times.iter().map(|t| network(*t) > from && network(*t) < to).collect::<Vec<_>>();
        let analog = |name: &str, phase: &str, unit: &str, values: Vec<f64>| comtrade::Analog { name: name.into(), phase: phase.into(), unit: unit.into(), to_primary: 1., values };
        let start = 1_738_074_196_383_000_000 + late_ns;
        from_comtrade(
            Comtrade {
                station: "Station".into(),
                device: name.into(),
                revision: 2013,
                frequency: 50.,
                rates: vec![(rate, count)],
                start_ns: Some(start),
                trigger_ns: Some(start + 102_000_000),
                zone: Some(0),
                quality: Some(if late_ns == 0 { 0 } else { 4 }),
                data: "BINARY",
                analog: (0..3).map(|p| analog(["VA", "VB", "VC"][p], ["A", "B", "C"][p], "kV", voltage(p))).chain((0..3).map(|p| analog(["IA", "IB", "IC"][p], ["A", "B", "C"][p], "kA", current(p)))).collect(),
                digital: vec![
                    comtrade::Digital { name: "51P pickup".into(), normal: false, values: state(0.004, 0.095) },
                    comtrade::Digital { name: "Trip".into(), normal: false, values: state(0.042, 0.11) },
                    comtrade::Digital { name: "Breaker open".into(), normal: false, values: state(0.09, 9.) },
                    comtrade::Digital { name: "Spare".into(), normal: false, values: vec![false; count] },
                ],
                times,
                missing: 0,
            },
            &format!("{name}.cfg"),
        )
    };
    [make("Relay A", 10_000., 0, 1.), make("Relay B", 4_000., 210_000, 0.98)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn records() -> Records {
        let mut records = Records::new();
        for record in two_relays() {
            records.add(record).unwrap();
        }
        records
    }

    #[test]
    fn clocks_triggers_and_waveforms_line_records_up() {
        let mut records = records();
        assert_eq!(records.align, Some(Align::Clock));
        assert!((records.list[1].offset - 0.00021).abs() < 1e-9);
        records.align(Align::Trigger);
        assert_eq!(records.list[1].offset, 0.);
        // Both triggers are 102 ms after their first sample, which is 0.21 ms apart.
        records.align(Align::Waveform);
        assert!((records.list[1].offset - 0.00021).abs() < 5e-6, "{} {}", records.list[1].offset, records.note);
        // A clock half a second and three periods wrong does not matter to the waveforms.
        records.list[1].trigger_ns = records.list[1].trigger_ns.map(|t| t + 60_000_000);
        records.align(Align::Waveform);
        assert!((records.list[1].offset - 0.00021).abs() < 5e-6, "{}", records.list[1].offset);
        // Without a clock, too.
        records.list[1].trigger_ns = None;
        records.align(Align::Waveform);
        assert!((records.list[1].offset - 0.00021).abs() < 5e-6, "{}", records.list[1].offset);
        records.align(Align::Clock);
        assert!(records.note.contains("Relay B"));
    }

    #[test]
    fn steady_waves_are_lined_up_within_half_a_period() {
        let [mut a, mut b] = two_relays();
        for record in [&mut a, &mut b] {
            let keep = record.times.partition_point(|t| *t < -0.02);
            record.times.truncate(keep);
            record.waves.iter_mut().for_each(|w| w.values.truncate(keep));
        }
        let (offset, likeness) = correlate(&a, &b).unwrap();
        assert!((offset - 0.00021).abs() < 2e-5 && likeness > 0.999, "{offset} {likeness}");
    }

    #[test]
    fn records_from_different_days_are_lined_up_by_their_triggers() {
        let [a, mut b] = two_relays();
        b.trigger_ns = b.trigger_ns.map(|t| t + 86_400_000_000_000);
        let mut records = Records::new();
        records.add(a).unwrap();
        records.add(b).unwrap();
        assert_eq!((records.align, records.list[1].offset), (Some(Align::Trigger), 0.));
        assert!(!records.note.is_empty());
    }

    #[test]
    fn the_events_of_all_records_make_one_list_in_order() {
        let records = records();
        assert!(records.events.windows(2).all(|w| w[0].t <= w[1].t));
        let of = |name: &str| records.events.iter().filter(|e| e.name == name).map(|e| (e.record, (e.t * 1e3).round() as i64, e.detail.as_str())).collect::<Vec<_>>();
        // The trigger is 2 ms after the fault, the pickup 4 ms.
        assert_eq!(of("51P pickup")[..2], [(0, 2, "0 → 1"), (1, 2, "0 → 1")]);
        assert_eq!(of("Trip").len(), 4);
        assert!(records.events.iter().any(|e| e.name.ends_with("VB") && e.active));
        assert!(records.events.iter().any(|e| e.name.ends_with("IB") && e.active));
        assert!(!records.events.iter().any(|e| e.name.ends_with("VA") || e.name.ends_with("IC")));
        assert!(records.list[0].states[1].visible && !records.list[0].states[3].visible);
        let mut records = records;
        records.filter = "relay b trip".into();
        assert_eq!(records.shown_events().len(), 2);
        let csv = records.csv();
        assert!(csv.lines().count() == 3 && csv.contains("2025-01-28 14:23:16.5"), "{csv}");
    }

    #[test]
    fn removing_the_first_record_keeps_the_others_in_place() {
        let mut records = records();
        records.list[1].offset = 0.01;
        records.remove(0);
        assert_eq!(records.list[0].offset, 0.);
        assert_eq!(records.list.len(), 1);
    }

    #[test]
    fn names_and_units_tell_the_quantity() {
        assert_eq!(meaning("GRID.U_L1"), (Quantity::Voltage, Some(1)));
        assert_eq!(meaning("IB"), (Quantity::Current, Some(2)));
        assert_eq!(meaning("vcn"), (Quantity::Voltage, Some(3)));
        assert_eq!(meaning("Init"), (Quantity::Other, None));
        assert_eq!((unit("kV"), unit("mA"), unit("VA"), unit("°C")), (("V", 1e3), ("A", 1e-3), ("VA", 1.), ("°C", 1.)));
    }
}
