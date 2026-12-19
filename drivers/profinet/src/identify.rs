//! What a device holds, read without an AR (implicit Read Record): its I&M0 and its real
//! modules, named from the catalog's `[communication.profinet]`. `bus.scan` with the name of
//! station in `address` answers with this, so Studio can compare a coupler's modules with the
//! project ("Read through the runtime").
use crate::ar::{self, Rpc};
use crate::cm;
use crate::rpc::Uuid;
use plc_runtime_client::bus::ScannedDevice;
use plc_runtime_client::IoModule;
use serde_json::Value;
use std::collections::BTreeMap;
use std::net::SocketAddr;

/// One module in a slot, as the device reports it.
#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    pub slot: u16,
    pub ident: u32,
    /// The catalog's module ID (`0455_0000`) and order number, when the catalog has the ident.
    pub id: Option<String>,
    pub order: Option<String>,
    /// Bytes of its submodules' data, from the catalog.
    pub input: u32,
    pub output: u32,
}

/// What was read.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub identification: Option<cm::Identification>,
    /// The device's own module in slot 0, and whether it is the catalog's access point.
    pub access_point: Option<u32>,
    pub access_point_matches: bool,
    pub modules: Vec<Module>,
}

fn number(value: &Value) -> Option<u64> {
    match value {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
            Some(hex) => u64::from_str_radix(hex, 16).ok(),
            None => s.parse().ok(),
        },
        _ => None,
    }
}

fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// The catalog module with this ident, and the data bytes of the submodules the device has in
/// it (each found by its ident; one not found counts 0).
fn named<'a>(
    communication: &'a Value,
    ident: u32,
    submodules: &[(u16, u32)],
) -> (Option<&'a Value>, u32, u32) {
    let entry = communication
        .get("module")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|m| m.get("ident").and_then(number) == Some(u64::from(ident)));
    let (mut input, mut output) = (0, 0);
    if let Some(entry) = entry {
        let offered: Vec<&Value> = entry
            .get("submodule")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .collect();
        for (subslot, sub_ident) in submodules {
            if let Some(s) = offered.iter().find(|s| {
                s.get("ident").and_then(number) == Some(u64::from(*sub_ident))
                    && s.get("subslot").and_then(number) == Some(u64::from(*subslot))
            }) {
                input += s.get("input").and_then(number).unwrap_or(0) as u32;
                output += s.get("output").and_then(number).unwrap_or(0) as u32;
            }
        }
    }
    (entry, input, output)
}

/// Reads a device's I&M0 and real identification at `address`, its object UUID from the
/// catalog's `object_index` and the device's vendor and device ID.
pub fn read(
    rpc: &mut Rpc,
    address: SocketAddr,
    vendor: u16,
    device: u16,
    communication: &Value,
) -> Result<Found, String> {
    let instance = communication
        .get("object_index")
        .and_then(number)
        .map_or(1, |n| n as u16);
    let object = Uuid::object(instance, device, vendor);
    let identification = ar::read_implicit(rpc, address, object, 0, 1, cm::INDEX_I_AND_M_0)
        .and_then(|d| cm::identification(&d))
        .ok();
    let real = cm::real_identification(&ar::read_implicit(
        rpc,
        address,
        object,
        0,
        1,
        cm::INDEX_REAL_IDENTIFICATION,
    )?)?;
    let expected = communication.get("ident").and_then(number);
    let mut found = Found {
        identification,
        access_point: None,
        access_point_matches: false,
        modules: Vec::new(),
    };
    for (_api, slot, ident, submodules) in &real {
        if *slot == 0 {
            found.access_point = Some(*ident);
            found.access_point_matches = expected == Some(u64::from(*ident));
            continue;
        }
        let (entry, input, output) = named(communication, *ident, submodules);
        found.modules.push(Module {
            slot: *slot,
            ident: *ident,
            id: entry.and_then(|e| text(e, "id")),
            order: entry.and_then(|e| text(e, "order")),
            input,
            output,
        });
    }
    found.modules.sort_by_key(|m| m.slot);
    Ok(found)
}

impl Found {
    /// The scan's answer: the device with its identity (`name_of_station`, I&M0 `order`,
    /// `serial`, `hardware`, `firmware`, `access_point` and whether it is the catalog's) and
    /// its modules: position = slot, label = the catalog's module ID (or the ident in hex when
    /// the catalog does not have it), data sizes in bits.
    pub fn scanned(
        &self,
        name: &str,
        address: SocketAddr,
        vendor: u16,
        device: u16,
    ) -> ScannedDevice {
        let mut identity: BTreeMap<String, Value> = BTreeMap::new();
        identity.insert("vendor_id".into(), vendor.into());
        identity.insert("device_id".into(), device.into());
        identity.insert("name_of_station".into(), name.into());
        if let Some(i) = &self.identification {
            identity.insert("order".into(), i.order.clone().into());
            identity.insert("serial".into(), i.serial.clone().into());
            identity.insert("hardware".into(), i.hardware.into());
            identity.insert("firmware".into(), i.software.clone().into());
        }
        if let Some(ap) = self.access_point {
            identity.insert("access_point".into(), format!("0x{ap:08x}").into());
            identity.insert(
                "access_point_matches".into(),
                self.access_point_matches.into(),
            );
        }
        let modules = self
            .modules
            .iter()
            .map(|m| IoModule {
                position: m.slot,
                label: m.id.clone().unwrap_or_else(|| format!("0x{:08x}", m.ident)),
                number: None,
                input_offset_bits: 0,
                output_offset_bits: 0,
                input_bits: (m.input * 8).min(u32::from(u16::MAX)) as u16,
                output_bits: (m.output * 8).min(u32::from(u16::MAX)) as u16,
            })
            .collect();
        ScannedDevice {
            position: 1,
            address: Some(address.ip().to_string()),
            identity,
            label: self.identification.as_ref().map(|i| i.order.clone()),
            modules,
        }
    }

    /// Plain text, one line per module (the command line's `modules` with `--catalog`).
    #[cfg(test)]
    pub fn text(&self) -> String {
        self.modules
            .iter()
            .map(|m| {
                format!(
                    "slot {}: {}",
                    m.slot,
                    m.order
                        .clone()
                        .unwrap_or_else(|| format!("0x{:08x}", m.ident))
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim_device;
    use std::net::UdpSocket;

    #[test]
    fn a_devices_modules_are_read_and_named_from_the_catalog() {
        let text = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/synthetic-gsdml.xml"
        ))
        .unwrap();
        let g = crate::gsdml::Gsdml::parse(&crate::gsdml::decode(&text)).unwrap();
        let dap = g.dap(None).unwrap();
        let communication = g.communication(dap);
        let placements = [
            crate::plan::Placement::parse("1=EX-DO8").unwrap(),
            crate::plan::Placement::parse("2=EX-AI2").unwrap(),
        ];
        let settings = crate::plan::Settings {
            station: "io-1".into(),
            controller: "procerion".into(),
            controller_mac: [0; 6],
            cycle_ms: 4,
            watchdog: 10,
        };
        let plan =
            crate::plan::plan(&g.identity(), &communication, &placements, &settings).unwrap();
        let mut modules: sim_device::Modules = plan
            .modules
            .iter()
            .map(|m| {
                (
                    m.slot,
                    m.ident,
                    m.submodules.iter().map(|s| (s.subslot, s.ident)).collect(),
                )
            })
            .collect();
        // A module the catalog does not know in slot 3.
        modules.push((3, 0x0bad_0001, vec![(1, 0x0bad_0002)]));
        let device = sim_device::start(plan.vendor_id, plan.device_id, modules).unwrap();
        let mut rpc = Rpc::new(UdpSocket::bind("127.0.0.1:0").unwrap());
        let found = read(
            &mut rpc,
            device.address,
            plan.vendor_id,
            plan.device_id,
            &communication,
        )
        .unwrap();
        assert!(found.access_point_matches);
        assert_eq!(found.modules.len(), 3);
        assert_eq!(found.modules[0].order.as_deref(), Some("EX-DO8"));
        assert_eq!((found.modules[0].input, found.modules[0].output), (0, 1));
        assert_eq!((found.modules[1].input, found.modules[1].output), (5, 0));
        assert_eq!(found.modules[2].id, None);
        assert!(found.text().contains("slot 3: 0x0bad0001"));
        let scanned = found.scanned("io-1", device.address, plan.vendor_id, plan.device_id);
        assert_eq!(scanned.identity["name_of_station"], "io-1");
        assert_eq!(scanned.identity["order"], "SIM-DEVICE");
        assert_eq!(scanned.modules[1].position, 2);
        assert_eq!(scanned.modules[1].input_bits, 40);
        assert_eq!(scanned.modules[2].label, "0x0bad0001");
        assert_eq!(
            scanned.modules[0].label,
            found.modules[0].id.clone().unwrap()
        );
    }
}
