//! The scan loop: inputs → bus → tasks → outputs → bus, on a fixed cycle.
use crate::bus_link::{BusConfig, BusCounters, BusLink};
use crate::image::ProcessImage;
use crate::io::IoAdapter;
use crate::pi_lock::{PiGuard, PiMutex};
use crate::program::{Area, Located, Parallel, Program, Variable};
use procerion_bus::now_ns;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

type ReadJob = (Vec<Variable>, mpsc::SyncSender<Vec<Vec<u8>>>);

/// Reads asked for by other threads, answered by the scan thread between two scans, so all
/// values in one answer come from the same scan.
#[derive(Clone, Default)]
pub struct ReadQueue(Arc<Mutex<Vec<ReadJob>>>);

impl ReadQueue {
    /// Queues a read; the answer has one raw value per variable, in order.
    pub fn request(&self, variables: Vec<Variable>) -> mpsc::Receiver<Vec<Vec<u8>>> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((variables, reply));
        answer
    }

    /// Answers queued reads. Never waits: if another thread holds the queue, the reads wait
    /// for the next scan.
    fn serve(&self, program: &dyn Program) {
        let jobs = match self.0.try_lock() {
            Ok(mut jobs) if !jobs.is_empty() => std::mem::take(&mut *jobs),
            _ => return,
        };
        for (variables, reply) in jobs {
            let _ = reply.try_send(variables.iter().map(|v| program.read(v)).collect());
        }
    }
}

/// What one write target does (plugin API v1.5, `runtime.write`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteKind {
    /// Sets the value once; the program may assign another value in the next scan.
    Write,
    /// Holds the value until it is released, whatever the program or the inputs assign.
    Force,
    /// Ends a force; the program owns the variable again.
    Release,
}

/// One write: a variable, what to do, and its raw little-endian value (empty for a release).
#[derive(Clone, Debug)]
pub struct WriteJob {
    pub variable: Variable,
    pub kind: WriteKind,
    pub bytes: Vec<u8>,
}

type WriteBatch = (Vec<WriteJob>, mpsc::SyncSender<Result<(), String>>);

/// Writes asked for by other threads, applied by the scan thread between two scans.
#[derive(Clone, Default)]
pub struct WriteQueue(Arc<Mutex<Vec<WriteBatch>>>);

impl WriteQueue {
    /// Queues writes; the answer says whether all were applied.
    pub fn request(&self, writes: Vec<WriteJob>) -> mpsc::Receiver<Result<(), String>> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((writes, reply));
        answer
    }

    /// Applies queued writes. Never waits: if another thread holds the queue, the writes
    /// wait for the next scan.
    fn serve(&self, scanner: &mut Scanner) {
        let batches = match self.0.try_lock() {
            Ok(mut batches) if !batches.is_empty() => std::mem::take(&mut *batches),
            _ => return,
        };
        for (writes, reply) in batches {
            let _ = reply.try_send(scanner.apply(&writes));
        }
    }
}

/// One program with its I/O, driven one scan at a time.
pub struct Scanner {
    program: Box<dyn Program>,
    /// The program's located variables, read once; their pointers are stable while loaded.
    located: Vec<Located>,
    image: ProcessImage,
    io: crate::remote_io::CompositeIo,
    bus: Option<BusLink>,
    /// Bus configuration not opened yet because no program was loaded.
    pending_bus: Option<(BusConfig, PathBuf)>,
    /// The configuration of the open bus, to go back to when a new one does not fit.
    bus_config: Option<(BusConfig, PathBuf)>,
    /// The configured base cycle, if any.
    configured_cycle_ns: Option<u64>,
    cycle_ns: u64,
    /// Task `i` runs every `every[i]` scans.
    every: Vec<u64>,
    scans: u64,
    /// Bytes of the input and output areas the program uses; only these go to and from I/O.
    inputs_used: usize,
    outputs_used: usize,
    /// Bytes of the marker area the program uses (for the Modbus server's copy).
    memory_used: usize,
    /// The Modbus server's view of the image (runtime v0.22.0), refreshed by the bus cycle task.
    slave: Option<std::sync::Arc<crate::modbus_server::SlaveImage>>,
    /// Located outputs a Modbus client wrote, to copy into the program before their task runs.
    slave_dirty: Vec<bool>,
    /// Forced variables and their values, held in every task until released. A new program
    /// starts without forces.
    forces: Vec<(Variable, Vec<u8>)>,
    /// When the program was installed (`now_ns`): TIME() in the program counts from here.
    epoch_ns: u64,
    /// The next program installed keeps the clock of this one (online change, runtime v0.87.0):
    /// the timers carried over count from start times on the same clock.
    keep_clock: bool,
    /// How long each task ran in the last scan; `None` when it did not run.
    ran: Vec<Option<u64>>,
    /// The scope recording (runtime v0.25.0), shared with the controller.
    recorder: crate::scope::Recorder,
    /// The black box's recording (runtime v0.27.0), always running while set up.
    black_box: crate::scope::Recorder,
    /// When the scan loop meant this scan to start (`now_ns`), for the scope's time axis; the
    /// actual start when not set.
    release_ns: Option<u64>,
    /// A fault in the program's code during the last scan (runtime v0.38.0); the scan sent
    /// all-zero outputs instead of the image, and the loop stops.
    program_fault: Option<String>,
    /// A test run (runtime v0.89.0): TIME() is the scan count times this period, so the
    /// program sees an exact cycle whatever the scan really took.
    simulated_period: Option<u64>,
}

/// The bytes of `area` up to the last one a located variable uses.
fn used(located: &[Located], area: crate::program::Area) -> usize {
    located
        .iter()
        .filter(|v| v.area == area)
        .map(|v| v.offset() + v.width.bytes())
        .max()
        .unwrap_or(0)
        .min(crate::image::AREA_BYTES)
}

/// The base cycle and how often each task runs, after checking the located variables.
fn timing(program: &dyn Program, configured: Option<u64>) -> Result<(u64, Vec<u64>), String> {
    let shortest = program
        .tasks()
        .iter()
        .map(|t| t.interval_ns as u64)
        .filter(|&i| i > 0)
        .min()
        .unwrap_or(10_000_000);
    let cycle_ns = configured.unwrap_or(shortest).max(1_000_000);
    let every = program
        .tasks()
        .iter()
        .map(|task| {
            let interval = task.interval_ns as u64;
            if interval == 0 {
                1
            } else {
                ((interval + cycle_ns / 2) / cycle_ns).max(1)
            }
        })
        .collect();
    for located in program.located() {
        if located.offset() + located.width.bytes() > crate::image::AREA_BYTES {
            return Err(format!(
                "{} is outside the process image",
                located.address()
            ));
        }
    }
    Ok((cycle_ns, every))
}

impl Scanner {
    /// `cycle_ns`: the base cycle. `None` uses the shortest task interval (at least 1 ms).
    pub fn new(
        program: Box<dyn Program>,
        io: Box<dyn IoAdapter>,
        bus: Option<BusLink>,
        cycle_ns: Option<u64>,
    ) -> Result<Self, String> {
        let (cycle, every) = timing(program.as_ref(), cycle_ns)?;
        let located = program.located().to_vec();
        let ran = vec![None; every.len()];
        Ok(Self {
            inputs_used: used(&located, crate::program::Area::Input),
            outputs_used: used(&located, crate::program::Area::Output),
            memory_used: used(&located, crate::program::Area::Memory),
            slave: None,
            slave_dirty: Vec::new(),
            located,
            program,
            image: ProcessImage::default(),
            io: crate::remote_io::CompositeIo::new(io),
            bus,
            pending_bus: None,
            bus_config: None,
            configured_cycle_ns: cycle_ns,
            cycle_ns: cycle,
            every,
            scans: 0,
            forces: Vec::new(),
            epoch_ns: now_ns(),
            keep_clock: false,
            ran,
            recorder: Default::default(),
            black_box: Default::default(),
            release_ns: None,
            program_fault: None,
            simulated_period: None,
        })
    }

    /// The scope recording, for the controller to start, read and stop.
    pub fn recorder(&self) -> crate::scope::Recorder {
        self.recorder.clone()
    }

    /// The black box's recording, for the controller to set up and save.
    pub fn black_box_recorder(&self) -> crate::scope::Recorder {
        self.black_box.clone()
    }

    /// After task `task` ran, released `time_ns` after the program started: the scope takes
    /// its variables.
    fn record(&self, task: usize, time_ns: u64) {
        for recorder in [&self.recorder, &self.black_box] {
            let mut slot = recorder.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(recording) = &mut slot.recording {
                recording.record(task, time_ns, self.program.as_ref());
            }
        }
    }

    /// Notes an event in both recordings (runtime v0.28.0); see [`crate::scope::Recording::note`].
    pub fn note(&self, kind: &'static str, text: &str, last: bool) {
        for recorder in [&self.recorder, &self.black_box] {
            let mut slot = recorder.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(recording) = &mut slot.recording {
                recording.note(kind, text.to_owned(), last);
            }
        }
    }

    /// The bus's alarms since the last scan, as marks at the newest sample.
    fn note_bus_alarms(&mut self) {
        for text in self.io.take_events() {
            self.note(plc_runtime_client::scope::EVENT_ALARM, &text, true);
        }
    }

    /// The first of an unbroken run of overruns, of task `task` (none: the scan of all tasks),
    /// as an event at the newest sample.
    fn note_overrun(&self, task: Option<usize>, took_ns: u64, cycle_ns: u64) {
        let name = match task {
            Some(task) => self.program.tasks().get(task).map_or_else(|| format!("task {}", task + 1), |t| t.name.clone()),
            None => "scan".to_owned(),
        };
        self.note(plc_runtime_client::scope::EVENT_OVERRUN, &format!("{name}: {:.2} ms > {:.2} ms", took_ns as f64 / 1e6, cycle_ns as f64 / 1e6), true);
        // A trigger on overruns (runtime v0.61.0), after the mark so the window holds it.
        for recorder in [&self.recorder, &self.black_box] {
            let mut slot = recorder.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(recording) = &mut slot.recording {
                recording.overran(task);
            }
        }
    }

    /// Records the configuration the open bus came from (see [`Self::swap_program_with_bus`]).
    pub fn with_bus_config(mut self, config: BusConfig, base: PathBuf) -> Self {
        self.bus_config = Some((config, base));
        self
    }

    /// Opens this bus configuration when the first program arrives (see [`Self::swap_program`]).
    pub fn with_pending_bus(mut self, config: BusConfig, base: PathBuf) -> Self {
        self.pending_bus = Some((config, base));
        self
    }

    /// True while no program is loaded.
    pub fn is_empty(&self) -> bool {
        self.program.identity().is_empty()
    }

    /// Replaces the program while the loop is stopped and returns the old one. The bus
    /// bindings move to the new program. On error nothing changes and the new program is
    /// handed back. Outputs and markers start from zero.
    #[allow(clippy::type_complexity)]
    pub fn swap_program(
        &mut self,
        program: Box<dyn Program>,
    ) -> Result<Box<dyn Program>, (String, Box<dyn Program>)> {
        let (cycle, every) = match timing(program.as_ref(), self.configured_cycle_ns) {
            Ok(timing) => timing,
            Err(error) => return Err((error, program)),
        };
        if let Some(bus) = &mut self.bus {
            if let Err(error) = bus.rebind(program.as_ref()) {
                return Err((format!("bus binding: {error}"), program));
            }
        } else if let Some((config, base)) = &self.pending_bus {
            match BusLink::open(config, program.as_ref(), base) {
                Ok(bus) => {
                    self.bus = Some(bus);
                    self.bus_config = self.pending_bus.take();
                }
                Err(error) => return Err((format!("bus binding: {error}"), program)),
            }
        }
        Ok(self.install(program, cycle, every))
    }

    /// Replaces the program and the bus together (a deploy that brings its own bus setup):
    /// the old bus is closed and `bus` opened for the new program, or no bus with `None`. If the
    /// new bus does not fit, the old one is opened again and nothing changes.
    #[allow(clippy::type_complexity)]
    pub fn swap_program_with_bus(
        &mut self,
        program: Box<dyn Program>,
        bus: Option<(BusConfig, PathBuf)>,
    ) -> Result<Box<dyn Program>, (String, Box<dyn Program>)> {
        let (cycle, every) = match timing(program.as_ref(), self.configured_cycle_ns) {
            Ok(timing) => timing,
            Err(error) => return Err((error, program)),
        };
        // Closed first: the same layout reuses the regions, and a group has one writer.
        let old_config = self.bus_config.take();
        drop(self.bus.take());
        if let Some((config, base)) = bus {
            match BusLink::open(&config, program.as_ref(), &base) {
                Ok(link) => {
                    self.bus = Some(link);
                    self.bus_config = Some((config, base));
                    self.pending_bus = None;
                }
                Err(error) => {
                    if let Some((config, base)) = old_config {
                        match BusLink::open(&config, self.program.as_ref(), &base) {
                            Ok(link) => {
                                self.bus = Some(link);
                                self.bus_config = Some((config, base));
                            }
                            Err(again) => {
                                eprintln!("procerion-runtime: the old bus could not be opened again: {again}")
                            }
                        }
                    }
                    return Err((format!("bus binding: {error}"), program));
                }
            }
        } else {
            self.pending_bus = None;
        }
        Ok(self.install(program, cycle, every))
    }

    /// The next program swapped in keeps this program's clock (TIME() goes on), so the values
    /// of an online change fit together (runtime v0.87.0). Only until that swap; `false` takes
    /// it back when the swap was refused.
    pub fn keep_clock(&mut self, keep: bool) {
        self.keep_clock = keep;
    }

    fn install(
        &mut self,
        program: Box<dyn Program>,
        cycle: u64,
        every: Vec<u64>,
    ) -> Box<dyn Program> {
        self.located = program.located().to_vec();
        self.inputs_used = used(&self.located, crate::program::Area::Input);
        self.outputs_used = used(&self.located, crate::program::Area::Output);
        self.memory_used = used(&self.located, crate::program::Area::Memory);
        self.cycle_ns = cycle;
        self.ran = vec![None; every.len()];
        self.every = every;
        self.scans = 0;
        let epoch_ns = if std::mem::take(&mut self.keep_clock) { self.epoch_ns } else { now_ns() };
        self.carry_recordings(program.as_ref(), epoch_ns.saturating_sub(self.epoch_ns));
        self.epoch_ns = epoch_ns;
        self.image.outputs.fill(0);
        self.image.memory.fill(0);
        self.forces.clear();
        std::mem::replace(&mut self.program, program)
    }

    /// At an upload (runtime v0.29.0): the scope recording and the black box go on with the new
    /// program when it has their channels and task, `offset_ns` on (the time between the two
    /// programs' starts), with the upload as an event. Otherwise the scope recording ends with
    /// the upload at its last sample, and the black box is set up again for the new program
    /// (`Controller::apply_black_box`).
    fn carry_recordings(&self, program: &dyn Program, offset_ns: u64) {
        let identity = program.identity();
        let text = format!("new program {}", identity.get(..8).unwrap_or(identity));
        let old = self.program.as_ref();
        for (recorder, scope) in [(&self.recorder, true), (&self.black_box, false)] {
            let mut slot = recorder.lock().unwrap_or_else(|e| e.into_inner());
            let Some(recording) = &mut slot.recording else { continue };
            if recording.carry(old, program, offset_ns, text.clone()) {
                continue;
            }
            if scope {
                recording.note(plc_runtime_client::scope::EVENT_UPLOAD, text.clone(), true);
                // The recorded variables belong to the old program.
                slot.end("The program changed");
            } else {
                slot.recording = None;
            }
        }
    }

    pub fn cycle_ns(&self) -> u64 {
        self.cycle_ns
    }

    /// The modules on the I/O adapter's own bus (plugin API v1.10).
    pub fn io_modules(&self) -> Option<plc_runtime_client::IoBus> {
        self.io.modules()
    }

    /// How to read the module tables from another thread: the I/O adapter's own (when it
    /// can change, as a Modbus coupler's) and the couplers'.
    pub fn io_module_sources(
        &self,
    ) -> (
        Option<crate::io::ModuleSource>,
        Vec<crate::io::ModuleSource>,
    ) {
        (self.io.module_source(), self.io.remote_module_sources())
    }

    /// Replaces the couplers beside the runtime's own I/O (while the loop stands).
    pub fn set_remotes(&mut self, remotes: Vec<crate::remote_io::Remote>) {
        self.io.set_remotes(remotes);
    }

    /// The couplers in use.
    pub fn remote_sources(&self) -> Vec<crate::remote_io::RemoteSource> {
        self.io.sources()
    }

    /// The program's tasks with their intervals and how often they run.
    pub fn tasks(&self) -> Vec<TaskTiming> {
        self.program
            .tasks()
            .iter()
            .zip(&self.every)
            .map(|(task, &every)| TaskTiming {
                name: task.name.clone(),
                interval_ns: task.interval_ns.max(0) as u64,
                every,
                period_ns: every * self.cycle_ns,
                ..TaskTiming::default()
            })
            .collect()
    }

    /// Serves the image to a Modbus server (runtime v0.22.0): its writes go into the image
    /// before the inputs are taken, and it gets a copy after the outputs were written.
    pub fn set_slave(&mut self, slave: Option<std::sync::Arc<crate::modbus_server::SlaveImage>>) {
        self.slave = slave;
    }

    /// The Modbus server's writes into the image; located outputs they touch are marked, and
    /// go into the program before their task next runs (see [`Self::slave_outputs`]).
    fn slave_in(&mut self) {
        let Some(slave) = &self.slave else {
            return;
        };
        let written = slave.take_writes(&mut self.image.outputs, &mut self.image.memory);
        if self.slave_dirty.len() != self.located.len() {
            self.slave_dirty = vec![false; self.located.len()];
        }
        for (index, var) in self.located.iter().enumerate() {
            if var.area == crate::program::Area::Output {
                let (start, end) = (var.offset(), var.offset() + var.width.bytes());
                if written.iter().any(|&(a, b)| a < end && start < b) {
                    self.slave_dirty[index] = true;
                }
            }
        }
    }

    /// Copies the marked located outputs among `indices` from the image into the program. Only
    /// from the thread whose task owns them, while it waits (or the single scan thread).
    fn slave_outputs(&mut self, indices: impl Iterator<Item = usize>) {
        for index in indices {
            if self.slave_dirty.get(index).copied().unwrap_or(false) {
                self.slave_dirty[index] = false;
                // SAFETY: the pointer comes from the loaded program; its task is not running.
                unsafe { self.image.outputs_in(std::iter::once(&self.located[index])) };
            }
        }
    }

    /// The image areas the program uses, for the Modbus server's reads.
    fn slave_out(&self) {
        if let Some(slave) = &self.slave {
            slave.publish(
                &self.image.inputs[..self.inputs_used],
                &self.image.outputs[..self.outputs_used],
                &self.image.memory[..self.memory_used],
            );
        }
    }

    /// The program, to write retained values into before it runs.
    pub fn program_mut(&mut self) -> &mut dyn Program {
        self.program.as_mut()
    }

    pub fn program(&self) -> &dyn Program {
        self.program.as_ref()
    }

    /// From now on TIME() in the program is the scan count times `period_ns` (a test run).
    pub fn simulate_clock(&mut self, period_ns: u64) {
        self.simulated_period = Some(period_ns);
    }

    /// UTC_SECONDS() in the program gives `utc` in the first scan and follows the simulated
    /// clock from there (runtime v0.96.0; a program built before keeps the computer's clock).
    pub fn simulate_utc(&mut self, utc: i64) {
        self.program.simulate_utc(utc);
    }

    /// The fault in the program's code from the last scan, if any.
    pub fn take_program_fault(&mut self) -> Option<String> {
        self.program_fault.take()
    }

    pub fn bus_counters(&self) -> Option<&BusCounters> {
        self.bus.as_ref().map(|bus| &bus.counters)
    }

    /// Reads variables while the scan loop is not running: the values from the last scan.
    pub fn read(&self, variables: &[Variable]) -> Vec<Vec<u8>> {
        variables.iter().map(|v| self.program.read(v)).collect()
    }

    /// Applies writes, forces and releases in order. Values are checked against their type
    /// first, so a wrong length changes nothing; a write the program refuses stops the batch
    /// (the targets before it are applied).
    pub fn apply(&mut self, writes: &[WriteJob]) -> Result<(), String> {
        for job in writes {
            let size = crate::program::type_size(&job.variable.kind);
            if job.kind != WriteKind::Release && size != Some(job.bytes.len()) {
                return Err(format!("{} cannot take this value", job.variable.path));
            }
        }
        for job in writes {
            self.note_write(job);
            match job.kind {
                WriteKind::Write => self.program.write(&job.variable, &job.bytes)?,
                WriteKind::Force => {
                    self.program.write(&job.variable, &job.bytes)?;
                    self.forces
                        .retain(|(variable, _)| variable != &job.variable);
                    self.forces.push((job.variable.clone(), job.bytes.clone()));
                }
                WriteKind::Release => self
                    .forces
                    .retain(|(variable, _)| variable != &job.variable),
            }
        }
        Ok(())
    }

    /// A write, force or release as an event at the next sample, the first that shows it.
    fn note_write(&self, job: &WriteJob) {
        use plc_runtime_client::scope::{EVENT_FORCE, EVENT_RELEASE, EVENT_WRITE};
        let value = || {
            plc_runtime_client::IecValue::from_le_bytes(&job.variable.kind, &job.bytes)
                .map(|value| match value {
                    plc_runtime_client::IecValue::Bool(b) => if b { "TRUE".to_owned() } else { "FALSE".to_owned() },
                    plc_runtime_client::IecValue::String(text) => format!("'{text}'"),
                    other => crate::scope::number(&other).map_or_else(String::new, |n| n.to_string()),
                })
                .unwrap_or_default()
        };
        match job.kind {
            WriteKind::Write => self.note(EVENT_WRITE, &format!("{} := {}", job.variable.path, value()), false),
            WriteKind::Force => self.note(EVENT_FORCE, &format!("{} := {}", job.variable.path, value()), false),
            WriteKind::Release => self.note(EVENT_RELEASE, &job.variable.path, false),
        }
    }

    /// The paths of the forced variables.
    pub fn forced(&self) -> Vec<String> {
        self.forces
            .iter()
            .map(|(variable, _)| variable.path.clone())
            .collect()
    }

    /// Writes the forced values into the program again.
    fn hold_forces(&mut self) {
        for (variable, bytes) in &self.forces {
            let _ = self.program.write(variable, bytes);
        }
    }

    /// Sends all-zero outputs to the I/O adapter: the safe state when the loop stops. The
    /// process image keeps its values, and the next scan sends them again.
    pub fn outputs_off(&mut self) {
        let zeros = vec![0; self.image.outputs.len()];
        self.io.write_outputs(&zeros);
    }

    /// Runs one scan and returns how long it took in nanoseconds.
    pub fn scan(&mut self) -> u64 {
        let start = now_ns();
        self.slave_in();
        self.io
            .read_inputs(&mut self.image.inputs[..self.inputs_used]);
        self.note_bus_alarms();
        if let Some(bus) = &mut self.bus {
            bus.before_scan(self.program.as_mut());
        }
        if !self.slave_dirty.is_empty() {
            self.slave_outputs(0..self.located.len());
        }
        // TIME() in the program: the same value for every task in this scan.
        let time = match self.simulated_period {
            Some(period) => self.scans.saturating_mul(period) as i64,
            None => start.saturating_sub(self.epoch_ns) as i64,
        };
        // The scope stamps a sample with when the scan was due, not when it began.
        let released = match self.simulated_period {
            Some(_) => time as u64,
            None => self.release_ns.take().unwrap_or(start).saturating_sub(self.epoch_ns),
        };
        for task in 0..self.every.len() {
            self.ran[task] = None;
            if self.scans.is_multiple_of(self.every[task]) {
                let begun = now_ns();
                // SAFETY: the pointers come from the loaded program and stay valid while it is
                // loaded; only this thread uses them.
                unsafe { self.image.to_program(&self.located) };
                // A force wins over inputs and the bus before the task, and over the
                // program's own assignment before the outputs are taken.
                self.hold_forces();
                self.program.run_task_at(task, time);
                if let Some(fault) = self.program.take_fault() {
                    // The task ended halfway: neither its outputs nor the later tasks run.
                    self.program_fault = Some(fault);
                    self.outputs_off();
                    self.scans += 1;
                    return now_ns().saturating_sub(start);
                }
                self.hold_forces();
                unsafe { self.image.from_program(&self.located) };
                self.record(task, released);
                self.ran[task] = Some(now_ns().saturating_sub(begun));
            }
        }
        self.io
            .write_outputs(&self.image.outputs[..self.outputs_used]);
        if let Some(bus) = &mut self.bus {
            bus.after_scan(self.program.as_ref(), now_ns());
        }
        self.slave_out();
        self.scans += 1;
        now_ns().saturating_sub(start)
    }

    /// With a thread per task, the bus task before its task runs: inputs from the I/O adapter
    /// and the bus.
    fn inputs_in(&mut self) {
        self.slave_in();
        self.io
            .read_inputs(&mut self.image.inputs[..self.inputs_used]);
        self.note_bus_alarms();
        if let Some(bus) = &mut self.bus {
            bus.before_scan(self.program.as_mut());
        }
    }

    /// With a thread per task, the bus task after its task ran: outputs to the I/O adapter and
    /// the bus.
    fn outputs_out(&mut self) {
        self.io
            .write_outputs(&self.image.outputs[..self.outputs_used]);
        if let Some(bus) = &mut self.bus {
            bus.after_scan(self.program.as_ref(), now_ns());
        }
        self.slave_out();
    }

    /// Before a task on its own thread: its located inputs and markers (`own` and `global`,
    /// indices into the located variables) from the image, the forces, and their values in
    /// `before` to see afterwards what the task changed.
    fn task_in(&mut self, own: &[usize], global: &[usize], before: &mut [u64]) {
        if !self.slave_dirty.is_empty() {
            self.slave_outputs(own.iter().chain(global).copied());
        }
        let located = &self.located;
        // SAFETY: the pointers come from the loaded program; the task's thread is waiting for
        // this lock, and the other tasks never touch these variables (they are their own, or
        // global ones they only touch through this lock or the program's own lock).
        unsafe {
            self.image
                .copy_in(own.iter().chain(global).map(|&i| &located[i]))
        };
        self.hold_forces();
        let located = &self.located;
        for (slot, &i) in before.iter_mut().zip(own.iter().chain(global)) {
            // SAFETY: as above.
            *slot = unsafe { crate::image::value(&located[i]) };
        }
    }

    /// After a task on its own thread: its own outputs always, and the markers and global
    /// variables it changed (all of them after its `first` run), so tasks that share a marker
    /// do not overwrite each other's changes.
    fn task_out(&mut self, own: &[usize], global: &[usize], before: &[u64], first: bool) {
        self.hold_forces();
        let located = &self.located;
        let mine = own.len();
        let changed = own
            .iter()
            .chain(global)
            .enumerate()
            .filter(|&(k, &i)| {
                let var = &located[i];
                // SAFETY: as in `task_in`.
                first
                    || (k < mine && var.area == Area::Output)
                    || unsafe { crate::image::value(var) } != before[k]
            })
            .map(|(_, &i)| &located[i]);
        // SAFETY: as in `task_in`.
        unsafe { self.image.copy_out(changed) };
    }
}

// The located pointers point into the program, which moves with the scanner; only the thread
// that owns the scanner uses them.
unsafe impl Send for Scanner {}

/// Upper bounds in microseconds of the scan-start lateness histogram; one more bucket counts
/// the scans at or above the last bound.
pub const JITTER_BUCKETS_US: [u64; 7] = [10, 20, 50, 100, 200, 500, 1000];

/// Length of a window for the recent figures: they cover the last one to two windows.
const WINDOW_NS: u64 = 10_000_000_000;

/// The largest value in the current and the previous window.
#[derive(Default)]
struct Recent {
    current: AtomicU64,
    previous: AtomicU64,
}

impl Recent {
    fn record(&self, value: u64) {
        self.current.fetch_max(value, Ordering::Relaxed);
    }

    fn roll(&self) {
        let current = self.current.swap(0, Ordering::Relaxed);
        self.previous.store(current, Ordering::Relaxed);
    }

    fn get(&self) -> u64 {
        self.current
            .load(Ordering::Relaxed)
            .max(self.previous.load(Ordering::Relaxed))
    }
}

/// Live figures from a running scan loop. The first scan after a start is left out of the
/// maximums and the histogram: it touches the newly loaded program for the first time.
#[derive(Default)]
struct Stats {
    scans: AtomicU64,
    /// Scans that took longer than the cycle.
    overruns: AtomicU64,
    last_ns: AtomicU64,
    max_ns: AtomicU64,
    /// Largest lateness of a scan start against its deadline.
    max_jitter_ns: AtomicU64,
    recent_ns: Recent,
    recent_jitter_ns: Recent,
    jitter_counts: [AtomicU64; JITTER_BUCKETS_US.len() + 1],
    bus_errors: AtomicU64,
    io_errors: AtomicU64,
    /// When the scan in progress started (`now_ns`); 0 between scans. Read by the watchdog.
    scan_started: AtomicU64,
    /// Per task, in the program's order.
    tasks: Vec<TaskStats>,
}

/// Live figures of one task. With a thread per task, `started` and `tid` are the task
/// thread's, for the watchdog.
#[derive(Default)]
struct TaskStats {
    runs: AtomicU64,
    overruns: AtomicU64,
    last_ns: AtomicU64,
    max_ns: AtomicU64,
    max_jitter_ns: AtomicU64,
    recent_ns: Recent,
    started: AtomicU64,
    tid: AtomicI64,
}

impl TaskStats {
    /// One run that took `took` and started `late` after its release; `first` runs are left
    /// out of the maximums.
    fn record(&self, late: u64, took: u64, first: bool) {
        self.runs.fetch_add(1, Ordering::Relaxed);
        self.last_ns.store(took, Ordering::Relaxed);
        if !first {
            self.max_ns.fetch_max(took, Ordering::Relaxed);
            self.max_jitter_ns.fetch_max(late, Ordering::Relaxed);
            self.recent_ns.record(took);
        }
    }
}

impl Stats {
    fn new(tasks: usize) -> Self {
        Self {
            tasks: (0..tasks).map(|_| TaskStats::default()).collect(),
            ..Self::default()
        }
    }

    fn record(&self, late: u64, took: u64) {
        self.max_jitter_ns.fetch_max(late, Ordering::Relaxed);
        self.max_ns.fetch_max(took, Ordering::Relaxed);
        self.recent_jitter_ns.record(late);
        self.recent_ns.record(took);
        let bucket = JITTER_BUCKETS_US
            .iter()
            .position(|&bound| late < bound * 1000)
            .unwrap_or(JITTER_BUCKETS_US.len());
        self.jitter_counts[bucket].fetch_add(1, Ordering::Relaxed);
    }

    fn roll(&self) {
        self.recent_ns.roll();
        self.recent_jitter_ns.roll();
        for task in &self.tasks {
            task.recent_ns.roll();
        }
    }
}

/// Sleeps until `deadline` on the monotonic clock. On Linux the kernel wakes the thread at the
/// absolute time, so time spent between reading the clock and sleeping does not add up.
fn sleep_until(deadline: u64) {
    #[cfg(target_os = "linux")]
    {
        let time = libc::timespec {
            tv_sec: (deadline / 1_000_000_000) as libc::time_t,
            tv_nsec: (deadline % 1_000_000_000) as libc::c_long,
        };
        // SAFETY: `time` is a valid timespec; no remainder is asked for with TIMER_ABSTIME.
        while unsafe {
            libc::clock_nanosleep(
                libc::CLOCK_MONOTONIC,
                libc::TIMER_ABSTIME,
                &time,
                std::ptr::null_mut(),
            )
        } == libc::EINTR
        {}
    }
    #[cfg(not(target_os = "linux"))]
    {
        let now = now_ns();
        if deadline > now {
            std::thread::sleep(Duration::from_nanos(deadline - now));
        }
    }
}

/// One task as the scan loop runs it, with its figures while the loop runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskTiming {
    pub name: String,
    /// The interval the program asks for; 0 means every scan.
    pub interval_ns: u64,
    /// With one scan thread the task runs every `every` scans, so its actual interval is
    /// `every * cycle_ns`. With a thread per task it is 1.
    pub every: u64,
    /// The interval it actually runs at.
    pub period_ns: u64,
    /// PRIORITY: 0 is the most urgent.
    pub priority: i32,
    pub runs: u64,
    /// Runs that ended after the next release (thread per task only).
    pub overruns: u64,
    pub last_ns: u64,
    pub max_ns: u64,
    /// Largest lateness of a start against the release.
    pub max_jitter_ns: u64,
    /// Longest run in the last 10–20 seconds.
    pub recent_max_ns: u64,
    /// The watchdog limit for this task.
    pub watchdog_ns: u64,
}

/// A summary for status and logs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub scans: u64,
    pub overruns: u64,
    /// The base cycle; with a thread per task, the bus task's interval.
    pub cycle_ns: u64,
    pub tasks: Vec<TaskTiming>,
    /// 1: the tasks take turns on one scan thread. More: a thread per task, the figures above
    /// are the bus task's (the one that exchanges the I/O and the bus).
    pub threads: usize,
    /// The task that exchanges inputs, outputs and the bus.
    pub bus_task: Option<String>,
    pub last_ns: u64,
    pub max_ns: u64,
    pub max_jitter_ns: u64,
    /// Longest scan and largest lateness in the last 10–20 seconds.
    pub recent_max_ns: u64,
    pub recent_jitter_ns: u64,
    /// Scans per lateness bucket, see [`JITTER_BUCKETS_US`].
    pub jitter_counts: Vec<u64>,
    pub bus_errors: u64,
    /// The I/O adapter, for example `simulated` or `kbus`, and its failed operations.
    pub io: String,
    pub io_errors: u64,
    pub realtime: String,
    /// The watchdog limit, see [`Guard`].
    pub watchdog_ns: u64,
    /// Why the watchdog stopped the loop.
    pub fault: Option<String>,
}

/// What protects the device from the program: real-time priority and the watchdog.
///
/// With `SCHED_FIFO` a program that loops forever, or never leaves time between scans, would
/// starve everything below its priority, including the network and SSH; on WAGO PFC200 the
/// kernel's real-time throttling is switched off (`sched_rt_runtime_us = -1`). The watchdog
/// stops that:
/// - a scan running longer than the limit: a watchdog thread one priority above the scan
///   thread moves it to normal priority (nice 19). The scan thread cannot be stopped safely, so
///   the runtime must be restarted.
/// - scans overrunning their cycle without a pause for longer than the limit: the scan thread
///   sends all-zero outputs and stops.
#[derive(Clone, Debug, Default)]
pub struct Guard {
    /// `SCHED_FIFO` priority for the scan thread on Linux (1–99).
    pub priority: Option<i32>,
    /// The limit for both cases. Default: [`default_watchdog_ns`].
    pub watchdog_ns: Option<u64>,
    /// The reason is written here when the watchdog trips, so the program is not started
    /// automatically after a restart.
    pub halt_file: Option<PathBuf>,
}

/// Ten cycles, at least 100 ms.
pub fn default_watchdog_ns(cycle_ns: u64) -> u64 {
    cycle_ns.saturating_mul(10).max(100_000_000)
}

type Fault = Arc<Mutex<Option<String>>>;

/// Records the first reason only, and writes it to the halt file.
fn trip(fault: &Fault, halt_file: Option<&std::path::Path>, message: String) {
    let mut slot = fault.lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_some() {
        return;
    }
    eprintln!("procerion-runtime: stopped: {message}");
    if let Some(path) = halt_file {
        if let Err(error) = std::fs::write(path, &message) {
            eprintln!("procerion-runtime: {}: {error}", path.display());
        }
    }
    *slot = Some(message);
}

/// The halt message for a fault in the program's code.
fn program_fault(error: &str) -> String {
    format!("program fault in {error}. The program is stopped and the outputs are off.")
}

/// The calling thread's id for [`demote`]; 0 where it is not needed.
fn thread_id() -> i64 {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: gettid has no arguments and cannot fail. (glibc 2.28 has no wrapper.)
        unsafe { libc::syscall(libc::SYS_gettid) as i64 }
    }
    #[cfg(not(target_os = "linux"))]
    {
        0
    }
}

/// Moves a thread to normal scheduling at the lowest priority.
fn demote(tid: i64) {
    #[cfg(target_os = "linux")]
    if tid > 0 {
        // SAFETY: sched_param is plain data; zero is the only valid priority for SCHED_OTHER.
        let param: libc::sched_param = unsafe { std::mem::zeroed() };
        // SAFETY: plain syscalls on a thread of this process.
        unsafe {
            libc::sched_setscheduler(tid as libc::pid_t, libc::SCHED_OTHER, &param);
            libc::setpriority(libc::PRIO_PROCESS as _, tid as libc::id_t, 19);
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = tid;
}

/// Gives the watchdog thread `SCHED_FIFO` one above the scan thread.
fn watchdog_priority(priority: Option<i32>) {
    #[cfg(target_os = "linux")]
    if let Some(priority) = priority {
        // SAFETY: sched_param is plain data; zero is valid for the fields other libcs add.
        let mut param: libc::sched_param = unsafe { std::mem::zeroed() };
        param.sched_priority = (priority + 1).min(99);
        // SAFETY: plain syscall on the calling thread.
        unsafe { libc::sched_setscheduler(0, libc::SCHED_FIFO, &param) };
    }
    #[cfg(not(target_os = "linux"))]
    let _ = priority;
}

/// Asks the operating system for real-time scheduling of the calling thread.
fn realtime(priority: Option<i32>) -> String {
    let Some(priority) = priority else {
        return "normal priority".into();
    };
    #[cfg(target_os = "linux")]
    {
        // SAFETY: sched_param is plain data; zero is valid for the fields other libcs add.
        let mut param: libc::sched_param = unsafe { std::mem::zeroed() };
        param.sched_priority = priority;
        // SAFETY: plain syscall on the calling thread.
        if unsafe { libc::sched_setscheduler(0, libc::SCHED_FIFO, &param) } == 0 {
            // Keep all memory resident, now and later, so the scan never waits for a page.
            // SAFETY: plain syscall without pointers.
            if unsafe { libc::mlockall(libc::MCL_CURRENT | libc::MCL_FUTURE) } == 0 {
                return format!("SCHED_FIFO {priority}, memory locked");
            }
            return format!(
                "SCHED_FIFO {priority}, memory not locked ({})",
                std::io::Error::last_os_error()
            );
        }
        format!(
            "SCHED_FIFO {priority} refused ({}); normal priority",
            std::io::Error::last_os_error()
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        format!("real-time priority {priority} is only available on Linux; normal priority")
    }
}

/// The threads that run the program.
enum Threads {
    /// One scan thread runs the tasks in turn and hands the scanner back.
    One(std::thread::JoinHandle<Scanner>),
    /// A thread per task; the scanner (process image, I/O, bus) is shared between them.
    PerTask(Vec<std::thread::JoinHandle<()>>, Arc<PiMutex<Scanner>>),
}

impl Threads {
    fn finished(&self) -> bool {
        match self {
            Self::One(thread) => thread.is_finished(),
            Self::PerTask(threads, _) => threads.iter().all(|thread| thread.is_finished()),
        }
    }
}

/// The scan loop on its own thread (or a thread per task), with its watchdog.
pub struct Running {
    /// The program's debugger (runtime v0.91.0): a stop lets a waiting task go on first.
    debugger: Option<Box<crate::debug::Debugger>>,
    stop: Arc<AtomicBool>,
    stats: Arc<Stats>,
    cycle_ns: u64,
    watchdog_ns: u64,
    tasks: Vec<TaskTiming>,
    bus_task: Option<usize>,
    io: String,
    realtime: Arc<Mutex<String>>,
    reads: ReadQueue,
    writes: WriteQueue,
    fault: Fault,
    /// Set by the watchdog when a scan or task run hangs (the thread may never return); other
    /// faults stop the loop by itself within a cycle.
    hung: Arc<AtomicBool>,
    thread: Option<Threads>,
    watchdog: Option<std::thread::JoinHandle<()>>,
    /// Tells the program how many task threads run it; 0 when they stop (runtime v0.32.0).
    #[allow(clippy::type_complexity)]
    threads: Option<Arc<dyn Fn(u32) + Send + Sync>>,
}

/// The scanner the task threads share; a holder inherits the priority of a task that waits.
fn lock(scanner: &PiMutex<Scanner>) -> PiGuard<'_, Scanner> {
    scanner.lock()
}

/// What the watchdog thread looks at.
struct Watch {
    stop: Arc<AtomicBool>,
    stats: Arc<Stats>,
    fault: Fault,
    /// Set when a thread hangs, see [`Running::is_stuck`].
    hung: Arc<AtomicBool>,
    /// The scan thread's id, with one scan thread.
    tid: Option<Arc<AtomicI64>>,
    /// The limit for the scan, or per task with a thread per task.
    limits: Vec<u64>,
    priority: Option<i32>,
    halt_file: Option<PathBuf>,
    emergency_off: Option<crate::io::EmergencyOff>,
    /// Ends the waits for mutexes and semaphores, so a task that hung waiting returns.
    #[allow(clippy::type_complexity)]
    threads: Option<Arc<dyn Fn(u32) + Send + Sync>>,
    /// A task that waits in a breakpoint does not hang (runtime v0.91.0).
    debugger: Option<crate::debug::Debugger>,
}

/// The watchdog: a scan, or a task's run, longer than its limit trips it.
fn spawn_watchdog(watch: Watch) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("procerion-watchdog".into())
        .spawn(move || {
            watchdog_priority(watch.priority);
            let shortest = watch.limits.iter().copied().min().unwrap_or(100_000_000);
            let interval = Duration::from_nanos((shortest / 4).clamp(1_000_000, 50_000_000));
            // Runs that waited in a breakpoint are timed from when the wait ended.
            let mut pauses = 0;
            let mut resumed = 0;
            while !watch.stop.load(Ordering::Relaxed) {
                std::thread::park_timeout(interval);
                if let Some(debugger) = &watch.debugger {
                    let (count, paused) = debugger.count();
                    if paused || count != pauses {
                        pauses = count;
                        resumed = now_ns();
                        continue;
                    }
                }
                // (when it started, its limit, its thread)
                let hung = match &watch.tid {
                    Some(tid) => {
                        let started = watch.stats.scan_started.load(Ordering::Relaxed);
                        (started != 0 && now_ns().saturating_sub(started.max(resumed)) > watch.limits[0])
                            .then(|| (watch.limits[0], tid.load(Ordering::Relaxed), None))
                    }
                    None => watch.stats.tasks.iter().zip(&watch.limits).enumerate().find_map(
                        |(index, (task, &limit))| {
                            let started = task.started.load(Ordering::Relaxed);
                            (started != 0 && now_ns().saturating_sub(started.max(resumed)) > limit)
                                .then(|| (limit, task.tid.load(Ordering::Relaxed), Some(index)))
                        },
                    ),
                };
                let Some((limit, tid, task)) = hung else {
                    continue;
                };
                // The hung thread cannot write outputs; the adapter turns them off from here
                // if it can. First, before anything else.
                let outputs = match watch.emergency_off.as_ref().map(|off| off()) {
                    Some(Ok(())) => " The outputs are off.".to_string(),
                    Some(Err(error)) => format!(" The outputs could not be switched off: {error}."),
                    None => String::new(),
                };
                let what = match task {
                    Some(index) => format!("task {} has run", index + 1),
                    None => "a scan has run".into(),
                };
                trip(
                    &watch.fault,
                    watch.halt_file.as_deref(),
                    format!(
                        "{what} for over {} ms; the program probably hangs in a loop.{outputs} The thread now has normal priority. Restart the runtime.",
                        limit / 1_000_000
                    ),
                );
                demote(tid);
                watch.hung.store(true, Ordering::Relaxed);
                watch.stop.store(true, Ordering::Relaxed);
                // A task waiting for a mutex or semaphore gives up and its thread ends.
                if let Some(threads) = &watch.threads {
                    threads(0);
                }
            }
        })
        .expect("watchdog thread")
}

/// One task on its own thread.
/// What starts a task's run (runtime v0.20.0).
#[derive(Clone)]
enum Release {
    /// Its interval.
    Cyclic,
    /// The end of its previous run, after [`FREEWHEEL_PAUSE_NS`].
    Freewheeling,
    /// A rising edge of this BOOL, looked at every [`EVENT_POLL_NS`]; `None` when the
    /// program does not have it, and then the task never runs.
    Event(Option<Variable>),
}

/// The pause after a freewheeling task's run, so less urgent tasks get the processor.
const FREEWHEEL_PAUSE_NS: u64 = 1_000_000;
/// How often an event task looks at its variable.
const EVENT_POLL_NS: u64 = 1_000_000;
/// The default watchdog of a task without an interval.
const UNTIMED_WATCHDOG_NS: u64 = 1_000_000_000;

struct TaskThread {
    index: usize,
    period_ns: u64,
    watchdog_ns: u64,
    /// SCHED_FIFO priority on Linux.
    fifo: Option<i32>,
    /// The task that exchanges the I/O and the bus, and serves reads and writes.
    bus: bool,
    release: Release,
    own: Vec<usize>,
    global: Vec<usize>,
    run: Arc<dyn Fn(usize, i64) + Send + Sync>,
    #[allow(clippy::type_complexity)]
    take_fault: Option<Arc<dyn Fn() -> Option<String> + Send + Sync>>,
    epoch_ns: u64,
    threads: usize,
    debugger: Option<crate::debug::Debugger>,
}

impl Running {
    /// Starts the loop with the default watchdog and no halt file.
    pub fn start(scanner: Scanner, priority: Option<i32>) -> Self {
        Self::start_guarded(
            scanner,
            Guard {
                priority,
                ..Guard::default()
            },
        )
    }

    /// Starts the loop. Scans start on absolute deadlines, so a slow scan does not shift the
    /// ones after it; a scan that overruns its cycle is counted and the next starts at once.
    ///
    /// A program with several tasks, built for several threads, gets a thread per task, each on
    /// its own interval and, on Linux, its own SCHED_FIFO priority (the configured priority
    /// minus the task's PRIORITY), so an urgent task interrupts a slower one as in CODESYS.
    pub fn start_guarded(scanner: Scanner, guard: Guard) -> Self {
        // Several tasks, or an event or freewheeling task, run a thread per task.
        let special = |parallel: &Parallel| {
            parallel.events.iter().any(Option::is_some)
                || scanner
                    .program
                    .tasks()
                    .iter()
                    .any(|task| task.interval_ns <= 0)
        };
        match scanner.program.parallel().filter(|parallel| {
            parallel.located.len() == scanner.every.len()
                && (scanner.every.len() > 1 || special(parallel))
        }) {
            Some(parallel) => Self::start_per_task(scanner, guard, parallel),
            None => Self::start_one(scanner, guard),
        }
    }

    fn start_one(mut scanner: Scanner, guard: Guard) -> Self {
        let debugger = scanner.program.debugger();
        let stop = Arc::new(AtomicBool::new(false));
        let stats = Arc::new(Stats::new(scanner.every.len()));
        let realtime_text = Arc::new(Mutex::new(String::new()));
        let fault = Fault::default();
        let hung = Arc::new(AtomicBool::new(false));
        let tid = Arc::new(AtomicI64::new(0));
        let cycle_ns = scanner.cycle_ns;
        let watchdog_ns = guard
            .watchdog_ns
            .unwrap_or_else(|| default_watchdog_ns(cycle_ns));
        let mut tasks = scanner.tasks();
        for task in &mut tasks {
            task.watchdog_ns = watchdog_ns;
        }
        let io = scanner.io.name().to_string();
        let emergency_off = scanner.io.emergency_off();
        let reads = ReadQueue::default();
        let writes = WriteQueue::default();
        let thread = {
            let (stop, stats, realtime_text) = (stop.clone(), stats.clone(), realtime_text.clone());
            let (reads, fault, tid) = (reads.clone(), fault.clone(), tid.clone());
            let writes = writes.clone();
            let (priority, halt_file) = (guard.priority, guard.halt_file.clone());
            let debugger = debugger.clone();
            std::thread::Builder::new()
                .name("procerion-scan".into())
                .spawn(move || {
                    tid.store(thread_id(), Ordering::Relaxed);
                    *realtime_text.lock().unwrap_or_else(|e| e.into_inner()) = realtime(priority);
                    scanner.io.started(watchdog_ns);
                    let mut deadline = now_ns();
                    let mut window_end = deadline + WINDOW_NS;
                    let mut first = true;
                    // Start of the first scan in an unbroken run of overruns.
                    let mut overloaded_since = None;
                    while !stop.load(Ordering::Relaxed) {
                        let started = now_ns();
                        let late = started.saturating_sub(deadline);
                        if deadline >= window_end {
                            stats.roll();
                            window_end = deadline + WINDOW_NS;
                        }
                        stats.scan_started.store(started.max(1), Ordering::Relaxed);
                        scanner.release_ns = Some(deadline);
                        let pauses = debugger.as_ref().map(|d| d.count().0);
                        let took = scanner.scan();
                        stats.scan_started.store(0, Ordering::Relaxed);
                        // A scan that waited in a breakpoint is neither timed nor an overrun,
                        // and the next one starts a cycle from now.
                        let waited = debugger.as_ref().map(|d| d.count().0) != pauses;
                        if let Some(error) = scanner.program_fault.take() {
                            trip(&fault, halt_file.as_deref(), program_fault(&error));
                            stop.store(true, Ordering::Relaxed);
                            break;
                        }
                        stats.scans.fetch_add(1, Ordering::Relaxed);
                        stats.last_ns.store(took, Ordering::Relaxed);
                        for (task, ran) in stats.tasks.iter().zip(&scanner.ran) {
                            if let Some(ran) = *ran {
                                task.record(late, ran, first || waited);
                            }
                        }
                        if !std::mem::take(&mut first) && !waited {
                            stats.record(late, took);
                        }
                        if let Some(bus) = scanner.bus_counters() {
                            stats.bus_errors.store(bus.errors, Ordering::Relaxed);
                        }
                        stats.io_errors.store(scanner.io.errors(), Ordering::Relaxed);
                        reads.serve(scanner.program());
                        writes.serve(&mut scanner);
                        if waited {
                            deadline = now_ns();
                            overloaded_since = None;
                        }
                        deadline += cycle_ns;
                        let now = now_ns();
                        if now >= deadline {
                            stats.overruns.fetch_add(1, Ordering::Relaxed);
                            if overloaded_since.is_none() {
                                scanner.note_overrun(None, took, cycle_ns);
                            }
                            deadline = now;
                            let since = *overloaded_since.get_or_insert(started);
                            if now - since >= watchdog_ns {
                                trip(
                                    &fault,
                                    halt_file.as_deref(),
                                    format!(
                                        "overloaded: the scans took longer than the cycle ({} ms) without a pause for {} ms. The program is stopped and the outputs are off.",
                                        cycle_ns as f64 / 1e6,
                                        watchdog_ns / 1_000_000
                                    ),
                                );
                                scanner.outputs_off();
                                stop.store(true, Ordering::Relaxed);
                            }
                        } else {
                            overloaded_since = None;
                            sleep_until(deadline);
                        }
                    }
                    scanner.io.stopped();
                    scanner
                })
                .expect("scan thread")
        };
        let watchdog = spawn_watchdog(Watch {
            stop: stop.clone(),
            stats: stats.clone(),
            fault: fault.clone(),
            hung: hung.clone(),
            tid: Some(tid),
            limits: vec![watchdog_ns],
            priority: guard.priority,
            halt_file: guard.halt_file,
            emergency_off,
            threads: None,
            debugger: debugger.clone(),
        });
        Self {
            debugger: debugger.map(Box::new),
            stop,
            stats,
            cycle_ns,
            watchdog_ns,
            tasks,
            bus_task: None,
            io,
            realtime: realtime_text,
            reads,
            writes,
            fault,
            hung,
            thread: Some(Threads::One(thread)),
            watchdog: Some(watchdog),
            threads: None,
        }
    }

    fn start_per_task(mut scanner: Scanner, guard: Guard, parallel: Parallel) -> Self {
        let debugger = scanner.program.debugger();
        // Mutexes and semaphores may wait now: each task has its own thread.
        let sync_threads = parallel.threads.clone();
        if let Some(tell) = &sync_threads {
            tell(parallel.priorities.len() as u32);
        }
        let count = scanner.every.len();
        let stop = Arc::new(AtomicBool::new(false));
        let stats = Arc::new(Stats::new(count));
        let realtime_text = Arc::new(Mutex::new(String::new()));
        let fault = Fault::default();
        let hung = Arc::new(AtomicBool::new(false));
        let mut tasks = scanner.tasks();
        let releases: Vec<Release> = (0..count)
            .map(
                |index| match parallel.events.get(index).cloned().flatten() {
                    Some(path) => Release::Event(scanner.program.variable(&path).cloned()),
                    None if tasks[index].interval_ns == 0 => Release::Freewheeling,
                    None => Release::Cyclic,
                },
            )
            .collect();
        for ((task, &priority), release) in
            tasks.iter_mut().zip(&parallel.priorities).zip(&releases)
        {
            task.every = 1;
            task.priority = priority;
            // Event and freewheeling tasks have no interval: period 0 in the status.
            task.period_ns = match release {
                Release::Cyclic => task.interval_ns.max(1_000_000),
                _ => 0,
            };
            task.watchdog_ns = guard.watchdog_ns.unwrap_or(match release {
                Release::Cyclic => default_watchdog_ns(task.period_ns),
                _ => UNTIMED_WATCHDOG_NS,
            });
        }
        // The bus task: the one the build names, else the cyclic task with the shortest
        // interval, then the most urgent, then the first, as CODESYS picks its bus cycle task
        // when none is set; without cyclic tasks the first freewheeling one. Never an event task.
        let not_event = |index: &usize| !matches!(releases[*index], Release::Event(_));
        let bus = parallel
            .bus
            .filter(|index| *index < count && not_event(index))
            .or_else(|| {
                (0..count)
                    .filter(|&index| matches!(releases[index], Release::Cyclic))
                    .min_by_key(|&index| (tasks[index].period_ns, tasks[index].priority, index))
            })
            .or_else(|| (0..count).find(not_event))
            .unwrap_or(0);
        let cycle_ns = tasks[bus].period_ns.max(FREEWHEEL_PAUSE_NS);
        let watchdog_ns = tasks[bus].watchdog_ns;
        let io = scanner.io.name().to_string();
        let emergency_off = scanner.io.emergency_off();
        let epoch_ns = scanner.epoch_ns;
        let reads = ReadQueue::default();
        let writes = WriteQueue::default();
        let shared = Arc::new(PiMutex::new(scanner));
        let threads = (0..count)
            .map(|index| {
                let task = TaskThread {
                    index,
                    period_ns: tasks[index].period_ns,
                    watchdog_ns: tasks[index].watchdog_ns,
                    fifo: guard
                        .priority
                        .map(|base| (base - parallel.priorities[index].clamp(0, 98)).max(1)),
                    bus: index == bus,
                    release: releases[index].clone(),
                    own: parallel.located[index].clone(),
                    global: parallel.global.clone(),
                    run: parallel.run.clone(),
                    take_fault: parallel.fault.clone(),
                    epoch_ns,
                    threads: count,
                    debugger: debugger.clone(),
                };
                let (shared, stop, stats) = (shared.clone(), stop.clone(), stats.clone());
                let (fault, realtime_text) = (fault.clone(), realtime_text.clone());
                let (reads, writes) = (reads.clone(), writes.clone());
                let halt_file = guard.halt_file.clone();
                std::thread::Builder::new()
                    .name(format!("procerion-task{}", index + 1))
                    .spawn(move || {
                        task.run(
                            &shared,
                            &stop,
                            &stats,
                            &fault,
                            &realtime_text,
                            &reads,
                            &writes,
                            halt_file.as_deref(),
                        )
                    })
                    .expect("task thread")
            })
            .collect();
        let watchdog = spawn_watchdog(Watch {
            stop: stop.clone(),
            stats: stats.clone(),
            fault: fault.clone(),
            hung: hung.clone(),
            tid: None,
            limits: tasks.iter().map(|task| task.watchdog_ns).collect(),
            priority: guard.priority,
            halt_file: guard.halt_file,
            emergency_off,
            threads: sync_threads.clone(),
            debugger: debugger.clone(),
        });
        Self {
            debugger: debugger.map(Box::new),
            stop,
            stats,
            cycle_ns,
            watchdog_ns,
            tasks,
            bus_task: Some(bus),
            io,
            realtime: realtime_text,
            reads,
            writes,
            fault,
            hung,
            thread: Some(Threads::PerTask(threads, shared)),
            watchdog: Some(watchdog),
            threads: sync_threads,
        }
    }

    /// Where other threads queue reads for the scan thread.
    pub fn writes(&self) -> WriteQueue {
        self.writes.clone()
    }

    pub fn reads(&self) -> ReadQueue {
        self.reads.clone()
    }

    /// Why the watchdog stopped the loop, if it did.
    pub fn fault(&self) -> Option<String> {
        self.fault.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// True when the watchdog tripped on a scan that has not returned: the scan thread can
    /// then not be stopped, and [`Self::stop`] would wait forever.
    pub fn is_stuck(&self) -> bool {
        self.hung.load(Ordering::Relaxed) && self.thread.as_ref().is_some_and(|t| !t.finished())
    }

    pub fn status(&self) -> Status {
        let get = |value: &AtomicU64| value.load(Ordering::Relaxed);
        let tasks = self
            .tasks
            .iter()
            .zip(&self.stats.tasks)
            .map(|(task, stats)| TaskTiming {
                runs: get(&stats.runs),
                overruns: get(&stats.overruns),
                last_ns: get(&stats.last_ns),
                max_ns: get(&stats.max_ns),
                max_jitter_ns: get(&stats.max_jitter_ns),
                recent_max_ns: stats.recent_ns.get(),
                ..task.clone()
            })
            .collect();
        Status {
            scans: get(&self.stats.scans),
            overruns: get(&self.stats.overruns),
            cycle_ns: self.cycle_ns,
            tasks,
            threads: if self.bus_task.is_some() {
                self.tasks.len()
            } else {
                1
            },
            bus_task: self.bus_task.map(|index| self.tasks[index].name.clone()),
            last_ns: get(&self.stats.last_ns),
            max_ns: get(&self.stats.max_ns),
            max_jitter_ns: get(&self.stats.max_jitter_ns),
            recent_max_ns: self.stats.recent_ns.get(),
            recent_jitter_ns: self.stats.recent_jitter_ns.get(),
            jitter_counts: self.stats.jitter_counts.iter().map(get).collect(),
            bus_errors: get(&self.stats.bus_errors),
            io: self.io.clone(),
            io_errors: get(&self.stats.io_errors),
            realtime: self
                .realtime
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            watchdog_ns: self.watchdog_ns,
            fault: self.fault(),
        }
    }

    /// Stops all threads; the scanner comes back unless a thread is stuck.
    fn halt(&mut self) -> Option<Scanner> {
        self.stop.store(true, Ordering::Relaxed);
        // A task waiting in a breakpoint goes on, so its thread can end.
        if let Some(debugger) = &self.debugger {
            debugger.release();
        }
        // A task waiting for a mutex or semaphore gives up, so its thread can end.
        if let Some(threads) = &self.threads {
            threads(0);
        }
        if let Some(watchdog) = self.watchdog.take() {
            watchdog.thread().unpark();
            let _ = watchdog.join();
        }
        if self.is_stuck() {
            // Left running at normal priority; it ends with the process.
            self.thread.take();
            return None;
        }
        match self.thread.take()? {
            Threads::One(thread) => Some(thread.join().expect("scan thread panicked")),
            Threads::PerTask(threads, shared) => {
                for thread in threads {
                    thread.join().expect("task thread panicked");
                }
                let scanner = Arc::try_unwrap(shared).ok()?;
                Some(scanner.into_inner())
            }
        }
    }

    /// Stops after the current scan and returns the scanner. Check [`Self::is_stuck`] first:
    /// a stuck scan thread cannot be stopped.
    pub fn stop(mut self) -> Scanner {
        assert!(!self.is_stuck(), "the scan thread is stuck");
        self.halt().expect("running")
    }
}

impl TaskThread {
    /// The task's loop: at each release, under the lock, the bus task reads the inputs and the
    /// bus, then the task takes its located inputs and markers from the image; it runs without
    /// the lock; under the lock again it puts back its outputs and the markers and global
    /// variables it changed, and the bus task writes the outputs and the bus and serves reads
    /// and writes.
    #[allow(clippy::too_many_arguments)]
    fn run(
        self,
        shared: &PiMutex<Scanner>,
        stop: &AtomicBool,
        stats: &Stats,
        fault: &Fault,
        realtime_text: &Mutex<String>,
        reads: &ReadQueue,
        writes: &WriteQueue,
        halt_file: Option<&std::path::Path>,
    ) {
        let figures = &stats.tasks[self.index];
        figures.tid.store(thread_id(), Ordering::Relaxed);
        let text = realtime(self.fifo);
        if self.bus {
            *realtime_text.lock().unwrap_or_else(|e| e.into_inner()) =
                format!("{text}; a thread per task ({})", self.threads);
            lock(shared).io.started(self.watchdog_ns);
        }
        let mut before = vec![0u64; self.own.len() + self.global.len()];
        let mut deadline = now_ns();
        let mut window_end = deadline + WINDOW_NS;
        let mut first = true;
        let mut overloaded_since = None;
        let mut was_high = false;
        while !stop.load(Ordering::Relaxed) {
            if let Release::Event(trigger) = &self.release {
                let high = trigger.as_ref().is_some_and(|variable| {
                    lock(shared)
                        .program()
                        .read(variable)
                        .first()
                        .is_some_and(|byte| *byte != 0)
                });
                let rising = high && !was_high;
                was_high = high;
                if !rising {
                    sleep_until(now_ns() + EVENT_POLL_NS);
                    continue;
                }
                deadline = now_ns();
            }
            let started = now_ns();
            let late = started.saturating_sub(deadline);
            if self.bus && deadline >= window_end {
                stats.roll();
                window_end = deadline + WINDOW_NS;
            }
            figures.started.store(started.max(1), Ordering::Relaxed);
            {
                let mut scanner = lock(shared);
                if self.bus {
                    scanner.inputs_in();
                }
                scanner.task_in(&self.own, &self.global, &mut before);
            }
            let pauses = self.debugger.as_ref().map(|d| d.count().0);
            (self.run)(self.index, deadline.saturating_sub(self.epoch_ns) as i64);
            // A run that waited in a breakpoint is neither timed nor an overrun.
            let waited = self.debugger.as_ref().map(|d| d.count().0) != pauses;
            if let Some(error) = self.take_fault.as_ref().and_then(|take| take()) {
                // The task ended halfway: its outputs are not taken, and every task stops.
                trip(fault, halt_file, program_fault(&error));
                lock(shared).outputs_off();
                stop.store(true, Ordering::Relaxed);
                break;
            }
            {
                let mut scanner = lock(shared);
                scanner.task_out(&self.own, &self.global, &before, first);
                scanner.record(self.index, deadline.saturating_sub(self.epoch_ns));
                if self.bus {
                    scanner.outputs_out();
                    if let Some(bus) = scanner.bus_counters() {
                        stats.bus_errors.store(bus.errors, Ordering::Relaxed);
                    }
                    stats
                        .io_errors
                        .store(scanner.io.errors(), Ordering::Relaxed);
                    reads.serve(scanner.program());
                    writes.serve(&mut scanner);
                }
            }
            let took = now_ns().saturating_sub(started);
            figures.started.store(0, Ordering::Relaxed);
            figures.record(late, took, first || waited);
            if self.bus {
                stats.scans.fetch_add(1, Ordering::Relaxed);
                stats.last_ns.store(took, Ordering::Relaxed);
                if !first && !waited {
                    stats.record(late, took);
                }
            }
            first = false;
            match self.release {
                Release::Cyclic => {}
                Release::Freewheeling => {
                    sleep_until(now_ns() + FREEWHEEL_PAUSE_NS);
                    deadline = now_ns();
                    continue;
                }
                Release::Event(_) => continue,
            }
            if waited {
                deadline = now_ns();
                overloaded_since = None;
            }
            deadline += self.period_ns;
            let now = now_ns();
            if now >= deadline {
                figures.overruns.fetch_add(1, Ordering::Relaxed);
                if self.bus {
                    stats.overruns.fetch_add(1, Ordering::Relaxed);
                }
                if overloaded_since.is_none() {
                    lock(shared).note_overrun(Some(self.index), took, self.period_ns);
                }
                deadline = now;
                let since = *overloaded_since.get_or_insert(started);
                if now - since >= self.watchdog_ns {
                    trip(
                        fault,
                        halt_file,
                        format!(
                            "overloaded: task {} took longer than its interval ({} ms) without a pause for {} ms. The program is stopped and the outputs are off.",
                            self.index + 1,
                            self.period_ns as f64 / 1e6,
                            self.watchdog_ns / 1_000_000
                        ),
                    );
                    lock(shared).outputs_off();
                    stop.store(true, Ordering::Relaxed);
                }
            } else {
                overloaded_since = None;
                sleep_until(deadline);
            }
        }
        if self.bus {
            let mut scanner = lock(shared);
            // After a fault the outputs stay off, even if this thread wrote them once more.
            if fault.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
                scanner.outputs_off();
            }
            scanner.io.stopped();
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.halt();
    }
}
