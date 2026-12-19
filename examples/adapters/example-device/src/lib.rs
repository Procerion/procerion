// SPDX-License-Identifier: MIT
//! An example device adapter for Procerion (plugin API v1, the `device` role).
//!
//! Studio starts the adapter as its own process and talks JSON-RPC 2.0 to it over stdin and
//! stdout (see `main.rs`). The adapter announces what it can do in `plugin.initialize`,
//! connects to a device in `runtime.connect`, lists the device's points in `device.points`
//! and reads them in `runtime.read`. Studio then shows the points in Watch, trends and the
//! HMI gateway exactly as it shows the variables of a program it built.
//!
//! The device here is simulated ([`Simulated`]), so the example runs without hardware. A real
//! adapter implements [`Device`] for its own protocol (Modbus, BACnet, a vendor's API …) and
//! keeps the rest of this file. Copy the folder, rename the crate and the package, and replace
//! the simulation.
use plc_runtime_client::{
    Capabilities, ConnectOptions, ErrorKind, IecValue, Points, Quality, ReadRequest, ReadResult,
    Reading, RpcError, RunState, Snapshot, Symbol, VariableAccess, API_MAJOR, MAX_POINTS,
    POINTS_METHOD, READ_METHOD,
};
use serde_json::{json, Value};
use std::collections::HashMap;

/// The minor version of the plugin API this adapter is written against. A host with a newer
/// minor version still talks to it: newer fields and capabilities are optional.
pub const API_MINOR: u64 = 13;
/// Most points one `runtime.read` may ask for. Choose what your device handles in one go.
pub const MAX_SYMBOLS: u32 = 64;

/// One point of the device's own application.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    /// The device's own reference for the point (an object number, a register …). It goes
    /// into the symbol's opaque `address`, so the host hands it back unchanged.
    pub id: u32,
    /// The path the user sees, for example `Ahu1.SupplyTemp`.
    pub path: String,
    /// The IEC type of the value: `BOOL`, `DINT`, `LREAL`, `STRING` …
    pub kind: &'static str,
}

/// A point's value and how far the device trusts it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub value: IecValue,
    pub quality: Quality,
    /// Why the quality is not good, in the device's own words (at most 256 characters).
    pub quality_text: Option<String>,
}

/// What the adapter needs from a device. Errors are messages for the user; the adapter
/// treats every error as a lost connection and the host connects again.
pub trait Device {
    /// A short description of the device and its firmware, shown in Studio's status line.
    fn version(&mut self) -> Result<String, String>;
    /// The points of the device's application.
    fn points(&mut self) -> Result<Vec<Point>, String>;
    /// Reads points by their [`Point::id`], in the order given.
    fn read(&mut self, ids: &[u32]) -> Result<Vec<Sample>, String>;
}

/// Opens a device for the address the user entered in Studio.
pub type Connector = Box<dyn FnMut(&str) -> Result<Box<dyn Device>, String>>;

/// The listed points of the current application, by path, and its identity.
struct Listing {
    program: String,
    points: HashMap<String, (u32, String)>,
}

pub struct Adapter {
    connect: Connector,
    device: Option<Box<dyn Device>>,
    version: String,
    listing: Option<Listing>,
}

/// What the adapter offers. Missing capabilities are false for the host, so announce only
/// what you implement.
pub fn capabilities() -> Capabilities {
    Capabilities {
        status: true,
        points: true,
        variables: VariableAccess {
            read: true,
            max_symbols: MAX_SYMBOLS,
            strings: true,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn invalid(message: impl Into<String>) -> RpcError {
    RpcError::new(ErrorKind::InvalidRequest, message)
}

/// A short, stable identity of the point list: when the device's application changes, the
/// identity changes and the host lists the points again. FNV-1a keeps the example free of
/// extra dependencies; any digest will do.
fn identity(points: &[Point]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for point in points {
        for byte in format!("{} {} {}\n", point.id, point.path, point.kind).bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("example:{hash:016x}")
}

/// The symbols of a point list, in the same format a build gives.
pub fn symbols(points: &[Point]) -> Points {
    Points {
        program: identity(points),
        symbols: points
            .iter()
            .take(MAX_POINTS)
            .map(|point| Symbol {
                path: point.path.clone(),
                kind: point.kind.into(),
                address: json!({ "id": point.id }),
            })
            .collect(),
        truncated: points.len() > MAX_POINTS,
    }
}

impl Adapter {
    pub fn new(connect: Connector) -> Self {
        Self {
            connect,
            device: None,
            version: String::new(),
            listing: None,
        }
    }

    fn snapshot(&self) -> Snapshot {
        // For a device, RUNNING means it answers. `Snapshot::new` leaves the fields a runtime
        // fills (tasks, I/O, …) empty, and keeps compiling when later versions add some.
        Snapshot::new(self.version.clone(), RunState::Running, capabilities())
    }

    fn device(&mut self) -> Result<&mut Box<dyn Device>, RpcError> {
        self.device
            .as_mut()
            .ok_or_else(|| RpcError::new(ErrorKind::NotConnected, "Not connected to the device"))
    }

    /// Ends the session after a device error: `unavailable` tells the host to connect again.
    fn lost(&mut self, error: String) -> RpcError {
        self.device = None;
        self.listing = None;
        RpcError::new(ErrorKind::Unavailable, error)
    }

    fn list(&mut self) -> Result<Points, RpcError> {
        let listed = self.device()?.points();
        let points = listed.map_err(|error| self.lost(error))?;
        let listing = symbols(&points);
        self.listing = Some(Listing {
            program: listing.program.clone(),
            points: points
                .iter()
                .map(|point| (point.path.to_lowercase(), (point.id, point.kind.to_string())))
                .collect(),
        });
        Ok(listing)
    }

    fn read(&mut self, request: ReadRequest) -> Result<ReadResult, RpcError> {
        plc_runtime_client::validate_symbols(&request.program, &request.symbols, MAX_SYMBOLS as usize)
            .map_err(invalid)?;
        // An adapter started by the HMI gateway reads without listing first; list once to
        // learn the application's identity.
        if self.listing.is_none() {
            self.list()?;
        }
        let listing = self.listing.as_ref().expect("listed above");
        if listing.program != request.program {
            return Err(RpcError::new(
                ErrorKind::IdentityMismatch,
                "The device's application has changed. List the points again.",
            ));
        }
        let mut ids = Vec::with_capacity(request.symbols.len());
        for symbol in &request.symbols {
            let id = symbol.address.get("id").and_then(Value::as_u64);
            match (listing.points.get(&symbol.path.to_lowercase()), id) {
                (Some((listed, kind)), Some(id)) if u64::from(*listed) == id && *kind == symbol.kind => {
                    ids.push(*listed)
                }
                _ => return Err(invalid(format!("{} is not a point of the device", symbol.path))),
            }
        }
        let read = self.device()?.read(&ids);
        let samples = read.map_err(|error| self.lost(error))?;
        if samples.len() != ids.len() {
            return Err(self.lost("The device gave the wrong number of values".into()));
        }
        Ok(ReadResult {
            program: request.program,
            values: request
                .symbols
                .iter()
                .zip(samples)
                .map(|(symbol, sample)| Reading {
                    path: symbol.path.clone(),
                    value: sample.value,
                    quality: Some(sample.quality),
                    quality_text: sample.quality_text,
                })
                .collect(),
            scans: None,
        })
    }

    /// Handles one request and gives its result. `main.rs` turns it into a JSON-RPC answer.
    pub fn dispatch(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        let encode = |value: Result<Value, serde_json::Error>| {
            value.map_err(|error| RpcError::new(ErrorKind::Failed, error.to_string()))
        };
        match method {
            "plugin.initialize" => {
                if params.pointer("/api/major").and_then(Value::as_u64) != Some(API_MAJOR) {
                    return Err(RpcError::new(ErrorKind::Unsupported, "Unsupported API major version"));
                }
                Ok(json!({
                    "api": {"major": API_MAJOR, "minor": API_MINOR},
                    "roles": ["device"],
                    "capabilities": capabilities(),
                }))
            }
            "runtime.connect" => {
                // The options carry the user's address and, for devices with a login, user
                // name and password. Never log the password.
                let options: ConnectOptions = serde_json::from_value(params)
                    .map_err(|error| invalid(format!("Invalid connect params: {error}")))?;
                let endpoint = options.endpoint.trim();
                if endpoint.is_empty() {
                    return Err(invalid("Enter the device's address"));
                }
                self.device = None;
                self.listing = None;
                let mut device = (self.connect)(endpoint).map_err(|e| RpcError::new(ErrorKind::Unavailable, e))?;
                self.version = device.version().map_err(|e| RpcError::new(ErrorKind::Unavailable, e))?;
                self.device = Some(device);
                encode(serde_json::to_value(self.snapshot()))
            }
            "runtime.status" => {
                let version = self.device()?.version();
                self.version = version.map_err(|error| self.lost(error))?;
                encode(serde_json::to_value(self.snapshot()))
            }
            POINTS_METHOD => {
                let points = self.list()?;
                encode(serde_json::to_value(points))
            }
            READ_METHOD => {
                let request: ReadRequest = serde_json::from_value(params)
                    .map_err(|error| invalid(format!("Invalid read params: {error}")))?;
                let result = self.read(request)?;
                encode(serde_json::to_value(result))
            }
            // A method the adapter does not offer: the host only calls what the capabilities
            // promise, so this is an error in the host or a newer host trying something.
            _ => Err(RpcError::new(
                ErrorKind::Unsupported,
                format!("{method} is not offered by the example device adapter"),
            )),
        }
    }
}

/// A simulated air handling unit with a room and an energy meter. The values follow the clock,
/// so Watch and trends show them moving.
pub struct Simulated {
    name: String,
    seconds: Box<dyn FnMut() -> f64>,
}

impl Simulated {
    /// `seconds` gives the time since some start; tests pass a fixed clock.
    pub fn new(name: &str, seconds: Box<dyn FnMut() -> f64>) -> Self {
        Self {
            name: name.into(),
            seconds,
        }
    }

    /// A device that runs on the wall clock from now.
    pub fn started_now(name: &str) -> Self {
        let start = std::time::Instant::now();
        Self::new(name, Box::new(move || start.elapsed().as_secs_f64()))
    }

    fn sample(&self, id: u32, t: f64) -> Option<Sample> {
        let good = |value| Sample {
            value,
            quality: Quality::Good,
            quality_text: None,
        };
        Some(match id {
            1 => good(IecValue::Lreal(19.0 + 2.0 * (t / 60.0).sin())),
            2 => good(IecValue::Bool(true)),
            3 => good(IecValue::Lreal(60.0 + 10.0 * (t / 45.0).sin())),
            4 => good(IecValue::Bool((t / 300.0) as u64 % 2 == 1)),
            5 => good(IecValue::Dint(1)),
            6 => good(IecValue::Lreal(650.0 + 150.0 * (t / 120.0).sin())),
            // A point whose sensor is missing: the value is shown with a warning.
            7 => Sample {
                value: IecValue::Lreal(f64::NAN),
                quality: Quality::Bad,
                quality_text: Some("No sensor".into()),
            },
            8 => good(IecValue::Lreal(1250.0 + t * 0.002)),
            9 => good(IecValue::String(self.name.clone())),
            _ => return None,
        })
    }
}

impl Device for Simulated {
    fn version(&mut self) -> Result<String, String> {
        Ok("Example controller 1.0 (simulated)".into())
    }

    fn points(&mut self) -> Result<Vec<Point>, String> {
        let point = |id, path: &str, kind| Point {
            id,
            path: path.into(),
            kind,
        };
        Ok(vec![
            point(1, "Ahu1.SupplyTemp", "LREAL"),
            point(2, "Ahu1.FanRunning", "BOOL"),
            point(3, "Ahu1.FanSpeed", "LREAL"),
            point(4, "Ahu1.FilterAlarm", "BOOL"),
            point(5, "Ahu1.Mode", "DINT"),
            point(6, "Room1.Co2", "LREAL"),
            point(7, "Room1.Humidity", "LREAL"),
            point(8, "Meter.Energy", "LREAL"),
            point(9, "Info.Name", "STRING"),
        ])
    }

    fn read(&mut self, ids: &[u32]) -> Result<Vec<Sample>, String> {
        let t = (self.seconds)();
        ids.iter()
            .map(|&id| self.sample(id, t).ok_or_else(|| format!("No point {id}")))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter() -> Adapter {
        Adapter::new(Box::new(|endpoint| {
            Ok(Box::new(Simulated::new(endpoint, Box::new(|| 0.0))) as Box<dyn Device>)
        }))
    }

    fn connected() -> Adapter {
        let mut adapter = adapter();
        adapter
            .dispatch("plugin.initialize", json!({"api": {"major": API_MAJOR, "minor": 37}}))
            .unwrap();
        adapter
            .dispatch(
                "runtime.connect",
                json!({"endpoint": "demo", "username": "", "password": "", "ca_pem": null, "allow_loopback_http": false}),
            )
            .unwrap();
        adapter
    }

    #[test]
    fn the_handshake_announces_the_device_role_and_refuses_another_major_version() {
        let mut adapter = adapter();
        let info = adapter
            .dispatch("plugin.initialize", json!({"api": {"major": API_MAJOR, "minor": 37}}))
            .unwrap();
        assert_eq!(info["roles"], json!(["device"]));
        assert_eq!(info["capabilities"]["points"], json!(true));
        let error = adapter
            .dispatch("plugin.initialize", json!({"api": {"major": 2, "minor": 0}}))
            .unwrap_err();
        assert_eq!(error.kind, Some(ErrorKind::Unsupported));
    }

    #[test]
    fn points_are_listed_and_read_with_their_quality() {
        let mut adapter = connected();
        let points: Points = serde_json::from_value(adapter.dispatch(POINTS_METHOD, json!({})).unwrap()).unwrap();
        points.validate().unwrap();
        let wanted: Vec<Symbol> = points
            .symbols
            .iter()
            .filter(|s| ["Ahu1.SupplyTemp", "Room1.Humidity", "Info.Name"].contains(&s.path.as_str()))
            .cloned()
            .collect();
        let request = json!({"program": points.program, "symbols": wanted});
        let result: ReadResult = serde_json::from_value(adapter.dispatch(READ_METHOD, request).unwrap()).unwrap();
        assert_eq!(result.values[0].value, IecValue::Lreal(19.0));
        assert_eq!(result.values[1].quality, Some(Quality::Bad));
        assert_eq!(result.values[2].value, IecValue::String("demo".into()));
    }

    #[test]
    fn a_read_for_another_application_or_an_unknown_point_is_refused() {
        let mut adapter = connected();
        let points: Points = serde_json::from_value(adapter.dispatch(POINTS_METHOD, json!({})).unwrap()).unwrap();
        let symbol = points.symbols[0].clone();
        let error = adapter
            .dispatch(READ_METHOD, json!({"program": "example:other", "symbols": [symbol]}))
            .unwrap_err();
        assert_eq!(error.kind, Some(ErrorKind::IdentityMismatch));
        let unknown = Symbol {
            path: "Ahu1.Missing".into(),
            ..symbol
        };
        let error = adapter
            .dispatch(READ_METHOD, json!({"program": points.program, "symbols": [unknown]}))
            .unwrap_err();
        assert_eq!(error.kind, Some(ErrorKind::InvalidRequest));
    }

    #[test]
    fn calls_before_connecting_and_unknown_methods_say_why() {
        let mut adapter = adapter();
        assert_eq!(adapter.dispatch(POINTS_METHOD, json!({})).unwrap_err().kind, Some(ErrorKind::NotConnected));
        assert_eq!(adapter.dispatch("runtime.start", json!({})).unwrap_err().kind, Some(ErrorKind::Unsupported));
    }
}
