//! RETAIN and PERSISTENT variables (runtime v0.21.0).
//!
//! STruC++ lists the retained variables in the variable table (`retainVars` in
//! `debug-map.json`; PERSISTENT folds into RETAIN there). The runtime keeps their values in a
//! file and writes them back into the program:
//! - at start, before the program first runs;
//! - at a deploy, from the program it replaces, for every variable whose path and type are the
//!   same in the new program (so a retained value also survives a changed program, as
//!   PERSISTENT does in CODESYS).
//!
//! Every write wears the controller's flash (a PFC's internal NAND), so the file is only
//! written when a value changed, at most once per `interval_ms`, and at a stop, a deploy and
//! an update. `interval_ms: 0` writes only then; `enabled: false` turns retain off; `path` puts
//! the file elsewhere (an SD card, a USB stick). A power cut loses at most the last interval.
//!
//! The file is JSON, written to a temporary file and renamed over the old one, so a power cut
//! while writing leaves the previous values.
use crate::program::{Program, Variable};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Default shortest time between two writes of the file.
pub const DEFAULT_INTERVAL_MS: u64 = 10_000;
const FILE_NAME: &str = "retain.json";

/// `retain` in the runtime configuration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetainConfig {
    /// Keep RETAIN/PERSISTENT values (default). Off: nothing is written or restored.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// The file, or a folder to put `retain.json` in. Default: the programs folder.
    #[serde(default)]
    pub path: Option<PathBuf>,
    /// Shortest time between two writes while the program runs, in ms; 0 writes only at a
    /// stop, a deploy and an update. Default 10 000.
    #[serde(default = "default_interval")]
    pub interval_ms: u64,
}

fn yes() -> bool {
    true
}

fn default_interval() -> u64 {
    DEFAULT_INTERVAL_MS
}

impl Default for RetainConfig {
    fn default() -> Self {
        Self { enabled: true, path: None, interval_ms: DEFAULT_INTERVAL_MS }
    }
}

impl RetainConfig {
    pub fn check(&self) -> Result<(), String> {
        if self.interval_ms != 0 && self.interval_ms < 1000 {
            return Err("retain.interval_ms must be 0 or at least 1000".into());
        }
        Ok(())
    }

    /// The store, or `None` when retain is off. `programs`: the default folder; a relative
    /// `path` is relative to `base` (the configuration's folder).
    pub fn store(&self, base: &Path, programs: &Path) -> Option<RetainStore> {
        if !self.enabled {
            return None;
        }
        let file = match &self.path {
            None => programs.join(FILE_NAME),
            Some(path) => {
                let path = if path.is_absolute() { path.clone() } else { base.join(path) };
                if path.is_dir() || path.extension().is_none() {
                    path.join(FILE_NAME)
                } else {
                    path
                }
            }
        };
        Some(RetainStore::new(file, Duration::from_millis(self.interval_ms)))
    }
}

/// One saved value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub path: String,
    pub kind: String,
    /// The raw little-endian value as hexadecimal.
    pub value: String,
}

#[derive(Serialize, Deserialize)]
struct File {
    schema: u32,
    /// The program the values were read from.
    program: String,
    values: Vec<Saved>,
}

/// The values of `variables` in `program`, to save or carry over.
pub fn read(program: &dyn Program, variables: &[Variable]) -> Vec<Saved> {
    variables
        .iter()
        .map(|variable| Saved {
            path: variable.path.clone(),
            kind: variable.kind.clone(),
            value: hex(&program.read(variable)),
        })
        .filter(|saved| !saved.value.is_empty())
        .collect()
}

/// Pairs read values with their variables (as [`read`] does from a stopped program).
pub fn from_values(variables: &[Variable], values: Vec<Vec<u8>>) -> Vec<Saved> {
    variables
        .iter()
        .zip(values)
        .filter(|(_, bytes)| !bytes.is_empty())
        .map(|(variable, bytes)| Saved { path: variable.path.clone(), kind: variable.kind.clone(), value: hex(&bytes) })
        .collect()
}

/// Logs a restore: how many values came back, and which did not.
pub fn report(when: &str, restored: usize, skipped: &[String]) {
    if restored > 0 {
        eprintln!("retain: {restored} value(s) restored ({when})");
    }
    if !skipped.is_empty() {
        eprintln!("retain: not restored, the type changed or the program refused: {}", skipped.join(", "));
    }
}

/// Writes the saved values into `program`'s retained variables with the same path and type.
/// Returns how many were restored, and the paths that could not be (type changed, refused).
pub fn restore(program: &mut dyn Program, saved: &[Saved]) -> (usize, Vec<String>) {
    let mut restored = 0;
    let mut skipped = Vec::new();
    let retained: Vec<Variable> = program.retained().to_vec();
    for variable in &retained {
        let Some(value) = saved.iter().find(|s| s.path.eq_ignore_ascii_case(&variable.path)) else {
            continue;
        };
        if !value.kind.eq_ignore_ascii_case(&variable.kind) {
            skipped.push(format!("{} ({} → {})", variable.path, value.kind, variable.kind));
            continue;
        }
        match unhex(&value.value).map(|bytes| program.write(variable, &bytes)) {
            Some(Ok(())) => restored += 1,
            _ => skipped.push(variable.path.clone()),
        }
    }
    (restored, skipped)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

/// The retain file, and when it was last written.
pub struct RetainStore {
    file: PathBuf,
    interval: Duration,
    state: Mutex<StoreState>,
}

struct StoreState {
    /// What the file holds now, so an unchanged set is not written again.
    written: Option<Vec<Saved>>,
    at: Option<Instant>,
}

impl RetainStore {
    pub fn new(file: PathBuf, interval: Duration) -> Self {
        Self { file, interval, state: Mutex::new(StoreState { written: None, at: None }) }
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Whether the values are saved while the program runs (`interval_ms` > 0).
    pub fn periodic(&self) -> Option<Duration> {
        (!self.interval.is_zero()).then_some(self.interval)
    }

    /// The saved values; none when there is no file yet.
    pub fn load(&self) -> Result<Vec<Saved>, String> {
        let bytes = match std::fs::read(&self.file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(format!("{}: {error}", self.file.display())),
        };
        let file: File = serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", self.file.display()))?;
        self.lock().written = Some(file.values.clone());
        Ok(file.values)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, StoreState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Writes `values` if they differ from what the file holds. `due_only`: also wait for the
    /// interval since the last write (the periodic save); a stop or a deploy writes at once.
    /// Returns whether the file was written.
    pub fn save(&self, program: &str, values: Vec<Saved>, due_only: bool) -> Result<bool, String> {
        let mut state = self.lock();
        if state.written.as_ref() == Some(&values) {
            return Ok(false);
        }
        if due_only && state.at.is_some_and(|at| at.elapsed() < self.interval) {
            return Ok(false);
        }
        let text = serde_json::to_vec_pretty(&File { schema: 1, program: program.into(), values: values.clone() })
            .map_err(|e| e.to_string())?;
        write_atomically(&self.file, &text).map_err(|e| format!("{}: {e}", self.file.display()))?;
        state.written = Some(values);
        state.at = Some(Instant::now());
        Ok(true)
    }

    /// Removes the saved values (a cold start: the next start uses the initial values).
    pub fn clear(&self) -> Result<(), String> {
        match std::fs::remove_file(&self.file) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", self.file.display())),
        }
        *self.lock() = StoreState { written: None, at: None };
        Ok(())
    }
}

/// Writes `text` beside `path` and renames it over `path`, synced to the disk first.
fn write_atomically(path: &Path, text: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("json.new");
    {
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(text)?;
        file.sync_all()?;
    }
    std::fs::rename(&temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::fake::FakeProgram;
    use crate::program::Task;

    fn program(retained: &[&str]) -> FakeProgram {
        FakeProgram::new(
            vec![Task { name: "Main".into(), interval_ns: 10_000_000 }],
            vec![("Main.Count", "DINT", None), ("Main.Setpoint", "REAL", None), ("Main.Temp", "INT", None)],
            Box::new(|_, _| {}),
        )
        .with_retained(retained)
    }

    #[test]
    fn values_are_saved_only_when_changed_and_restored_by_path_and_type() {
        let dir = tempfile::tempdir().unwrap();
        let store = RetainStore::new(dir.path().join("retain.json"), Duration::from_secs(10));
        let mut first = program(&["Main.Count", "Main.Setpoint"]);
        let count = first.variable("MAIN.COUNT").unwrap().clone();
        first.write(&count, &42i32.to_le_bytes()).unwrap();
        let retained = first.retained().to_vec();
        assert!(store.save("a", read(&first, &retained), false).unwrap());
        // Unchanged: not written again; changed but not due: not written either.
        assert!(!store.save("a", read(&first, &retained), false).unwrap());
        first.write(&count, &43i32.to_le_bytes()).unwrap();
        assert!(!store.save("a", read(&first, &retained), true).unwrap());
        assert!(store.save("a", read(&first, &retained), false).unwrap());

        // A new program: Count kept, Setpoint changed type, Temp not retained.
        let mut second = FakeProgram::new(
            vec![Task { name: "Main".into(), interval_ns: 10_000_000 }],
            vec![("Main.Count", "DINT", None), ("Main.Setpoint", "INT", None), ("Main.Temp", "INT", None)],
            Box::new(|_, _| {}),
        )
        .with_retained(&["Main.Count", "Main.Setpoint"]);
        let saved = RetainStore::new(dir.path().join("retain.json"), Duration::ZERO).load().unwrap();
        let (restored, skipped) = restore(&mut second, &saved);
        assert_eq!(restored, 1);
        assert_eq!(skipped.len(), 1, "{skipped:?}");
        let count = second.variable("MAIN.COUNT").unwrap().clone();
        assert_eq!(second.read(&count), 43i32.to_le_bytes());

        store.clear().unwrap();
        assert!(store.load().unwrap().is_empty());
    }

    #[test]
    fn the_configuration_turns_retain_off_or_moves_the_file() {
        let base = Path::new("/etc/procerion");
        let programs = Path::new("/home/procerion/programs");
        let off: RetainConfig = serde_json::from_str(r#"{"enabled": false}"#).unwrap();
        assert!(off.store(base, programs).is_none());
        let default = RetainConfig::default().store(base, programs).unwrap();
        assert_eq!(default.file(), programs.join("retain.json"));
        assert_eq!(default.periodic(), Some(Duration::from_secs(10)));
        let moved: RetainConfig = serde_json::from_str(r#"{"path": "/media/sd/procerion", "interval_ms": 0}"#).unwrap();
        let store = moved.store(base, programs).unwrap();
        assert_eq!(store.file(), Path::new("/media/sd/procerion/retain.json"));
        assert_eq!(store.periodic(), None);
        let file: RetainConfig = serde_json::from_str(r#"{"path": "/media/sd/keep.json"}"#).unwrap();
        assert_eq!(file.store(base, programs).unwrap().file(), Path::new("/media/sd/keep.json"));
        let fast: RetainConfig = serde_json::from_str(r#"{"interval_ms": 100}"#).unwrap();
        assert!(fast.check().is_err());
    }

    #[test]
    fn a_reset_gives_the_stopped_program_its_initial_values_and_deletes_the_file() {
        use crate::control::Controller;
        use crate::io::SimulatedIo;
        use crate::scan::Scanner;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("retain.json");
        let mut first = program(&["Main.Count"]);
        let count = first.variable("MAIN.COUNT").unwrap().clone();
        first.write(&count, &42i32.to_le_bytes()).unwrap();
        let (io, _) = SimulatedIo::new(16);
        let scanner = Scanner::new(Box::new(first), Box::new(io), None, None).unwrap();
        let controller = Controller::new(scanner, None, true)
            .with_retain(Some(RetainStore::new(file.clone(), Duration::ZERO)));
        // Refused while the program runs.
        let refused = controller.retain_reset_with(Box::new(program(&["Main.Count"])), "lab").unwrap_err();
        assert!(refused.message.contains("Stop"), "{}", refused.message);
        controller.stop().unwrap();
        assert!(file.is_file(), "a stop saves");
        // Another program is not the loaded one.
        let mut other = program(&["Main.Count"]);
        other.identity = "other".into();
        assert!(controller.retain_reset_with(Box::new(other), "lab").is_err());
        assert_eq!(controller.read(vec![count.clone()]).unwrap()[0][..4], 42i32.to_le_bytes());
        let result = controller.retain_reset_with(Box::new(program(&["Main.Count"])), "lab").unwrap();
        assert_eq!(result.retained, 1);
        assert!(!file.exists(), "the saved values are deleted");
        assert_eq!(controller.read(vec![count.clone()]).unwrap()[0][..4], 0i32.to_le_bytes());
        assert!(controller.scan_status().is_none(), "the program stays stopped");
        // Without a deployer there is no installed program to load again.
        assert!(controller.retain_reset("lab").is_err());
    }

    #[test]
    fn hex_round_trips() {
        assert_eq!(unhex(&hex(&[0, 1, 0xab, 0xff])), Some(vec![0, 1, 0xab, 0xff]));
        assert_eq!(unhex("abc"), None);
        assert_eq!(unhex("zz"), None);
    }
}
