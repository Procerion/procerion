//! Programs compiled to a shared library that exports `abi/procerion_program.h`.
use crate::program::{type_size, Area, Located, Parallel, Program, Task, Variable, Width};
use libloading::{Library, Symbol};
use serde::Deserialize;
use std::ffi::{c_char, CStr};
use std::path::Path;

/// The ABI version this runtime drives.
pub const PROGRAM_ABI: u32 = 1;
const MAX_VARIABLE_BYTES: usize = 512;

#[repr(C)]
struct RawLocated {
    area: u8,
    size: u8,
    byte_index: u16,
    bit_index: u8,
    reserved: [u8; 3],
    pointer: *mut u8,
}

type Abi = unsafe extern "C" fn() -> u32;
type Identity = unsafe extern "C" fn() -> *const c_char;
type Count = unsafe extern "C" fn() -> u32;
type TaskInfo = unsafe extern "C" fn(u32, *mut *const c_char, *mut i64) -> u32;
type TaskRun = unsafe extern "C" fn(u32);
type Unload = unsafe extern "C" fn();
type TaskRunAt = unsafe extern "C" fn(u32, i64);
type TaskPriority = unsafe extern "C" fn(u32) -> i32;
type TaskLocated = unsafe extern "C" fn(u32, u32, *mut u32, *mut u32) -> u32;
type BusTask = unsafe extern "C" fn() -> *const c_char;
type EventTasks = unsafe extern "C" fn() -> *const c_char;
type SyncThreads = unsafe extern "C" fn(u32);
type TakeFault = unsafe extern "C" fn(*mut c_char, u32) -> u32;
type SimulateUtc = unsafe extern "C" fn(i64);
type LocatedInfo = unsafe extern "C" fn(u32, *mut RawLocated) -> u32;
type VariableRead = unsafe extern "C" fn(u8, u16, *mut u8, u32) -> u32;
type VariableWrite = unsafe extern "C" fn(u8, u16, *const u8, u32) -> u32;
type ProfileNames = unsafe extern "C" fn() -> *const c_char;
type ProfileValue = unsafe extern "C" fn(u32, u32, *mut u64) -> u32;
type ProfileReset = unsafe extern "C" fn();

/// The variable table STruC++ writes next to the program (`debug-map.json`).
#[derive(Deserialize)]
struct DebugMap {
    md5: String,
    leaves: Vec<Leaf>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Leaf {
    array_idx: u8,
    elem_idx: u16,
    path: String,
    #[serde(rename = "type")]
    kind: String,
    /// RETAIN or PERSISTENT (STruC++ 0.7: `"retain": true`, inherited into retained blocks).
    #[serde(default)]
    retain: bool,
}

/// Reads a variable table (`debug-map.json`) without loading the library: the build's identity
/// and its variables. Works for libraries built for another platform.
pub fn read_debug_map(debug_map: &Path) -> Result<(String, Vec<Variable>), String> {
    let (md5, variables, _) = parse_debug_map(debug_map)?;
    Ok((md5, variables))
}

/// As [`read_debug_map`], with the RETAIN and PERSISTENT variables among them.
pub fn read_debug_map_retained(
    debug_map: &Path,
) -> Result<(String, Vec<Variable>, Vec<Variable>), String> {
    parse_debug_map(debug_map)
}

/// The build's identity, its variables and the retained ones among them.
fn parse_debug_map(debug_map: &Path) -> Result<(String, Vec<Variable>, Vec<Variable>), String> {
    let map: DebugMap = serde_json::from_slice(
        &std::fs::read(debug_map).map_err(|e| format!("{}: {e}", debug_map.display()))?,
    )
    .map_err(|e| format!("{}: {e}", debug_map.display()))?;
    let mut retained = Vec::new();
    let variables = map
        .leaves
        .into_iter()
        .map(|leaf| {
            let variable = Variable {
                path: leaf.path.to_ascii_uppercase(),
                kind: leaf.kind,
                array: leaf.array_idx,
                element: leaf.elem_idx,
            };
            if leaf.retain {
                retained.push(variable.clone());
            }
            variable
        })
        .collect();
    Ok((map.md5, variables, retained))
}

/// A loaded program library. Unloading happens when this is dropped.
pub struct NativeProgram {
    identity: String,
    tasks: Vec<Task>,
    located: Vec<Located>,
    variables: Vec<Variable>,
    /// The RETAIN/PERSISTENT variables (runtime v0.21.0).
    retained: Vec<Variable>,
    run: TaskRun,
    /// `procerion_task_run_at` (runtime v0.18.0 builds), so TIME() advances.
    run_at: Option<TaskRunAt>,
    /// Set when the library was built for several threads.
    parallel: Option<Parallel>,
    /// `procerion_take_fault` (runtime v0.38.0 builds catch the program's exceptions).
    take_fault: Option<TakeFault>,
    /// `procerion_simulate_utc` (runtime v0.96.0).
    simulate_utc: Option<SimulateUtc>,
    read: VariableRead,
    write: VariableWrite,
    /// The profiler's counters and reset (runtime v0.90.0), in a program built to be measured.
    profile: Option<(ProfileValue, ProfileReset)>,
    /// `procerion_unload` (runtime v0.86.0 builds on Linux): runs the library's static
    /// destructors before it is unloaded, see [`Drop`].
    unload: Option<Unload>,
    /// The debugger (runtime v0.91.0), in a program built with `// procerion:debug`.
    debugger: Option<crate::debug::Debugger>,
    // Kept last so the function pointers above are dropped before the library.
    _library: std::sync::Arc<Library>,
}

impl Drop for NativeProgram {
    fn drop(&mut self) {
        // A library linked by Zig leaves its static destructors registered with __cxa_atexit
        // after dlclose; exit() would then call into unmapped memory. The glue runs and removes
        // them here, while the library is still loaded.
        // A task that waits in a breakpoint goes on first (it does not run here any more, but
        // nothing may wait on the library's lock when its objects go).
        if let Some(debugger) = &self.debugger {
            debugger.release();
        }
        if let Some(unload) = self.unload {
            // SAFETY: the program is no longer run (it is being dropped), and the function only
            // calls __cxa_finalize for this library's own handle.
            unsafe { unload() };
        }
    }
}

// The library's state is only touched from the thread that owns the program.
unsafe impl Send for NativeProgram {}

fn symbol<T: Copy>(library: &Library, name: &str) -> Result<T, String> {
    // SAFETY: the type matches the declaration in procerion_program.h.
    unsafe {
        let symbol: Symbol<T> = library
            .get(name.as_bytes())
            .map_err(|e| format!("program does not export {name}: {e}"))?;
        Ok(*symbol)
    }
}

impl NativeProgram {
    /// Loads `library` and its variable table `debug_map`. Refuses a library built for another
    /// ABI or a table that belongs to another build.
    pub fn load(library: &Path, debug_map: &Path) -> Result<Self, String> {
        let (md5, variables, retained) = parse_debug_map(debug_map)?;
        // SAFETY: loading runs the library's static constructors. Libraries come from Studio's
        // build of the user's own program, delivered by deploy.
        let lib = unsafe { Library::new(library) }
            .map_err(|e| format!("could not load {}: {e}", library.display()))?;
        let abi: Abi = symbol(&lib, "procerion_program_abi")?;
        // SAFETY: plain C calls into the library, per procerion_program.h.
        unsafe {
            let version = abi();
            if version != PROGRAM_ABI {
                return Err(format!(
                    "program uses interface version {version}; this runtime supports {PROGRAM_ABI}"
                ));
            }
            let identity: Identity = symbol(&lib, "procerion_program_identity")?;
            let text = identity();
            let identity = if text.is_null() {
                String::new()
            } else {
                CStr::from_ptr(text).to_string_lossy().into_owned()
            };
            if identity != md5 {
                return Err(format!(
                    "variable table belongs to build {}, the program is {identity}",
                    md5
                ));
            }
            let task_count: Count = symbol(&lib, "procerion_task_count")?;
            let task_info: TaskInfo = symbol(&lib, "procerion_task_info")?;
            let mut tasks = Vec::new();
            for index in 0..task_count() {
                let mut name = std::ptr::null();
                let mut interval = 0i64;
                if task_info(index, &mut name, &mut interval) != 0 {
                    return Err(format!("task {index} could not be described"));
                }
                tasks.push(Task {
                    name: if name.is_null() {
                        format!("TASK{index}")
                    } else {
                        CStr::from_ptr(name).to_string_lossy().into_owned()
                    },
                    interval_ns: interval.max(0),
                });
            }
            if tasks.is_empty() {
                return Err("program declares no task".into());
            }
            let located_count: Count = symbol(&lib, "procerion_located_count")?;
            let located_info: LocatedInfo = symbol(&lib, "procerion_located_info")?;
            let mut located = Vec::new();
            for index in 0..located_count() {
                let mut raw = RawLocated {
                    area: 0,
                    size: 0,
                    byte_index: 0,
                    bit_index: 0,
                    reserved: [0; 3],
                    pointer: std::ptr::null_mut(),
                };
                if located_info(index, &mut raw) != 0 || raw.pointer.is_null() {
                    return Err(format!("located variable {index} could not be described"));
                }
                located.push(Located {
                    area: match raw.area {
                        0 => Area::Input,
                        1 => Area::Output,
                        2 => Area::Memory,
                        other => return Err(format!("unknown located area {other}")),
                    },
                    width: match raw.size {
                        0 => Width::Bit,
                        1 => Width::Byte,
                        2 => Width::Word,
                        3 => Width::DWord,
                        4 => Width::LWord,
                        other => return Err(format!("unknown located size {other}")),
                    },
                    byte: raw.byte_index,
                    bit: raw.bit_index.min(7),
                    pointer: raw.pointer,
                });
            }
            let run_at: Option<TaskRunAt> = symbol(&lib, "procerion_task_run_at").ok();
            let threaded =
                symbol::<Count>(&lib, "procerion_threaded").is_ok_and(|threaded| threaded() == 1);
            let parallel = match (run_at, threaded) {
                (Some(run_at), true) => Some(parallel(&lib, run_at, tasks.len(), located.len())?),
                _ => None,
            };
            let take_fault: Option<TakeFault> = symbol(&lib, "procerion_take_fault").ok();
            // The profiler's POUs: their variables follow the program's own.
            let mut variables = variables;
            let profile = match symbol::<ProfileNames>(&lib, "procerion_profile_names") {
                Ok(names) => {
                    let text = names();
                    let text = if text.is_null() {
                        String::new()
                    } else {
                        CStr::from_ptr(text).to_string_lossy().into_owned()
                    };
                    let list: Vec<String> = text
                        .split(';')
                        .filter(|n| !n.is_empty())
                        .map(str::to_owned)
                        .collect();
                    crate::profile::parse_names(&serde_json::to_string(&list).unwrap_or_default())?;
                    variables.extend(crate::profile::variables(&list));
                    Some((
                        symbol(&lib, "procerion_profile_value")?,
                        symbol(&lib, "procerion_profile_reset")?,
                    ))
                }
                Err(_) => None,
            };
            let parallel = parallel.map(|parallel| Parallel {
                bus: bus_task(&lib, &tasks),
                events: event_tasks(&lib, &tasks),
                threads: symbol::<SyncThreads>(&lib, "procerion_sync_threads")
                    .ok()
                    .map(|tell| {
                        // The glue's function only stores the number and wakes its waiters.
                        std::sync::Arc::new(move |threads: u32| tell(threads))
                            as std::sync::Arc<dyn Fn(u32) + Send + Sync>
                    }),
                fault: take_fault.map(|take| {
                    // The glue's function guards its message with a mutex.
                    std::sync::Arc::new(move || fault_of(take))
                        as std::sync::Arc<dyn Fn() -> Option<String> + Send + Sync>
                }),
                ..parallel
            });
            let lib = std::sync::Arc::new(lib);
            let debugger = crate::debug::Debugger::of(&lib)?;
            Ok(Self {
                identity,
                tasks,
                located,
                variables,
                retained,
                run: symbol(&lib, "procerion_task_run")?,
                run_at,
                parallel,
                take_fault,
                simulate_utc: symbol(&lib, "procerion_simulate_utc").ok(),
                read: symbol(&lib, "procerion_variable_read")?,
                write: symbol(&lib, "procerion_variable_write")?,
                profile,
                unload: symbol(&lib, "procerion_unload").ok(),
                debugger,
                _library: lib,
            })
        }
    }
}

/// The tasks' priorities and located variables, for a library built for several threads.
///
/// # Safety
/// `library` exports `procerion_program.h` and `run_at` comes from it.
unsafe fn parallel(
    library: &Library,
    run_at: TaskRunAt,
    tasks: usize,
    located: usize,
) -> Result<Parallel, String> {
    let priority: TaskPriority = symbol(library, "procerion_task_priority")?;
    let ranges: TaskLocated = symbol(library, "procerion_task_located")?;
    let mut owned = vec![false; located];
    let mut own = Vec::new();
    for task in 0..tasks as u32 {
        let mut mine = Vec::new();
        for program in 0.. {
            let (mut offset, mut count) = (0u32, 0u32);
            if ranges(task, program, &mut offset, &mut count) != 0 {
                break;
            }
            let end = (offset as usize).saturating_add(count as usize);
            if end > located {
                return Err(format!(
                    "task {task} claims located variables beyond the {located} there are"
                ));
            }
            owned[offset as usize..end].fill(true);
            mine.extend(offset as usize..end);
        }
        own.push(mine);
    }
    let global: Vec<usize> = (0..located).filter(|&index| !owned[index]).collect();
    Ok(Parallel {
        // SAFETY: the glue runs different tasks on different threads (STRUCPP_THREADED); the
        // library stays loaded while the scan loop runs.
        run: std::sync::Arc::new(move |task, time| unsafe { run_at(task as u32, time) }),
        located: own,
        global,
        priorities: (0..tasks as u32).map(|task| priority(task)).collect(),
        bus: None,
        events: vec![None; tasks],
        threads: None,
        fault: None,
    })
}

/// Takes the program's fault message, if it has one.
fn fault_of(take: TakeFault) -> Option<String> {
    let mut buffer = [0u8; 512];
    // SAFETY: the glue writes at most the given size, NUL included, and locks its message.
    let found = unsafe { take(buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    (found == 1).then(|| {
        let end = buffer.iter().position(|&b| b == 0).unwrap_or(buffer.len());
        String::from_utf8_lossy(&buffer[..end]).into_owned()
    })
}

/// Per task, its event variable (`procerion_event_tasks`, runtime v0.20.0).
///
/// # Safety
/// `library` exports `procerion_program.h`.
unsafe fn event_tasks(library: &Library, tasks: &[Task]) -> Vec<Option<String>> {
    let mut events = vec![None; tasks.len()];
    let Ok(table) = symbol::<EventTasks>(library, "procerion_event_tasks") else {
        return events;
    };
    let table = table();
    if table.is_null() {
        return events;
    }
    for entry in CStr::from_ptr(table).to_string_lossy().split(';') {
        let Some((task, variable)) = entry.split_once('=') else {
            continue;
        };
        if let Some(index) = tasks.iter().position(|t| t.name.eq_ignore_ascii_case(task)) {
            events[index] = Some(variable.to_ascii_uppercase());
        }
    }
    events
}

/// The task the build names as its bus cycle task (`procerion_bus_task`, runtime v0.19.0),
/// if it is one of the program's tasks.
///
/// # Safety
/// `library` exports `procerion_program.h`.
unsafe fn bus_task(library: &Library, tasks: &[Task]) -> Option<usize> {
    let name: BusTask = symbol(library, "procerion_bus_task").ok()?;
    let name = name();
    if name.is_null() {
        return None;
    }
    let name = CStr::from_ptr(name).to_string_lossy();
    tasks
        .iter()
        .position(|task| task.name.eq_ignore_ascii_case(&name))
}

impl Program for NativeProgram {
    fn identity(&self) -> &str {
        &self.identity
    }
    fn tasks(&self) -> &[Task] {
        &self.tasks
    }
    fn located(&self) -> &[Located] {
        &self.located
    }
    fn variables(&self) -> &[Variable] {
        &self.variables
    }
    fn retained(&self) -> &[Variable] {
        &self.retained
    }
    fn run_task(&mut self, task: usize) {
        if task < self.tasks.len() {
            // SAFETY: index checked; called from the owning thread only.
            unsafe { (self.run)(task as u32) }
        }
    }
    fn run_task_at(&mut self, task: usize, time_ns: i64) {
        match self.run_at {
            // SAFETY: index checked; called from the owning thread only.
            Some(run_at) if task < self.tasks.len() => unsafe { run_at(task as u32, time_ns) },
            _ => self.run_task(task),
        }
    }
    fn parallel(&self) -> Option<Parallel> {
        self.parallel.clone()
    }
    fn take_fault(&mut self) -> Option<String> {
        self.take_fault.and_then(fault_of)
    }
    fn simulate_utc(&mut self, utc: i64) {
        if let Some(set) = self.simulate_utc {
            // SAFETY: plain C call that sets a number in the library.
            unsafe { set(utc) }
        }
    }
    fn debugger(&self) -> Option<crate::debug::Debugger> {
        self.debugger.clone()
    }
    fn read(&self, variable: &Variable) -> Vec<u8> {
        if let Some((value, _)) = self.profile {
            if variable.array == crate::profile::ARRAY && crate::profile::is_profile(&variable.path)
            {
                return crate::profile::read(variable, |site, counter| {
                    let mut out = 0u64;
                    // SAFETY: plain C call; the glue checks the site and the field.
                    unsafe { value(site as u32, counter as u32, &mut out) };
                    out
                });
            }
        }
        let mut buffer = [0u8; MAX_VARIABLE_BYTES];
        // SAFETY: the buffer is as large as the capacity passed.
        let n = unsafe {
            (self.read)(
                variable.array,
                variable.element,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
            )
        } as usize;
        buffer[..n.min(MAX_VARIABLE_BYTES)].to_vec()
    }
    fn write(&mut self, variable: &Variable, bytes: &[u8]) -> Result<(), String> {
        if let Some((_, reset)) = self.profile {
            if variable.array == crate::profile::ARRAY && crate::profile::is_profile(&variable.path)
            {
                if crate::profile::write(variable, bytes)? {
                    // SAFETY: plain C call; the counters are atomics.
                    unsafe { reset() };
                }
                return Ok(());
            }
        }
        if let Some(size) = type_size(&variable.kind) {
            if bytes.len() != size {
                return Err(format!("{} needs {size} bytes", variable.kind));
            }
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
            0 => Ok(()),
            1 => Err(format!("{} does not exist in the program", variable.path)),
            2 => Err(format!("{} is a constant", variable.path)),
            _ => Err(format!("{} cannot take this value", variable.path)),
        }
    }
}
