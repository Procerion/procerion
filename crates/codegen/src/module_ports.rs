//! I/O modules a function block can take as its port, as CODESYS takes `_750_643_08`: a
//! module with its own byte area (MP-Bus, serial, DALI) on the local K-bus (`S8`) or on a
//! coupler (`R1_S3`). Studio knows their addresses from the device view, so an FBD block
//! names the module and the build declares the located byte arrays itself.
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0 (moved from Studio in Studio 0.999.260)
use std::sync::RwLock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    /// `S8` on the local K-bus, `R1_S3` on coupler 1.
    pub name: String,
    pub model: String,
    /// Byte addresses of the module's areas, `%IB32` and `%QB0`.
    pub input: String,
    pub output: String,
    pub input_bytes: usize,
    pub output_bytes: usize,
    /// A variable in Main already declared on one of the areas (mapped in the device view).
    pub mapped: Option<String>,
}

impl Port {
    pub fn label(&self) -> String {
        format!("{} · {} · {}/{}", self.name, self.model, self.input, self.output)
    }
}

static ACTIVE: RwLock<Vec<Port>> = RwLock::new(Vec::new());

/// The modules of the selected device, kept current by Studio.
pub fn active() -> Vec<Port> {
    ACTIVE.read().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn set_active(ports: Vec<Port>) {
    let mut active = ACTIVE.write().unwrap_or_else(|e| e.into_inner());
    if *active != ports {
        *active = ports;
    }
}

pub fn find<'a>(ports: &'a [Port], name: &str) -> Option<&'a Port> {
    ports.iter().find(|port| port.name.eq_ignore_ascii_case(name.trim()))
}
