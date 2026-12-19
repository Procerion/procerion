//! The K-bus on WAGO PFC controllers, through the controller's Device Abstraction Layer (DAL).
//!
//! `libdal.so` is part of the controller firmware. It is loaded at run time with dlopen and is
//! never linked into or shipped with Procerion. The interface declarations in [`interface`]
//! are our own, written from public descriptions of the interface for interoperability; no
//! WAGO header or source is copied. This crate is MIT licensed.
//!
//! Only one program can own the DAL at a time: set the PLC runtime to "None" in the
//! controller's web management before opening the K-bus.
//!
//! The K-bus device ("libpackbus") runs one bus cycle per [`KBus::push`]: it sends the
//! outputs written since the last push and fetches new inputs, which [`KBus::read`] then
//! returns.
pub mod interface;
pub mod kbus_info;

use interface::{DeviceEntry, DeviceId, Interface, StateEvent, FAILURE, NOT_USED, SUCCESS};
use std::ffi::{c_void, CStr, CString};
use std::time::Duration;

/// The library names tried in order.
const LIBRARIES: [&str; 3] = ["libdal.so.0", "libdal.so", "/usr/lib/libdal.so.0.0.1"];
/// The K-bus device's name in the DAL.
pub const KBUS_DEVICE: &str = "libpackbus";
const PUSH: &str = "libpackbus_Push";
/// Room for the device list; the controllers have about ten device libraries.
const MAX_DEVICES: usize = 64;

/// The loaded DAL. Dropping it releases the DAL.
pub struct Dal {
    table: *const Interface,
    initialized: bool,
    // Last: the table points into the library.
    _library: libloading::Library,
}

// SAFETY: the DAL is used from one thread at a time (`&mut self`); it is not tied to the
// thread that opened it.
unsafe impl Send for Dal {}

fn check(what: &str, status: i32) -> Result<(), String> {
    match status {
        SUCCESS => Ok(()),
        NOT_USED => Err(format!("{what}: not implemented by any DAL device")),
        FAILURE => Err(format!("{what} failed")),
        other => Err(format!("{what} failed ({other})")),
    }
}

fn need<T>(name: &str, f: Option<T>) -> Result<T, String> {
    f.ok_or_else(|| format!("the DAL has no {name} function"))
}

impl Dal {
    /// Loads `libdal.so` and claims the DAL.
    pub fn open() -> Result<Self, String> {
        let mut errors = Vec::new();
        for name in LIBRARIES {
            // SAFETY: loading runs the library's initialisers; libdal is the firmware's own.
            match unsafe { libloading::Library::new(name) } {
                Ok(library) => return Self::from_library(library),
                Err(error) => errors.push(format!("{name}: {error}")),
            }
        }
        Err(format!(
            "cannot load the WAGO DAL (is this a PFC controller?): {}",
            errors.join("; ")
        ))
    }

    fn from_library(library: libloading::Library) -> Result<Self, String> {
        // SAFETY: the symbol has this signature in every libdal.
        let table = unsafe {
            let get: libloading::Symbol<unsafe extern "C" fn() -> *const Interface> = library
                .get(b"adi_GetApplicationInterface\0")
                .map_err(|e| format!("libdal: {e}"))?;
            get()
        };
        if table.is_null() {
            return Err("libdal returned no interface".into());
        }
        let mut dal = Self {
            table,
            initialized: false,
            _library: library,
        };
        check(
            "DAL init (is the PLC runtime set to \"None\" on the controller?)",
            unsafe { need("Init", dal.table().init)?() },
        )?;
        dal.initialized = true;
        check("DAL device scan", unsafe {
            need("ScanDevices", dal.table().scan_devices)?()
        })?;
        Ok(dal)
    }

    fn table(&self) -> &Interface {
        // SAFETY: checked non-null; the table lives as long as the library.
        unsafe { &*self.table }
    }

    /// The devices the DAL found: `(id, name)`.
    pub fn devices(&self) -> Result<Vec<(DeviceId, String)>, String> {
        let mut entries = [DeviceEntry {
            id: 0,
            name: std::ptr::null(),
        }; MAX_DEVICES];
        let mut found = 0usize;
        // The capacity is given in bytes, as WAGO's own examples do; the list has room for
        // MAX_DEVICES entries either way.
        check("DAL device list", unsafe {
            need("GetDeviceList", self.table().device_list)?(
                std::mem::size_of_val(&entries),
                entries.as_mut_ptr(),
                &mut found,
            )
        })?;
        Ok(entries
            .iter()
            .take(found.min(MAX_DEVICES))
            .map(|entry| {
                let name = if entry.name.is_null() {
                    String::new()
                } else {
                    // SAFETY: a NUL-terminated name owned by the DAL.
                    unsafe { CStr::from_ptr(entry.name) }
                        .to_string_lossy()
                        .into_owned()
                };
                (entry.id, name)
            })
            .collect())
    }
}

impl Drop for Dal {
    fn drop(&mut self) {
        if self.initialized {
            if let Some(exit) = self.table().exit {
                // SAFETY: Init succeeded.
                unsafe { exit() };
            }
        }
    }
}

/// The K-bus, open and running. Dropping it stops the watchdog and closes the bus.
pub struct KBus {
    device: DeviceId,
    input_bytes: usize,
    output_bytes: usize,
    watchdog: bool,
    /// The DAL takes write data through a mutable pointer; copy into this first.
    scratch: Vec<u8>,
    /// The module table, or why it could not be read.
    info: Result<kbus_info::BusInfo, String>,
    dal: Dal,
}

impl KBus {
    /// Opens the DAL and the K-bus, sets the application running and runs one bus cycle so
    /// that the first [`Self::read`] has inputs.
    pub fn open() -> Result<Self, String> {
        let dal = Dal::open()?;
        let devices = dal.devices()?;
        let Some(&(device, _)) = devices.iter().find(|(_, name)| name == KBUS_DEVICE) else {
            let names: Vec<_> = devices.iter().map(|(_, name)| name.as_str()).collect();
            return Err(format!(
                "the DAL has no K-bus device ({KBUS_DEVICE}); found: {}",
                names.join(", ")
            ));
        };
        let t = dal.table();
        check("open the K-bus", unsafe {
            need("OpenDevice", t.open_device)?(device)
        })?;
        let (mut inputs, mut outputs) = (0u32, 0u32);
        // Some firmware reports the largest possible image instead; only used as a limit.
        let sizes = unsafe { need("GetIoSizes", t.io_sizes)?(device, &mut inputs, &mut outputs) };
        let mut bus = Self {
            device,
            input_bytes: if sizes == SUCCESS { inputs as usize } else { 0 },
            output_bytes: if sizes == SUCCESS {
                outputs as usize
            } else {
                0
            },
            watchdog: false,
            scratch: Vec::new(),
            info: Err("not read".into()),
            dal,
        };
        bus.set_state(interface::STATE_RUNNING)?;
        bus.push()?;
        // The DAL may report the largest possible image; the module table gives the real one.
        bus.info = kbus_info::read();
        if let Ok(info) = &bus.info {
            if !info.modules.is_empty() {
                (bus.input_bytes, bus.output_bytes) = info.image_bytes();
            }
        }
        Ok(bus)
    }

    /// The modules and where their data lies, read when the bus was opened.
    pub fn info(&self) -> Result<&kbus_info::BusInfo, &str> {
        self.info.as_ref().map_err(String::as_str)
    }

    fn table(&self) -> &Interface {
        self.dal.table()
    }

    fn set_state(&mut self, state: u32) -> Result<(), String> {
        check("set the application state", unsafe {
            need(
                "ApplicationStateChanged",
                self.table().application_state_changed,
            )?(StateEvent { state })
        })
    }

    /// Process image sizes as the DAL reports them, `(inputs, outputs)` in bytes; 0 if unknown.
    pub fn io_sizes(&self) -> (usize, usize) {
        (self.input_bytes, self.output_bytes)
    }

    /// One bus cycle: sends the written outputs and fetches new inputs.
    pub fn push(&mut self) -> Result<(), String> {
        let name = CString::new(PUSH).expect("no NUL");
        let mut result: i32 = FAILURE;
        check("K-bus cycle", unsafe {
            need(
                "CallDeviceSpecificFunction",
                self.table().call_device_function,
            )?(name.as_ptr(), (&mut result as *mut i32).cast::<c_void>())
        })?;
        check("K-bus cycle", result)
    }

    /// Reads the inputs of the last bus cycle from byte 0 into `data` (at most the reported
    /// input size; the rest of `data` is left alone).
    pub fn read(&mut self, data: &mut [u8]) -> Result<(), String> {
        let n = limit(data.len(), self.input_bytes);
        let t = self.table();
        let (start, bytes, end) = (
            need("ReadStart", t.read_start)?,
            need("ReadBytes", t.read_bytes)?,
            need("ReadEnd", t.read_end)?,
        );
        // SAFETY: `data` has at least `n` bytes.
        unsafe {
            check("K-bus read", start(self.device, 0))?;
            let read = bytes(self.device, 0, 0, n as u32, data.as_mut_ptr());
            check("K-bus read end", end(self.device, 0))?;
            check("K-bus read", read)
        }
    }

    /// Writes outputs from byte 0 (at most the reported output size); they go out with the
    /// next [`Self::push`].
    pub fn write(&mut self, data: &[u8]) -> Result<(), String> {
        let n = limit(data.len(), self.output_bytes);
        self.scratch.clear();
        self.scratch.extend_from_slice(&data[..n]);
        let t = self.dal.table();
        let (start, bytes, end) = (
            need("WriteStart", t.write_start)?,
            need("WriteBytes", t.write_bytes)?,
            need("WriteEnd", t.write_end)?,
        );
        // SAFETY: `scratch` has `n` bytes.
        unsafe {
            check("K-bus write", start(self.device, 0))?;
            let written = bytes(self.device, 0, 0, n as u32, self.scratch.as_mut_ptr());
            check("K-bus write end", end(self.device, 0))?;
            check("K-bus write", written)
        }
    }

    /// Starts the controller's watchdog: without [`Self::trigger_watchdog`] for `timeout`,
    /// the DAL takes the bus to its safe state.
    pub fn start_watchdog(&mut self, timeout: Duration) -> Result<(), String> {
        let ms = u32::try_from(timeout.as_millis().max(1)).unwrap_or(u32::MAX);
        let t = self.table();
        let (set, start) = (
            need("WatchdogSetTime", t.watchdog_set_time)?,
            need("WatchdogStart", t.watchdog_start)?,
        );
        check("set the watchdog time", unsafe { set(ms, 1000) })?;
        check("start the watchdog", unsafe { start() })?;
        self.watchdog = true;
        Ok(())
    }

    pub fn trigger_watchdog(&mut self) -> Result<(), String> {
        check("trigger the watchdog", unsafe {
            need("WatchdogTrigger", self.table().watchdog_trigger)?()
        })
    }

    pub fn stop_watchdog(&mut self) -> Result<(), String> {
        if !std::mem::take(&mut self.watchdog) {
            return Ok(());
        }
        check("stop the watchdog", unsafe {
            need("WatchdogStop", self.table().watchdog_stop)?()
        })
    }
}

impl Drop for KBus {
    fn drop(&mut self) {
        let _ = self.stop_watchdog();
        let _ = self.set_state(interface::STATE_STOPPED);
        if let Some(close) = self.table().close_device {
            // SAFETY: the device was opened in `open`.
            unsafe { close(self.device) };
        }
    }
}

/// `len`, capped at `size` when the DAL reported one.
fn limit(len: usize, size: usize) -> usize {
    if size == 0 {
        len
    } else {
        len.min(size)
    }
}

#[cfg(test)]
mod tests {
    use super::interface::{Interface, FIELDS};
    use std::mem::{offset_of, size_of};

    #[test]
    fn the_table_has_the_dal_layout() {
        let p = size_of::<usize>();
        assert_eq!(size_of::<Interface>(), FIELDS * p);
        assert_eq!(offset_of!(Interface, open_device), 4 * p);
        assert_eq!(offset_of!(Interface, write_start), 12 * p);
        assert_eq!(offset_of!(Interface, read_start), 17 * p);
        assert_eq!(offset_of!(Interface, read_end), 21 * p);
        assert_eq!(offset_of!(Interface, application_state_changed), 27 * p);
        assert_eq!(offset_of!(Interface, call_device_function), 28 * p);
        assert_eq!(offset_of!(Interface, watchdog_trigger), 33 * p);
    }

    #[test]
    fn limits_follow_the_reported_size() {
        assert_eq!(super::limit(100, 0), 100);
        assert_eq!(super::limit(100, 12), 12);
        assert_eq!(super::limit(4, 12), 4);
    }

    #[test]
    fn opening_without_a_dal_says_so() {
        // No libdal on the build machine.
        let error = super::Dal::open().err().expect("no DAL here");
        assert!(error.contains("cannot load the WAGO DAL"), "{error}");
    }
}
