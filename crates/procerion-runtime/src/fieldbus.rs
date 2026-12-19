//! The program package's fieldbus setup (`fieldbus.json`, runtime v0.10.0, format 1): the buses
//! a program uses and the devices on them, each named by its device description (manufacturer
//! and article in the device catalog, format 3) with what the description says about talking to
//! it (`communication`). It replaces `io.json` (which stays readable) and is the contract every
//! bus driver reads; see docs/FELTBUSS-OG-ENHETSPAKKER.md.
//!
//! ```json
//! { "format": 1, "buses": [ { "protocol": "modbus", "devices": [
//!   { "name": "R1", "vendor": "wago", "article": "750-362", "address": "192.168.10.225:502",
//!     "unit": 1, "input_offset": 1000, "output_offset": 1000,
//!     "communication": { "profile": "process-image", "inputs": { "start": 0 }, "...": "..." } } ] } ] }
//! ```
//!
//! This runtime drives Modbus couplers with a process image itself (`modbus_io`, the profile
//! from the description). Other protocols and kinds of devices need their bus driver: until it
//! is installed, a package that asks for one is refused at deploy with a reason, never run half.
use crate::modbus_io::Profile;
use crate::remote_io::RemoteSource;
use serde::{Deserialize, Serialize};

/// The file in a program package.
pub const FILE: &str = "fieldbus.json";
pub const FORMAT: u32 = 1;
/// Most devices one package names, over all buses.
pub const MAX_DEVICES: usize = 256;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fieldbus {
    pub format: u32,
    #[serde(default)]
    pub buses: Vec<Bus>,
}

/// One bus: a protocol, and for a fieldbus the network interface it runs on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bus {
    /// `modbus`, `ethercat`, `ethernetip`, `bacnet` … as in the device catalog.
    pub protocol: String,
    /// The network interface a fieldbus master uses (EtherCAT); none for TCP/IP protocols.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interface: Option<String>,
    /// The bus cycle; the driver's default when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cycle_ms: Option<u64>,
    #[serde(default)]
    pub devices: Vec<Device>,
}

/// One device on a bus.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Device {
    /// The device's name in the project.
    pub name: String,
    /// Its description in the device catalog.
    pub vendor: String,
    pub article: String,
    /// `host:port` for TCP/IP protocols.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// Modbus unit ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<u8>,
    /// Where its inputs and outputs start in the process image (bytes), for devices with an
    /// image; devices with points use the signal bus instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_offset: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_offset: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    /// The device's own watchdog, if it has one (0 leaves it alone).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watchdog_ms: Option<u64>,
    /// The description's `[communication.<protocol>]`, as the catalog has it.
    #[serde(default)]
    pub communication: serde_json::Value,
    /// The description's `[identity.<protocol>]` (runtime v0.12.0): a driver checks that the
    /// device on the bus is the one the project names (EtherCAT vendor and product code).
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub identity: serde_json::Value,
    /// The modules the project places in the device, for a driver that sets them up itself
    /// (runtime v0.47.0; PROFINET: `[{"slot": 1, "module": "75x-430"}]`, with `submodule` where
    /// the module has a choice).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modules: Vec<serde_json::Value>,
    /// A field device's points with their places in its part of the image (runtime v0.52.0;
    /// Modbus: `modbus_points::Point`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<serde_json::Value>,
    /// A device on a serial line (protocol `modbus-rtu`, runtime v0.53.0): baud, parity and
    /// stop bits; `address` is the port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<serde_json::Value>,
}

pub fn parse(text: &str) -> Result<Fieldbus, String> {
    let setup: Fieldbus = serde_json::from_str(text).map_err(|e| format!("{FILE}: {e}"))?;
    if setup.format != FORMAT {
        return Err(format!("{FILE}: format {} is not supported", setup.format));
    }
    let devices: usize = setup.buses.iter().map(|b| b.devices.len()).sum();
    if devices > MAX_DEVICES {
        return Err(format!("{FILE}: more than {MAX_DEVICES} devices"));
    }
    for bus in &setup.buses {
        if bus.protocol.is_empty()
            || !bus.protocol.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(format!("{FILE}: protocol {:?} is not valid", bus.protocol));
        }
        for device in &bus.devices {
            if device.name.trim().is_empty() || device.vendor.is_empty() || device.article.is_empty() {
                return Err(format!("{FILE}: every device needs a name, vendor and article"));
            }
        }
    }
    Ok(setup)
}

/// The couplers this runtime drives itself, in process image order. A device it has no driver
/// for is an error naming it.
pub fn sources(setup: &Fieldbus) -> Result<Vec<RemoteSource>, String> {
    let mut sources = Vec::new();
    for bus in &setup.buses {
        // A bus an installed driver runs: one source for the whole bus, its part of the image
        // starting at its first device's offsets.
        if !["modbus", "modbus-rtu", "bacnet", "ethernetip"].contains(&bus.protocol.as_str()) && crate::drivers::installed_for(&bus.protocol) {
            let first = bus
                .devices
                .iter()
                .find(|d| d.input_offset.is_some() || d.output_offset.is_some())
                .ok_or_else(|| format!("{} bus: no device has an address area", bus.protocol))?;
            let at = format!("{} ({} {})", first.name, first.vendor, first.article);
            sources.push(RemoteSource {
                kind: bus.protocol.clone(),
                input_offset: first.input_offset.ok_or_else(|| format!("{at}: input_offset is missing"))?,
                output_offset: first.output_offset.ok_or_else(|| format!("{at}: output_offset is missing"))?,
                address: bus.interface.clone().unwrap_or_else(|| bus.protocol.clone()),
                unit: 1,
                cycle_ms: bus.cycle_ms.unwrap_or(10),
                timeout_ms: 200,
                watchdog_ms: 0,
                profile: None,
                bus: Some(serde_json::to_value(bus).map_err(|e| e.to_string())?),
            });
            continue;
        }
        for device in &bus.devices {
            let at = format!("{} ({} {})", device.name, device.vendor, device.article);
            // An EtherNet/IP adapter with a class 1 connection (runtime v0.57.0).
            if bus.protocol == "ethernetip" {
                let setup = serde_json::json!({
                    "name": device.name,
                    "communication": device.communication,
                });
                crate::eip::Communication::parse(&device.communication).map_err(|e| format!("{at}: {e}"))?;
                sources.push(RemoteSource {
                    kind: "ethernetip".into(),
                    input_offset: device.input_offset.ok_or_else(|| format!("{at}: input_offset is missing"))?,
                    output_offset: device.output_offset.ok_or_else(|| format!("{at}: output_offset is missing"))?,
                    address: device.address.clone().ok_or_else(|| format!("{at}: address is missing"))?,
                    unit: 1,
                    cycle_ms: bus.cycle_ms.unwrap_or(10),
                    timeout_ms: device.timeout_ms.unwrap_or(1000),
                    watchdog_ms: 0,
                    profile: None,
                    bus: Some(setup),
                });
                continue;
            }
            // A BACnet/IP device with points (runtime v0.55.0).
            if bus.protocol == "bacnet" {
                if device.points.is_empty() {
                    return Err(format!("{at}: a BACnet device needs its points"));
                }
                let setup = serde_json::json!({
                    "name": device.name,
                    "communication": device.communication,
                    "points": device.points,
                });
                crate::bacnet::Setup::parse(&setup).map_err(|e| format!("{at}: {e}"))?;
                sources.push(RemoteSource {
                    kind: "bacnet".into(),
                    input_offset: device.input_offset.ok_or_else(|| format!("{at}: input_offset is missing"))?,
                    output_offset: device.output_offset.ok_or_else(|| format!("{at}: output_offset is missing"))?,
                    address: device.address.clone().ok_or_else(|| format!("{at}: address is missing"))?,
                    unit: 1,
                    cycle_ms: bus.cycle_ms.unwrap_or(1000),
                    timeout_ms: device.timeout_ms.unwrap_or(1000),
                    watchdog_ms: 0,
                    profile: None,
                    bus: Some(setup),
                });
                continue;
            }
            // A Modbus field device with points (runtime v0.52.0), over TCP or on a serial
            // line (`modbus-rtu`, runtime v0.53.0).
            let rtu = bus.protocol == "modbus-rtu";
            if rtu && device.points.is_empty() {
                return Err(format!("{at}: a Modbus RTU device needs its points"));
            }
            if (bus.protocol == "modbus" || rtu) && !device.points.is_empty() {
                let mut setup = serde_json::json!({
                    "name": device.name,
                    "communication": device.communication,
                    "points": device.points,
                });
                if rtu {
                    crate::modbus_points::Line::parse(device.line.as_ref()).map_err(|e| format!("{at}: {e}"))?;
                    setup["line"] = device.line.clone().unwrap_or_default();
                }
                crate::modbus_points::Setup::parse(&setup).map_err(|e| format!("{at}: {e}"))?;
                sources.push(RemoteSource {
                    kind: if rtu { "modbus_points_rtu" } else { "modbus_points" }.into(),
                    input_offset: device.input_offset.ok_or_else(|| format!("{at}: input_offset is missing"))?,
                    output_offset: device.output_offset.ok_or_else(|| format!("{at}: output_offset is missing"))?,
                    address: device.address.clone().ok_or_else(|| format!("{at}: address is missing"))?,
                    unit: device.unit.unwrap_or(1),
                    cycle_ms: bus.cycle_ms.unwrap_or(100),
                    timeout_ms: device.timeout_ms.unwrap_or(500),
                    watchdog_ms: 0,
                    profile: None,
                    bus: Some(setup),
                });
                continue;
            }
            let image = device.communication.get("profile").and_then(|p| p.as_str()) == Some("process-image");
            if bus.protocol != "modbus" || !image {
                return Err(format!(
                    "{at}: this runtime has no driver for {} {}; install the device package with its bus driver",
                    bus.protocol,
                    if image { "couplers" } else { "devices of this kind" }
                ));
            }
            let profile = Profile::from_description(&device.communication).map_err(|e| format!("{at}: {e}"))?;
            sources.push(RemoteSource {
                kind: "modbus".into(),
                input_offset: device.input_offset.ok_or_else(|| format!("{at}: input_offset is missing"))?,
                output_offset: device.output_offset.ok_or_else(|| format!("{at}: output_offset is missing"))?,
                address: device.address.clone().ok_or_else(|| format!("{at}: address is missing"))?,
                unit: device.unit.unwrap_or(1),
                cycle_ms: bus.cycle_ms.unwrap_or(10),
                timeout_ms: device.timeout_ms.unwrap_or(200),
                watchdog_ms: device.watchdog_ms.unwrap_or(500),
                profile: (profile != Profile::default()).then_some(profile),
                bus: None,
            });
        }
    }
    sources.sort_by_key(|s| (s.input_offset, s.output_offset));
    crate::remote_io::validate(&sources)?;
    Ok(sources)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wago(name: &str, offset: u32) -> serde_json::Value {
        serde_json::json!({
            "name": name, "vendor": "wago", "article": "750-362",
            "address": "192.168.10.225:502", "unit": 1,
            "input_offset": offset, "output_offset": offset,
            "communication": {
                "profile": "process-image",
                "inputs": {"function": "input", "start": 0},
                "outputs": {"function": "holding", "start": 0},
                "image_sizes": {"analog_out_bits": "0x1022", "analog_in_bits": "0x1023", "digital_out_bits": "0x1024", "digital_in_bits": "0x1025"},
                "watchdog": {"time": "0x1000", "restart": "0x1003"},
                "module_list": {"start": "0x2030"}
            }
        })
    }

    #[test]
    fn a_wago_coupler_becomes_the_same_source_as_from_io_json() {
        let text = serde_json::json!({"format": 1, "buses": [{"protocol": "modbus", "devices": [wago("R1", 1000)]}]}).to_string();
        let sources = sources(&parse(&text).unwrap()).unwrap();
        let from_io_json = crate::remote_io::parse(
            r#"{"format":1,"remote":[{"kind":"modbus","address":"192.168.10.225:502","unit":1,"input_offset":1000,"output_offset":1000}]}"#,
        )
        .unwrap();
        assert_eq!(sources, from_io_json, "the 750-362 described as data runs as before");
    }

    #[test]
    fn another_coupler_brings_its_registers_and_unknown_drivers_are_refused() {
        let mut other = wago("B1", 2000);
        other["vendor"] = "beckhoff".into();
        other["article"] = "BK9000".into();
        other["communication"]["outputs"]["start"] = "0x0800".into();
        other["communication"]["watchdog"] = false.into();
        let text = serde_json::json!({"format": 1, "buses": [{"protocol": "modbus", "cycle_ms": 20, "devices": [wago("R1", 1000), other]}]}).to_string();
        let sources = sources(&parse(&text).unwrap()).unwrap();
        assert_eq!(sources[0].profile, None);
        let profile = sources[1].profile.as_ref().unwrap();
        assert_eq!((profile.output_start, profile.watchdog), (0x0800, None));
        assert_eq!(sources[1].cycle_ms, 20);
        // A protocol without an installed driver, or a Modbus field device with points, needs
        // its bus driver.
        let canopen = serde_json::json!({"format": 1, "buses": [{"protocol": "canopen", "devices": [
            {"name": "K1", "vendor": "omron", "article": "NX-CIF210", "communication": {}}]}]}).to_string();
        let error = sources_of(&canopen);
        assert!(error.contains("K1 (omron NX-CIF210)") && error.contains("no driver for canopen"), "{error}");
        let pump = serde_json::json!({"format": 1, "buses": [{"protocol": "modbus", "devices": [
            {"name": "HP", "vendor": "nibe", "article": "S1255", "address": "10.0.0.5:502", "communication": {"unit": 1}}]}]}).to_string();
        assert!(sources_of(&pump).contains("devices of this kind"));
        // Bad files.
        assert!(parse(r#"{"format": 2}"#).is_err());
        assert!(parse(r#"{"format": 1, "buses": [{"protocol": "Mod bus"}]}"#).is_err());
        assert!(parse(r#"{"format": 1, "buses": [{"protocol": "modbus", "devices": [{"name": "", "vendor": "w", "article": "a"}]}]}"#).is_err());
        let mut missing = wago("R1", 1000);
        missing.as_object_mut().unwrap().remove("address");
        assert!(sources_of(&serde_json::json!({"format": 1, "buses": [{"protocol": "modbus", "devices": [missing]}]}).to_string()).contains("address"));
    }

    #[test]
    fn a_bacnet_device_with_points_is_run_by_this_runtime() {
        let device = serde_json::json!({"name": "RC1", "vendor": "generic", "article": "bacnet-ip", "address": "192.168.1.30",
            "input_offset": 1200, "output_offset": 1200, "communication": {"device_instance": 1030},
            "points": [{"name": "RoomTemp", "direction": "input", "type": "REAL", "byte": 0,
                        "bacnet": {"object": "analog-input", "instance": 1}}]});
        let text = serde_json::json!({"format": 1, "buses": [{"protocol": "bacnet", "devices": [device.clone()]}]}).to_string();
        let sources = sources(&parse(&text).unwrap()).unwrap();
        assert_eq!((sources[0].kind.as_str(), sources[0].address.as_str(), sources[0].cycle_ms, sources[0].timeout_ms), ("bacnet", "192.168.1.30", 1000, 1000));
        crate::remote_io::validate(&sources).unwrap();
        let mut bad = device;
        bad["points"][0]["bacnet"]["object"] = "analogue-input".into();
        let error = sources_of(&serde_json::json!({"format": 1, "buses": [{"protocol": "bacnet", "devices": [bad.clone()]}]}).to_string());
        assert!(error.contains("RC1 (generic bacnet-ip)") && error.contains("unknown object type"), "{error}");
        bad["points"] = serde_json::json!([]);
        assert!(sources_of(&serde_json::json!({"format": 1, "buses": [{"protocol": "bacnet", "devices": [bad]}]}).to_string()).contains("needs its points"));
    }

    #[test]
    fn an_ethernet_ip_adapter_is_run_by_this_runtime() {
        let device = serde_json::json!({"name": "IO1", "vendor": "generic", "article": "ethernet-ip", "address": "192.168.1.40",
            "input_offset": 2000, "output_offset": 2000,
            "communication": {"rpi_ms": 20, "input": {"instance": 100, "size": 8}, "output": {"instance": 150, "size": 4}, "config": {"instance": 1}}});
        let text = serde_json::json!({"format": 1, "buses": [{"protocol": "ethernetip", "devices": [device.clone()]}]}).to_string();
        let sources = sources(&parse(&text).unwrap()).unwrap();
        assert_eq!((sources[0].kind.as_str(), sources[0].address.as_str(), sources[0].input_offset), ("ethernetip", "192.168.1.40", 2000));
        crate::remote_io::validate(&sources).unwrap();
        let mut bad = device;
        bad["communication"]["input"]["size"] = 0.into();
        let error = sources_of(&serde_json::json!({"format": 1, "buses": [{"protocol": "ethernetip", "devices": [bad]}]}).to_string());
        assert!(error.contains("IO1 (generic ethernet-ip)") && error.contains("no bytes"), "{error}");
    }

    #[test]
    fn the_modules_of_a_device_go_to_its_driver() {
        let text = serde_json::json!({"format": 1, "buses": [{"protocol": "profinet", "interface": "br0", "devices": [
            {"name": "IO1", "vendor": "wago", "article": "750-375", "address": "io-1",
             "communication": {"ident": "0x0b000177"},
             "modules": [{"slot": 1, "module": "75x-430"}, {"slot": 2, "module": "75x-495"}]}]}]})
        .to_string();
        let setup = parse(&text).unwrap();
        let bus = serde_json::to_value(&setup.buses[0]).unwrap();
        assert_eq!(bus["devices"][0]["modules"][1]["module"], "75x-495");
        // A device without modules has none in its bus object.
        let modbus = serde_json::to_value(&parse(&serde_json::json!({"format": 1, "buses": [{"protocol": "modbus", "devices": [wago("R1", 1000)]}]}).to_string()).unwrap().buses[0]).unwrap();
        assert!(modbus["devices"][0].get("modules").is_none());
    }

    #[test]
    fn a_modbus_field_device_with_points_is_run_by_this_runtime() {
        let points = serde_json::json!([
            {"name": "Supply", "direction": "input", "type": "REAL", "byte": 0, "scale": 0.1,
             "modbus": {"function": "input", "address": 5, "format": "int16"}},
            {"name": "Setpoint", "direction": "output", "type": "REAL", "byte": 0,
             "modbus": {"function": "holding", "address": 40, "format": "float32"}}]);
        let text = serde_json::json!({"format": 1, "buses": [{"protocol": "modbus", "devices": [
            wago("R1", 1000),
            {"name": "HP", "vendor": "nibe", "article": "S1255", "address": "10.0.0.5:502", "unit": 3,
             "input_offset": 2000, "output_offset": 2000, "communication": {"max_registers": 60},
             "points": points}]}]}).to_string();
        let sources = sources(&parse(&text).unwrap()).unwrap();
        let pump = &sources[1];
        assert_eq!((pump.kind.as_str(), pump.unit, pump.input_offset, pump.cycle_ms), ("modbus_points", 3, 2000, 100));
        let setup = crate::modbus_points::Setup::parse(pump.bus.as_ref().unwrap()).unwrap();
        assert_eq!((setup.points.len(), setup.communication.max_registers), (2, 60));
        assert_eq!(pump.bus.as_ref().unwrap()["name"], "HP");
        crate::remote_io::validate(&sources).unwrap();
        // A point the runtime cannot run names the device.
        let mut bad: serde_json::Value = serde_json::from_str(&text).unwrap();
        bad["buses"][0]["devices"][1]["points"][1]["modbus"]["function"] = "input".into();
        let error = sources_of(&bad.to_string());
        assert!(error.contains("HP (nibe S1255)") && error.contains("cannot be written"), "{error}");
    }

    #[test]
    fn field_devices_on_a_serial_line_are_run_by_this_runtime() {
        let points = serde_json::json!([
            {"name": "Supply", "direction": "input", "type": "INT", "byte": 0,
             "modbus": {"function": "input", "address": 0}}]);
        let device = |name: &str, unit: u8, at: u32| {
            serde_json::json!({"name": name, "vendor": "generic", "article": "modbus-rtu", "address": "/dev/ttyO0",
                "unit": unit, "input_offset": at, "output_offset": at, "line": {"baud": 9600, "parity": "none"},
                "points": points})
        };
        let text = serde_json::json!({"format": 1, "buses": [{"protocol": "modbus-rtu", "devices": [
            device("M1", 1, 3000), device("M2", 2, 3008)]}]})
        .to_string();
        let sources = sources(&parse(&text).unwrap()).unwrap();
        assert_eq!(sources.len(), 2);
        assert_eq!((sources[1].kind.as_str(), sources[1].address.as_str(), sources[1].unit), ("modbus_points_rtu", "/dev/ttyO0", 2));
        assert_eq!(sources[0].bus.as_ref().unwrap()["line"]["baud"], 9600);
        // Bad line settings, and a device without points, name the device.
        let mut bad: serde_json::Value = serde_json::from_str(&text).unwrap();
        bad["buses"][0]["devices"][0]["line"]["stop_bits"] = 3.into();
        assert!(sources_of(&bad.to_string()).contains("M1"));
        bad["buses"][0]["devices"][0]["line"]["stop_bits"] = 1.into();
        bad["buses"][0]["devices"][1]["points"] = serde_json::json!([]);
        assert!(sources_of(&bad.to_string()).contains("M2"));
        // The port of a PLC services RTU line cannot also be a field device's.
        let mut both = sources.clone();
        both[0].kind = "modbus_rtu".into();
        both[0].bus = Some(serde_json::json!({"slaves": [{"unit": 1, "read": [{"function": 4, "start": 0, "count": 1}]}]}));
        assert!(crate::remote_io::validate(&both).unwrap_err().contains("serial port"));
    }

    #[test]
    fn a_package_carries_fieldbus_json_or_io_json() {
        use crate::bundle::{check_extras, BUS_LAYOUT, FIELDBUS, IO_SOURCES};
        assert!(check_extras([FIELDBUS]).is_ok());
        assert!(check_extras([BUS_LAYOUT, FIELDBUS]).is_ok());
        assert!(check_extras([IO_SOURCES, FIELDBUS]).unwrap_err().contains("not both"));
    }

    fn sources_of(text: &str) -> String {
        sources(&parse(text).unwrap()).unwrap_err()
    }
}
