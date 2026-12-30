//! The program interface between the scan loop and a compiled PLC program.
//!
//! [`crate::native::NativeProgram`] implements it for shared libraries that export
//! `abi/procerion_program.h` (STruC++ today, Procerion's own compiler later). The scan loop,
//! the bus and the plugin API only see this trait, so the compiler can change underneath.

/// Memory area of a located variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Input,
    Output,
    Memory,
}

/// Width of a located variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    Bit,
    Byte,
    Word,
    DWord,
    LWord,
}

impl Width {
    /// Bytes in the process image; a bit occupies part of one byte.
    pub fn bytes(self) -> usize {
        match self {
            Self::Bit | Self::Byte => 1,
            Self::Word => 2,
            Self::DWord => 4,
            Self::LWord => 8,
        }
    }

    fn letter(self) -> char {
        match self {
            Self::Bit => 'X',
            Self::Byte => 'B',
            Self::Word => 'W',
            Self::DWord => 'D',
            Self::LWord => 'L',
        }
    }
}

/// A variable declared `AT %I…`, `%Q…` or `%M…`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Located {
    pub area: Area,
    pub width: Width,
    pub byte: u16,
    pub bit: u8,
    /// The variable's storage inside the program. Only the scan thread touches it.
    pub pointer: *mut u8,
}

impl Located {
    /// Where the variable starts in its area. The number in the address counts units of
    /// the address's width, as in IEC 61131-3 and CODESYS: `%IW6` is `%IB12`, `%MD2` is
    /// `%MB8`; `%IX3.1` and `%IB3` are byte 3. (STruC++ passes the number as it is written.)
    pub fn offset(&self) -> usize {
        match self.width {
            Width::Bit | Width::Byte => self.byte as usize,
            width => self.byte as usize * width.bytes(),
        }
    }

    /// The IEC address, for example `%IX0.3` or `%QW10`.
    pub fn address(&self) -> String {
        let area = match self.area {
            Area::Input => 'I',
            Area::Output => 'Q',
            Area::Memory => 'M',
        };
        match self.width {
            Width::Bit => format!("%{area}X{}.{}", self.byte, self.bit),
            width => format!("%{area}{}{}", width.letter(), self.byte),
        }
    }
}

/// A task the program declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub name: String,
    /// 0 means every scan.
    pub interval_ns: i64,
}

/// A variable the runtime can read and write by name, for Watch and the bus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variable {
    /// Upper-case path, for example `MAININSTANCE.COUNTER` or `CONFIG0.PRICES.SPOTPRICENOW`.
    pub path: String,
    /// IEC type name.
    pub kind: String,
    pub array: u8,
    pub element: u16,
}

/// What a program built for several threads offers (runtime v0.18.0): each task on its own
/// thread, at the same time as the others.
#[derive(Clone)]
pub struct Parallel {
    /// Runs task `.0` with TIME() at `.1` nanoseconds. Safe to call for different tasks from
    /// different threads at once, never for the same task twice at once.
    #[allow(clippy::type_complexity)]
    pub run: std::sync::Arc<dyn Fn(usize, i64) + Send + Sync>,
    /// Per task, the indices into [`Program::located`] of its own programs.
    pub located: Vec<Vec<usize>>,
    /// The located variables no program claims (`VAR_GLOBAL … AT`): every task exchanges
    /// them, and writes back only what it changed.
    pub global: Vec<usize>,
    /// Per task, its PRIORITY: 0 is the most urgent.
    pub priorities: Vec<i32>,
    /// The task chosen to exchange the I/O and the buses (runtime v0.19.0); `None` picks the
    /// shortest interval.
    pub bus: Option<usize>,
    /// Per task, the BOOL variable whose rising edge starts it (an event task, `SINGLE`,
    /// runtime v0.20.0). A task with neither an interval nor an event is freewheeling.
    pub events: Vec<Option<String>>,
    /// Tells the program how many task threads run it (`procerion_sync_threads`, runtime
    /// v0.32.0): its mutexes and semaphores wait only with more than one, and 0 ends the waits
    /// when the threads stop.
    #[allow(clippy::type_complexity)]
    pub threads: Option<std::sync::Arc<dyn Fn(u32) + Send + Sync>>,
    /// The first fault in the program's code since the last call (`procerion_take_fault`,
    /// runtime v0.38.0), as [`Program::take_fault`], callable from the task threads.
    #[allow(clippy::type_complexity)]
    pub fault: Option<std::sync::Arc<dyn Fn() -> Option<String> + Send + Sync>>,
}

/// A loaded program, driven by the scan loop from one thread.
pub trait Program: Send {
    /// Identity of the build, compared with the symbol table Studio has.
    fn identity(&self) -> &str;
    fn tasks(&self) -> &[Task];
    fn located(&self) -> &[Located];
    fn variables(&self) -> &[Variable];
    /// The RETAIN/PERSISTENT variables, kept across restarts and deploys (runtime v0.21.0).
    fn retained(&self) -> &[Variable] {
        &[]
    }
    fn run_task(&mut self, task: usize);
    /// Runs a task with TIME() at `time_ns` (since the program started). A program that does
    /// not take the time runs as [`Self::run_task`].
    fn run_task_at(&mut self, task: usize, time_ns: i64) {
        let _ = time_ns;
        self.run_task(task);
    }
    /// UTC_SECONDS() is `utc` plus TIME() from now on, for a simulation.
    fn simulate_utc(&mut self, utc: i64) {
        let _ = utc;
    }
    /// The first fault in the program's code since the last call (runtime v0.38.0): an
    /// exception the task caught, for example an array index out of its bounds. The task ended
    /// there; the scan loop stops the program with the outputs off.
    fn take_fault(&mut self) -> Option<String> {
        None
    }
    /// How to run the tasks on threads of their own, if the program was built for it.
    fn parallel(&self) -> Option<Parallel> {
        None
    }
    /// The debugger, if the program was built with `// procerion:debug` (runtime v0.91.0).
    fn debugger(&self) -> Option<crate::debug::Debugger> {
        None
    }
    /// Reads a variable's raw little-endian value. Empty if it cannot be read.
    fn read(&self, variable: &Variable) -> Vec<u8>;
    /// Writes a variable's raw value. The program may overwrite it on the next scan.
    fn write(&mut self, variable: &Variable, bytes: &[u8]) -> Result<(), String>;

    fn variable(&self, path: &str) -> Option<&Variable> {
        self.variables()
            .iter()
            .find(|v| v.path.eq_ignore_ascii_case(path))
    }
}

/// Byte size of an IEC elementary type, as the program stores it.
pub fn type_size(kind: &str) -> Option<usize> {
    Some(match kind {
        "BOOL" | "SINT" | "USINT" | "BYTE" => 1,
        "INT" | "UINT" | "WORD" => 2,
        "DINT" | "UDINT" | "DWORD" | "REAL" => 4,
        "LINT" | "ULINT" | "LWORD" | "LREAL" | "TIME" => 8,
        // The STruC++ debug image: a length byte and 126 bytes of text (plugin API v1.13).
        "STRING" => plc_runtime_client::STRING_IMAGE_BYTES,
        _ => return None,
    })
}

/// No program loaded: the runtime waits for its first deploy. Its identity is empty.
pub struct EmptyProgram;

impl Program for EmptyProgram {
    fn identity(&self) -> &str {
        ""
    }
    fn tasks(&self) -> &[Task] {
        &[]
    }
    fn located(&self) -> &[Located] {
        &[]
    }
    fn variables(&self) -> &[Variable] {
        &[]
    }
    fn run_task(&mut self, _task: usize) {}
    fn read(&self, _variable: &Variable) -> Vec<u8> {
        Vec::new()
    }
    fn write(&mut self, _variable: &Variable, _bytes: &[u8]) -> Result<(), String> {
        Err("no program is loaded".into())
    }
}

/// A program written in Rust, for tests of the scan loop without a C++ toolchain.
pub mod fake {
    use super::*;

    /// Storage for one located or plain variable.
    pub struct Cell {
        pub variable: Variable,
        pub bytes: Box<[u8; 8]>,
    }

    /// Calls `body` on every run with the cells; located cells are listed first.
    pub struct FakeProgram {
        pub identity: String,
        pub tasks: Vec<Task>,
        pub located: Vec<Located>,
        pub variables: Vec<Variable>,
        pub cells: Vec<Cell>,
        #[allow(clippy::type_complexity)]
        pub body: Box<dyn FnMut(usize, &mut [Cell]) + Send>,
        /// Offered as [`Program::parallel`]; `None` from [`Self::new`].
        pub parallel: Option<Parallel>,
        /// Offered as [`Program::retained`]; see [`Self::with_retained`].
        pub retained: Vec<Variable>,
    }

    // The raw pointers point into `cells`, which the program owns and never moves.
    unsafe impl Send for FakeProgram {}

    impl FakeProgram {
        /// `cells`: (path, type, optional located address as (area, width, byte, bit)).
        #[allow(clippy::type_complexity)]
        pub fn new(
            tasks: Vec<Task>,
            cells: Vec<(&str, &str, Option<(Area, Width, u16, u8)>)>,
            body: Box<dyn FnMut(usize, &mut [Cell]) + Send>,
        ) -> Self {
            let mut program = Self {
                identity: "fake".into(),
                tasks,
                located: Vec::new(),
                variables: Vec::new(),
                cells: Vec::new(),
                body,
                parallel: None,
                retained: Vec::new(),
            };
            for (index, (path, kind, place)) in cells.into_iter().enumerate() {
                let variable = Variable {
                    path: path.to_ascii_uppercase(),
                    kind: kind.into(),
                    array: 0,
                    element: index as u16,
                };
                let mut cell = Cell {
                    variable: variable.clone(),
                    bytes: Box::new([0; 8]),
                };
                if let Some((area, width, byte, bit)) = place {
                    program.located.push(Located {
                        area,
                        width,
                        byte,
                        bit,
                        pointer: cell.bytes.as_mut_ptr(),
                    });
                }
                program.variables.push(variable);
                program.cells.push(cell);
            }
            program
        }

        /// Marks these variables RETAIN.
        pub fn with_retained(mut self, paths: &[&str]) -> Self {
            self.retained = paths
                .iter()
                .filter_map(|path| self.variable(path).cloned())
                .collect();
            self
        }

        pub fn cell(cells: &mut [Cell], path: &str) -> usize {
            cells
                .iter()
                .position(|c| c.variable.path.eq_ignore_ascii_case(path))
                .unwrap()
        }
    }

    impl Program for FakeProgram {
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
            (self.body)(task, &mut self.cells);
        }
        fn parallel(&self) -> Option<Parallel> {
            self.parallel.clone()
        }
        fn read(&self, variable: &Variable) -> Vec<u8> {
            let size = type_size(&variable.kind).unwrap_or(0);
            self.cells
                .get(variable.element as usize)
                .map(|c| c.bytes[..size].to_vec())
                .unwrap_or_default()
        }
        fn write(&mut self, variable: &Variable, bytes: &[u8]) -> Result<(), String> {
            let size = type_size(&variable.kind).ok_or("unsupported type")?;
            if bytes.len() != size {
                return Err(format!("{} needs {size} bytes", variable.kind));
            }
            let cell = self
                .cells
                .get_mut(variable.element as usize)
                .ok_or("no such variable")?;
            cell.bytes[..size].copy_from_slice(bytes);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_written_as_in_iec() {
        let at = |area, width, byte, bit| {
            Located {
                area,
                width,
                byte,
                bit,
                pointer: std::ptr::null_mut(),
            }
            .address()
        };
        assert_eq!(at(Area::Input, Width::Bit, 0, 3), "%IX0.3");
        assert_eq!(at(Area::Output, Width::Word, 10, 0), "%QW10");
        assert_eq!(at(Area::Memory, Width::LWord, 8, 0), "%ML8");
        let located = |width, byte| Located {
            area: Area::Input,
            width,
            byte,
            bit: 0,
            pointer: std::ptr::null_mut(),
        };
        assert_eq!(located(Width::Word, 6).offset(), 12);
        assert_eq!(located(Width::DWord, 2).offset(), 8);
        assert_eq!(located(Width::LWord, 1).offset(), 8);
        assert_eq!(located(Width::Byte, 5).offset(), 5);
        assert_eq!(located(Width::Bit, 3).offset(), 3);
    }
}
