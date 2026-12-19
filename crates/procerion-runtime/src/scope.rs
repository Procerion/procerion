//! Scope recordings (runtime v0.25.0, plugin API v1.18): after every run of one task the
//! chosen variables are copied into a ring buffer with the task's release time, so the host
//! can draw them without a lost cycle and on the runtime's own time axis. The scan thread (or
//! the task's thread) records under a short lock; the control thread copies blocks out.
use crate::program::{Program, Variable};
use plc_runtime_client::scope::{ScopeData, ScopeEvent, ScopeTrigger, TriggerSource};
use plc_runtime_client::IecValue;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// The recording shared by the scanner and the controller; `None` when nothing records.
pub type Recorder = Arc<Mutex<Slot>>;

#[derive(Default)]
pub struct Slot {
    pub recording: Option<Recording>,
    /// Why the last recording ended, for a read after it.
    pub ended: Option<(u64, String)>,
    next_id: u64,
}

impl Slot {
    /// Starts `recording`, numbered after the last; returns its number.
    pub fn start(&mut self, mut recording: Recording) -> u64 {
        self.next_id += 1;
        recording.id = self.next_id;
        self.recording = Some(recording);
        self.next_id
    }

    /// Ends the recording, if any, keeping its samples for a last read.
    pub fn end(&mut self, why: &str) {
        if let Some(recording) = &mut self.recording {
            recording.running = false;
            self.ended = Some((recording.id, why.to_owned()));
        }
    }
}

pub struct Recording {
    pub id: u64,
    /// The program's task index recorded after.
    pub task: usize,
    every: u32,
    runs: u64,
    variables: Vec<Variable>,
    kinds: Vec<String>,
    capacity: usize,
    times: VecDeque<u64>,
    /// Row by row: a value per channel for each sample.
    values: VecDeque<f64>,
    /// The number the next sample gets.
    next: u64,
    running: bool,
    /// With a trigger (runtime v0.26.0): windows around it instead of every sample.
    trigger: Option<Triggered>,
    /// Events waiting for the next sample (runtime v0.28.0).
    pending_events: Vec<(&'static str, String)>,
    /// Events with their sample, as long as the buffer has it.
    events: VecDeque<ScopeEvent>,
    /// Added to the task's release times, so the axis goes on through uploads (runtime
    /// v0.29.0): each program counts from its own start.
    offset_ns: u64,
}

/// Events kept; a flood of writes keeps the newest.
const EVENTS: usize = 512;

/// A trigger's state: waiting, filling the window after a hit, and the windows kept.
struct Triggered {
    /// The channel condition; none for a black box saved only when asked or by the watchdog.
    trigger: Option<ScopeTrigger>,
    window: u32,
    pre: u32,
    single: bool,
    /// The trigger channel's last value, to see it cross the level.
    previous: Option<f64>,
    armed: bool,
    /// The sample it was armed at (set at the first sample after arming), for `auto`.
    armed_at: Option<u64>,
    /// After a hit: the first sample of the window, the hit's time, the sample after the
    /// window and why.
    pending: Option<(u64, u64, u64, &'static str)>,
    frames: VecDeque<Frame>,
    count: u64,
}

/// A window around a trigger, ready to be read.
pub struct Frame {
    pub number: u64,
    pub first: u64,
    pub trigger_ns: u64,
    pub times: Vec<u64>,
    pub values: Vec<Vec<f64>>,
    /// `trigger`, `request`, `alarm`, `watchdog`, `auto` or `overrun`.
    pub reason: &'static str,
    pub events: Vec<ScopeEvent>,
}

/// Windows kept for a slow reader; older ones are dropped.
const FRAMES: usize = 8;

impl Triggered {
    fn new(trigger: Option<ScopeTrigger>, window: u32, pre: u32, single: bool) -> Self {
        Self { trigger, window, pre, single, previous: None, armed: true, armed_at: None, pending: None, frames: VecDeque::new(), count: 0 }
    }

    /// Keeps a finished window, numbered, dropping the oldest beyond [`FRAMES`].
    fn push(&mut self, mut frame: Frame) {
        self.count += 1;
        frame.number = self.count;
        self.frames.push_back(frame);
        while self.frames.len() > FRAMES {
            self.frames.pop_front();
        }
    }
}

/// A value as a number for the scope: BOOL 0 or 1, TIME in nanoseconds; STRING has none.
pub fn number(value: &IecValue) -> Option<f64> {
    Some(match *value {
        IecValue::Bool(b) => f64::from(u8::from(b)),
        IecValue::Sint(v) => f64::from(v),
        IecValue::Int(v) => f64::from(v),
        IecValue::Dint(v) => f64::from(v),
        IecValue::Lint(v) => v as f64,
        IecValue::Usint(v) | IecValue::Byte(v) => f64::from(v),
        IecValue::Uint(v) | IecValue::Word(v) => f64::from(v),
        IecValue::Udint(v) | IecValue::Dword(v) => f64::from(v),
        IecValue::Ulint(v) | IecValue::Lword(v) => v as f64,
        IecValue::Real(v) => f64::from(v),
        IecValue::Lreal(v) => v,
        IecValue::Time(v) => v as f64,
        IecValue::String(_) => return None,
    })
}

impl Recording {
    pub fn new(task: usize, every: u32, variables: Vec<Variable>, kinds: Vec<String>, samples: u32, trigger: Option<ScopeTrigger>) -> Self {
        // The buffer holds at least one window.
        let capacity = (samples.max(1)).max(trigger.map_or(0, |t| t.window)) as usize;
        Self {
            id: 0,
            task,
            every: every.max(1),
            runs: 0,
            capacity,
            times: VecDeque::with_capacity(capacity.min(4096)),
            values: VecDeque::with_capacity((capacity * variables.len()).min(65_536)),
            variables,
            kinds,
            next: 0,
            running: true,
            trigger: trigger.map(|trigger| Triggered::new(Some(trigger), trigger.window, trigger.pre, trigger.single)),
            pending_events: Vec::new(),
            events: VecDeque::new(),
            offset_ns: 0,
        }
    }

    /// Notes an event (runtime v0.28.0): with `last`, at the newest sample (a scan that
    /// overran); otherwise at the next sample, the first that shows a write's effect.
    pub fn note(&mut self, kind: &'static str, text: String, last: bool) {
        if !self.running {
            return;
        }
        match self.times.back() {
            Some(&time_ns) if last => self.keep_event(ScopeEvent { sample: self.next - 1, time_ns, kind: kind.into(), text }),
            _ if last => {}
            _ => {
                if self.pending_events.len() < EVENTS {
                    self.pending_events.push((kind, text));
                }
            }
        }
    }

    /// Goes on recording a new program (runtime v0.29.0) when it has every channel, by path
    /// and type, and the task, by name; the new program's times count `offset_ns` after the
    /// old one's. The upload is an event at the first sample of the new program. False (and
    /// nothing changes) when something is missing or the recording has ended.
    pub fn carry(&mut self, old: &dyn Program, new: &dyn Program, offset_ns: u64, text: String) -> bool {
        if !self.running {
            return false;
        }
        let task = match old.tasks().get(self.task) {
            Some(task) => match new.tasks().iter().position(|t| t.name.eq_ignore_ascii_case(&task.name)) {
                Some(index) => index,
                None => return false,
            },
            None if new.tasks().is_empty() => self.task,
            None => return false,
        };
        let mut variables = Vec::with_capacity(self.variables.len());
        for (variable, kind) in self.variables.iter().zip(&self.kinds) {
            match new.variable(&variable.path) {
                Some(found) if &found.kind == kind => variables.push(found.clone()),
                _ => return false,
            }
        }
        self.task = task;
        self.variables = variables;
        self.offset_ns += offset_ns;
        self.runs = 0;
        self.note(plc_runtime_client::scope::EVENT_UPLOAD, text, false);
        true
    }

    /// A time of this recording as nanoseconds since the running program started, the same
    /// in every recording whatever uploads each went on through (runtime v0.31.0).
    pub fn program_ns(&self, time_ns: u64) -> i128 {
        i128::from(time_ns) - i128::from(self.offset_ns)
    }

    /// Notes an event at the sample nearest `program_ns` (see [`Recording::program_ns`]),
    /// when the buffer still holds that moment (runtime v0.31.0); false otherwise.
    pub fn note_at(&mut self, kind: &'static str, text: String, program_ns: i128) -> bool {
        let Ok(time_ns) = u64::try_from(program_ns + i128::from(self.offset_ns)) else { return false };
        let (Some(&first), Some(&last)) = (self.times.front(), self.times.back()) else { return false };
        // Half a period of slack at the ends, for a black box that samples less often.
        let slack = self.times.get(1).map_or(0, |second| (second - first) / 2);
        if time_ns + slack < first || time_ns > last + slack {
            return false;
        }
        let at = self.times.partition_point(|&t| t < time_ns);
        let row = [at.saturating_sub(1), at.min(self.times.len() - 1)]
            .into_iter()
            .min_by_key(|&row| self.times[row].abs_diff(time_ns))
            .unwrap_or(0);
        let oldest = self.next - self.times.len() as u64;
        let event = ScopeEvent { sample: oldest + row as u64, time_ns: self.times[row], kind: kind.into(), text };
        let index = self.events.partition_point(|e| e.sample <= event.sample);
        self.events.insert(index, event);
        while self.events.len() > EVENTS {
            self.events.pop_front();
        }
        true
    }

    fn keep_event(&mut self, event: ScopeEvent) {
        self.events.push_back(event);
        let oldest = self.next - self.times.len() as u64;
        while self.events.len() > EVENTS || self.events.front().is_some_and(|e| e.sample < oldest) {
            self.events.pop_front();
        }
    }

    /// The events of samples `first..end`.
    fn events_in(&self, first: u64, end: u64) -> Vec<ScopeEvent> {
        self.events.iter().filter(|e| (first..end).contains(&e.sample)).cloned().collect()
    }

    /// The black box's recording (runtime v0.27.0): always running, windows of `window`
    /// samples (`pre` percent before) at the trigger, if any, or when asked.
    pub fn black_box(task: usize, every: u32, variables: Vec<Variable>, kinds: Vec<String>, window: u32, pre: u32, trigger: Option<ScopeTrigger>) -> Self {
        let mut recording = Self::new(task, every, variables, kinds, window, None);
        recording.trigger = Some(Triggered::new(trigger, window, pre, false));
        recording
    }

    /// Saves a window around now, as if it had triggered, for `reason` (`request`, or `alarm`
    /// from runtime v0.30.0); false when one is being filled already or nothing was recorded yet.
    pub fn force(&mut self, reason: &'static str) -> bool {
        let Some(at) = self.times.back().copied() else { return false };
        let index = self.next - 1;
        let Some(state) = &mut self.trigger else { return false };
        if state.pending.is_some() {
            return false;
        }
        let window = u64::from(state.window);
        let first = index.saturating_sub(window * u64::from(state.pre) / 100);
        state.pending = Some((first, at, first + window, reason));
        state.armed = false;
        true
    }

    /// Keeps the newest window at once, for when no more samples come (the watchdog stopped
    /// the program).
    pub fn capture_now(&mut self, reason: &'static str) -> bool {
        let Some(at) = self.times.back().copied() else { return false };
        let Some(window) = self.trigger.as_ref().map(|s| s.window as usize) else { return false };
        let count = self.times.len().min(window);
        let start = self.times.len() - count;
        let (times, values) = self.rows(start, count);
        let first = self.next - count as u64;
        let events = self.events_in(first, self.next);
        let state = self.trigger.as_mut().unwrap();
        state.pending = None;
        state.push(Frame { number: 0, first, trigger_ns: at, times, values, reason, events });
        true
    }

    /// The windows ready, taken out (the black box writes them).
    pub fn take_frames(&mut self) -> Vec<Frame> {
        self.trigger.as_mut().map(|s| s.frames.drain(..).collect()).unwrap_or_default()
    }

    /// Rows `start..start + count` of the buffer, as times and a column per channel.
    fn rows(&self, start: usize, count: usize) -> (Vec<u64>, Vec<Vec<f64>>) {
        let channels = self.variables.len();
        let mut values = vec![Vec::with_capacity(count); channels];
        for row in start..start + count {
            for (channel, column) in values.iter_mut().enumerate() {
                column.push(self.values[row * channels + channel]);
            }
        }
        (self.times.range(start..start + count).copied().collect(), values)
    }

    /// The recorded task (or, with `None`, the one scan loop) overran its cycle (runtime
    /// v0.61.0): a trigger on overruns keeps the window around the newest sample. False when
    /// it does not wait for overruns or is not armed.
    pub fn overran(&mut self, task: Option<usize>) -> bool {
        if task.is_some_and(|task| task != self.task) || !self.running {
            return false;
        }
        let Some(state) = &self.trigger else { return false };
        let overruns = state.trigger.is_some_and(|t| t.source == TriggerSource::Overrun);
        if !overruns || !state.armed || state.pending.is_some() {
            return false;
        }
        self.force("overrun")
    }

    /// After a sample: does it trigger, and is a window complete?
    fn watch_trigger(&mut self, time_ns: u64) {
        let channels = self.variables.len();
        let Some(state) = &mut self.trigger else { return };
        let index = self.next - 1;
        if state.armed && state.pending.is_none() {
            let armed_at = *state.armed_at.get_or_insert(index);
            // Auto: nothing triggered for a whole window, so keep one anyway.
            if state.trigger.is_some_and(|t| t.auto) && index - armed_at >= u64::from(state.window) {
                let window = u64::from(state.window);
                let first = index.saturating_sub(window * u64::from(state.pre) / 100);
                state.pending = Some((first, time_ns, first + window, "auto"));
                state.armed = false;
            }
        }
        if let Some(trigger) = state.trigger.filter(|t| t.source == TriggerSource::Channel) {
            let value = self.values[self.values.len() - channels + trigger.channel as usize];
            if state.pending.is_none() && state.armed {
                if let Some(previous) = state.previous {
                    if value.is_finite() && trigger.edge.crosses(previous, value, trigger.level) {
                        let window = u64::from(state.window);
                        let before = window * u64::from(state.pre) / 100;
                        let first = index.saturating_sub(before);
                        state.pending = Some((first, time_ns, first + window, "trigger"));
                        state.armed = false;
                    }
                }
            }
            if value.is_finite() {
                state.previous = Some(value);
            }
        }
        let Some((first, trigger_ns, end, reason)) = state.pending else { return };
        if self.next < end {
            return;
        }
        // The window is complete: keep it (from what the buffer still has) and wait again.
        let oldest = self.next - self.times.len() as u64;
        let from = first.max(oldest);
        let (times, values) = self.rows((from - oldest) as usize, (end - from) as usize);
        let events = self.events_in(from, end);
        let state = self.trigger.as_mut().unwrap();
        state.push(Frame { number: 0, first: from, trigger_ns, times, values, reason, events });
        state.pending = None;
        if state.single {
            self.running = false;
        } else {
            state.armed = true;
            state.armed_at = None;
        }
    }

    /// After task `task` ran, released at `time_ns` (since the program started).
    pub fn record(&mut self, task: usize, time_ns: u64, program: &dyn Program) {
        if !self.running || task != self.task {
            return;
        }
        self.runs += 1;
        if !(self.runs - 1).is_multiple_of(u64::from(self.every)) {
            return;
        }
        let time_ns = time_ns + self.offset_ns;
        if self.times.len() == self.capacity {
            self.times.pop_front();
            for _ in 0..self.variables.len() {
                self.values.pop_front();
            }
        }
        self.times.push_back(time_ns);
        for (variable, kind) in self.variables.iter().zip(&self.kinds) {
            let bytes = program.read(variable);
            let value = IecValue::from_le_bytes(kind, &bytes).ok().and_then(|v| number(&v)).unwrap_or(f64::NAN);
            self.values.push_back(value);
        }
        self.next += 1;
        for (kind, text) in std::mem::take(&mut self.pending_events) {
            self.keep_event(ScopeEvent { sample: self.next - 1, time_ns, kind: kind.into(), text });
        }
        self.watch_trigger(time_ns);
    }

    /// The samples after `after`, at most `max`.
    pub fn read(&self, after: u64, max: u32, message: Option<String>) -> ScopeData {
        // With a trigger, `after` is the last window read: the next one, if any.
        if let Some(state) = &self.trigger {
            let armed = Some(state.pending.is_none() && state.armed);
            return match state.frames.iter().find(|f| f.number > after) {
                Some(frame) => ScopeData {
                    recording: self.id,
                    first: frame.first,
                    times_ns: frame.times.clone(),
                    values: frame.values.clone(),
                    next: frame.number,
                    // Windows dropped before they were read.
                    lost: frame.number - after - 1,
                    running: self.running || state.frames.back().is_some_and(|f| f.number > frame.number),
                    message,
                    trigger_ns: Some(frame.trigger_ns),
                    frame: Some(frame.number),
                    armed,
                    reason: (frame.reason != "trigger").then(|| frame.reason.to_owned()),
                    events: frame.events.clone(),
                },
                None => ScopeData {
                    recording: self.id,
                    first: self.next,
                    times_ns: Vec::new(),
                    values: vec![Vec::new(); self.variables.len()],
                    next: after,
                    lost: 0,
                    running: self.running,
                    message,
                    trigger_ns: None,
                    frame: None,
                    armed,
                    reason: None,
                    events: Vec::new(),
                },
            };
        }
        let oldest = self.next - self.times.len() as u64;
        let first = after.max(oldest);
        let lost = first - after.min(first);
        let start = (first - oldest) as usize;
        let count = (self.times.len() - start.min(self.times.len())).min(max as usize);
        let (times_ns, values) = self.rows(start, count);
        ScopeData {
            recording: self.id,
            first,
            times_ns,
            values,
            next: first + count as u64,
            lost,
            running: self.running,
            message,
            events: self.events_in(first, first + count as u64),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::fake::FakeProgram;
    use crate::program::Task;

    fn program() -> (FakeProgram, Variable) {
        let program = FakeProgram::new(
            vec![Task { name: "Main".into(), interval_ns: 10_000_000 }],
            vec![("Main.Count", "DINT", None)],
            Box::new(|_, cells| {
                let count = FakeProgram::cell(cells, "Main.Count");
                let value = i32::from_le_bytes(cells[count].bytes[..4].try_into().unwrap()) + 1;
                cells[count].bytes[..4].copy_from_slice(&value.to_le_bytes());
            }),
        );
        let variable = program.variable("Main.Count").unwrap().clone();
        (program, variable)
    }

    #[test]
    fn every_run_is_kept_with_its_time_and_old_samples_make_room() {
        let (mut program, variable) = program();
        let mut slot = Slot::default();
        let id = slot.start(Recording::new(0, 1, vec![variable], vec!["DINT".into()], 5, None));
        let recording = slot.recording.as_mut().unwrap();
        for run in 0..8u64 {
            program.run_task(0);
            recording.record(0, run * 10_000_000, &program);
            recording.record(1, run, &program); // another task: not recorded
        }
        let data = recording.read(0, 100, None);
        assert_eq!(data.recording, id);
        assert_eq!((data.first, data.next, data.lost), (3, 8, 3), "5 kept, 3 overwritten");
        assert_eq!(data.times_ns, [30_000_000, 40_000_000, 50_000_000, 60_000_000, 70_000_000]);
        assert_eq!(data.values, [vec![4., 5., 6., 7., 8.]]);
        // Reading on from `next` gives only what is new; `max` limits a block.
        assert!(recording.read(8, 100, None).times_ns.is_empty());
        let block = recording.read(5, 2, None);
        assert_eq!((block.first, block.next, block.values[0].clone()), (5, 7, vec![6., 7.]));
        slot.end("stopped");
        let last = slot.recording.as_ref().unwrap().read(7, 100, None);
        assert!(!last.running && last.values[0] == [8.]);
    }

    #[test]
    fn every_nth_run() {
        let (mut program, variable) = program();
        let mut recording = Recording::new(0, 3, vec![variable], vec!["DINT".into()], 100, None);
        for run in 0..9u64 {
            program.run_task(0);
            recording.record(0, run, &program);
        }
        assert_eq!(recording.read(0, 100, None).times_ns, [0, 3, 6]);
    }

    /// A square wave of period 6: 0, 0, 0, 1, 1, 1, … written into the program before each
    /// sample, which is taken every 10 ms.
    fn square(recording: &mut Recording, samples: u64) {
        let (mut program, variable) = program();
        for run in 0..samples {
            let level: i32 = if run % 6 >= 3 { 1 } else { 0 };
            program.write(&variable, &level.to_le_bytes()).unwrap();
            recording.record(0, run * 10_000_000, &program);
        }
    }

    fn trigger(json: serde_json::Value) -> Option<ScopeTrigger> {
        Some(serde_json::from_value(json).unwrap())
    }

    #[test]
    fn a_trigger_keeps_a_window_around_each_rising_edge() {
        let (_, variable) = program();
        let rising = trigger(serde_json::json!({"channel": 0, "edge": "rising", "window": 6, "pre": 50}));
        let mut recording = Recording::new(0, 1, vec![variable], vec!["DINT".into()], 100, rising);
        square(&mut recording, 14);
        // Rising at samples 3 and 9: windows 0..6 and 6..12, half before the edge.
        let first = recording.read(0, 100, None);
        assert_eq!((first.frame, first.first, first.next, first.lost), (Some(1), 0, 1, 0));
        assert_eq!(first.trigger_ns, Some(30_000_000));
        assert_eq!(first.values[0], [0., 0., 0., 1., 1., 1.]);
        assert_eq!(first.times_ns, [0, 10_000_000, 20_000_000, 30_000_000, 40_000_000, 50_000_000]);
        let second = recording.read(1, 100, None);
        assert_eq!((second.frame, second.first, second.trigger_ns), (Some(2), 6, Some(90_000_000)));
        // No third window yet: it waits for the next edge (at sample 15).
        let none = recording.read(2, 100, None);
        assert!(none.times_ns.is_empty() && none.frame.is_none() && none.running);
        assert_eq!((none.next, none.armed), (2, Some(true)));
        // Windows nobody reads in time are dropped, and the next read says how many.
        square(&mut recording, 120);
        let late = recording.read(2, 100, None);
        assert!(late.lost > 0 && late.frame.unwrap() > 3, "{:?} {}", late.frame, late.lost);
    }

    /// `samples` samples of a value that never changes, from sample `from`.
    fn flat(recording: &mut Recording, from: u64, samples: u64) {
        let (mut program, variable) = program();
        for run in from..from + samples {
            program.write(&variable, &0i32.to_le_bytes()).unwrap();
            recording.record(0, run * 10_000_000, &program);
        }
    }

    #[test]
    fn auto_keeps_a_window_when_nothing_triggers_for_one() {
        let (_, variable) = program();
        let auto = trigger(serde_json::json!({"channel": 0, "edge": "rising", "window": 10, "pre": 0, "auto": true}));
        let mut recording = Recording::new(0, 1, vec![variable.clone()], vec!["DINT".into()], 100, auto);
        flat(&mut recording, 0, 25);
        // Armed at sample 0, nothing by sample 10: a window from there, marked auto.
        let data = recording.read(0, 100, None);
        assert_eq!((data.frame, data.first, data.trigger_ns), (Some(1), 10, Some(100_000_000)));
        assert_eq!(data.reason.as_deref(), Some("auto"));
        assert_eq!(data.values[0].len(), 10);
        // Armed again at sample 20: the next comes at sample 30, not before.
        assert!(recording.read(1, 100, None).frame.is_none());
        flat(&mut recording, 25, 16);
        assert_eq!(recording.read(1, 100, None).first, 30);
        // Edges more often than a window: every window is a real trigger.
        let auto = trigger(serde_json::json!({"channel": 0, "edge": "rising", "window": 10, "pre": 0, "auto": true}));
        let mut recording = Recording::new(0, 1, vec![variable.clone()], vec!["DINT".into()], 100, auto);
        square(&mut recording, 60);
        let mut after = 0;
        while let Some(frame) = recording.read(after, 100, None).frame {
            assert_eq!(recording.read(after, 100, None).reason, None);
            after = frame;
        }
        assert!(after >= 3);
        // Without auto, a flat signal gives nothing.
        let normal = trigger(serde_json::json!({"channel": 0, "edge": "rising", "window": 10}));
        let mut recording = Recording::new(0, 1, vec![variable], vec!["DINT".into()], 100, normal);
        flat(&mut recording, 0, 50);
        assert!(recording.read(0, 100, None).frame.is_none());
    }

    #[test]
    fn an_overrun_of_the_recorded_task_triggers_when_asked_to() {
        let (_, variable) = program();
        let overrun = trigger(serde_json::json!({"channel": 0, "edge": "rising", "window": 4, "pre": 50, "source": "overrun"}));
        let mut recording = Recording::new(0, 1, vec![variable.clone()], vec!["DINT".into()], 100, overrun);
        // The channel is not watched: a square wave gives nothing.
        square(&mut recording, 10);
        assert!(recording.read(0, 100, None).frame.is_none());
        assert!(!recording.overran(Some(1)), "another task's overrun");
        assert!(recording.overran(Some(0)));
        assert!(!recording.overran(None), "one window at a time");
        flat(&mut recording, 10, 4);
        let data = recording.read(0, 100, None);
        assert_eq!((data.frame, data.first, data.trigger_ns), (Some(1), 7, Some(90_000_000)));
        assert_eq!(data.reason.as_deref(), Some("overrun"));
        assert!(recording.overran(None), "armed again: the scan loop's overrun counts");
        // A channel trigger does not take overruns.
        let rising = trigger(serde_json::json!({"channel": 0, "edge": "rising", "window": 4}));
        let mut recording = Recording::new(0, 1, vec![variable], vec!["DINT".into()], 100, rising);
        flat(&mut recording, 0, 5);
        assert!(!recording.overran(None));
    }

    #[test]
    fn a_single_trigger_ends_the_recording_after_one_window() {
        let (_, variable) = program();
        let falling = trigger(serde_json::json!({"channel": 0, "edge": "falling", "window": 4, "pre": 25, "single": true}));
        let mut recording = Recording::new(0, 1, vec![variable], vec!["DINT".into()], 100, falling);
        square(&mut recording, 30);
        // Falling at sample 6: one sample before, three from it.
        let data = recording.read(0, 100, None);
        assert_eq!((data.frame, data.first, data.values[0].clone()), (Some(1), 5, vec![1., 0., 0., 0.]));
        assert!(!data.running);
        assert!(recording.read(1, 100, None).frame.is_none(), "only one window");
    }

    #[test]
    fn an_early_trigger_has_what_came_before_it() {
        let (_, variable) = program();
        let rising = trigger(serde_json::json!({"channel": 0, "edge": "rising", "window": 10, "pre": 90}));
        let mut recording = Recording::new(0, 1, vec![variable], vec!["DINT".into()], 10, rising);
        square(&mut recording, 12);
        // Rising at 3 wants 9 samples before; there are 3, so the window is 0..1 + 9 = 0..10.
        let data = recording.read(0, 100, None);
        assert_eq!((data.first, data.times_ns.len()), (0, 10));
    }

    #[test]
    fn events_belong_to_the_sample_that_shows_them_and_go_with_blocks_and_windows() {
        let (_, variable) = program();
        let mut recording = Recording::new(0, 1, vec![variable.clone()], vec!["DINT".into()], 100, None);
        recording.note("write", "too early".into(), true); // nothing recorded yet: dropped
        square(&mut recording, 4);
        recording.note("force", "MAIN.COUNT := 1".into(), false);
        recording.note("overrun", "scan: 12 ms > 10 ms".into(), true);
        square(&mut recording, 2);
        // The force waits for the next sample (4); the overrun is at the newest (3).
        let data = recording.read(0, 100, None);
        let events: Vec<(u64, u64, &str)> = data.events.iter().map(|e| (e.sample, e.time_ns, e.kind.as_str())).collect();
        assert_eq!(events, [(3, 30_000_000, "overrun"), (4, 0, "force")], "square restarts its clock");
        // A block has only its own samples' events.
        assert_eq!(recording.read(4, 100, None).events.len(), 1);
        assert!(recording.read(0, 3, None).events.is_empty());
        // A window carries the events in it, and so does what the black box saves.
        let rising = trigger(serde_json::json!({"channel": 0, "edge": "rising", "window": 6, "pre": 50}));
        let mut triggered = Recording::new(0, 1, vec![variable], vec!["DINT".into()], 100, rising);
        square(&mut triggered, 2);
        triggered.note("write", "MAIN.COUNT := 0".into(), false);
        square(&mut triggered, 8);
        let window = triggered.read(0, 100, None);
        assert_eq!(window.events.len(), 1);
        assert_eq!(window.events[0].sample, 2);
        // The newest window only has the release noted after the first.
        triggered.note("release", "MAIN.COUNT".into(), false);
        square(&mut triggered, 1);
        let saved = triggered.capture_now("watchdog").then(|| triggered.take_frames().pop().unwrap().events);
        assert_eq!(saved.map(|events| events.iter().map(|e| e.kind.clone()).collect::<Vec<_>>()), Some(vec!["release".to_owned()]));
    }

    #[test]
    fn a_recording_goes_on_through_an_upload_when_the_new_program_has_its_channels() {
        let (mut old, variable) = program();
        let mut recording = Recording::new(0, 1, vec![variable], vec!["DINT".into()], 100, None);
        for run in 0..3u64 {
            old.run_task(0);
            recording.record(0, run * 10_000_000, &old);
        }
        // A program without the channel, or without the task, is not carried.
        let other = |task: &str, path: &str| FakeProgram::new(vec![Task { name: task.into(), interval_ns: 10_000_000 }], vec![(path, "DINT", None)], Box::new(|_, _| {}));
        assert!(!recording.carry(&old, &other("Main", "Main.Other"), 1, "x".into()));
        assert!(!recording.carry(&old, &other("Slow", "Main.Count"), 1, "x".into()));
        let wrong_type = FakeProgram::new(vec![Task { name: "MAIN".into(), interval_ns: 1 }], vec![("Main.Count", "INT", None)], Box::new(|_, _| {}));
        assert!(!recording.carry(&old, &wrong_type, 1, "x".into()));
        // The same channel and task (by name, in any case) at other places: it goes on.
        let (mut new, _) = program();
        new.run_task(0);
        assert!(recording.carry(&old, &new, 100_000_000, "new program 0123abcd".into()));
        for run in 0..2u64 {
            new.run_task(0);
            recording.record(0, run * 10_000_000, &new);
        }
        let data = recording.read(0, 100, None);
        assert_eq!(data.times_ns, [0, 10_000_000, 20_000_000, 100_000_000, 110_000_000], "the axis goes on");
        assert_eq!(data.values[0], [1., 2., 3., 2., 3.]);
        let events: Vec<(u64, &str, &str)> = data.events.iter().map(|e| (e.sample, e.kind.as_str(), e.text.as_str())).collect();
        assert_eq!(events, [(3, "upload", "new program 0123abcd")], "at the new program's first sample");
        // An ended recording is not carried.
        recording.running = false;
        assert!(!recording.carry(&old, &new, 1, "x".into()));
    }

    #[test]
    fn values_become_numbers() {
        assert_eq!(number(&IecValue::Bool(true)), Some(1.));
        assert_eq!(number(&IecValue::Time(1_500_000)), Some(1_500_000.));
        assert_eq!(number(&IecValue::Real(-2.5)), Some(-2.5));
        assert_eq!(number(&IecValue::String("x".into())), None);
    }
}

#[cfg(test)]
mod controller_tests {
    use crate::control::Controller;
    use crate::io::SimulatedIo;
    use crate::program::fake::FakeProgram;
    use crate::program::Task;
    use crate::scan::Scanner;
    use plc_runtime_client::scope::{ScopeRead, ScopeStart, ScopeStop};
    use plc_runtime_client::Symbol;

    fn counting() -> FakeProgram {
        FakeProgram::new(
            vec![Task { name: "Fast".into(), interval_ns: 10_000_000 }],
            vec![("Main.Count", "DINT", None), ("Main.Name", "STRING", None)],
            Box::new(|_, cells| {
                let count = FakeProgram::cell(cells, "Main.Count");
                let value = i32::from_le_bytes(cells[count].bytes[..4].try_into().unwrap()) + 1;
                cells[count].bytes[..4].copy_from_slice(&value.to_le_bytes());
            }),
        )
    }

    /// A symbol of `counting`: its cells are elements 0 and 1 of array 0.
    fn symbol(path: &str, kind: &str) -> Symbol {
        let element = if path == "MAIN.COUNT" { 0 } else { 1 };
        Symbol { path: path.into(), kind: kind.into(), address: serde_json::json!({"array": 0, "element": element}) }
    }

    #[test]
    fn a_running_program_is_recorded_every_cycle_on_its_own_clock() {
        let (io, _) = SimulatedIo::new(16);
        let scanner = Scanner::new(Box::new(counting()), Box::new(io), None, None).unwrap();
        let controller = Controller::new(scanner, None, true);
        let start = ScopeStart { program: "fake".into(), channels: vec![symbol("MAIN.COUNT", "DINT")], task: None, every: 1, samples: 1000, trigger: None };
        let started = controller.scope_start(&start).unwrap();
        assert_eq!((started.task.as_str(), started.period_ns), ("Fast", 10_000_000));
        // Read in blocks, as the host does, until 20 samples came.
        let (mut times, mut counts, mut after) = (Vec::new(), Vec::new(), 0);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while times.len() < 20 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(30));
            let data = controller.scope_read(&ScopeRead { recording: started.recording, after, max: None }).unwrap();
            assert_eq!(data.first, after);
            assert_eq!(data.lost, 0);
            after = data.next;
            times.extend(data.times_ns);
            counts.extend(data.values[0].iter().copied());
        }
        assert!(times.len() >= 20, "{} samples", times.len());
        // Every cycle, none lost: the counter goes up by one, the time by the period.
        for pair in counts.windows(2) {
            assert_eq!(pair[1] - pair[0], 1., "{counts:?}");
        }
        for pair in times.windows(2) {
            assert_eq!(pair[1] - pair[0], 10_000_000, "release times, not when it ran: {times:?}");
        }
        // STRING, an unknown task and a foreign build are refused.
        assert!(controller.scope_start(&ScopeStart { channels: vec![symbol("MAIN.NAME", "STRING")], ..start.clone() }).is_err());
        assert!(controller.scope_start(&ScopeStart { task: Some("Slow".into()), ..start.clone() }).is_err());
        assert!(controller.scope_start(&ScopeStart { program: "other".into(), ..start.clone() }).is_err());
        // Stopped: the last samples can still be read, and it says so.
        controller.scope_stop(&ScopeStop { recording: started.recording }).unwrap();
        let data = controller.scope_read(&ScopeRead { recording: started.recording, after, max: None }).unwrap();
        assert!(!data.running);
        assert_eq!(data.message.as_deref(), Some("Stopped"));
        // A new program without the channel ends a recording, with the upload at its last sample.
        let again = controller.scope_start(&start).unwrap();
        assert!(again.recording > started.recording);
        std::thread::sleep(std::time::Duration::from_millis(40));
        let other = FakeProgram::new(vec![Task { name: "Fast".into(), interval_ns: 10_000_000 }], vec![("Main.Other", "DINT", None)], Box::new(|_, _| {}));
        controller.replace(Box::new(other)).unwrap();
        let data = controller.scope_read(&ScopeRead { recording: again.recording, after: 0, max: None }).unwrap();
        assert!(!data.running);
        assert_eq!(data.message.as_deref(), Some("The program changed"));
        let last = data.events.last().expect("the upload");
        assert_eq!((last.kind.as_str(), last.sample), ("upload", data.next - 1));
        assert!(controller.scope_read(&ScopeRead { recording: 999, after: 0, max: None }).is_err());
    }

    /// Reads every sample there is now: times, the first channel's values and the events.
    fn read_all(controller: &Controller, recording: u64) -> (Vec<u64>, Vec<f64>, Vec<plc_runtime_client::scope::ScopeEvent>, bool) {
        let (mut times, mut values, mut events, mut after) = (Vec::new(), Vec::new(), Vec::new(), 0);
        loop {
            let data = controller.scope_read(&ScopeRead { recording, after, max: None }).unwrap();
            events.extend(data.events);
            if data.times_ns.is_empty() {
                return (times, values, events, data.running);
            }
            after = data.next;
            times.extend(data.times_ns);
            values.extend(data.values[0].iter().copied());
        }
    }

    #[test]
    fn an_upload_and_an_alarm_are_events_in_a_recording_that_goes_on() {
        use plc_runtime_client::scope::ScopeNote;
        let (io, _) = SimulatedIo::new(16);
        let scanner = Scanner::new(Box::new(counting()), Box::new(io), None, None).unwrap();
        let controller = Controller::new(scanner, None, true);
        let start = ScopeStart { program: "fake".into(), channels: vec![symbol("MAIN.COUNT", "DINT")], task: None, every: 1, samples: 1000, trigger: None };
        let started = controller.scope_start(&start).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(60));
        controller.replace(Box::new(counting())).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(60));
        let alarm = ScopeNote { kind: "alarm".into(), text: "raised: Zone 1 high".into(), ..Default::default() };
        controller.scope_note(&alarm).unwrap();
        assert!(controller.scope_note(&ScopeNote { kind: "write".into(), ..alarm.clone() }).is_err());
        std::thread::sleep(std::time::Duration::from_millis(40));
        let (times, values, events, running) = read_all(&controller, started.recording);
        assert!(running, "the new program has the channel");
        assert!(times.windows(2).all(|p| p[1] > p[0]), "one time axis through the upload: {times:?}");
        let kinds: Vec<(&str, &str)> = events.iter().map(|e| (e.kind.as_str(), e.text.as_str())).collect();
        assert_eq!(kinds, [("upload", "new program fake"), ("alarm", "raised: Zone 1 high")], "{events:?}");
        // The upload is at the new program's first sample: its counter starts again.
        let uploaded = events[0].sample as usize;
        assert_eq!(values[uploaded], 1., "{values:?}");
        assert!(values[uploaded - 1] > 1.);
        assert_eq!(times[uploaded], events[0].time_ns);
        assert!(events[1].sample as usize > uploaded);
    }

    /// Simulated I/O whose bus has alarms, as a bus driver's `alarm` events give them.
    struct Alarming {
        io: SimulatedIo,
        alarms: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl crate::io::IoAdapter for Alarming {
        fn read_inputs(&mut self, inputs: &mut [u8]) {
            self.io.read_inputs(inputs);
        }
        fn write_outputs(&mut self, outputs: &[u8]) {
            self.io.write_outputs(outputs);
        }
        fn name(&self) -> &str {
            "alarming"
        }
        fn take_events(&mut self) -> Vec<String> {
            std::mem::take(&mut *self.alarms.lock().unwrap())
        }
    }

    #[test]
    fn a_bus_alarm_is_a_mark_in_the_recording() {
        let (io, _) = SimulatedIo::new(16);
        let alarms = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let io = Alarming { io, alarms: alarms.clone() };
        let scanner = Scanner::new(Box::new(counting()), Box::new(io), None, None).unwrap();
        let controller = Controller::new(scanner, None, true);
        let start = ScopeStart { program: "fake".into(), channels: vec![symbol("MAIN.COUNT", "DINT")], task: None, every: 1, samples: 1000, trigger: None };
        let started = controller.scope_start(&start).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        alarms.lock().unwrap().push("IO1: slot 3 subslot 0x0001: diagnosis: channel 2 (input): line break — appears".into());
        std::thread::sleep(std::time::Duration::from_millis(50));
        let (_, _, events, _) = read_all(&controller, started.recording);
        let kinds: Vec<(&str, &str)> = events.iter().map(|e| (e.kind.as_str(), e.text.as_str())).collect();
        assert_eq!(kinds, [("alarm", "IO1: slot 3 subslot 0x0001: diagnosis: channel 2 (input): line break — appears")]);
    }

    #[test]
    fn a_force_and_its_release_are_events_at_the_samples_that_show_them() {
        use plc_runtime_client::{IecValue, WriteMode, WriteRequest, WriteTarget};
        let (io, _) = SimulatedIo::new(16);
        let scanner = Scanner::new(Box::new(counting()), Box::new(io), None, None).unwrap();
        let controller = Controller::new(scanner, None, true);
        let count = symbol("MAIN.COUNT", "DINT");
        let start = ScopeStart { program: "fake".into(), channels: vec![count.clone()], task: None, every: 1, samples: 1000, trigger: None };
        let started = controller.scope_start(&start).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let write = |mode, value| WriteRequest { program: "fake".into(), mode, targets: vec![match value {
            Some(value) => WriteTarget::with_value(count.clone(), IecValue::Dint(value)).unwrap(),
            None => WriteTarget { symbol: count.clone(), value: None },
        }] };
        controller.write_symbols(&write(WriteMode::Force, Some(-1000))).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        controller.write_symbols(&write(WriteMode::Release, None)).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let (mut events, mut times, mut values, mut after) = (Vec::new(), Vec::new(), Vec::new(), 0);
        loop {
            let data = controller.scope_read(&ScopeRead { recording: started.recording, after, max: None }).unwrap();
            if data.times_ns.is_empty() {
                break;
            }
            after = data.next;
            events.extend(data.events);
            times.extend(data.times_ns);
            values.extend(data.values[0].iter().copied());
        }
        let kinds: Vec<(&str, &str)> = events.iter().map(|e| (e.kind.as_str(), e.text.as_str())).collect();
        assert_eq!(kinds, [("force", "MAIN.COUNT := -1000"), ("release", "MAIN.COUNT")], "{events:?}");
        // The force's sample is the first with the forced value, at that sample's time.
        let forced = events[0].sample as usize;
        assert_eq!(values[forced], -1000., "{values:?}");
        assert!(values[forced - 1] > 0.);
        assert_eq!(times[forced], events[0].time_ns);
        // Released, the program counts on from where the force left it.
        let released = events[1].sample as usize;
        assert!(values[released - 1] == -1000. && values[released] == -999., "{values:?}");
    }
}
