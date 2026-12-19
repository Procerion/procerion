//! I/O adapters move data between the process image and the outside world.
//!
//! Two kinds are planned (docs/PLS-PROSESSER.md): «bus master» (WAGO K-bus via ADI/DAL),
//! where the adapter drives the field bus cycle, and «host buffer» (PLCnext Axioline), where it
//! copies to and from a buffer the vendor firmware drives. Both fit this trait. The first
//! adapter is a simulation for PCs and tests.
use std::sync::{Arc, Mutex, TryLockError};

/// Turns the outputs off from the watchdog thread while a scan hangs (see
/// [`IoAdapter::emergency_off`]). Afterwards the adapter writes no outputs until the loop is
/// started again.
pub type EmergencyOff = Box<dyn Fn() -> Result<(), String> + Send>;

pub trait IoAdapter: Send {
    /// Called at the start of a scan: fill `inputs`, the start of the input area up to the
    /// last byte the program uses (empty if it uses none).
    fn read_inputs(&mut self, inputs: &mut [u8]);
    /// Called at the end of a scan with the start of the output area up to the last byte the
    /// program uses, or with the whole area (all zero) when the loop stops.
    fn write_outputs(&mut self, outputs: &[u8]);
    /// Shown in status, for example `simulated`.
    fn name(&self) -> &str;
    /// The scan loop starts on this thread (also after an emergency off: write outputs again).
    /// `watchdog_ns` is the loop's watchdog limit; an adapter with a hardware watchdog arms it
    /// here and triggers it in `write_outputs`.
    fn started(&mut self, _watchdog_ns: u64) {}
    /// How the watchdog thread turns the outputs off when a scan hangs and the scan thread
    /// cannot, or `None` when this adapter cannot do that from another thread. Asked once
    /// before each start of the loop.
    fn emergency_off(&mut self) -> Option<EmergencyOff> {
        None
    }
    /// The scan loop has ended (the outputs have been set to zero if it was stopped by the
    /// watchdog). Disarm a hardware watchdog.
    fn stopped(&mut self) {}
    /// Alarms from the adapter's bus since the last call (a bus driver's `alarm` events,
    /// runtime v0.48.0), in plain text. The scan loop puts them in the scope as marks.
    fn take_events(&mut self) -> Vec<String> {
        Vec::new()
    }
    /// Failed reads, writes and bus cycles so far.
    fn errors(&self) -> u64 {
        0
    }
    /// The modules on the adapter's own bus, for the status (plugin API v1.10).
    fn modules(&self) -> Option<plc_runtime_client::IoBus> {
        None
    }
    /// For an adapter whose module table can change while the scan loop owns it (a Modbus
    /// coupler reads it at each connection): a way to read it from another thread. None
    /// when [`Self::modules`] is fixed once the adapter is open.
    fn module_source(&self) -> Option<ModuleSource> {
        None
    }
}

/// Reads an adapter's current module table from any thread.
pub type ModuleSource = std::sync::Arc<dyn Fn() -> Option<plc_runtime_client::IoBus> + Send + Sync>;

/// Inputs and outputs kept in memory. Tests and, later, the plugin API's simulation commands
/// set inputs and read outputs through a [`SimulatedHandle`].
pub struct SimulatedIo {
    shared: Arc<Mutex<Shared>>,
    /// Last values seen, used when the handle holds the lock during a scan.
    inputs: Vec<u8>,
}

struct Shared {
    inputs: Vec<u8>,
    outputs: Vec<u8>,
    /// Set by an emergency off: outputs stay zero until the loop starts again.
    halted: bool,
}

/// Access to simulated I/O from outside the scan thread.
#[derive(Clone)]
pub struct SimulatedHandle(Arc<Mutex<Shared>>);

impl SimulatedIo {
    /// `bytes` per area; addresses beyond read as zero.
    pub fn new(bytes: usize) -> (Self, SimulatedHandle) {
        let shared = Arc::new(Mutex::new(Shared {
            inputs: vec![0; bytes],
            outputs: vec![0; bytes],
            halted: false,
        }));
        (
            Self {
                shared: shared.clone(),
                inputs: vec![0; bytes],
            },
            SimulatedHandle(shared),
        )
    }
}

impl IoAdapter for SimulatedIo {
    fn read_inputs(&mut self, inputs: &mut [u8]) {
        // Only the bytes asked for: the scan passes the part of the image the program uses.
        let n = self.inputs.len().min(inputs.len());
        // Never wait for the handle: if it is busy, use the previous inputs.
        match self.shared.try_lock() {
            Ok(shared) => self.inputs[..n].copy_from_slice(&shared.inputs[..n]),
            Err(TryLockError::Poisoned(shared)) => {
                self.inputs[..n].copy_from_slice(&shared.into_inner().inputs[..n])
            }
            Err(TryLockError::WouldBlock) => {}
        }
        inputs[..n].copy_from_slice(&self.inputs[..n]);
    }

    fn write_outputs(&mut self, outputs: &[u8]) {
        if let Ok(mut shared) = self.shared.try_lock() {
            if !shared.halted {
                let n = shared.outputs.len().min(outputs.len());
                shared.outputs[..n].copy_from_slice(&outputs[..n]);
            }
        }
    }

    fn name(&self) -> &str {
        "simulated"
    }

    fn started(&mut self, _watchdog_ns: u64) {
        self.shared.lock().unwrap_or_else(|e| e.into_inner()).halted = false;
    }

    fn emergency_off(&mut self) -> Option<EmergencyOff> {
        let shared = self.shared.clone();
        Some(Box::new(move || {
            let mut shared = shared.lock().unwrap_or_else(|e| e.into_inner());
            shared.halted = true;
            shared.outputs.fill(0);
            Ok(())
        }))
    }
}

impl SimulatedHandle {
    pub fn set_input_bit(&self, byte: usize, bit: u8, value: bool) {
        let mut shared = self.0.lock().unwrap_or_else(|e| e.into_inner());
        crate::image::set_bit(&mut shared.inputs, byte, bit, value);
    }

    pub fn set_input_bytes(&self, byte: usize, bytes: &[u8]) {
        let mut shared = self.0.lock().unwrap_or_else(|e| e.into_inner());
        shared.inputs[byte..byte + bytes.len()].copy_from_slice(bytes);
    }

    pub fn output_bit(&self, byte: usize, bit: u8) -> bool {
        let shared = self.0.lock().unwrap_or_else(|e| e.into_inner());
        crate::image::bit(&shared.outputs, byte, bit)
    }

    pub fn output_bytes(&self, byte: usize, len: usize) -> Vec<u8> {
        let shared = self.0.lock().unwrap_or_else(|e| e.into_inner());
        shared.outputs[byte..byte + len].to_vec()
    }
}
