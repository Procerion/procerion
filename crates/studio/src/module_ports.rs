//! I/O modules a function block can take as its port, as CODESYS takes `_750_643_08`: a
//! module with its own byte area (MP-Bus, serial, DALI) on the local K-bus (`S8`) or on a
//! coupler (`R1_S3`). Studio knows their addresses from the device view, so an FBD block
//! names the module and the build declares the located byte arrays itself.
use crate::device_view::{self, LocalRack, Station};
pub use procerion_codegen::module_ports::{active, find, set_active, Port};

/// The byte-area modules of one station.
fn station_ports(
    station: Station,
    packing: Option<&serde_json::Value>,
    modules: &[crate::io_topology::Module],
    overrides: &crate::io_addresses::Overrides,
    offsets: (u32, u32),
    main: &std::collections::HashMap<String, (String, String)>,
) -> Vec<Port> {
    let (_, items) =
        device_view::items_at_packed(packing, modules, overrides, offsets.0, offsets.1);
    let mut ports = Vec::new();
    for input in items.iter().filter(|item| item.slot != 0 && item.channel == "In") {
        let Some(output) = items
            .iter()
            .find(|item| item.slot == input.slot && item.channel == "Out")
        else {
            continue;
        };
        let (Some(input_address), Some(output_address)) = (&input.address, &output.address)
        else {
            continue;
        };
        if input.bytes == 0 || output.bytes == 0 {
            continue;
        }
        let mapped = [input_address, output_address]
            .iter()
            .find_map(|address| main.get(&address.to_ascii_uppercase()))
            .map(|(name, _)| name.clone());
        ports.push(Port {
            name: format!("{}S{}", device_view::prefix(station), input.slot),
            model: input.model.clone(),
            input: input_address.clone(),
            output: output_address.clone(),
            input_bytes: input.bytes,
            output_bytes: output.bytes,
            mapped,
        });
    }
    ports
}

/// The ports of a device: its local K-bus, then each coupler.
pub fn device_ports(
    local: Option<&LocalRack>,
    couplers: &[crate::io_topology::Coupler],
    coupler_overrides: impl Fn(u64) -> crate::io_addresses::Overrides,
    main: &str,
) -> Vec<Port> {
    let declared = device_view::declared_addresses(main);
    let mut ports = Vec::new();
    if let Some(rack) = local {
        ports.extend(station_ports(
            Station::Local,
            None,
            &rack.modules,
            &rack.overrides(),
            (0, 0),
            &declared,
        ));
    }
    for coupler in couplers {
        ports.extend(station_ports(
            Station::Coupler(coupler.id),
            device_view::packing(Some(coupler)).as_deref(),
            &coupler.modules,
            &coupler_overrides(coupler.id),
            (coupler.input_offset, coupler.output_offset),
            &declared,
        ));
    }
    ports
}

/// Whether a module suits a function block: the device catalog names the block for the
/// module (750-643 → FB_MPBUS); any byte module of the right size is allowed as well.
pub fn suits(port: &Port, fb: &str, bytes: (usize, usize)) -> bool {
    (port.input_bytes, port.output_bytes) == bytes
        || device_view::block(&port.model).is_some_and(|block| block.fb.eq_ignore_ascii_case(fb))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_and_coupler_modules_with_byte_areas_become_ports() {
        let rack = LocalRack {
            head: "750-8212".into(),
            modules: vec![
                device_view::module(1, "750-400"),
                device_view::module(2, "750-643"),
            ],
            sizes: Vec::new(),
        };
        let mut coupler: crate::io_topology::Coupler = toml::from_str(
            "id = 1\nname = \"Coupler\"\ndefinition = \"org.procerion.wago-750-362\"\nversion = \"1\"\nprotocol = \"modbus-tcp\"\nbus = \"wago-kbus\"\nendpoint = \"192.168.1.10:502\"\nunit = 1\n",
        )
        .unwrap();
        coupler.input_offset = 1000;
        coupler.output_offset = 1000;
        coupler.modules = vec![device_view::module(1, "750-652")];
        let main = "PROGRAM Main\nVAR\n    Mp AT %IB0 : ARRAY[0..7] OF BYTE;\nEND_VAR\nEND_PROGRAM\n";
        let ports = device_ports(Some(&rack), &[coupler], |_| Default::default(), main);
        let names: Vec<_> = ports.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["S2", "R1_S1"]);
        assert_eq!((ports[0].input_bytes, ports[0].output_bytes), (8, 8));
        assert_eq!(ports[0].mapped.as_deref(), Some("Mp"));
        assert_eq!(ports[1].input, "%IB1000");
        assert_eq!(ports[1].input_bytes, 24);
        assert!(find(&ports, "s2").is_some());
        assert!(suits(&ports[0], "FB_MPBUS", (1, 1)));
        assert!(suits(&ports[1], "FB_Other", (24, 24)));
        assert!(!suits(&ports[1], "FB_MPBUS", (8, 8)));
    }
}
