//! The black box on the PLC (runtime v0.27.0, plugin API v1.20): with `blackbox.json` in the
//! program's package the runtime always records the chosen variables after every run of a task,
//! and saves the window around a moment to a file on the PLC: when a channel triggers, when
//! the watchdog stops the program, when an IDE asks, or (runtime v0.30.0, `on_alarm`) when the
//! HMI gateway says an alarm came. The files stay until the newest `keep`
//! push them out, so a fault can be looked at afterwards, also when no IDE was connected.
//!
//! The scanner records under a short lock (a recording like the scope's, never stopped); a
//! thread of its own writes the windows, so the scan never waits for the flash. Triggered
//! and alarm saves come at most every `min_interval_s`, to spare the flash.
use plc_runtime_client::blackbox::{BlackBoxConfig, BlackBoxEntry, BlackBoxList, BlackBoxRecording, FILE};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// The black box's setup for the running program, and the writer's state.
#[derive(Default)]
pub struct BlackBox {
    /// Where the files go; none: no black box (for example in tests that do not ask for one).
    pub dir: Option<PathBuf>,
    pub setup: Option<Setup>,
    last_save: Option<Instant>,
    pub suppressed: u64,
    /// The watchdog's fault when it was last looked at, to save once when a new one comes.
    fault_seen: Option<String>,
    /// Why the program's black box could not be set up.
    pub message: Option<String>,
}

pub struct Setup {
    pub config: BlackBoxConfig,
    pub program: String,
    pub task: String,
    pub period_ns: u64,
}

/// The setup in a program's folder, if its package brought one.
pub fn load(dir: &Path) -> Result<Option<BlackBoxConfig>, String> {
    match std::fs::read_to_string(dir.join(FILE)) {
        Ok(text) => BlackBoxConfig::parse(&text).map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{FILE}: {error}")),
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// `bb-<saved ms>-<reason>-<samples>`: the list needs no file opened.
fn parse_id(id: &str) -> Option<(u64, String, u32)> {
    let mut parts = id.strip_prefix("bb-")?.splitn(3, '-');
    let saved = parts.next()?.parse().ok()?;
    let reason = parts.next()?.to_owned();
    let samples = parts.next()?.parse().ok()?;
    Some((saved, reason, samples))
}

impl BlackBox {
    /// Remembers the fault there is now, so only a new one saves.
    pub fn arm(&mut self, fault: Option<String>) {
        self.fault_seen = fault;
    }

    /// Whether `fault` is new since the last look; remembers it.
    pub fn new_fault(&mut self, fault: Option<String>) -> Option<String> {
        if fault == self.fault_seen {
            return None;
        }
        self.fault_seen = fault.clone();
        fault
    }

    /// Writes a window; a triggered one only when the last save is long enough ago.
    pub fn write(&mut self, frame: crate::scope::Frame, fault: Option<&str>) -> Result<Option<String>, String> {
        let (Some(dir), Some(setup)) = (&self.dir, &self.setup) else { return Ok(None) };
        if frame.reason == "trigger" || frame.reason == plc_runtime_client::scope::EVENT_ALARM {
            let interval = std::time::Duration::from_secs(u64::from(setup.config.min_interval_s));
            if self.last_save.is_some_and(|at| at.elapsed() < interval) {
                self.suppressed += 1;
                return Ok(None);
            }
        }
        let mut saved_ms = now_ms();
        // Two saves in the same millisecond keep both.
        while dir.join(format!("bb-{saved_ms}-{}-{}.json", frame.reason, frame.times.len())).exists() {
            saved_ms += 1;
        }
        let id = format!("bb-{saved_ms}-{}-{}", frame.reason, frame.times.len());
        let reason = match (frame.reason, fault) {
            ("watchdog", Some(fault)) => format!("watchdog: {fault}"),
            // The alarm noted at the moment it was saved for says which.
            ("alarm", _) => match frame.events.iter().rev().find(|e| e.kind == "alarm" && e.time_ns == frame.trigger_ns) {
                Some(event) => format!("alarm: {}", event.text),
                None => "alarm".to_owned(),
            },
            (reason, _) => reason.to_owned(),
        };
        let recording = BlackBoxRecording {
            format: 1,
            id: id.clone(),
            saved_ms,
            reason,
            program: setup.program.clone(),
            task: setup.task.clone(),
            period_ns: setup.period_ns,
            channels: setup.config.channels.clone(),
            trigger_ns: frame.trigger_ns,
            times_ns: frame.times,
            values: frame.values,
            events: frame.events,
        };
        std::fs::create_dir_all(dir).map_err(|e| format!("black box: {}: {e}", dir.display()))?;
        let text = serde_json::to_string(&recording).map_err(|e| e.to_string())?;
        // Written beside it and renamed, so a power cut leaves no half file under the name.
        let temporary = dir.join(format!("{id}.tmp"));
        std::fs::write(&temporary, text).map_err(|e| format!("black box: {e}"))?;
        std::fs::rename(&temporary, dir.join(format!("{id}.json"))).map_err(|e| format!("black box: {e}"))?;
        self.last_save = Some(Instant::now());
        self.prune(setup.config.keep as usize);
        Ok(Some(id))
    }

    /// Keeps the newest `keep` recordings.
    fn prune(&self, keep: usize) {
        let mut entries = self.entries();
        if entries.len() <= keep {
            return;
        }
        entries.sort_by_key(|e| std::cmp::Reverse(e.saved_ms));
        if let Some(dir) = &self.dir {
            for old in &entries[keep..] {
                let _ = std::fs::remove_file(dir.join(format!("{}.json", old.id)));
            }
        }
    }

    /// The saved recordings, newest first.
    pub fn entries(&self) -> Vec<BlackBoxEntry> {
        let Some(dir) = &self.dir else { return Vec::new() };
        let Ok(read) = std::fs::read_dir(dir) else { return Vec::new() };
        let mut entries: Vec<BlackBoxEntry> = read
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                let id = name.strip_suffix(".json")?.to_owned();
                let (saved_ms, reason, samples) = parse_id(&id)?;
                let bytes = entry.metadata().map_or(0, |m| m.len());
                Some(BlackBoxEntry { id, saved_ms, reason, samples, bytes })
            })
            .collect();
        entries.sort_by_key(|e| std::cmp::Reverse(e.saved_ms));
        entries
    }

    pub fn list(&self) -> BlackBoxList {
        BlackBoxList {
            configured: self.setup.is_some(),
            channels: self.setup.as_ref().map(|s| s.config.channels.clone()).unwrap_or_default(),
            task: self.setup.as_ref().map(|s| s.task.clone()),
            suppressed: self.suppressed,
            recordings: self.entries(),
            message: self.message.clone(),
        }
    }

    pub fn get(&self, id: &str) -> Result<BlackBoxRecording, String> {
        let dir = self.dir.as_ref().ok_or("This runtime keeps no black box.")?;
        if !plc_runtime_client::blackbox::valid_id(id) {
            return Err("Not a black box recording.".into());
        }
        let text = std::fs::read_to_string(dir.join(format!("{id}.json"))).map_err(|_| format!("No black box recording {id}."))?;
        serde_json::from_str(&text).map_err(|e| format!("{id}: {e}"))
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        let dir = self.dir.as_ref().ok_or("This runtime keeps no black box.")?;
        if !plc_runtime_client::blackbox::valid_id(id) {
            return Err("Not a black box recording.".into());
        }
        std::fs::remove_file(dir.join(format!("{id}.json"))).map_err(|_| format!("No black box recording {id}."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_carry_what_the_list_shows() {
        assert_eq!(parse_id("bb-1733220000000-trigger-2000"), Some((1733220000000, "trigger".into(), 2000)));
        assert_eq!(parse_id("bb-1-watchdog-5"), Some((1, "watchdog".into(), 5)));
        assert_eq!(parse_id("other.json"), None);
    }
}

#[cfg(test)]
mod controller_tests {
    use super::*;
    use crate::control::Controller;
    use crate::io::SimulatedIo;
    use crate::program::fake::FakeProgram;
    use crate::program::Task;
    use crate::scan::Scanner;
    use std::time::Duration;

    fn counting() -> FakeProgram {
        FakeProgram::new(
            vec![Task { name: "Fast".into(), interval_ns: 10_000_000 }],
            vec![("Main.Count", "DINT", None)],
            Box::new(|_, cells| {
                let count = FakeProgram::cell(cells, "Main.Count");
                let value = i32::from_le_bytes(cells[count].bytes[..4].try_into().unwrap()) + 1;
                cells[count].bytes[..4].copy_from_slice(&value.to_le_bytes());
            }),
        )
    }

    /// Ticks the writer until `done` or 5 s.
    fn until(controller: &Controller, done: impl Fn(&BlackBoxList) -> bool) -> BlackBoxList {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            controller.black_box_tick();
            let list = controller.black_box_list();
            if done(&list) || Instant::now() > deadline {
                return list;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn the_black_box_saves_at_its_trigger_and_when_asked_and_keeps_the_newest() {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("program");
        std::fs::create_dir_all(&program).unwrap();
        // COUNT goes up every 10 ms: it rises through 30.5 at its 31st cycle.
        std::fs::write(program.join(FILE), r#"{"format": 1, "channels": [{"path": "MAIN.COUNT", "type": "DINT"}], "window": 20, "pre": 50, "trigger": {"channel": 0, "edge": "rising", "level": 30.5}, "keep": 2, "min_interval_s": 60}"#).unwrap();
        let (io, _) = SimulatedIo::new(16);
        let scanner = Scanner::new(Box::new(counting()), Box::new(io), None, None).unwrap();
        let controller = Controller::new(scanner, None, true).with_black_box_dir(folder.path().join("blackbox"));
        assert!(!controller.black_box_list().configured);
        controller.apply_black_box(Some(&program)).unwrap();
        let list = until(&controller, |l| !l.recordings.is_empty());
        assert!(list.configured && list.task.as_deref() == Some("Fast"));
        let first = &list.recordings[0];
        assert_eq!((first.reason.as_str(), first.samples), ("trigger", 20));
        let recording = controller.black_box_get(&first.id).unwrap();
        assert_eq!(recording.values[0][10], 31., "the trigger is in the middle: {:?}", recording.values[0]);
        assert_eq!(recording.trigger_ns, recording.times_ns[10]);
        assert!(recording.values[0].windows(2).all(|p| p[1] - p[0] == 1.), "every cycle");
        assert_eq!((recording.task.as_str(), recording.period_ns, recording.program.as_str()), ("Fast", 10_000_000, "fake"));
        // Asked for: saved once the part after now came in.
        controller.save_black_box().unwrap();
        let list = until(&controller, |l| l.recordings.len() == 2);
        assert_eq!(list.recordings[0].reason, "request");
        // A third: only the newest two stay.
        std::thread::sleep(Duration::from_millis(20));
        controller.save_black_box().unwrap();
        let list = until(&controller, |l| l.recordings.iter().filter(|r| r.reason == "request").count() == 2);
        assert_eq!(list.recordings.len(), 2, "{:?}", list.recordings);
        assert!(list.recordings.iter().all(|r| r.reason == "request"), "the oldest, the trigger, went");
        // Deleted, and ids that are not files of the black box.
        controller.black_box_delete(&list.recordings[1].id).unwrap();
        assert_eq!(controller.black_box_list().recordings.len(), 1);
        assert!(controller.black_box_get("../secret").is_err());
        assert!(controller.black_box_delete("bb-1-x-1").is_err());
        // A new program without a black box ends it.
        controller.replace(Box::new(counting())).unwrap();
        controller.apply_black_box(None).unwrap();
        assert!(!controller.black_box_list().configured);
        assert!(controller.save_black_box().is_err());
    }

    /// Runtime v0.29.0: an upload with the same black box keeps its recording, so what is
    /// saved after it shows the old program, the upload and the new one on one axis.
    #[test]
    fn the_black_box_goes_on_through_an_upload_with_the_same_setup() {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("program");
        std::fs::create_dir_all(&program).unwrap();
        std::fs::write(program.join(FILE), r#"{"format": 1, "channels": [{"path": "MAIN.COUNT", "type": "DINT"}], "window": 60, "pre": 50}"#).unwrap();
        let (io, _) = SimulatedIo::new(16);
        let scanner = Scanner::new(Box::new(counting()), Box::new(io), None, None).unwrap();
        let controller = Controller::new(scanner, None, true).with_black_box_dir(folder.path().join("blackbox"));
        controller.apply_black_box(Some(&program)).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        controller.replace(Box::new(counting())).unwrap();
        controller.apply_black_box(Some(&program)).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        controller.save_black_box().unwrap();
        let list = until(&controller, |l| !l.recordings.is_empty());
        let recording = controller.black_box_get(&list.recordings[0].id).unwrap();
        let upload = recording.events.iter().find(|e| e.kind == "upload").expect("the upload is in the window");
        let at = recording.times_ns.iter().position(|&t| t == upload.time_ns).unwrap();
        let counts = &recording.values[0];
        assert!(at > 0 && counts[at] == 1. && counts[at - 1] > 1., "the old program before it: {counts:?}");
        assert!(recording.times_ns.windows(2).all(|p| p[1] > p[0]), "{:?}", recording.times_ns);
        // Another setup starts afresh: what came before belongs to the old one.
        std::fs::write(program.join(FILE), r#"{"format": 1, "channels": [{"path": "MAIN.COUNT", "type": "DINT"}], "window": 30, "pre": 50}"#).unwrap();
        controller.replace(Box::new(counting())).unwrap();
        controller.apply_black_box(Some(&program)).unwrap();
        std::thread::sleep(Duration::from_millis(150));
        controller.save_black_box().unwrap();
        let list = until(&controller, |l| l.recordings.len() == 2);
        let fresh = controller.black_box_get(&list.recordings[0].id).unwrap();
        assert!(fresh.events.iter().all(|e| e.kind != "upload"), "{:?}", fresh.events);
    }

    /// Runtime v0.30.0: an alarm that came saves the window around it when the setup has
    /// `on_alarm`, at most every `min_interval_s`; one that went or was acknowledged does not.
    #[test]
    fn an_alarm_that_came_saves_the_window_around_it() {
        use plc_runtime_client::scope::ScopeNote;
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("program");
        std::fs::create_dir_all(&program).unwrap();
        let note = |text: &str, raised| ScopeNote { kind: "alarm".into(), text: text.into(), raised, ..Default::default() };
        std::fs::write(program.join(FILE), r#"{"format": 1, "channels": [{"path": "MAIN.COUNT", "type": "DINT"}], "window": 20, "pre": 50, "on_alarm": true, "min_interval_s": 60}"#).unwrap();
        let (io, _) = SimulatedIo::new(16);
        let scanner = Scanner::new(Box::new(counting()), Box::new(io), None, None).unwrap();
        let controller = Controller::new(scanner, None, true).with_black_box_dir(folder.path().join("blackbox"));
        controller.apply_black_box(Some(&program)).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        // Gone and acknowledged: marks only.
        controller.scope_note(&note("cleared: Tank high (TANK.HIGH)", false)).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        controller.black_box_tick();
        assert!(controller.black_box_list().recordings.is_empty(), "nothing saved for a cleared alarm");
        controller.scope_note(&note("raised: Tank high (TANK.HIGH)", true)).unwrap();
        let list = until(&controller, |l| !l.recordings.is_empty());
        assert_eq!((list.recordings[0].reason.as_str(), list.recordings[0].samples), ("alarm", 20));
        let recording = controller.black_box_get(&list.recordings[0].id).unwrap();
        assert_eq!(recording.reason, "alarm: raised: Tank high (TANK.HIGH)");
        assert_eq!(recording.trigger_ns, recording.times_ns[10], "the alarm is in the middle");
        assert!(recording.events.iter().any(|e| e.kind == "alarm" && e.time_ns == recording.trigger_ns));
        // Another soon after spares the flash: counted, not saved.
        controller.scope_note(&note("raised: Pump fault (PUMP.FAULT)", true)).unwrap();
        let list = until(&controller, |l| l.suppressed > 0);
        assert_eq!((list.recordings.len(), list.suppressed), (1, 1));
        // Without on_alarm the alarm is only a mark.
        std::fs::write(program.join(FILE), r#"{"format": 1, "channels": [{"path": "MAIN.COUNT", "type": "DINT"}], "window": 20, "pre": 50, "min_interval_s": 0}"#).unwrap();
        controller.replace(Box::new(counting())).unwrap();
        controller.apply_black_box(Some(&program)).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        controller.scope_note(&note("raised: Tank high (TANK.HIGH)", true)).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        controller.black_box_tick();
        assert_eq!(controller.black_box_list().recordings.len(), 1, "no new save");
    }

    /// Runtime v0.45.0: the alarms of the alarm configuration that the runtime watches are marks
    /// in the black box (and the scope recording) by themselves, and one that came saves the
    /// window around it with `on_alarm`, with no HMI gateway.
    #[test]
    fn an_alarm_of_the_alarm_configuration_saves_the_black_box_by_itself() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("program");
        std::fs::create_dir_all(&program).unwrap();
        std::fs::write(program.join(FILE), r#"{"format": 1, "channels": [{"path": "MAIN.COUNT", "type": "DINT"}], "window": 20, "pre": 50, "on_alarm": true, "min_interval_s": 0}"#).unwrap();
        std::fs::write(
            program.join(plc_runtime_client::alarms::FILE),
            r#"{"format": 1, "alarms": [{"name": "Tank", "message": "Tank high", "severity": 4, "active": "Main.Alarm_Tank_Active"}]}"#,
        )
        .unwrap();
        let active = std::sync::Arc::new(AtomicBool::new(false));
        let on = active.clone();
        let fake = FakeProgram::new(
            vec![Task { name: "Fast".into(), interval_ns: 10_000_000 }],
            vec![("Main.Count", "DINT", None), ("Main.Alarm_Tank_Active", "BOOL", None)],
            Box::new(move |_, cells| {
                let count = FakeProgram::cell(cells, "Main.Count");
                let value = i32::from_le_bytes(cells[count].bytes[..4].try_into().unwrap()) + 1;
                cells[count].bytes[..4].copy_from_slice(&value.to_le_bytes());
                let alarm = FakeProgram::cell(cells, "Main.Alarm_Tank_Active");
                cells[alarm].bytes[0] = on.load(Ordering::Relaxed) as u8;
            }),
        );
        let (io, _) = SimulatedIo::new(16);
        let scanner = Scanner::new(Box::new(fake), Box::new(io), None, None).unwrap();
        let controller = Controller::new(scanner, None, true)
            .with_black_box_dir(folder.path().join("blackbox"))
            .with_alarm_dir(folder.path().join("alarms"));
        controller.apply_black_box(Some(&program)).unwrap();
        controller.apply_alarms(Some(&program)).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        controller.alarm_tick();
        active.store(true, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(50));
        controller.alarm_tick();
        let list = until(&controller, |l| !l.recordings.is_empty());
        assert_eq!(list.recordings[0].reason, "alarm");
        let recording = controller.black_box_get(&list.recordings[0].id).unwrap();
        assert_eq!(recording.reason, "alarm: raised: Tank high (Tank)");
        // It went: a mark, no save.
        active.store(false, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(50));
        controller.alarm_tick();
        std::thread::sleep(Duration::from_millis(300));
        controller.black_box_tick();
        assert_eq!(controller.black_box_list().recordings.len(), 1);
    }

    /// Runtime v0.31.0: a note from an IDE at a sample of the scope recording goes there and at
    /// the black box's sample of the same moment, also when the black box went on through an
    /// upload and the scope recording started after it (their times differ).
    #[test]
    fn a_note_at_a_scope_sample_reaches_the_black_box_at_the_same_moment() {
        use plc_runtime_client::scope::{ScopeNote, ScopeRead, ScopeStart};
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("program");
        std::fs::create_dir_all(&program).unwrap();
        std::fs::write(program.join(FILE), r#"{"format": 1, "channels": [{"path": "MAIN.COUNT", "type": "DINT"}], "window": 200, "pre": 90}"#).unwrap();
        let (io, _) = SimulatedIo::new(16);
        let scanner = Scanner::new(Box::new(counting()), Box::new(io), None, None).unwrap();
        let controller = Controller::new(scanner, None, true).with_black_box_dir(folder.path().join("blackbox"));
        controller.apply_black_box(Some(&program)).unwrap();
        std::thread::sleep(Duration::from_millis(150));
        // An upload: the black box goes on, its times now after the old program's.
        controller.replace(Box::new(counting())).unwrap();
        controller.apply_black_box(Some(&program)).unwrap();
        let count = plc_runtime_client::Symbol { path: "MAIN.COUNT".into(), kind: "DINT".into(), address: serde_json::json!({"array": 0, "element": 0}) };
        let start = ScopeStart { program: "fake".into(), channels: vec![count], task: None, every: 1, samples: 1000, trigger: None };
        let started = controller.scope_start(&start).unwrap();
        std::thread::sleep(Duration::from_millis(250));
        let data = controller.scope_read(&ScopeRead { recording: started.recording, after: 0, max: None }).unwrap();
        assert!(data.times_ns.len() > 10, "{}", data.times_ns.len());
        let row = data.times_ns.len() - 8;
        let (time_ns, value) = (data.times_ns[row], data.values[0][row]);
        let note = ScopeNote { kind: "note".into(), text: "valve opened by hand".into(), recording: Some(started.recording), time_ns: Some(time_ns), ..Default::default() };
        controller.scope_note(&note).unwrap();
        // In the scope recording at that sample (read again from the start).
        let again = controller.scope_read(&ScopeRead { recording: started.recording, after: 0, max: None }).unwrap();
        let noted = again.events.iter().find(|e| e.kind == "note").expect("the note is in the scope recording");
        assert_eq!((noted.time_ns, noted.sample, noted.text.as_str()), (time_ns, data.first + row as u64, "valve opened by hand"));
        // In the black box at the sample that shows the same count.
        controller.save_black_box().unwrap();
        let list = until(&controller, |l| !l.recordings.is_empty());
        let saved = controller.black_box_get(&list.recordings[0].id).unwrap();
        let event = saved.events.iter().find(|e| e.kind == "note").expect("the note is in the black box");
        let at = saved.times_ns.iter().position(|&t| t == event.time_ns).unwrap();
        assert_eq!(saved.values[0][at], value, "the same moment: {:?} vs {value}", &saved.values[0][at.saturating_sub(2)..at + 2]);
        assert_ne!(event.time_ns, time_ns, "the black box counts from before the upload");
        // A recording that is gone, and a moment the buffer no longer holds.
        assert!(controller.scope_note(&ScopeNote { recording: Some(started.recording + 1), ..note.clone() }).is_err());
        controller.scope_note(&ScopeNote { time_ns: Some(1), ..note }).unwrap();
        let notes = controller.scope_read(&ScopeRead { recording: started.recording, after: 0, max: None }).unwrap().events.into_iter().filter(|e| e.kind == "note").count();
        assert_eq!(notes, 1, "nothing at a moment before the recording");
    }

    #[test]
    fn a_new_watchdog_fault_saves_what_came_before_once() {
        let folder = tempfile::tempdir().unwrap();
        let config = BlackBoxConfig::parse(r#"{"format": 1, "channels": [{"path": "MAIN.COUNT", "type": "DINT"}], "window": 10}"#).unwrap();
        let mut black_box = BlackBox { dir: Some(folder.path().into()), ..Default::default() };
        black_box.setup = Some(Setup { config, program: "fake".into(), task: "Fast".into(), period_ns: 10_000_000 });
        // A fault from before a restart does not save; a new one does, once.
        black_box.arm(Some("old".into()));
        assert_eq!(black_box.new_fault(Some("old".into())), None);
        assert_eq!(black_box.new_fault(Some("overloaded".into())).as_deref(), Some("overloaded"));
        assert_eq!(black_box.new_fault(Some("overloaded".into())), None);
        let program = counting();
        let variable = crate::program::Program::variable(&program, "Main.Count").unwrap().clone();
        let mut recording = crate::scope::Recording::black_box(0, 1, vec![variable], vec!["DINT".into()], 10, 80, None);
        let mut program = program;
        for run in 0..25u64 {
            crate::program::Program::run_task(&mut program, 0);
            recording.record(0, run * 10_000_000, &program);
        }
        assert!(recording.capture_now("watchdog"));
        let frames = recording.take_frames();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].values[0], (16..=25).map(f64::from).collect::<Vec<_>>(), "the newest window");
        let id = black_box.write(frames.into_iter().next().unwrap(), Some("overloaded")).unwrap().unwrap();
        let saved = black_box.get(&id).unwrap();
        assert_eq!(saved.reason, "watchdog: overloaded");
        assert_eq!(saved.trigger_ns, 240_000_000, "the last sample before it stopped");
    }
}
