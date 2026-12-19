//! The alarm history on the PLC (runtime v0.43.0, plugin API v1.25). A program package may
//! carry `alarms.json` ([`plc_runtime_client::alarms::AlarmSetup`]): the alarms Studio's Alarm
//! Configuration writes into the program, each with the BOOL that is TRUE while it is active
//! and the one that is TRUE until it is acknowledged. The controller reads them every tenth of
//! a second ([`crate::control::Controller::keep_alarm_history`]) and this module turns the
//! changes into events (raised, cleared, acknowledged), kept in `history.jsonl` in the runtime's
//! `alarms` folder, also when no IDE or HMI is connected.
//!
//! The flash is spared: events are appended at most once a second, the file is compacted only
//! when it holds twice what is kept, and an alarm that chatters gives at most [`BURST`] events
//! a minute, after which one `suppressed` event says how many were left out.
//!
//! After a restart or an upload, the first reading is compared with what the history says is
//! open: an alarm active now that the history has as cleared is raised, and one the history has
//! as raised that is no longer active (or no longer there) is cleared, so the history stays
//! whole without repeating what it already has.
use plc_runtime_client::alarms::{
    AlarmErase, AlarmEvent, AlarmHistory, AlarmHistoryRequest, AlarmSetup, EVENT_ACKNOWLEDGED,
    EVENT_CLEARED, EVENT_ERASED, EVENT_RAISED, EVENT_SUPPRESSED, FILE, MAX_KEEP, MAX_READ,
};
use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};

/// The history file in the runtime's `alarms` folder.
pub const HISTORY: &str = "history.jsonl";
/// Events a minute at most; more are counted and noted as one `suppressed` event.
pub const BURST: usize = 120;
/// Shortest time between two writes to the file.
pub const WRITE_INTERVAL_MS: u64 = 1000;

/// The setup a program package brought, or none.
pub fn load(dir: &Path) -> Result<Option<AlarmSetup>, String> {
    match std::fs::read_to_string(dir.join(FILE)) {
        Ok(text) => AlarmSetup::parse(&text).map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{FILE}: {error}")),
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// An alarm's state as read: (active, unacknowledged when it is acknowledged at all).
pub type State = (bool, Option<bool>);

/// The history and the alarms watched.
#[derive(Debug, Default)]
pub struct History {
    /// Where the file is; none: kept in memory only (tests, and when the folder cannot be made).
    dir: Option<PathBuf>,
    setup: Option<AlarmSetup>,
    events: VecDeque<AlarmEvent>,
    last_seq: u64,
    /// Alarms the history has as raised: upper-case name → (name, severity, message).
    open: BTreeMap<String, (String, u8, String)>,
    /// The last reading; none: the next one is compared with `open`.
    previous: Option<Vec<State>>,
    /// The newest events not written yet.
    unwritten: usize,
    file_lines: usize,
    last_write_ms: u64,
    /// The minute being counted: (start, events, left out).
    minute: (u64, usize, u64),
    /// The file must be written anew at the next write (after an erase).
    rewrite: bool,
    /// Why the alarms are not watched, or the last write failed.
    pub message: Option<String>,
}

impl History {
    /// The history kept in `dir` (made when missing); what is in the file is read back.
    pub fn open_dir(dir: PathBuf) -> Self {
        let mut history = Self::default();
        if let Err(error) = std::fs::create_dir_all(&dir) {
            history.message = Some(format!("alarm history: {}: {error}", dir.display()));
            return history;
        }
        if let Ok(text) = std::fs::read_to_string(dir.join(HISTORY)) {
            for line in text.lines() {
                history.file_lines += 1;
                // A line cut short by a power loss is left out.
                if let Ok(event) = serde_json::from_str::<AlarmEvent>(line) {
                    history.remember(event);
                }
            }
        }
        history.dir = Some(dir);
        history
    }

    /// An event read back or new: kept, and what is open follows it.
    fn remember(&mut self, event: AlarmEvent) {
        let key = event.alarm.to_ascii_uppercase();
        match event.event.as_str() {
            // What came before an erase is gone, also when a file read back still has it.
            EVENT_ERASED => {
                self.events.clear();
                self.open.clear();
            }
            EVENT_RAISED => {
                self.open.insert(
                    key,
                    (event.alarm.clone(), event.severity, event.message.clone()),
                );
            }
            EVENT_CLEARED => {
                self.open.remove(&key);
            }
            _ => {}
        }
        self.last_seq = self.last_seq.max(event.seq);
        self.events.push_back(event);
        let keep = self.keep();
        while self.events.len() > keep {
            self.events.pop_front();
        }
        self.unwritten = self.unwritten.min(self.events.len());
    }

    fn keep(&self) -> usize {
        self.setup.as_ref().map_or(MAX_KEEP, |s| s.keep) as usize
    }

    /// The alarms of the program now running (none: not watched). The next reading is
    /// compared with what the history has as open.
    pub fn set_setup(&mut self, setup: Option<AlarmSetup>) {
        self.setup = setup;
        self.previous = None;
        let keep = self.keep();
        while self.events.len() > keep {
            self.events.pop_front();
        }
        self.unwritten = self.unwritten.min(self.events.len());
    }

    pub fn setup(&self) -> Option<&AlarmSetup> {
        self.setup.as_ref()
    }

    /// A reading of every alarm, in the setup's order, at `now` (ms since 1970).
    pub fn observe(&mut self, states: &[State], now: u64) {
        let Some(setup) = self.setup.clone() else {
            return;
        };
        if states.len() != setup.alarms.len() {
            return;
        }
        match self.previous.take() {
            None => {
                for (alarm, (active, _)) in setup.alarms.iter().zip(states) {
                    let open = self.open.contains_key(&alarm.name.to_ascii_uppercase());
                    if *active && !open {
                        self.push(
                            &alarm.name,
                            EVENT_RAISED,
                            alarm.severity,
                            &alarm.message,
                            now,
                        );
                    } else if !*active && open {
                        self.push(
                            &alarm.name,
                            EVENT_CLEARED,
                            alarm.severity,
                            &alarm.message,
                            now,
                        );
                    }
                }
                // Open in the history, but gone from the program.
                let gone: Vec<_> = self
                    .open
                    .iter()
                    .filter(|(key, _)| {
                        !setup
                            .alarms
                            .iter()
                            .any(|a| a.name.eq_ignore_ascii_case(key))
                    })
                    .map(|(_, open)| open.clone())
                    .collect();
                for (name, severity, message) in gone {
                    self.push(&name, EVENT_CLEARED, severity, &message, now);
                }
            }
            Some(previous) => {
                for ((alarm, (active, unacked)), (was_active, was_unacked)) in
                    setup.alarms.iter().zip(states).zip(&previous)
                {
                    if *active != *was_active {
                        let event = if *active { EVENT_RAISED } else { EVENT_CLEARED };
                        self.push(&alarm.name, event, alarm.severity, &alarm.message, now);
                    }
                    if *was_unacked == Some(true) && *unacked == Some(false) {
                        self.push(
                            &alarm.name,
                            EVENT_ACKNOWLEDGED,
                            alarm.severity,
                            &alarm.message,
                            now,
                        );
                    }
                }
            }
        }
        self.previous = Some(states.to_vec());
        self.end_minute(now);
    }

    /// A minute that has passed with changes left out gives its `suppressed` event.
    fn end_minute(&mut self, now: u64) {
        if now.saturating_sub(self.minute.0) < 60_000 {
            return;
        }
        let left_out = self.minute.2;
        self.minute = (now, 0, 0);
        if left_out > 0 {
            self.add(AlarmEvent {
                seq: 0,
                time_ms: now,
                alarm: String::new(),
                event: EVENT_SUPPRESSED.into(),
                severity: 0,
                message: format!("{left_out} alarm changes in the last minute were left out"),
            });
        }
    }

    fn push(&mut self, alarm: &str, event: &str, severity: u8, message: &str, now: u64) {
        self.end_minute(now);
        let event = AlarmEvent {
            seq: 0,
            time_ms: now,
            alarm: alarm.into(),
            event: event.into(),
            severity,
            message: message.into(),
        };
        if self.minute.1 >= BURST {
            // Left out, but what is open still follows the alarm.
            self.minute.2 += 1;
            let key = event.alarm.to_ascii_uppercase();
            match event.event.as_str() {
                EVENT_RAISED => {
                    self.open
                        .insert(key, (event.alarm, event.severity, event.message));
                }
                EVENT_CLEARED => {
                    self.open.remove(&key);
                }
                _ => {}
            }
            return;
        }
        self.minute.1 += 1;
        self.add(event);
    }

    fn add(&mut self, mut event: AlarmEvent) {
        self.last_seq += 1;
        event.seq = self.last_seq;
        self.unwritten += 1;
        self.remember(event);
    }

    /// Writes the new events when the last write is a second old (`force`: at once).
    pub fn write(&mut self, now: u64, force: bool) {
        if self.unwritten == 0
            || (!force && now.saturating_sub(self.last_write_ms) < WRITE_INTERVAL_MS)
        {
            return;
        }
        let Some(dir) = self.dir.clone() else {
            self.unwritten = 0;
            return;
        };
        self.last_write_ms = now;
        let result = if self.rewrite || self.file_lines + self.unwritten > 2 * self.keep() {
            self.compact(&dir)
        } else {
            self.append(&dir)
        };
        match result {
            Ok(()) => {
                self.unwritten = 0;
                self.rewrite = false;
                if self
                    .message
                    .as_deref()
                    .is_some_and(|m| m.starts_with("alarm history: not written"))
                {
                    self.message = None;
                }
            }
            Err(error) => {
                let message = format!("alarm history: not written: {error}");
                if self.message.as_deref() != Some(message.as_str()) {
                    eprintln!("procerion-runtime: {message}");
                }
                self.message = Some(message);
            }
        }
    }

    fn lines(events: impl Iterator<Item = AlarmEvent>) -> String {
        events
            .filter_map(|e| serde_json::to_string(&e).ok())
            .map(|line| line + "\n")
            .collect()
    }

    fn append(&mut self, dir: &Path) -> std::io::Result<()> {
        let new = self.events.len() - self.unwritten;
        let text = Self::lines(self.events.iter().skip(new).cloned());
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(HISTORY))?;
        file.write_all(text.as_bytes())?;
        file.sync_data()?;
        self.file_lines += self.unwritten;
        Ok(())
    }

    /// The file written anew with what is kept (temporary file, then renamed).
    fn compact(&mut self, dir: &Path) -> std::io::Result<()> {
        let text = Self::lines(self.events.iter().cloned());
        let temporary = dir.join(format!("{HISTORY}.tmp"));
        {
            let mut file = std::fs::File::create(&temporary)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
        }
        std::fs::rename(&temporary, dir.join(HISTORY))?;
        self.file_lines = self.events.len();
        Ok(())
    }

    /// The newest `seq` (0: none).
    pub fn last_seq(&self) -> u64 {
        self.last_seq
    }

    /// The events kept after `seq`, oldest first.
    pub fn events_after(&self, seq: u64) -> Vec<AlarmEvent> {
        self.events
            .iter()
            .filter(|e| e.seq > seq)
            .cloned()
            .collect()
    }

    /// `runtime.alarms.erase` (runtime v0.44.0): everything kept goes, and the file is written
    /// anew at once with an `erased` event that says by whom and how many, followed by the
    /// alarms active now as `raised`, so the history still says which are on. `seq` goes on
    /// counting, so a reader sees the erase as the next event.
    pub fn erase(&mut self, by: &str, now: u64) -> AlarmErase {
        let erased = self.events.len() as u32;
        let open: Vec<_> = self.open.values().cloned().collect();
        self.add(AlarmEvent {
            seq: 0,
            time_ms: now,
            alarm: String::new(),
            event: EVENT_ERASED.into(),
            severity: 0,
            message: format!("{erased} events erased by {by}")
                .chars()
                .take(plc_runtime_client::alarms::MAX_MESSAGE)
                .collect(),
        });
        let seq = self.last_seq;
        for (alarm, severity, message) in open {
            self.add(AlarmEvent {
                seq: 0,
                time_ms: now,
                alarm,
                event: EVENT_RAISED.into(),
                severity,
                message,
            });
        }
        self.rewrite = true;
        self.write(now, true);
        AlarmErase { erased, seq }
    }

    /// `runtime.alarms.history`.
    pub fn read(&self, request: &AlarmHistoryRequest) -> AlarmHistory {
        let max = request.max.unwrap_or(MAX_READ).clamp(1, MAX_READ) as usize;
        let mut after = self.events.iter().filter(|e| e.seq > request.after);
        let events: Vec<_> = after.by_ref().take(max).cloned().collect();
        AlarmHistory {
            configured: self.setup.is_some(),
            alarms: self.setup.as_ref().map_or(0, |s| s.alarms.len() as u32),
            last: self.last_seq,
            more: after.next().is_some(),
            events,
            message: self.message.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plc_runtime_client::alarms::AlarmDefinition;

    fn setup(names: &[&str]) -> AlarmSetup {
        AlarmSetup {
            format: 1,
            alarms: names
                .iter()
                .map(|name| AlarmDefinition {
                    name: (*name).into(),
                    message: format!("{name} message"),
                    severity: 4,
                    active: format!("MAIN.Alarm_{name}_Active"),
                    unacked: Some(format!("MAIN.Alarm_{name}_Unacked")),
                })
                .collect(),
            keep: 100,
        }
    }

    fn kinds(history: &History) -> Vec<(String, String)> {
        history
            .events
            .iter()
            .map(|e| (e.alarm.clone(), e.event.clone()))
            .collect()
    }

    fn pair(alarm: &str, event: &str) -> (String, String) {
        (alarm.into(), event.into())
    }

    #[test]
    fn changes_become_events_kept_in_a_file_and_read_back_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut history = History::open_dir(dir.path().join("alarms"));
        history.set_setup(Some(setup(&["Tank", "Pump"])));
        // The first reading: nothing open in the history, so only the active one is raised.
        history.observe(&[(true, Some(true)), (false, Some(false))], 1_000);
        history.observe(&[(true, Some(false)), (true, Some(true))], 1_100);
        history.observe(&[(false, Some(false)), (true, Some(true))], 1_200);
        assert_eq!(
            kinds(&history),
            [
                pair("Tank", "raised"),
                pair("Tank", "acknowledged"),
                pair("Pump", "raised"),
                pair("Tank", "cleared")
            ]
        );
        assert_eq!(
            history.events.iter().map(|e| e.seq).collect::<Vec<_>>(),
            [1, 2, 3, 4]
        );
        // Not a second since the first write yet: kept back, then written.
        history.write(1_200, false);
        assert!(!dir.path().join("alarms").join(HISTORY).exists() || history.unwritten == 0);
        history.write(2_500, false);
        assert_eq!(history.unwritten, 0);

        let read = history.read(&AlarmHistoryRequest {
            after: 2,
            max: Some(1),
        });
        assert_eq!(
            (read.configured, read.alarms, read.last, read.more),
            (true, 2, 4, true)
        );
        assert_eq!(read.events[0].seq, 3);

        // A restart: the file gives the events back, and Pump is open. Pump is no longer active
        // and Tank came back, so the first reading clears one and raises the other.
        let mut again = History::open_dir(dir.path().join("alarms"));
        assert_eq!(again.events.len(), 4);
        again.set_setup(Some(setup(&["Tank", "Pump"])));
        again.observe(&[(true, Some(true)), (false, Some(false))], 9_000);
        assert_eq!(
            &kinds(&again)[4..],
            [pair("Tank", "raised"), pair("Pump", "cleared")]
        );
        assert_eq!(again.last_seq, 6);
        // An upload without Tank: still open in the history, so it is cleared.
        again.set_setup(Some(setup(&["Pump"])));
        again.observe(&[(false, Some(false))], 9_100);
        assert_eq!(kinds(&again).last().unwrap(), &pair("Tank", "cleared"));
        // The same alarm still active across an upload is not raised again.
        again.set_setup(Some(setup(&["Pump"])));
        again.observe(&[(true, Some(true))], 9_200);
        again.set_setup(Some(setup(&["Pump"])));
        again.observe(&[(true, Some(true))], 9_300);
        assert_eq!(
            kinds(&again)
                .iter()
                .filter(|k| **k == pair("Pump", "raised"))
                .count(),
            2
        );
        again.write(10_000, true);

        // A line cut short by a power loss is left out.
        let file = dir.path().join("alarms").join(HISTORY);
        let mut text = std::fs::read_to_string(&file).unwrap();
        text.push_str("{\"seq\": 99, \"time");
        std::fs::write(&file, text).unwrap();
        let read_back = History::open_dir(dir.path().join("alarms"));
        assert_eq!(read_back.events.len(), again.events.len());
        assert_eq!(read_back.last_seq, again.last_seq);
    }

    #[test]
    fn an_erase_leaves_one_event_and_the_alarms_still_on_also_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut history = History::open_dir(dir.path().to_path_buf());
        history.set_setup(Some(setup(&["Tank", "Pump"])));
        history.observe(&[(true, Some(true)), (false, Some(false))], 1_000);
        history.observe(&[(true, Some(false)), (true, Some(true))], 1_100);
        history.observe(&[(true, Some(false)), (false, Some(true))], 1_200);
        history.write(2_000, true);
        assert_eq!(history.events.len(), 4);
        let result = history.erase("lab", 3_000);
        assert_eq!(result, AlarmErase { erased: 4, seq: 5 });
        assert_eq!(
            kinds(&history),
            [pair("", "erased"), pair("Tank", "raised")]
        );
        assert_eq!(history.events[0].message, "4 events erased by lab");
        assert_eq!(history.events[1].seq, 6);
        // The file holds only what is left, and a restart keeps the seq and what is open: Tank
        // still on is not raised again.
        let text = std::fs::read_to_string(dir.path().join(HISTORY)).unwrap();
        assert_eq!(text.lines().count(), 2);
        let mut again = History::open_dir(dir.path().to_path_buf());
        assert_eq!(again.last_seq, 6);
        again.set_setup(Some(setup(&["Tank", "Pump"])));
        again.observe(&[(true, Some(false)), (false, Some(false))], 9_000);
        assert_eq!(again.events.len(), 2);
        // A reader after the last event it had sees the erase first.
        let read = again.read(&AlarmHistoryRequest {
            after: 4,
            max: None,
        });
        assert_eq!(read.events[0].event, EVENT_ERASED);
        // A file that still has events before an erase (written before the rewrite): dropped.
        let before = AlarmEvent {
            seq: 3,
            time_ms: 500,
            alarm: "Pump".into(),
            event: EVENT_RAISED.into(),
            severity: 4,
            message: String::new(),
        };
        let text = History::lines(std::iter::once(before).chain(history.events.iter().cloned()));
        std::fs::write(dir.path().join(HISTORY), text).unwrap();
        let read_back = History::open_dir(dir.path().to_path_buf());
        assert_eq!(
            kinds(&read_back),
            [pair("", "erased"), pair("Tank", "raised")]
        );
        assert!(!read_back.open.contains_key("PUMP"));
    }

    #[test]
    fn a_chattering_alarm_is_cut_off_and_the_file_is_compacted() {
        let dir = tempfile::tempdir().unwrap();
        let mut history = History::open_dir(dir.path().to_path_buf());
        let mut chatter = setup(&["Chatter"]);
        chatter.keep = 1000;
        history.set_setup(Some(chatter.clone()));
        let mut now = 100_000;
        history.observe(&[(false, None)], now);
        for i in 0..400 {
            now += 100;
            history.observe(&[(i % 2 == 0, None)], now);
        }
        // 400 changes in 40 s: BURST go in, the rest are counted.
        assert_eq!(history.events.len(), BURST);
        assert_eq!(history.minute.2, 400 - BURST as u64);
        now += 60_000;
        history.observe(&[(false, None)], now);
        let last = history.events.back().unwrap();
        assert_eq!(last.event, EVENT_SUPPRESSED);
        assert!(
            last.message.starts_with(&format!("{} ", 400 - BURST)),
            "{}",
            last.message
        );

        // Keep 100: written in parts, the file never holds more than twice that.
        chatter.keep = 100;
        history.set_setup(Some(chatter));
        for step in 0..30 {
            history.write(now + step * 2_000, false);
            for i in 0..10 {
                history.observe(&[(i % 2 == 0, None)], now + step * 2_000 + 61_000 * (i + 1));
            }
        }
        history.write(u64::MAX / 2, true);
        assert!(history.events.len() <= 100);
        let lines = std::fs::read_to_string(dir.path().join(HISTORY))
            .unwrap()
            .lines()
            .count();
        assert!(lines <= 200 && lines >= history.events.len(), "{lines}");
        let read_back = History::open_dir(dir.path().to_path_buf());
        assert_eq!(read_back.events.back(), history.events.back());
    }
}
