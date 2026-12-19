//! Field devices with points (F1, Studio 0.999.228): a heat pump, an air handling unit or an
//! energy meter whose registers the device catalog lists as `[[point]]`. Studio lays the points
//! out in the device's address area (each on a multiple of its size, BOOLs as bits), shows them
//! as rows of the device view with their addresses, and sends them with their places to the
//! runtime in `fieldbus.json`, which reads and writes them (runtime v0.52.0).
//!
//! An `inout` point (a set point the device also reports) becomes an input and an output of the
//! same name: the program reads what the device holds and writes what it wants.
use crate::device_catalog::{Channel, Direction as Way};
use crate::device_view::{Item, MapType};
use crate::io_addresses::Direction;

/// A point with its place in the device's part of the image.
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    pub name: String,
    pub direction: Direction,
    /// The IEC type the program sees.
    pub kind: String,
    /// Byte from the device's input or output offset, and the bit of a BOOL.
    pub byte: u32,
    pub bit: u8,
    pub unit: Option<String>,
    pub scale: Option<f64>,
    pub offset: Option<f64>,
    /// The catalog's protocol table (`[point.modbus]` or `[point.bacnet]`), passed on unread
    /// under its name.
    pub protocol: (String, serde_json::Value),
}

/// The image bytes of a type the runtime can put a point in (BOOL: 0, a bit).
pub fn type_bytes(kind: &str) -> Option<u32> {
    Some(match kind {
        "BOOL" => 0,
        "SINT" | "USINT" | "BYTE" => 1,
        "INT" | "UINT" | "WORD" => 2,
        "DINT" | "UDINT" | "DWORD" | "REAL" => 4,
        "LINT" | "ULINT" | "LWORD" | "LREAL" => 8,
        _ => return None,
    })
}

/// The row type a point is declared as.
pub fn map_type(kind: &str) -> Option<MapType> {
    Some(match kind {
        "BOOL" => MapType::Bool,
        "SINT" => MapType::Sint,
        "USINT" => MapType::Usint,
        "BYTE" => MapType::Byte,
        "INT" => MapType::Int,
        "UINT" => MapType::Uint,
        "WORD" => MapType::Word,
        "DINT" => MapType::Dint,
        "UDINT" => MapType::Udint,
        "DWORD" => MapType::Dword,
        "LINT" => MapType::Lint,
        "ULINT" => MapType::Ulint,
        "LWORD" => MapType::Lword,
        "REAL" => MapType::Real,
        "LREAL" => MapType::Lreal,
        _ => return None,
    })
}

/// The catalog's points of a coupler that is a field device; None for a coupler with modules.
pub fn points(coupler: &crate::io_topology::Coupler) -> Option<Vec<Channel>> {
    // A BACnet/IP device's own object list (F4), also before it is imported.
    if !coupler.objects.is_empty() || coupler.definition == crate::io_topology::GENERIC_BACNET {
        return Some(
            coupler
                .objects
                .iter()
                .map(crate::bacnet_list::channel)
                .collect(),
        );
    }
    // An own register list (imported from CSV) before the catalog's points; a generic Modbus
    // device is a field device also before its list is imported.
    if !coupler.points.is_empty() || coupler.is_generic_modbus() {
        return Some(
            coupler
                .points
                .iter()
                .map(crate::field_list::channel)
                .collect(),
        );
    }
    let (vendor, article) = coupler.description()?;
    #[cfg(test)]
    if let Some(points) = TEST_POINTS.with(|p| {
        p.borrow()
            .get(&(vendor.to_owned(), article.to_owned()))
            .cloned()
    }) {
        return Some(points);
    }
    let catalog = crate::device_catalog::active()?;
    let entry = catalog.device(vendor, article)?;
    let points: Vec<Channel> = entry.channels.iter().filter(|c| c.point).cloned().collect();
    (!points.is_empty()).then_some(points)
}

#[cfg(test)]
thread_local! {
    /// Points of field devices for tests on this thread (the active catalog is shared).
    static TEST_POINTS: std::cell::RefCell<std::collections::BTreeMap<(String, String), Vec<Channel>>> =
        Default::default();
}

/// Gives the device `vendor`/`article` these points in tests on this thread.
#[cfg(test)]
pub(crate) fn set_for_test(vendor: &str, article: &str, points: Vec<Channel>) {
    TEST_POINTS.with(|p| {
        p.borrow_mut()
            .insert((vendor.into(), article.into()), points)
    });
}

/// Whether a catalog entry is a field device Studio can add: points, reached over Modbus TCP,
/// on a serial line (Modbus RTU) or over BACnet/IP.
pub fn is_field_device(entry: &crate::device_catalog::Entry) -> bool {
    entry.channels.iter().any(|c| c.point)
        && entry
            .ports
            .iter()
            .any(|p| matches!(p.bus.as_str(), "modbus-tcp" | "modbus-rtu" | "bacnet-ip"))
}

/// Lays the points out: inputs and outputs each from byte 0 in the catalog's order, every
/// value on a multiple of its size, BOOLs as bits of a byte of their own. Points of types the
/// runtime cannot hold (STRING, ARRAY OF BYTE, TIME) are left out; the error says which.
pub fn layout(points: &[Channel]) -> (Vec<Laid>, Vec<String>) {
    let mut laid = Vec::new();
    let mut skipped = Vec::new();
    // Per direction: the next free byte, and the byte and next bit of the BOOLs.
    let mut next = [0u32; 2];
    let mut bools: [Option<(u32, u8)>; 2] = [None; 2];
    for point in points {
        let Some(size) = type_bytes(&point.kind) else {
            skipped.push(format!("{} ({})", point.name, point.kind));
            continue;
        };
        let directions: &[Direction] = match point.direction {
            Way::Input => &[Direction::Input],
            Way::Output => &[Direction::Output],
            Way::InOut => &[Direction::Input, Direction::Output],
        };
        for &direction in directions {
            let n = usize::from(direction == Direction::Output);
            let (byte, bit) = if size == 0 {
                match bools[n] {
                    Some((byte, bit)) if bit < 8 => {
                        bools[n] = Some((byte, bit + 1));
                        (byte, bit)
                    }
                    _ => {
                        let byte = next[n];
                        next[n] += 1;
                        bools[n] = Some((byte, 1));
                        (byte, 0)
                    }
                }
            } else {
                let byte = next[n].div_ceil(size) * size;
                next[n] = byte + size;
                (byte, 0)
            };
            laid.push(Laid {
                name: point.name.clone(),
                direction,
                kind: point.kind.clone(),
                byte,
                bit,
                unit: point.unit.clone(),
                scale: point.scale,
                offset: point.offset,
                protocol: ["modbus", "bacnet"]
                    .into_iter()
                    .find_map(|name| {
                        point
                            .protocol
                            .get(name)
                            .map(|table| (name.to_owned(), table.clone()))
                    })
                    .unwrap_or_else(|| ("modbus".to_owned(), serde_json::Value::Null)),
            });
        }
    }
    (laid, skipped)
}

/// The address of a laid point in an area starting at `offset` (a multiple of 8).
pub fn address(point: &Laid, offset: u32) -> String {
    let area = if point.direction == Direction::Input {
        'I'
    } else {
        'Q'
    };
    let at = offset + point.byte;
    match type_bytes(&point.kind).unwrap_or(0) {
        0 => format!("%{area}X{at}.{}", point.bit),
        1 => format!("%{area}B{at}"),
        2 => format!("%{area}W{}", at / 2),
        4 => format!("%{area}D{}", at / 4),
        _ => format!("%{area}L{}", at / 8),
    }
}

/// The device view's rows: one per point, with its address and type.
pub fn items(laid: &[Laid], model: &str, input_offset: u32, output_offset: u32) -> Vec<Item> {
    laid.iter()
        .map(|point| {
            let offset = if point.direction == Direction::Input {
                input_offset
            } else {
                output_offset
            };
            Item {
                slot: 0,
                model: model.to_owned(),
                channel: point.name.clone(),
                direction: point.direction,
                // Without an address area the runtime cannot read the device.
                address: (offset != 0).then(|| address(point, offset)),
                types: map_type(&point.kind).into_iter().collect(),
                bytes: type_bytes(&point.kind).unwrap_or(0).max(1) as usize,
                note: None,
            }
        })
        .collect()
}

/// The points for the runtime (`fieldbus.json`, runtime v0.52.0 `modbus_points::Point`,
/// v0.55.0 `bacnet::Point`).
pub fn driver(laid: &[Laid]) -> Vec<serde_json::Value> {
    laid.iter()
        .map(|point| {
            let mut value = serde_json::json!({
                "name": point.name,
                "direction": if point.direction == Direction::Input { "input" } else { "output" },
                "type": point.kind,
                "byte": point.byte,
            });
            value[point.protocol.0.as_str()] = point.protocol.1.clone();
            if point.bit != 0 {
                value["bit"] = point.bit.into();
            }
            if let Some(scale) = point.scale {
                value["scale"] = scale.into();
            }
            if let Some(offset) = point.offset {
                value["offset"] = offset.into();
            }
            value
        })
        .collect()
}

/// Bytes the laid points take in the input and output area.
pub fn sizes(laid: &[Laid]) -> (u32, u32) {
    let mut sizes = (0, 0);
    for point in laid {
        let end = point.byte + type_bytes(&point.kind).unwrap_or(0).max(1);
        let size = if point.direction == Direction::Input {
            &mut sizes.0
        } else {
            &mut sizes.1
        };
        *size = (*size).max(end);
    }
    sizes
}

/// Whether a `fieldbus.json` text has a device with points (it needs runtime v0.52.0).
pub fn has_points(fieldbus: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(fieldbus).is_ok_and(|value| {
        value["buses"].as_array().is_some_and(|buses| {
            buses.iter().any(|bus| {
                bus["devices"].as_array().is_some_and(|devices| {
                    devices.iter().any(|d| {
                        d.get("points")
                            .is_some_and(|p| p.as_array().is_some_and(|p| !p.is_empty()))
                    })
                })
            })
        })
    })
}

/// Whether a `fieldbus.json` text has a BACnet/IP device (runtime v0.55.0).
pub fn has_bacnet(fieldbus: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(fieldbus).is_ok_and(|value| {
        value["buses"]
            .as_array()
            .is_some_and(|buses| buses.iter().any(|bus| bus["protocol"] == "bacnet"))
    })
}

/// Whether a `fieldbus.json` text has a BACnet/IP device with change of value subscriptions
/// (runtime v0.56.0).
pub fn has_bacnet_cov(fieldbus: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(fieldbus).is_ok_and(|value| {
        value["buses"].as_array().is_some_and(|buses| {
            buses
                .iter()
                .filter(|bus| bus["protocol"] == "bacnet")
                .any(|bus| {
                    bus["devices"].as_array().is_some_and(|devices| {
                        devices
                            .iter()
                            .any(|device| device["communication"]["cov"] == true)
                    })
                })
        })
    })
}

/// Whether a `fieldbus.json` text has a serial line (Modbus RTU field devices, runtime v0.53.0).
pub fn has_serial_line(fieldbus: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(fieldbus).is_ok_and(|value| {
        value["buses"]
            .as_array()
            .is_some_and(|buses| buses.iter().any(|bus| bus["protocol"] == "modbus-rtu"))
    })
}

/// Whether a fieldbus.json has a coupler whose description needs runtime v0.54.0: two image
/// size registers, a timer watchdog or an identifier list (Weidmüller UR20).
pub fn has_identified_coupler(fieldbus: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(fieldbus).is_ok_and(|value| {
        value["buses"].as_array().is_some_and(|buses| {
            buses
                .iter()
                .flat_map(|bus| bus["devices"].as_array().into_iter().flatten())
                .any(|device| {
                    let c = &device["communication"];
                    c["image_sizes"].get("out_bits").is_some()
                        || c["watchdog"]["kind"] == "timer"
                        || c["module_list"]["kind"] == "identifiers"
                })
        })
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::BTreeMap;

    pub(crate) fn point(
        name: &str,
        direction: Way,
        kind: &str,
        function: &str,
        address: u16,
    ) -> Channel {
        Channel {
            name: name.into(),
            count: 1,
            direction,
            kind: kind.into(),
            unit: None,
            scale: None,
            offset: None,
            point: true,
            description: BTreeMap::new(),
            protocol: BTreeMap::from([(
                "modbus".to_string(),
                serde_json::json!({"function": function, "address": address}),
            )]),
        }
    }

    #[test]
    fn points_are_laid_out_on_multiples_of_their_size_and_bools_share_bytes() {
        let mut supply = point("Supply", Way::Input, "REAL", "input", 5);
        supply.scale = Some(0.1);
        supply.unit = Some("°C".into());
        let points = [
            point("Alarm", Way::Input, "BOOL", "discrete", 1),
            supply,
            point("Mode", Way::Input, "INT", "holding", 3),
            point("Warning", Way::Input, "BOOL", "discrete", 2),
            point("Energy", Way::Input, "LREAL", "input", 20),
            point("Setpoint", Way::InOut, "REAL", "holding", 40),
            point("Name", Way::Input, "STRING", "holding", 100),
            point("Run", Way::Output, "BOOL", "coil", 1),
        ];
        let (laid, skipped) = layout(&points);
        assert_eq!(skipped, ["Name (STRING)"]);
        let at: Vec<(&str, Direction, u32, u8)> = laid
            .iter()
            .map(|p| (p.name.as_str(), p.direction, p.byte, p.bit))
            .collect();
        assert_eq!(
            at,
            [
                ("Alarm", Direction::Input, 0, 0),
                ("Supply", Direction::Input, 4, 0),
                ("Mode", Direction::Input, 8, 0),
                ("Warning", Direction::Input, 0, 1),
                ("Energy", Direction::Input, 16, 0),
                ("Setpoint", Direction::Input, 24, 0),
                ("Setpoint", Direction::Output, 0, 0),
                ("Run", Direction::Output, 4, 0),
            ]
        );
        assert_eq!(sizes(&laid), (28, 5));
        // Addresses in an area from byte 2000.
        let items = items(&laid, "S1255", 2000, 2000);
        let address = |name: &str, d: Direction| {
            items
                .iter()
                .find(|i| i.channel == name && i.direction == d)
                .unwrap()
                .address
                .clone()
                .unwrap()
        };
        assert_eq!(address("Alarm", Direction::Input), "%IX2000.0");
        assert_eq!(address("Warning", Direction::Input), "%IX2000.1");
        assert_eq!(address("Supply", Direction::Input), "%ID501");
        assert_eq!(address("Mode", Direction::Input), "%IW1004");
        assert_eq!(address("Energy", Direction::Input), "%IL252");
        assert_eq!(address("Setpoint", Direction::Output), "%QD500");
        assert_eq!(address("Run", Direction::Output), "%QX2004.0");
        assert_eq!(items[1].types, [MapType::Real]);
        // For the runtime: the place, scale and the catalog's modbus table.
        let points = driver(&laid);
        assert_eq!(points[1]["byte"], 4);
        assert_eq!(points[1]["scale"], 0.1);
        assert_eq!(points[1]["modbus"]["address"], 5);
        assert_eq!(points[3]["bit"], 1);
        assert!(points[0].get("bit").is_none());
        assert_eq!(points[6]["direction"], "output");
    }

    #[test]
    fn a_fieldbus_text_tells_whether_it_has_points() {
        assert!(has_points(
            r#"{"format":1,"buses":[{"protocol":"modbus","devices":[{"points":[{"name":"A"}]}]}]}"#
        ));
        assert!(!has_points(
            r#"{"format":1,"buses":[{"protocol":"modbus","devices":[{"name":"R1"}]}]}"#
        ));
        assert!(!has_points("not json"));
    }
}
