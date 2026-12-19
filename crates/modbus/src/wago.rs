//! Explicit read-only identification of WAGO 750-362 couplers.
use crate::{Function, Request, Values};
use std::{
    io,
    net::SocketAddr,
    time::{Duration, Instant},
};
#[derive(Debug)]
pub struct Discovery {
    pub firmware: [u16; 3],
    pub sizes: [u16; 4],
    pub errors: [u16; 2],
    pub modules: Vec<u16>,
}
/// Reported digital input positions, not physical terminal identities.
/// Return no slot interpretation if descriptors or total width are inconsistent.
impl Discovery {
    pub fn digital_input_positions(&self) -> Option<Vec<(usize, u16)>> {
        self.digital_positions(true)
    }
    pub fn digital_output_positions(&self) -> Option<Vec<(usize, u16)>> {
        self.digital_positions(false)
    }
    fn digital_positions(&self, input: bool) -> Option<Vec<(usize, u16)>> {
        let mut positions = Vec::new();
        for (index, raw) in self.modules.iter().copied().enumerate() {
            if raw & 0x8000 == 0 {
                continue;
            }
            let width = (raw >> 8) & 127;
            if raw & 0xfc != 0 || width == 0 || raw & 3 == 0 {
                return None;
            }
            if raw & if input { 1 } else { 2 } != 0 {
                positions.extend((1..=width).map(|bit| (index + 1, bit)));
            }
        }
        (positions.len() == usize::from(self.sizes[if input { 3 } else { 2 }])
            && positions.len() <= 512)
            .then_some(positions)
    }
}
pub fn module_label(raw: u16) -> String {
    if raw & 0x8000 == 0 {
        return format!("Word-based module 750-{raw:03}");
    }
    let width = (raw >> 8) & 127;
    if raw & 0xfc != 0 || width == 0 || raw & 3 == 0 {
        return format!("Unknown descriptor 0x{raw:04X}");
    }
    format!(
        "Digital: {} input / {} output bits; article unknown",
        if raw & 1 != 0 { width } else { 0 },
        if raw & 2 != 0 { width } else { 0 }
    )
}
pub fn discover(endpoint: SocketAddr, unit: u8) -> io::Result<Discovery> {
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut transaction = 0;
    inspect(|address, count| {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::TimedOut, "Discovery deadline exceeded")
            })?;
        transaction += 1;
        match crate::read_once(
            endpoint,
            Request {
                transaction,
                unit,
                function: Function::HoldingRegisters,
                address,
                count,
            },
            (remaining / 3).min(Duration::from_secs(1)),
        )? {
            Values::Registers(words) => Ok(words),
            _ => Err(io::Error::other("Expected registers")),
        }
    })
}
fn inspect(mut read: impl FnMut(u16, u16) -> io::Result<Vec<u16>>) -> io::Result<Discovery> {
    let mut words = |address, count| {
        let values = read(address, count)?;
        if values.len() != usize::from(count) {
            return Err(io::Error::other("Incomplete discovery response"));
        }
        Ok(values)
    };
    for (address, expected) in [(0x2002, 0x1234), (0x2011, 750), (0x2012, 362)] {
        if words(address, 1)?[0] != expected {
            return Err(io::Error::other("Target is not a recognized WAGO 750-362"));
        }
    }
    let firmware = [
        words(0x2013, 1)?[0],
        words(0x2014, 1)?[0],
        words(0x2010, 1)?[0],
    ];
    let sizes = [
        words(0x1022, 1)?[0],
        words(0x1023, 1)?[0],
        words(0x1024, 1)?[0],
        words(0x1025, 1)?[0],
    ];
    let errors = [words(0x1020, 1)?[0], words(0x1021, 1)?[0]];
    let mut modules = Vec::new();
    for page in 0..4 {
        let mut block = words(0x2030 + page, if page == 0 { 65 } else { 64 })?;
        if page == 0 && block.remove(0) != 362 {
            return Err(io::Error::other("Rack identity mismatch"));
        }
        for raw in block {
            if raw == 0 {
                return Ok(Discovery {
                    firmware,
                    sizes,
                    errors,
                    modules,
                });
            }
            if modules.len() == 250 {
                return Err(io::Error::other("Rack exceeds 250 supported slots"));
            }
            modules.push(raw);
        }
    }
    Ok(Discovery {
        firmware,
        sizes,
        errors,
        modules,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_wrong_identity_early() {
        let mut calls = 0;
        assert!(inspect(|_, _| {
            calls += 1;
            Ok(vec![0])
        })
        .is_err());
        assert_eq!(calls, 1);
    }
    #[test]
    fn distinguishes_shape_from_article() {
        assert!(module_label(0x8203).contains("2 input / 2 output"));
        assert!(module_label(466).contains("750-466"));
        assert!(module_label(0x8004).contains("Unknown"));
    }
    #[test]
    fn separate_windows_and_terminated_rack() {
        let result = inspect(|address, count| {
            let mut values = vec![0; count as usize];
            values[0] = match address {
                0x2002 => 0x1234,
                0x2011 => 750,
                0x2012 | 0x2030 => 362,
                _ => 0,
            };
            if address == 0x2030 {
                assert_eq!(count, 65);
                values[1] = 0x8201;
                values[2] = 466;
            } else {
                assert_eq!(count, 1);
                assert!(address < 0x2030);
            }
            Ok(values)
        })
        .unwrap();
        assert_eq!(result.modules, vec![0x8201, 466]);
    }
    #[test]
    fn rejects_incomplete_and_propagates_transport_errors() {
        assert!(inspect(|_, _| Ok(vec![])).is_err());
        let error =
            inspect(|_, _| Err(io::Error::new(io::ErrorKind::TimedOut, "fixture"))).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }
    #[test]
    fn continues_full_rack_window_without_reinterpreting_coupler() {
        let mut pages = Vec::new();
        let scan = inspect(|address, count| {
            let mut values = vec![0; count as usize];
            match address {
                0x2002 => values[0] = 0x1234,
                0x2011 => values[0] = 750,
                0x2012 => values[0] = 362,
                0x2030 => {
                    pages.push(address);
                    values.fill(466);
                    values[0] = 362;
                }
                0x2031 => {
                    pages.push(address);
                    assert_eq!(count, 64);
                    values[0] = 0x8201;
                }
                _ => {}
            }
            Ok(values)
        })
        .unwrap();
        assert_eq!(pages, vec![0x2030, 0x2031]);
        assert_eq!(scan.modules.len(), 65);
        assert_eq!(scan.modules[64], 0x8201);
    }
    #[test]
    fn digital_positions_follow_input_width_not_output_width_or_analog_order() {
        let mut scan = Discovery {
            firmware: [1, 6, 11],
            sizes: [0, 96, 12, 12],
            errors: [0, 0],
            modules: vec![
                0x8201, 0x8201, 0x8203, 0x8203, 0x8203, 0x8203, 0x8402, 466, 466, 466,
            ],
        };
        let positions = scan.digital_input_positions().unwrap();
        assert_eq!(positions.len(), 12);
        assert_eq!(&positions[..5], &[(1, 1), (1, 2), (2, 1), (2, 2), (3, 1)]);
        assert_eq!(positions[11], (6, 2));
        scan.sizes[3] = 4;
        assert!(scan.digital_input_positions().is_none());
        scan.sizes[3] = 12;
        scan.modules[0] = 0x8205;
        assert!(scan.digital_input_positions().is_none());
    }
    #[test]
    fn output_positions_match_lab_rack_without_consuming_input_or_analog_bits() {
        let mut scan = Discovery {
            firmware: [1, 6, 11],
            sizes: [0, 96, 12, 12],
            errors: [0, 0],
            modules: vec![
                0x8201, 0x8201, 0x8203, 0x8203, 0x8203, 0x8203, 0x8402, 466, 466, 466,
            ],
        };
        let positions = scan.digital_output_positions().unwrap();
        assert_eq!(positions.len(), 12);
        assert_eq!(positions[0], (3, 1));
        assert_eq!(positions[7], (6, 2));
        assert_eq!(positions[8], (7, 1));
        assert_eq!(positions[11], (7, 4));
        scan.sizes[2] = 4;
        assert!(scan.digital_output_positions().is_none());
    }
}
