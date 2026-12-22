//! The debugger (runtime v0.91.0): breakpoints, stepping and the call stack in a program built
//! with `// procerion:debug` in its source (plugin API v1.49, `runtime.debug.*`).
//!
//! The rewrite before STruC++ puts a frame first in every PROGRAM, FUNCTION_BLOCK, FUNCTION and
//! METHOD and a probe before the first statement of each line (scripts/st-rewrite.mjs); the
//! library waits in the probe of a breakpoint (abi/procerion_std.hpp) and exports the controls
//! (abi/strucpp_glue.cpp). Only the task that reaches it waits: with one scan thread that is the
//! whole program, with a thread per task the other tasks go on. While it waits:
//! - the scan loop does not count the pause as an overrun and starts its next scan from now;
//! - the watchdog leaves the waiting thread alone;
//! - reads and plain writes go to the program at once, under the debugger's lock;
//! - the outputs keep their last values: the I/O is not exchanged. A fieldbus coupler's own
//!   watchdog may switch its outputs off.
//!
//! A stop, a deploy or a shutdown first takes every breakpoint away and lets the task go on.

use crate::program::Variable;
use libloading::Library;
use plc_runtime_client::debug::{effective, DebugState, Frame, Resume};
use serde::{Deserialize, Serialize};
use std::ffi::c_char;
use std::sync::{Arc, Mutex};

/// The file with the names and lines, written next to `debug-map.json` by compile-openplc.mjs.
pub const FILE: &str = "debug.json";
/// Lines the library can hold breakpoints for (`MAX_LINES` in the header).
pub const MAX_LINES: u32 = 1 << 18;

/// What the build knows: the POUs (in the order of their frames), the lines with a probe, and
/// the first and last line of each POU's body.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DebugInfo {
    pub names: Vec<String>,
    pub lines: Vec<u32>,
    pub starts: Vec<u32>,
    pub ends: Vec<u32>,
}

impl DebugInfo {
    /// Checks the file's content: names as the profiler's, lines within the library's limit.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut info: DebugInfo = serde_json::from_str(text).map_err(|e| format!("{FILE}: {e}"))?;
        crate::profile::parse_names(&serde_json::to_string(&info.names).unwrap_or_default())
            .map_err(|e| e.replace(crate::profile::FILE, FILE))?;
        if info
            .lines
            .iter()
            .chain(&info.starts)
            .chain(&info.ends)
            .any(|l| *l == 0 || *l >= MAX_LINES)
        {
            return Err(format!("{FILE}: a line outside 1–{}", MAX_LINES - 1));
        }
        if info.starts.len() != info.names.len() || info.ends.len() != info.names.len() {
            return Err(format!("{FILE}: a start and an end for each POU"));
        }
        info.lines.sort_unstable();
        info.lines.dedup();
        Ok(info)
    }

    /// The first and last line of each body.
    pub fn bodies(&self) -> Vec<(u32, u32)> {
        self.starts
            .iter()
            .copied()
            .zip(self.ends.iter().copied())
            .collect()
    }

    /// The file next to a debug map, if the program was built for the debugger.
    pub fn beside(debug_map: &std::path::Path) -> Result<Option<Self>, String> {
        match std::fs::read_to_string(debug_map.with_file_name(FILE)) {
            Ok(text) => Self::parse(&text).map(Some),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("{FILE}: {error}")),
        }
    }

    /// The glue function that gives the library's copy of it to the runtime.
    pub fn glue(&self) -> String {
        let json = serde_json::to_string(self)
            .unwrap_or_default()
            .replace('\\', "\\\\")
            .replace('"', "\\\"");
        format!("\nextern \"C\" PROCERION_EXPORT const char *procerion_debug_info(void) {{ return \"{json}\"; }}\n")
    }
}

type Set = unsafe extern "C" fn(*const u32, u32);
type FilterFn = unsafe extern "C" fn(*mut std::ffi::c_void, u32) -> u32;
type Rules =
    unsafe extern "C" fn(*const u32, *const u8, u32, Option<FilterFn>, *mut std::ffi::c_void);
type VariableRead = unsafe extern "C" fn(u8, u16, *mut u8, u32) -> u32;
type ResumeFn = unsafe extern "C" fn(u32);
type StateFn = unsafe extern "C" fn(*mut c_char, u32) -> u32;
type Count = unsafe extern "C" fn() -> u32;
type Read = unsafe extern "C" fn(u8, u16, *mut u8, u32) -> u32;
type Write = unsafe extern "C" fn(u8, u16, *const u8, u32) -> u32;
type Info = unsafe extern "C" fn() -> *const c_char;
type ProfileValue = unsafe extern "C" fn(u32, u32, *mut u64) -> u32;

const NOT_PAUSED: u32 = u32::MAX;

/// The library's debugger, usable from any thread while the program is loaded.
#[derive(Clone)]
pub struct Debugger {
    set: Set,
    /// `procerion_debug_rules` and `procerion_variable_read` (runtime v0.92.0 builds).
    rules: Option<(Rules, VariableRead)>,
    /// The conditions the library asks; kept while it may ask them.
    filter: Arc<Mutex<Option<Arc<Filter>>>>,
    resume: ResumeFn,
    state: StateFn,
    count: Count,
    read: Read,
    write: Write,
    profile: Option<ProfileValue>,
    info: Arc<DebugInfo>,
    breakpoints: Arc<Mutex<Vec<u32>>>,
    // Keeps the library mapped while a copy of this is around.
    _library: Arc<Library>,
}

/// Where the library says it stands.
#[derive(Debug, Default, PartialEq, Deserialize)]
struct Raw {
    paused: bool,
    pauses: u32,
    #[serde(default)]
    task: String,
    #[serde(default)]
    line: u32,
    #[serde(default)]
    stack: Vec<(u32, u32)>,
}

impl Debugger {
    /// The debugger of `library`, if it was built with `// procerion:debug`.
    ///
    /// # Safety
    /// `library` is a program library built by the Procerion toolchain.
    pub unsafe fn of(library: &Arc<Library>) -> Result<Option<Self>, String> {
        let Ok(info) = library.get::<Info>(b"procerion_debug_info\0") else {
            return Ok(None);
        };
        let text = info();
        if text.is_null() {
            return Ok(None);
        }
        let info = DebugInfo::parse(&std::ffi::CStr::from_ptr(text).to_string_lossy())?;
        let get = |name: &str| format!("the program lacks {name} of the debugger");
        Ok(Some(Self {
            set: *library
                .get(b"procerion_debug_set\0")
                .map_err(|_| get("procerion_debug_set"))?,
            rules: library
                .get::<Rules>(b"procerion_debug_rules\0")
                .ok()
                .map(|f| *f)
                .zip(
                    library
                        .get::<VariableRead>(b"procerion_variable_read\0")
                        .ok()
                        .map(|f| *f),
                ),
            filter: Arc::default(),
            resume: *library
                .get(b"procerion_debug_resume\0")
                .map_err(|_| get("procerion_debug_resume"))?,
            state: *library
                .get(b"procerion_debug_state\0")
                .map_err(|_| get("procerion_debug_state"))?,
            count: *library
                .get(b"procerion_debug_count\0")
                .map_err(|_| get("procerion_debug_count"))?,
            read: *library
                .get(b"procerion_debug_read\0")
                .map_err(|_| get("procerion_debug_read"))?,
            write: *library
                .get(b"procerion_debug_write\0")
                .map_err(|_| get("procerion_debug_write"))?,
            profile: library
                .get::<ProfileValue>(b"procerion_profile_value\0")
                .ok()
                .map(|f| *f),
            info: Arc::new(info),
            breakpoints: Arc::default(),
            _library: library.clone(),
        }))
    }

    pub fn info(&self) -> &DebugInfo {
        &self.info
    }

    /// The program can take conditions and hit counts (built by runtime v0.92.0 or newer).
    pub fn takes_conditions(&self) -> bool {
        self.rules.is_some()
    }

    /// Sets the breakpoints asked for, each on the line that takes it, with the conditions and
    /// hit counts of some of them (`rules`, keyed by a line asked for); gives the lines.
    pub fn set_with(&self, lines: &[u32], rules: Vec<WhenToStop>) -> Result<Vec<u32>, String> {
        if rules.is_empty() {
            return Ok(self.set(lines));
        }
        let Some((set_rules, read)) = self.rules else {
            return Err("The program was built by an older runtime and cannot take conditions. Build and upload it again.".into());
        };
        let bodies = self.info.bodies();
        let at = |line: u32| effective(line, &self.info.lines, &bodies);
        let mut taken: Vec<u32> = lines.iter().filter_map(|line| at(*line)).collect();
        taken.sort_unstable();
        taken.dedup();
        let mut by_line = std::collections::HashMap::new();
        for rule in rules {
            if let Some(line) = at(rule.line) {
                by_line.insert(line, rule);
            }
        }
        let kinds: Vec<u8> = taken
            .iter()
            .map(|line| if by_line.contains_key(line) { 2 } else { 1 })
            .collect();
        let filter = Arc::new(Filter {
            read,
            rules: by_line,
        });
        let context = Arc::as_ptr(&filter) as *mut std::ffi::c_void;
        // SAFETY: the arrays describe `taken` and `kinds`; the glue installs the filter under its
        // lock, and `self.filter` keeps it alive until the next set or release replaces it there.
        unsafe {
            set_rules(
                taken.as_ptr(),
                kinds.as_ptr(),
                taken.len() as u32,
                Some(ask),
                context,
            )
        };
        let old = self
            .filter
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replace(filter);
        drop(old);
        *self.breakpoints.lock().unwrap_or_else(|e| e.into_inner()) = taken.clone();
        Ok(taken)
    }

    /// Sets the breakpoints asked for, each on the line that takes it; gives those lines.
    pub fn set(&self, lines: &[u32]) -> Vec<u32> {
        let bodies = self.info.bodies();
        let mut taken: Vec<u32> = lines
            .iter()
            .filter_map(|line| effective(*line, &self.info.lines, &bodies))
            .collect();
        taken.sort_unstable();
        taken.dedup();
        // SAFETY: pointer and length describe `taken`; the glue copies them under its lock.
        unsafe { (self.set)(taken.as_ptr(), taken.len() as u32) };
        *self.breakpoints.lock().unwrap_or_else(|e| e.into_inner()) = taken.clone();
        taken
    }

    pub fn resume(&self, mode: Resume) {
        let mode = match mode {
            Resume::Continue => 0,
            Resume::Into => 1,
            Resume::Over => 2,
            Resume::Out => 3,
        };
        // SAFETY: plain C call.
        unsafe { (self.resume)(mode) };
    }

    /// Takes every breakpoint away and lets a waiting task go on: before a stop or a deploy.
    pub fn release(&self) {
        self.breakpoints
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        // SAFETY: plain C call.
        unsafe { (self.resume)(4) };
        // The glue has forgotten the filter.
        self.filter.lock().unwrap_or_else(|e| e.into_inner()).take();
    }

    /// How many pauses so far, and whether a task waits now.
    pub fn count(&self) -> (u32, bool) {
        // SAFETY: plain C call.
        let value = unsafe { (self.count)() };
        (value >> 1, value & 1 == 1)
    }

    pub fn paused(&self) -> bool {
        self.count().1
    }

    fn raw(&self) -> Raw {
        let mut buffer = vec![0u8; 4096];
        // SAFETY: the glue writes at most `size` bytes and says when it needs more.
        let mut n =
            unsafe { (self.state)(buffer.as_mut_ptr().cast(), buffer.len() as u32) } as usize;
        if n >= buffer.len() {
            buffer = vec![0u8; n + 1];
            // SAFETY: as above, with the size it asked for.
            n = unsafe { (self.state)(buffer.as_mut_ptr().cast(), buffer.len() as u32) } as usize;
        }
        serde_json::from_slice(&buffer[..n.min(buffer.len())]).unwrap_or_default()
    }

    /// Where the program stands, for `runtime.debug.state`.
    pub fn state(&self, program: &str) -> DebugState {
        let raw = self.raw();
        let name = |site: u32| {
            self.info
                .names
                .get(site as usize)
                .cloned()
                .unwrap_or_else(|| "?".into())
        };
        let mut stack: Vec<Frame> = raw
            .stack
            .iter()
            .map(|(site, line)| Frame {
                pou: name(*site),
                line: *line,
            })
            .collect();
        stack.truncate(plc_runtime_client::debug::MAX_FRAMES);
        DebugState {
            program: program.into(),
            available: true,
            paused: raw.paused,
            task: raw.task,
            line: raw.line,
            stack,
            pauses: raw.pauses,
            breakpoints: self
                .breakpoints
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
        }
    }

    /// Reads a variable while a task waits; None when none does.
    pub fn read(&self, variable: &Variable) -> Option<Vec<u8>> {
        if variable.array == crate::profile::ARRAY && crate::profile::is_profile(&variable.path) {
            let value = self.profile?;
            return Some(crate::profile::read(variable, |site, counter| {
                let mut out = 0u64;
                // SAFETY: plain C call; the glue checks the site and the field.
                unsafe { value(site as u32, counter as u32, &mut out) };
                out
            }));
        }
        let mut buffer = [0u8; 512];
        // SAFETY: the buffer is as large as the capacity passed.
        let n = unsafe {
            (self.read)(
                variable.array,
                variable.element,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
            )
        };
        (n != NOT_PAUSED).then(|| buffer[..(n as usize).min(buffer.len())].to_vec())
    }

    /// Writes a variable once while a task waits; None when none does.
    pub fn write(&self, variable: &Variable, bytes: &[u8]) -> Option<Result<(), String>> {
        if crate::profile::is_profile(&variable.path) {
            return Some(Err(format!(
                "{} cannot be written while the program waits",
                variable.path
            )));
        }
        // SAFETY: pointer and length describe `bytes`.
        match unsafe {
            (self.write)(
                variable.array,
                variable.element,
                bytes.as_ptr(),
                bytes.len() as u32,
            )
        } {
            NOT_PAUSED => None,
            0 => Some(Ok(())),
            2 => Some(Err(format!("{} is a constant", variable.path))),
            _ => Some(Err(format!("{} cannot take this value", variable.path))),
        }
    }
}

/// When a breakpoint stops: a condition over variables of the program, and a hit count.
pub struct WhenToStop {
    /// The line asked for (it moves with the breakpoint to the line that takes it).
    pub line: u32,
    pub condition: Option<(plc_runtime_client::debug_expr::Condition, Vec<Variable>)>,
    /// Stops every `hits`-th time the condition holds (0 and 1 = every time).
    pub hits: u32,
    pub count: std::sync::atomic::AtomicU32,
}

struct Filter {
    read: VariableRead,
    rules: std::collections::HashMap<u32, WhenToStop>,
}

/// The value of a variable as a number: BOOL 0/1, TIME in ms, NaN for what is not a number.
pub fn number(kind: &str, bytes: &[u8]) -> f64 {
    let take = |n: usize| -> Option<[u8; 8]> {
        let mut out = [0u8; 8];
        out[..n].copy_from_slice(bytes.get(..n)?);
        Some(out)
    };
    let value = || -> Option<f64> {
        Some(match kind {
            "BOOL" => (*bytes.first()? != 0) as u8 as f64,
            "SINT" => bytes.first().map(|b| *b as i8 as f64)?,
            "USINT" | "BYTE" => *bytes.first()? as f64,
            "INT" => i16::from_le_bytes(take(2)?[..2].try_into().ok()?) as f64,
            "UINT" | "WORD" => u16::from_le_bytes(take(2)?[..2].try_into().ok()?) as f64,
            "DINT" => i32::from_le_bytes(take(4)?[..4].try_into().ok()?) as f64,
            "UDINT" | "DWORD" => u32::from_le_bytes(take(4)?[..4].try_into().ok()?) as f64,
            "REAL" => f32::from_le_bytes(take(4)?[..4].try_into().ok()?) as f64,
            "LINT" => i64::from_le_bytes(take(8)?) as f64,
            "ULINT" | "LWORD" => u64::from_le_bytes(take(8)?) as f64,
            "LREAL" => f64::from_le_bytes(take(8)?),
            "TIME" => i64::from_le_bytes(take(8)?) as f64 / 1e6,
            _ => return None,
        })
    };
    value().unwrap_or(f64::NAN)
}

/// Whether `kind` can be read in a condition.
pub fn is_number(kind: &str) -> bool {
    !number(kind, &[0; 8]).is_nan()
}

/// Asked by the library at a breakpoint with a rule, on the task's thread.
unsafe extern "C" fn ask(context: *mut std::ffi::c_void, line: u32) -> u32 {
    // SAFETY: `context` is the filter installed with this function; it lives until the glue has
    // dropped it (see `Debugger::set_with`).
    let filter = unsafe { &*(context as *const Filter) };
    let Some(rule) = filter.rules.get(&line) else {
        return 1;
    };
    if let Some((condition, variables)) = &rule.condition {
        let values: Vec<f64> = variables
            .iter()
            .map(|variable| {
                let mut buffer = [0u8; 16];
                // SAFETY: the buffer is as large as the capacity passed; this is the task's own
                // thread, inside the program.
                let n = unsafe {
                    (filter.read)(
                        variable.array,
                        variable.element,
                        buffer.as_mut_ptr(),
                        buffer.len() as u32,
                    )
                };
                number(&variable.kind, &buffer[..(n as usize).min(buffer.len())])
            })
            .collect();
        if !condition.holds(&values) {
            return 0;
        }
    }
    let count = rule
        .count
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        + 1;
    (rule.hits <= 1 || count % rule.hits == 0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_checked_and_goes_into_the_library_as_a_string() {
        let info = DebugInfo::parse(
            r#"{"names":["FB_A.Twice","Main"],"lines":[9,3,4,4],"starts":[2,8],"ends":[5,10]}"#,
        )
        .unwrap();
        assert_eq!(info.lines, [3, 4, 9]);
        assert_eq!(info.bodies(), [(2, 5), (8, 10)]);
        assert!(
            DebugInfo::parse(r#"{"names":["A;B"],"lines":[],"starts":[1],"ends":[2]}"#).is_err()
        );
        assert!(
            DebugInfo::parse(r#"{"names":["A"],"lines":[0],"starts":[1],"ends":[2]}"#).is_err()
        );
        assert!(DebugInfo::parse(r#"{"names":["A"],"lines":[],"starts":[],"ends":[]}"#).is_err());
        let glue = info.glue();
        assert!(glue.contains(r#"return "{\"names\":[\"FB_A.Twice\",\"Main\"],\"lines\":[3,4,9],\"starts\":[2,8],\"ends\":[5,10]}";"#), "{glue}");
    }

    #[test]
    fn values_become_numbers() {
        assert_eq!(number("BOOL", &[1]), 1.0);
        assert_eq!(number("INT", &(-5i16).to_le_bytes()), -5.0);
        assert_eq!(number("REAL", &2.5f32.to_le_bytes()), 2.5);
        assert_eq!(number("TIME", &2_000_000_000i64.to_le_bytes()), 2000.0);
        assert!(number("STRING", &[3, b'a']).is_nan());
        assert!(number("DINT", &[1]).is_nan());
        assert!(is_number("UDINT") && !is_number("STRING"));
    }

    #[test]
    fn the_librarys_state_reads() {
        let raw: Raw = serde_json::from_str(
            r#"{"paused":true,"pauses":2,"task":"Fast","line":12,"stack":[[1,30],[0,12]]}"#,
        )
        .unwrap();
        assert_eq!(raw.stack, [(1, 30), (0, 12)]);
        let idle: Raw = serde_json::from_str(r#"{"paused":false,"pauses":0}"#).unwrap();
        assert!(!idle.paused && idle.stack.is_empty());
    }
}
