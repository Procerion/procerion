//! The DAL's interface table: a C struct of function pointers that
//! `adi_GetApplicationInterface()` returns. Declared here from public descriptions of the
//! interface (field order and argument types); no WAGO header is copied or needed.
//!
//! Every function returns [`SUCCESS`] or [`FAILURE`] unless noted. `task` arguments are
//! unused by the DAL and passed as 0.
use std::ffi::{c_char, c_void};

pub type DeviceId = i32;

pub const SUCCESS: i32 = 0;
pub const FAILURE: i32 = -1;
/// A device-specific function that no device library implements.
pub const NOT_USED: i32 = 1;

/// Application states for [`Interface::application_state_changed`].
pub const STATE_RUNNING: u32 = 1;
pub const STATE_STOPPED: u32 = 2;
pub const STATE_UNCONFIGURED: u32 = 3;

/// One entry of [`Interface::device_list`]. The name belongs to the DAL.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct DeviceEntry {
    pub id: DeviceId,
    pub name: *const c_char,
}

/// The argument of [`Interface::application_state_changed`], passed by value.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct StateEvent {
    pub state: u32,
}

/// `(source, event id, event arguments, user data)`.
pub type EventHandler = Option<unsafe extern "C" fn(*mut c_void, u32, *mut c_void, *mut c_void)>;

type Call0 = Option<unsafe extern "C" fn() -> i32>;
type CallDevice = Option<unsafe extern "C" fn(DeviceId) -> i32>;
type CallTask = Option<unsafe extern "C" fn(DeviceId, u32) -> i32>;
/// `(device, task, byte offset, byte count, data)`.
type CallBytes = Option<unsafe extern "C" fn(DeviceId, u32, u32, u32, *mut u8) -> i32>;
/// `(device, task, bit offset, data)`.
type CallBit = Option<unsafe extern "C" fn(DeviceId, u32, u32, *mut u8) -> i32>;

/// The table, in the DAL's order. Each field is one pointer; the order is what matters.
#[repr(C)]
pub struct Interface {
    /// Claims the DAL. Fails when another program (for example CODESYS) has it.
    pub init: Call0,
    pub exit: Call0,
    /// Loads the device libraries in `/usr/lib/dal`.
    pub scan_devices: Call0,
    /// `(capacity, entries, found)`.
    pub device_list: Option<unsafe extern "C" fn(usize, *mut DeviceEntry, *mut usize) -> i32>,
    pub open_device: CallDevice,
    pub close_device: CallDevice,
    pub is_device_open: Option<unsafe extern "C" fn(DeviceId) -> bool>,
    /// `(device, buffer size, buffer, length)`.
    pub device_name: Option<unsafe extern "C" fn(DeviceId, usize, *mut c_char, *mut usize) -> i32>,
    pub device_flags: Option<unsafe extern "C" fn(DeviceId, *mut u32) -> i32>,
    /// `(device, input bytes, output bytes)`.
    pub io_sizes: Option<unsafe extern "C" fn(DeviceId, *mut u32, *mut u32) -> i32>,
    pub configure_subdevice: Option<unsafe extern "C" fn(DeviceId, i32, *mut c_void) -> i32>,
    pub configure_device: Option<unsafe extern "C" fn(DeviceId, *mut c_void) -> i32>,
    pub write_start: CallTask,
    pub write_bit: CallBit,
    pub write_bool: Option<unsafe extern "C" fn(DeviceId, u32, u32, bool) -> i32>,
    pub write_bytes: CallBytes,
    /// Hands the written process data to the device.
    pub write_end: CallTask,
    /// Takes the device's latest input data.
    pub read_start: CallTask,
    pub read_bit: CallBit,
    pub read_bool: Option<unsafe extern "C" fn(DeviceId, u32, u32, *mut bool) -> i32>,
    pub read_bytes: CallBytes,
    pub read_end: CallTask,
    /// `(device, buffer size, buffer, bus state)`.
    pub device_state: Option<unsafe extern "C" fn(DeviceId, u32, *mut u8, *mut u32) -> i32>,
    /// `(device, subdevice, buffer size, buffer, diagnosis state)`.
    pub subdevice_state:
        Option<unsafe extern "C" fn(DeviceId, i32, usize, *mut u8, *mut i32) -> i32>,
    pub register_event_handler:
        Option<unsafe extern "C" fn(DeviceId, EventHandler, *mut c_void) -> i32>,
    pub unregister_event_handler: Option<unsafe extern "C" fn(DeviceId, EventHandler) -> i32>,
    pub last_error: Option<unsafe extern "C" fn(DeviceId, *mut u32) -> i32>,
    pub application_state_changed: Option<unsafe extern "C" fn(StateEvent) -> i32>,
    /// `(function name, return value, further arguments...)`: returns [`NOT_USED`] when no
    /// device library has the function.
    pub call_device_function: Option<unsafe extern "C" fn(*const c_char, *mut c_void, ...) -> i32>,
    /// The `va_list` form of the above. Never called here.
    pub call_device_function_va: Option<unsafe extern "C" fn()>,
    /// `(factor, timeout µs)`: the watchdog fires after `factor × timeout` without a trigger.
    pub watchdog_set_time: Option<unsafe extern "C" fn(u32, u32) -> i32>,
    pub watchdog_start: Call0,
    pub watchdog_stop: Call0,
    pub watchdog_trigger: Call0,
}

/// 34 pointers: 136 bytes on the controller (armv7).
pub const FIELDS: usize = 34;
const _: () = assert!(std::mem::size_of::<Interface>() == FIELDS * std::mem::size_of::<usize>());
