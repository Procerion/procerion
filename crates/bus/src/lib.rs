//! Procerion signal bus v1.
//!
//! Processes on a PLC (runtime, motion engine, script engine, edge gateway) exchange cyclic
//! data through **groups** in shared memory. Each group has exactly one writer. Readers never
//! wait for the writer, and the runtime never waits for anyone: a reader that catches the
//! writer mid-publish keeps its previous sample.
//!
//! - [`layout`]: the groups, owners and signals Studio generates, and their byte offsets.
//! - [`region`]: the shared-memory regions, [`Writer`] and [`Reader`].
//! - [`value`]: typed access to a group's payload.
//! - [`message`]: the request/reply format for events (transport comes later).
//!
//! The formats are locked in `docs/SIGNALBUSS.md` and `docs/bus/v1/`.
#[cfg(not(target_endian = "little"))]
compile_error!("the bus format is little-endian; big-endian targets are not supported");

pub mod layout;
pub mod message;
pub mod region;
pub mod value;

pub use layout::{default_stale_ms, Group, GroupLayout, Layout, Signal};
pub use message::{Message, Reply, Request, Status};
pub use region::{create_all, now_ns, BusError, Published, Quality, Reader, Sample, Writer};
pub use value::Value;

/// Where the regions of one bus instance live on Linux: a tmpfs, so the files are memory.
#[cfg(target_os = "linux")]
pub fn default_dir(instance: &str) -> std::path::PathBuf {
    std::path::Path::new("/dev/shm/procerion-bus").join(instance)
}
