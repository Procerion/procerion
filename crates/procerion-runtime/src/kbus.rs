//! The K-bus on WAGO PFC controllers as an I/O adapter (`"io": {"kind": "kbus"}`).
//!
//! Each scan reads the inputs of the last bus cycle; at the end of the scan the outputs are
//! written and the next bus cycle runs, so outputs reach the modules at once (also the zeros
//! when the loop stops). The process image follows the K-bus layout: byte-oriented modules
//! (analog, special) first in module order, then the digital bits packed.
//!
//! If a scan hangs, the runtime's watchdog thread turns the outputs off through
//! [`IoAdapter::emergency_off`]: the scan thread holds the bus only while it reads or writes,
//! not while the program runs. The controller's own watchdog (DAL) is armed and triggered too,
//! but on a 750-8212 it only reports a timeout; it left the outputs on in the lab.
//!
//! While no scan loop drives the bus, an idle thread keeps it cycling (see
//! [`KbusIo::cycle_when_idle`]), as CODESYS does in STOP.
use crate::io::{EmergencyOff, IoAdapter};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

/// How long an emergency off waits for the scan thread to leave a bus call.
const EMERGENCY_WAIT: Duration = Duration::from_millis(50);
/// Bus cycle interval while no scan loop runs.
const IDLE_CYCLE: Duration = Duration::from_millis(20);

/// What [`KbusIo`] needs from the bus; [`wago_dal::KBus`] on a controller, a fake in tests.
pub trait Fieldbus: Send {
    fn push(&mut self) -> Result<(), String>;
    fn read(&mut self, data: &mut [u8]) -> Result<(), String>;
    fn write(&mut self, data: &[u8]) -> Result<(), String>;
    fn start_watchdog(&mut self, timeout: Duration) -> Result<(), String>;
    fn trigger_watchdog(&mut self) -> Result<(), String>;
    fn stop_watchdog(&mut self) -> Result<(), String>;
}

impl Fieldbus for wago_dal::KBus {
    fn push(&mut self) -> Result<(), String> {
        wago_dal::KBus::push(self)
    }
    fn read(&mut self, data: &mut [u8]) -> Result<(), String> {
        wago_dal::KBus::read(self, data)
    }
    fn write(&mut self, data: &[u8]) -> Result<(), String> {
        wago_dal::KBus::write(self, data)
    }
    fn start_watchdog(&mut self, timeout: Duration) -> Result<(), String> {
        wago_dal::KBus::start_watchdog(self, timeout)
    }
    fn trigger_watchdog(&mut self) -> Result<(), String> {
        wago_dal::KBus::trigger_watchdog(self)
    }
    fn stop_watchdog(&mut self) -> Result<(), String> {
        wago_dal::KBus::stop_watchdog(self)
    }
}

pub struct KbusIo<B: Fieldbus> {
    bus: Arc<Mutex<B>>,
    /// Set by an emergency off, checked with the bus locked: no outputs until the next start.
    halted: Arc<AtomicBool>,
    /// Length of the last output write, for the zeros of an emergency off.
    written: Arc<AtomicUsize>,
    /// The scan loop runs (between `started` and `stopped`).
    running: Arc<AtomicBool>,
    idle: Option<Idle>,
    errors: u64,
    watchdog: bool,
    /// The module table read when the bus was opened, for the status.
    modules: Option<plc_runtime_client::IoBus>,
}

/// Bus cycles while no scan loop drives the bus (see [`KbusIo::cycle_when_idle`]).
struct Idle {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl<B: Fieldbus> Drop for KbusIo<B> {
    fn drop(&mut self) {
        if let Some(idle) = &mut self.idle {
            idle.stop.store(true, Ordering::SeqCst);
            if let Some(thread) = idle.thread.take() {
                thread.thread().unpark();
                let _ = thread.join();
            }
        }
    }
}

/// The module table for the status (plugin API v1.10).
pub fn io_bus(info: &wago_dal::kbus_info::BusInfo) -> plc_runtime_client::IoBus {
    plc_runtime_client::IoBus {
        kind: "kbus".into(),
        modules: info
            .modules
            .iter()
            .map(|module| plc_runtime_client::IoModule {
                position: module.position as u16,
                label: module.label(),
                number: match module.kind {
                    wago_dal::kbus_info::Kind::Numbered(n) => Some(n),
                    wago_dal::kbus_info::Kind::Digital { .. } => None,
                },
                input_offset_bits: module.place.input_offset_bits,
                output_offset_bits: module.place.output_offset_bits,
                input_bits: module.place.input_bits,
                output_bits: module.place.output_bits,
            })
            .collect(),
        address: None,
        sizes: None,
        name: None,
        state: None,
        message: None,
    }
}

impl KbusIo<wago_dal::KBus> {
    /// Opens the controller's K-bus.
    pub fn open() -> Result<Self, String> {
        let bus = wago_dal::KBus::open().map_err(|e| format!("K-bus: {e}"))?;
        let (inputs, outputs) = bus.io_sizes();
        eprintln!("procerion-runtime: K-bus open ({inputs} input bytes, {outputs} output bytes)");
        let modules = match bus.info() {
            Ok(info) => {
                eprint!("{}", wago_dal::kbus_info::table(info));
                Some(io_bus(info))
            }
            Err(error) => {
                eprintln!("procerion-runtime: no K-bus module table: {error}");
                None
            }
        };
        let mut io = Self::new(bus);
        io.modules = modules;
        Ok(io.cycle_when_idle(IDLE_CYCLE))
    }
}

impl<B: Fieldbus + 'static> KbusIo<B> {
    pub fn new(bus: B) -> Self {
        Self {
            bus: Arc::new(Mutex::new(bus)),
            halted: Arc::default(),
            written: Arc::default(),
            running: Arc::default(),
            idle: None,
            errors: 0,
            watchdog: false,
            modules: None,
        }
    }

    /// Runs a bus cycle every `interval` while no scan loop drives the bus: before the first
    /// start, after a stop and after an emergency off. The outputs stay as last written (zero
    /// after a stop), the modules see a live bus, and the firmware's K-bus services (module
    /// table, I/O-Check) keep getting answers, which they only do during bus cycles.
    pub fn cycle_when_idle(mut self, interval: Duration) -> Self {
        let (bus, running, halted) = (self.bus.clone(), self.running.clone(), self.halted.clone());
        let stop = Arc::new(AtomicBool::new(false));
        let driven = move || running.load(Ordering::SeqCst) && !halted.load(Ordering::SeqCst);
        let thread = {
            let stop = stop.clone();
            std::thread::Builder::new()
                .name("procerion-kbus-idle".into())
                .spawn(move || {
                    while !stop.load(Ordering::SeqCst) {
                        std::thread::park_timeout(interval);
                        if driven() {
                            continue;
                        }
                        let mut bus = bus.lock().unwrap_or_else(|e| e.into_inner());
                        // Checked again with the bus held: the loop may have started meanwhile.
                        if !driven() && !stop.load(Ordering::SeqCst) {
                            let _ = bus.push();
                        }
                    }
                })
                .expect("K-bus idle thread")
        };
        self.idle = Some(Idle {
            stop,
            thread: Some(thread),
        });
        self
    }

    /// Counts an error. The first one is logged; the count is in status.
    fn count(&mut self, result: Result<(), String>) {
        if let Err(error) = result {
            if self.errors == 0 {
                eprintln!("procerion-runtime: K-bus: {error} (further errors are only counted)");
            }
            self.errors += 1;
        }
    }

    /// The bus, for tests and diagnostics.
    pub fn bus(&self) -> MutexGuard<'_, B> {
        self.bus.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl<B: Fieldbus + 'static> IoAdapter for KbusIo<B> {
    fn read_inputs(&mut self, inputs: &mut [u8]) {
        if !inputs.is_empty() {
            let result = self.bus().read(inputs);
            self.count(result);
        }
    }

    fn write_outputs(&mut self, outputs: &[u8]) {
        let mut results = Vec::with_capacity(3);
        {
            let mut bus = self.bus.lock().unwrap_or_else(|e| e.into_inner());
            if self.halted.load(Ordering::SeqCst) {
                return;
            }
            if !outputs.is_empty() {
                self.written.store(outputs.len(), Ordering::Relaxed);
                results.push(bus.write(outputs));
            }
            results.push(bus.push());
            if self.watchdog {
                results.push(bus.trigger_watchdog());
            }
        }
        for result in results {
            self.count(result);
        }
    }

    fn name(&self) -> &str {
        "kbus"
    }

    fn started(&mut self, watchdog_ns: u64) {
        self.halted.store(false, Ordering::SeqCst);
        self.running.store(true, Ordering::SeqCst);
        let result = self.bus().start_watchdog(Duration::from_nanos(watchdog_ns));
        self.watchdog = result.is_ok();
        self.count(result);
    }

    fn stopped(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        if std::mem::take(&mut self.watchdog) {
            let result = self.bus().stop_watchdog();
            self.count(result);
        }
    }

    fn errors(&self) -> u64 {
        self.errors
    }

    fn modules(&self) -> Option<plc_runtime_client::IoBus> {
        self.modules.clone()
    }

    fn emergency_off(&mut self) -> Option<EmergencyOff> {
        let (bus, halted, written) = (self.bus.clone(), self.halted.clone(), self.written.clone());
        Some(Box::new(move || {
            // Halt first: once we hold the bus, the scan thread can write no more outputs.
            halted.store(true, Ordering::SeqCst);
            let deadline = Instant::now() + EMERGENCY_WAIT;
            let mut bus = loop {
                match bus.try_lock() {
                    Ok(bus) => break bus,
                    Err(TryLockError::Poisoned(bus)) => break bus.into_inner(),
                    Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(1))
                    }
                    Err(TryLockError::WouldBlock) => {
                        return Err("The K-bus is busy (the scan hangs in a bus call)".into())
                    }
                }
            };
            let _ = bus.stop_watchdog();
            bus.write(&vec![0; written.load(Ordering::Relaxed)])?;
            bus.push()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Records calls; inputs are the number of pushes so far.
    #[derive(Default)]
    struct Fake {
        calls: Vec<String>,
        pushes: u32,
        outputs: Vec<u8>,
        fail_push: bool,
    }

    impl Fieldbus for Fake {
        fn push(&mut self) -> Result<(), String> {
            self.calls.push("push".into());
            if self.fail_push {
                return Err("bus fault".into());
            }
            self.pushes += 1;
            Ok(())
        }
        fn read(&mut self, data: &mut [u8]) -> Result<(), String> {
            self.calls.push(format!("read {}", data.len()));
            data.fill(self.pushes as u8);
            Ok(())
        }
        fn write(&mut self, data: &[u8]) -> Result<(), String> {
            self.calls.push(format!("write {}", data.len()));
            self.outputs = data.to_vec();
            Ok(())
        }
        fn start_watchdog(&mut self, timeout: Duration) -> Result<(), String> {
            self.calls
                .push(format!("watchdog {} ms", timeout.as_millis()));
            Ok(())
        }
        fn trigger_watchdog(&mut self) -> Result<(), String> {
            self.calls.push("trigger".into());
            Ok(())
        }
        fn stop_watchdog(&mut self) -> Result<(), String> {
            self.calls.push("stop".into());
            Ok(())
        }
    }

    #[test]
    fn a_scan_reads_then_writes_pushes_and_triggers_the_watchdog() {
        let mut io = KbusIo::new(Fake::default());
        io.started(100_000_000);
        let mut inputs = [0u8; 3];
        io.read_inputs(&mut inputs);
        io.write_outputs(&[1, 2]);
        io.read_inputs(&mut inputs);
        assert_eq!(inputs, [1, 1, 1], "inputs of the last bus cycle");
        io.read_inputs(&mut []);
        io.write_outputs(&[]);
        io.stopped();
        io.stopped();
        assert_eq!(
            io.bus().calls,
            [
                "watchdog 100 ms",
                "read 3",
                "write 2",
                "push",
                "trigger",
                "read 3",
                "push",
                "trigger",
                "stop"
            ]
        );
        assert_eq!(io.bus().outputs, [1, 2]);
        assert_eq!(io.errors(), 0);
    }

    #[test]
    fn without_a_running_loop_outputs_still_go_out_but_nothing_is_triggered() {
        let mut io = KbusIo::new(Fake::default());
        io.write_outputs(&[0; 4]);
        assert_eq!(io.bus().calls, ["write 4", "push"]);
    }

    #[test]
    fn bus_errors_are_counted() {
        let mut io = KbusIo::new(Fake {
            fail_push: true,
            ..Fake::default()
        });
        io.write_outputs(&[1]);
        io.write_outputs(&[1]);
        assert_eq!(io.errors(), 2);
    }

    #[test]
    fn an_emergency_off_writes_zeros_and_holds_them_until_the_next_start() {
        let mut io = KbusIo::new(Fake::default());
        io.started(100_000_000);
        io.write_outputs(&[0xFF, 0x3F]);
        let off = io.emergency_off().unwrap();
        // From another thread, as the watchdog does.
        std::thread::spawn(off).join().unwrap().unwrap();
        assert_eq!(io.bus().outputs, [0, 0]);
        // A scan that comes back writes nothing.
        io.write_outputs(&[0xFF, 0x3F]);
        assert_eq!(io.bus().outputs, [0, 0]);
        io.bus().calls.clear();
        io.started(100_000_000);
        io.write_outputs(&[1, 0]);
        assert_eq!(io.bus().outputs, [1, 0]);
        assert_eq!(
            io.bus().calls,
            ["watchdog 100 ms", "write 2", "push", "trigger"]
        );
    }

    #[test]
    fn an_emergency_off_gives_up_while_the_bus_is_held() {
        let mut io = KbusIo::new(Fake::default());
        let off = io.emergency_off().unwrap();
        let held = io.bus();
        let error = std::thread::scope(|s| s.spawn(off).join().unwrap()).unwrap_err();
        drop(held);
        assert!(error.contains("busy"), "{error}");
    }

    fn pushes(io: &KbusIo<Fake>) -> u32 {
        io.bus().pushes
    }

    fn wait_for_pushes(io: &KbusIo<Fake>, at_least: u32) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while pushes(io) < at_least {
            assert!(Instant::now() < deadline, "no idle bus cycles");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn the_bus_cycles_while_no_loop_drives_it() {
        let mut io = KbusIo::new(Fake::default()).cycle_when_idle(Duration::from_millis(1));
        wait_for_pushes(&io, 3);
        // A running loop drives the bus itself: no idle cycles in between.
        io.started(100_000_000);
        std::thread::sleep(Duration::from_millis(10));
        let before = pushes(&io);
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(pushes(&io), before);
        // After an emergency off the bus keeps cycling, with the zeros.
        io.write_outputs(&[0xFF]);
        let off = io.emergency_off().unwrap();
        off().unwrap();
        wait_for_pushes(&io, pushes(&io) + 3);
        assert_eq!(io.bus().outputs, [0]);
        // And after a stop.
        io.started(100_000_000);
        io.stopped();
        wait_for_pushes(&io, pushes(&io) + 3);
        drop(io);
    }

    #[test]
    fn the_module_table_goes_into_the_status() {
        use wago_dal::kbus_info::{BusInfo, Kind, Module, Status, TerminalInfo};
        let place = |input_offset_bits, output_offset_bits, input_bits, output_bits| TerminalInfo {
            input_offset_bits,
            output_offset_bits,
            input_bits,
            output_bits,
            additional: 0,
        };
        let info = BusInfo {
            status: Status::default(),
            modules: vec![
                Module {
                    position: 1,
                    kind: Kind::Numbered(643),
                    place: place(0, 0, 64, 64),
                },
                Module {
                    position: 2,
                    kind: Kind::Digital {
                        channels: 2,
                        input: true,
                        output: true,
                    },
                    place: place(64, 64, 2, 2),
                },
            ],
        };
        let bus = io_bus(&info);
        assert_eq!(bus.kind, "kbus");
        assert_eq!(bus.modules[0].number, Some(643));
        assert_eq!(bus.modules[0].label, "750-643");
        assert_eq!(bus.modules[1].number, None);
        assert_eq!(bus.modules[1].label, "2DI/2DO");
        assert_eq!(
            (bus.modules[1].input_offset_bits, bus.modules[1].output_bits),
            (64, 2)
        );
        let json = serde_json::to_string(&bus).unwrap();
        assert!(!json.contains("\"number\":null"));
        assert_eq!(
            serde_json::from_str::<plc_runtime_client::IoBus>(&json).unwrap(),
            bus
        );
    }
}
