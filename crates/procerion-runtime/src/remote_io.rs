//! I/O sources beside the runtime's own (runtime v0.6.0): couplers on the network, each in its
//! own part of the process image. The runtime's own source (simulated or the PFC's K-bus)
//! keeps the image from byte 0; a coupler with `input_offset: 1000` puts its register n at
//! `%IW(500 + n)`, so a PFC with K-bus modules and a 750-362 can run side by side.
//!
//! The couplers come from the program package (`io.json`, sent by Studio with the deploy) or,
//! when the package has none, from `remote_io` in the runtime configuration. A deploy that
//! brings other couplers swaps them together with the program, while the scan loop stands.
//!
//! ```json
//! { "format": 1, "remote": [ { "kind": "modbus", "address": "192.168.10.225:502", "unit": 1,
//!   "watchdog_ms": 500, "input_offset": 1000, "output_offset": 1000 } ] }
//! ```
use crate::io::{EmergencyOff, IoAdapter};
use crate::modbus_io::{ModbusConfig, ModbusIo};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The file in a program package.
pub const FILE: &str = "io.json";
pub const FORMAT: u32 = 1;
/// Most couplers one runtime drives.
pub const MAX_REMOTE: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sources {
    pub format: u32,
    #[serde(default)]
    pub remote: Vec<RemoteSource>,
}

/// One coupler and where its data goes in the process image.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteSource {
    /// `modbus` (a WAGO 750-362 or another coupler with the same process image).
    pub kind: String,
    /// Byte where the coupler's inputs start in the input area.
    pub input_offset: u32,
    /// Byte where the coupler's outputs start in the output area.
    pub output_offset: u32,
    pub address: String,
    #[serde(default = "default_unit")]
    pub unit: u8,
    #[serde(default = "default_cycle")]
    pub cycle_ms: u64,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
    #[serde(default = "default_watchdog")]
    pub watchdog_ms: u64,
    /// The coupler's registers when it is not a 750-362 (from its device description).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<crate::modbus_io::Profile>,
    /// For a bus a driver runs (kind `ethercat` …, runtime v0.12.0): the bus from
    /// `fieldbus.json` as the driver gets it. Its part of the image runs to the next source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bus: Option<serde_json::Value>,
}

fn default_unit() -> u8 {
    1
}
fn default_cycle() -> u64 {
    10
}
fn default_timeout() -> u64 {
    200
}
fn default_watchdog() -> u64 {
    500
}

impl RemoteSource {
    pub fn modbus(&self) -> ModbusConfig {
        ModbusConfig {
            profile: self.profile.clone().unwrap_or_default(),
            address: self.address.clone(),
            unit: self.unit,
            cycle_ms: self.cycle_ms,
            timeout_ms: self.timeout_ms,
            watchdog_ms: self.watchdog_ms,
        }
    }
}

/// Checks a list of couplers: known kind, offsets after byte 0 and inside the image, and each
/// coupler's offsets above the one before it (a coupler's part runs to the next one).
pub fn validate(sources: &[RemoteSource]) -> Result<(), String> {
    if sources.len() > MAX_REMOTE {
        return Err(format!("at most {MAX_REMOTE} remote I/O sources"));
    }
    let limit = crate::image::AREA_BYTES as u32;
    let mut last: Option<(u32, u32)> = None;
    for source in sources {
        if source.kind == "modbus_rtu" {
            match &source.bus {
                Some(bus) => {
                    crate::modbus_rtu::RtuBus::parse(bus)?;
                }
                None => return Err(format!("{}: modbus_rtu needs its port settings and slaves in bus", source.address)),
            }
        } else if source.kind == "ethernetip" {
            match &source.bus {
                Some(bus) => {
                    crate::eip::Communication::parse(bus.get("communication").unwrap_or(&serde_json::Value::Null))?;
                }
                None => return Err(format!("{}: ethernetip needs its connection in bus", source.address)),
            }
        } else if source.kind == "bacnet" {
            match &source.bus {
                Some(bus) => {
                    crate::bacnet::Setup::parse(bus)?;
                }
                None => return Err(format!("{}: bacnet needs its points in bus", source.address)),
            }
        } else if source.kind == "modbus_points" || source.kind == "modbus_points_rtu" {
            match &source.bus {
                Some(bus) => {
                    crate::modbus_points::Setup::parse(bus)?;
                }
                None => return Err(format!("{}: modbus_points needs its points in bus", source.address)),
            }
        } else if source.kind != "modbus" && source.bus.is_none() {
            return Err(format!("unknown remote I/O kind {:?}", source.kind));
        }
        if source.address.trim().is_empty() {
            return Err("a remote I/O source has no address".into());
        }
        if source.input_offset == 0 || source.output_offset == 0 {
            return Err(format!(
                "{}: offset 0 is the runtime's own I/O",
                source.address
            ));
        }
        if source.input_offset >= limit || source.output_offset >= limit {
            return Err(format!(
                "{}: offset outside the process image",
                source.address
            ));
        }
        if let Some((input, output)) = last {
            if source.input_offset <= input || source.output_offset <= output {
                return Err(format!(
                    "{}: offsets must grow from one source to the next",
                    source.address
                ));
            }
        }
        last = Some((source.input_offset, source.output_offset));
    }
    // A serial port is either one RTU master's (PLC services) or shared by field devices.
    for source in sources.iter().filter(|s| s.kind == "modbus_rtu") {
        if sources.iter().filter(|s| s.address == source.address).count() > 1 {
            return Err(format!(
                "{}: the serial port is used by a Modbus RTU line of the PLC services and by another source",
                source.address
            ));
        }
    }
    Ok(())
}

pub fn parse(text: &str) -> Result<Vec<RemoteSource>, String> {
    let sources: Sources = serde_json::from_str(text).map_err(|e| format!("{FILE}: {e}"))?;
    if sources.format != FORMAT {
        return Err(format!(
            "{FILE}: format {} is not supported",
            sources.format
        ));
    }
    validate(&sources.remote)?;
    Ok(sources.remote)
}

/// The couplers in an unpacked program package: from `fieldbus.json` (runtime v0.10.0) or
/// `io.json`, or `None` when it has neither.
pub fn load(dir: &Path) -> Result<Option<Vec<RemoteSource>>, String> {
    let fieldbus = dir.join(crate::fieldbus::FILE);
    match std::fs::read_to_string(&fieldbus) {
        Ok(text) => {
            if dir.join(FILE).exists() {
                return Err(format!("a package carries {FILE} or {}, not both", crate::fieldbus::FILE));
            }
            return crate::fieldbus::sources(&crate::fieldbus::parse(&text)?).map(Some);
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{}: {error}", crate::fieldbus::FILE)),
    }
    let path = dir.join(FILE);
    match std::fs::read_to_string(&path) {
        Ok(text) => parse(&text).map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{FILE}: {error}")),
    }
}

/// An opened coupler.
pub struct Remote {
    pub source: RemoteSource,
    io: Box<dyn IoAdapter>,
}

impl Remote {
    /// Opens the couplers (the connections are made by their own threads).
    pub fn open(sources: &[RemoteSource]) -> Result<Vec<Remote>, String> {
        validate(sources)?;
        sources
            .iter()
            .map(|source| {
                let io: Box<dyn IoAdapter> = match &source.bus {
                    // A serial Modbus RTU line (runtime v0.23.0): its port is the address.
                    Some(bus) if source.kind == "modbus_rtu" => Box::new(crate::modbus_rtu::ModbusRtuIo::open(
                        &source.address,
                        bus,
                        source.cycle_ms,
                        source.timeout_ms,
                    )?),
                    // A Modbus field device with points (runtime v0.52.0).
                    Some(bus) if source.kind == "modbus_points" => Box::new(crate::modbus_points::ModbusPointsIo::open(
                        bus.get("name").and_then(|n| n.as_str()).unwrap_or(&source.address),
                        &source.address,
                        source.unit,
                        bus,
                        source.cycle_ms,
                        source.timeout_ms,
                    )?),
                    // A field device on a serial line (runtime v0.53.0): its port is the address.
                    Some(bus) if source.kind == "modbus_points_rtu" => Box::new(crate::modbus_points::ModbusPointsIo::open_rtu(
                        bus.get("name").and_then(|n| n.as_str()).unwrap_or(&source.address),
                        &source.address,
                        source.unit,
                        bus,
                        source.cycle_ms,
                        source.timeout_ms,
                    )?),
                    // An EtherNet/IP adapter (runtime v0.57.0).
                    Some(bus) if source.kind == "ethernetip" => Box::new(crate::eip::EipIo::open(
                        bus.get("name").and_then(|n| n.as_str()).unwrap_or(&source.address),
                        &source.address,
                        bus,
                        source.timeout_ms,
                    )?),
                    // A BACnet/IP device with points (runtime v0.55.0).
                    Some(bus) if source.kind == "bacnet" => Box::new(crate::bacnet::BacnetIo::open(
                        bus.get("name").and_then(|n| n.as_str()).unwrap_or(&source.address),
                        &source.address,
                        bus,
                        source.cycle_ms,
                        source.timeout_ms,
                    )?),
                    Some(bus) => Box::new(crate::drivers::DriverIo::open(&source.kind, bus)?),
                    None => Box::new(ModbusIo::open(&source.modbus())?),
                };
                Ok(Remote { source: source.clone(), io })
            })
            .collect()
    }

    /// For tests: a coupler with any adapter.
    pub fn with_adapter(source: RemoteSource, io: Box<dyn IoAdapter>) -> Remote {
        Remote { source, io }
    }
}

/// The runtime's own I/O and the couplers, as one adapter for the scan loop.
pub struct CompositeIo {
    base: Box<dyn IoAdapter>,
    remotes: Vec<Remote>,
    name: String,
}

impl CompositeIo {
    pub fn new(base: Box<dyn IoAdapter>) -> Self {
        let name = base.name().to_owned();
        Self {
            base,
            remotes: Vec::new(),
            name,
        }
    }

    /// Replaces the couplers (only while the scan loop stands). The old ones are closed: they
    /// write zeros and stop their watchdogs.
    pub fn set_remotes(&mut self, remotes: Vec<Remote>) {
        self.remotes = remotes;
        self.name = std::iter::once(self.base.name().to_owned())
            .chain(self.remotes.iter().map(|r| {
                format!(
                    "{} @ %IB{}/%QB{}",
                    r.io.name(),
                    r.source.input_offset,
                    r.source.output_offset
                )
            }))
            .collect::<Vec<_>>()
            .join(" + ");
    }

    pub fn sources(&self) -> Vec<RemoteSource> {
        self.remotes.iter().map(|r| r.source.clone()).collect()
    }

    /// How to read each coupler's module table from another thread (plugin API v1.11).
    pub fn remote_module_sources(&self) -> Vec<crate::io::ModuleSource> {
        self.remotes
            .iter()
            .filter_map(|r| r.io.module_source())
            .collect()
    }

    /// The part of an area of `len` bytes that source `index` owns (`None` for the base).
    fn part(&self, index: Option<usize>, len: usize, input: bool) -> std::ops::Range<usize> {
        let offset = |r: &Remote| {
            if input {
                r.source.input_offset as usize
            } else {
                r.source.output_offset as usize
            }
        };
        let start = index.map_or(0, |i| offset(&self.remotes[i]));
        let end = match index {
            None => self.remotes.first().map(offset),
            Some(i) => self.remotes.get(i + 1).map(offset),
        }
        .unwrap_or(len);
        start.min(len)..end.min(len)
    }
}

impl IoAdapter for CompositeIo {
    fn take_events(&mut self) -> Vec<String> {
        let mut list = self.base.take_events();
        for remote in &mut self.remotes {
            list.extend(remote.io.take_events());
        }
        list
    }

    fn read_inputs(&mut self, inputs: &mut [u8]) {
        let len = inputs.len();
        let base = self.part(None, len, true);
        self.base.read_inputs(&mut inputs[base]);
        for i in 0..self.remotes.len() {
            let part = self.part(Some(i), len, true);
            if !part.is_empty() {
                self.remotes[i].io.read_inputs(&mut inputs[part]);
            }
        }
    }

    fn write_outputs(&mut self, outputs: &[u8]) {
        let len = outputs.len();
        let base = self.part(None, len, false);
        self.base.write_outputs(&outputs[base]);
        for i in 0..self.remotes.len() {
            let part = self.part(Some(i), len, false);
            if !part.is_empty() {
                self.remotes[i].io.write_outputs(&outputs[part]);
            }
        }
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn started(&mut self, watchdog_ns: u64) {
        self.base.started(watchdog_ns);
        for remote in &mut self.remotes {
            remote.io.started(watchdog_ns);
        }
    }

    /// Offered when the runtime's own I/O can turn its outputs off; the couplers that can
    /// are turned off too.
    fn emergency_off(&mut self) -> Option<EmergencyOff> {
        let base = self.base.emergency_off()?;
        let remotes: Vec<EmergencyOff> = self
            .remotes
            .iter_mut()
            .filter_map(|r| r.io.emergency_off())
            .collect();
        Some(Box::new(move || {
            let mut errors = Vec::new();
            for off in std::iter::once(&base).chain(remotes.iter()) {
                if let Err(error) = off() {
                    errors.push(error);
                }
            }
            if errors.is_empty() {
                Ok(())
            } else {
                Err(errors.join("; "))
            }
        }))
    }

    fn stopped(&mut self) {
        self.base.stopped();
        for remote in &mut self.remotes {
            remote.io.stopped();
        }
    }

    fn errors(&self) -> u64 {
        self.base.errors() + self.remotes.iter().map(|r| r.io.errors()).sum::<u64>()
    }

    fn modules(&self) -> Option<plc_runtime_client::IoBus> {
        self.base.modules()
    }

    fn module_source(&self) -> Option<crate::io::ModuleSource> {
        self.base.module_source()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::SimulatedIo;

    fn source(input_offset: u32, output_offset: u32) -> RemoteSource {
        RemoteSource {
            kind: "modbus".into(),
            input_offset,
            output_offset,
            address: "192.168.10.225:502".into(),
            unit: 1,
            cycle_ms: 10,
            timeout_ms: 200,
            watchdog_ms: 500,
            profile: None,
            bus: None,
        }
    }

    #[test]
    fn io_json_is_read_and_checked() {
        let text = r#"{"format":1,"remote":[{"kind":"modbus","address":"192.168.10.225","input_offset":1000,"output_offset":1000}]}"#;
        let sources = parse(text).unwrap();
        assert_eq!(sources[0].unit, 1);
        assert_eq!(sources[0].watchdog_ms, 500);
        assert_eq!(sources[0].modbus().address, "192.168.10.225");
        assert!(parse(r#"{"format":2,"remote":[]}"#).is_err());
        assert!(parse(r#"{"format":1,"remote":[],"x":1}"#).is_err());
        assert!(validate(&[source(0, 1000)]).is_err());
        assert!(validate(&[source(1000, 1000), source(1000, 2000)]).is_err());
        assert!(validate(&[source(70000, 1000)]).is_err());
        let mut other = source(1000, 1000);
        other.kind = "profinet".into();
        assert!(validate(&[other]).is_err());
        validate(&[source(1000, 1000), source(2000, 2000)]).unwrap();
        let dir = std::env::temp_dir().join(format!("procerion-io-json-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(load(&dir).unwrap(), None);
        std::fs::write(dir.join(FILE), text).unwrap();
        assert_eq!(load(&dir).unwrap().unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn each_source_gets_its_part_of_the_image() {
        let (base, base_handle) = SimulatedIo::new(2000);
        let (first, first_handle) = SimulatedIo::new(1000);
        let (second, second_handle) = SimulatedIo::new(1000);
        let mut io = CompositeIo::new(Box::new(base));
        io.set_remotes(vec![
            Remote::with_adapter(source(1000, 100), Box::new(first)),
            Remote::with_adapter(source(1500, 200), Box::new(second)),
        ]);
        assert_eq!(io.sources().len(), 2);
        assert!(io.name().contains("@ %IB1000/%QB100"));
        base_handle.set_input_bytes(0, &[1]);
        first_handle.set_input_bytes(0, &[2]);
        second_handle.set_input_bytes(3, &[4]);
        let mut inputs = vec![0u8; 1504];
        io.read_inputs(&mut inputs);
        assert_eq!((inputs[0], inputs[1000], inputs[1503]), (1, 2, 4));
        let mut outputs = vec![0u8; 202];
        outputs[5] = 7;
        outputs[100] = 8;
        outputs[201] = 9;
        io.write_outputs(&outputs);
        assert_eq!(base_handle.output_bytes(5, 1), [7]);
        assert_eq!(first_handle.output_bytes(0, 1), [8]);
        assert_eq!(second_handle.output_bytes(1, 1), [9]);
        // A short area reaches only the sources it covers.
        let mut short = vec![0u8; 10];
        io.read_inputs(&mut short);
        assert_eq!(short[0], 1);
        // Without couplers everything goes to the base.
        io.set_remotes(Vec::new());
        assert_eq!(io.name(), "simulated");
        let mut all = vec![0u8; 1504];
        io.read_inputs(&mut all);
        assert_eq!(all[1000], 0);
    }

    #[test]
    fn the_status_reads_each_couplers_module_list() {
        use crate::modbus_io::tests::{lab_rack, serve};
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, Mutex};
        let stop = Arc::new(AtomicBool::new(false));
        let address = serve(Arc::new(Mutex::new(lab_rack())), stop.clone());
        let (base, _handle) = SimulatedIo::new(2000);
        let mut io = CompositeIo::new(Box::new(base));
        assert!(io.module_source().is_none());
        assert!(io.remote_module_sources().is_empty());
        let mut coupler = source(1000, 1000);
        coupler.address = address.to_string();
        coupler.watchdog_ms = 0;
        io.set_remotes(Remote::open(&[coupler]).unwrap());
        let sources = io.remote_module_sources();
        assert_eq!(sources.len(), 1);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while sources[0]().is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let bus = sources[0]().unwrap();
        assert_eq!(bus.address, Some(address.to_string()));
        assert_eq!(bus.modules.len(), 8);
        // The base keeps its own (none for simulated I/O).
        assert_eq!(io.modules(), None);
        io.set_remotes(Vec::new());
        assert!(io.remote_module_sources().is_empty());
        stop.store(true, Ordering::SeqCst);
    }
}
