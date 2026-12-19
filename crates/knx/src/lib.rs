//! KNX for Procerion, written from the public KNX protocol descriptions (KNXnet/IP, cEMI and the
//! datapoint types). No third-party KNX code is used.
//!
//! - [`address`]: group addresses (`1/2/3`) and individual addresses (`1.1.10`).
//! - [`cemi`]: the cEMI frame carrying a group telegram (`L_Data`).
//! - [`dpt`]: datapoint types, between bytes on the bus and values.
//! - [`knxip`]: KNXnet/IP frames (connect, tunneling, routing, heartbeat).
//! - [`tunnel`]: a tunneling connection as a state machine without I/O: feed it datagrams and
//!   the time, take the datagrams to send and the events.
//! - [`client`]: the tunnel and routing over UDP sockets.
pub mod address;
pub mod cemi;
pub mod client;
pub mod dpt;
pub mod knxip;
pub mod tunnel;

pub use address::{GroupAddress, IndividualAddress};
pub use cemi::{Apci, Frame};
pub use dpt::{Dpt, Value};
