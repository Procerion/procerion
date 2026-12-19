//! KNX addresses. A group address is 16 bits, written with three levels `main/middle/sub`
//! (5/3/8 bits) or two levels `main/sub` (5/11 bits). An individual address is
//! `area.line.device` (4/4/8 bits).
use std::fmt;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GroupAddress(pub u16);

impl GroupAddress {
    pub fn three_level(main: u8, middle: u8, sub: u8) -> Option<Self> {
        (main <= 31 && middle <= 7)
            .then(|| Self(u16::from(main) << 11 | u16::from(middle) << 8 | u16::from(sub)))
    }

    pub fn two_level(main: u8, sub: u16) -> Option<Self> {
        (main <= 31 && sub <= 2047).then(|| Self(u16::from(main) << 11 | sub))
    }

    pub fn main(self) -> u8 {
        (self.0 >> 11) as u8
    }

    pub fn middle(self) -> u8 {
        ((self.0 >> 8) & 7) as u8
    }

    pub fn sub(self) -> u8 {
        self.0 as u8
    }
}

/// Three levels, as ETS shows them by default.
impl fmt::Display for GroupAddress {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}/{}/{}", self.main(), self.middle(), self.sub())
    }
}

impl FromStr for GroupAddress {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let bad = || format!("invalid group address {text:?} (expected main/middle/sub)");
        let parts: Vec<&str> = text.trim().split('/').collect();
        let numbers: Vec<u16> = parts
            .iter()
            .map(|p| p.trim().parse::<u16>().map_err(|_| bad()))
            .collect::<Result<_, _>>()?;
        match numbers[..] {
            [main, middle, sub] if main <= 31 && middle <= 7 && sub <= 255 => {
                Ok(Self::three_level(main as u8, middle as u8, sub as u8).unwrap())
            }
            [main, sub] if main <= 31 && sub <= 2047 => {
                Ok(Self::two_level(main as u8, sub).unwrap())
            }
            _ => Err(bad()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct IndividualAddress(pub u16);

impl IndividualAddress {
    pub fn new(area: u8, line: u8, device: u8) -> Option<Self> {
        (area <= 15 && line <= 15)
            .then(|| Self(u16::from(area) << 12 | u16::from(line) << 8 | u16::from(device)))
    }
}

impl fmt::Display for IndividualAddress {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "{}.{}.{}",
            self.0 >> 12,
            (self.0 >> 8) & 15,
            self.0 & 255
        )
    }
}

impl FromStr for IndividualAddress {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let bad = || format!("invalid individual address {text:?} (expected area.line.device)");
        let numbers: Vec<u16> = text
            .trim()
            .split('.')
            .map(|p| p.trim().parse::<u16>().map_err(|_| bad()))
            .collect::<Result<_, _>>()?;
        match numbers[..] {
            [area, line, device] if area <= 15 && line <= 15 && device <= 255 => {
                Ok(Self::new(area as u8, line as u8, device as u8).unwrap())
            }
            _ => Err(bad()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_addresses_parse_and_print_in_three_levels() {
        let ga: GroupAddress = "1/2/3".parse().unwrap();
        assert_eq!(ga.0, 0x0A03);
        assert_eq!(ga.to_string(), "1/2/3");
        assert_eq!("31/7/255".parse::<GroupAddress>().unwrap().0, 0xFFFF);
        // Two levels: main/sub with an 11-bit sub group.
        assert_eq!("1/515".parse::<GroupAddress>().unwrap(), ga);
        for bad in ["32/0/0", "0/8/0", "0/0/256", "1/2048", "1", "a/b/c", ""] {
            assert!(bad.parse::<GroupAddress>().is_err(), "{bad}");
        }
    }

    #[test]
    fn individual_addresses_parse_and_print() {
        let ia: IndividualAddress = "1.1.10".parse().unwrap();
        assert_eq!(ia.0, 0x110A);
        assert_eq!(ia.to_string(), "1.1.10");
        assert!("16.0.0".parse::<IndividualAddress>().is_err());
        assert!("1.1".parse::<IndividualAddress>().is_err());
    }
}
