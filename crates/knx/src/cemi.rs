//! The cEMI frame (common External Message Interface) for `L_Data`: what KNXnet/IP tunneling
//! and routing carry.
//!
//! ```text
//! message code | additional info length | additional info… |
//! control 1 | control 2 | source (2) | destination (2) | length | TPCI | APCI/data…
//! ```
//! `length` counts the bytes after the TPCI byte. A group service is the 4-bit APCI split over
//! the low two bits of the TPCI byte and the top two of the next; values of up to six bits sit
//! in the rest of that byte ("small"), longer values follow it.
use crate::address::{GroupAddress, IndividualAddress};

/// Message codes.
pub const L_DATA_REQ: u8 = 0x11;
pub const L_DATA_CON: u8 = 0x2E;
pub const L_DATA_IND: u8 = 0x29;

/// The group services (APCI) and anything else, kept raw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Apci {
    GroupValueRead,
    GroupValueResponse,
    GroupValueWrite,
    Other(u16),
}

impl Apci {
    fn code(self) -> u16 {
        match self {
            Apci::GroupValueRead => 0x000,
            Apci::GroupValueResponse => 0x040,
            Apci::GroupValueWrite => 0x080,
            Apci::Other(code) => code & 0x3C0,
        }
    }

    fn from_code(code: u16) -> Self {
        match code {
            0x000 => Apci::GroupValueRead,
            0x040 => Apci::GroupValueResponse,
            0x080 => Apci::GroupValueWrite,
            other => Apci::Other(other),
        }
    }
}

/// The value of a telegram: six bits in the APCI byte, or bytes after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Payload {
    Small(u8),
    Bytes(Vec<u8>),
}

impl Payload {
    /// The bytes a datapoint type decodes: one byte for a small value.
    pub fn bytes(&self) -> Vec<u8> {
        match self {
            Payload::Small(v) => vec![*v],
            Payload::Bytes(b) => b.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub code: u8,
    pub source: IndividualAddress,
    /// A group address when `group`, otherwise an individual address.
    pub destination: u16,
    pub group: bool,
    pub apci: Apci,
    pub payload: Payload,
    /// Priority 0 system, 1 normal, 2 urgent, 3 low.
    pub priority: u8,
    pub hops: u8,
    /// `L_Data.con` only: the interface could not send the telegram.
    pub failed: bool,
}

impl Frame {
    /// A group telegram to send (`L_Data.req` for tunneling, `L_Data.ind` for routing). The
    /// source 0.0.0 lets a tunneling interface fill in its own address.
    pub fn group(code: u8, destination: GroupAddress, apci: Apci, payload: Payload) -> Self {
        Self {
            code,
            source: IndividualAddress(0),
            destination: destination.0,
            group: true,
            apci,
            payload,
            priority: 3,
            hops: 6,
            failed: false,
        }
    }

    pub fn group_address(&self) -> Option<GroupAddress> {
        self.group.then_some(GroupAddress(self.destination))
    }

    pub fn encode(&self) -> Vec<u8> {
        // Standard frame, do not repeat, broadcast, priority, no ack request.
        let control1 = 0x80 | 0x20 | 0x10 | (self.priority & 3) << 2 | self.failed as u8;
        let control2 = (self.group as u8) << 7 | (self.hops & 7) << 4;
        let apci = self.apci.code();
        let mut out = vec![self.code, 0, control1, control2];
        out.extend_from_slice(&self.source.0.to_be_bytes());
        out.extend_from_slice(&self.destination.to_be_bytes());
        let tpci = (apci >> 8) as u8 & 3;
        let second = apci as u8 & 0xC0;
        match &self.payload {
            Payload::Small(v) => {
                out.extend_from_slice(&[1, tpci, second | (v & 0x3F)]);
            }
            Payload::Bytes(bytes) => {
                out.push(1 + bytes.len() as u8);
                out.extend_from_slice(&[tpci, second]);
                out.extend_from_slice(bytes);
            }
        }
        out
    }

    pub fn decode(data: &[u8]) -> Result<Self, String> {
        let short = || format!("cEMI frame too short ({} bytes)", data.len());
        let code = *data.first().ok_or_else(short)?;
        if ![L_DATA_REQ, L_DATA_CON, L_DATA_IND].contains(&code) {
            return Err(format!("cEMI message code {code:#04x} is not L_Data"));
        }
        let info = *data.get(1).ok_or_else(short)? as usize;
        let rest = data.get(2 + info..).ok_or_else(short)?;
        if rest.len() < 8 {
            return Err(short());
        }
        let (control1, control2) = (rest[0], rest[1]);
        if control1 & 0x80 == 0 {
            return Err("extended cEMI frames are not supported".into());
        }
        let source = IndividualAddress(u16::from_be_bytes([rest[2], rest[3]]));
        let destination = u16::from_be_bytes([rest[4], rest[5]]);
        let length = rest[6] as usize;
        let tpdu = &rest[7..];
        if tpdu.len() < length + 1 || length == 0 {
            return Err(format!(
                "cEMI length {length} does not match {} TPDU bytes",
                tpdu.len()
            ));
        }
        let apci = u16::from(tpdu[0] & 3) << 8 | u16::from(tpdu[1] & 0xC0);
        let payload = if length == 1 {
            Payload::Small(tpdu[1] & 0x3F)
        } else {
            Payload::Bytes(tpdu[2..=length].to_vec())
        };
        Ok(Self {
            code,
            source,
            destination,
            group: control2 & 0x80 != 0,
            apci: Apci::from_code(apci),
            payload,
            priority: (control1 >> 2) & 3,
            hops: (control2 >> 4) & 7,
            failed: control1 & 1 != 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_telegram_encodes_like_on_the_bus() {
        let ga: GroupAddress = "1/2/3".parse().unwrap();
        let frame = Frame::group(L_DATA_REQ, ga, Apci::GroupValueWrite, Payload::Small(1));
        let bytes = frame.encode();
        assert_eq!(
            bytes,
            [0x11, 0x00, 0xBC, 0xE0, 0x00, 0x00, 0x0A, 0x03, 0x01, 0x00, 0x81]
        );
        assert_eq!(Frame::decode(&bytes).unwrap(), frame);
    }

    #[test]
    fn longer_values_follow_the_apci_byte() {
        let ga: GroupAddress = "0/0/10".parse().unwrap();
        let frame = Frame::group(
            L_DATA_IND,
            ga,
            Apci::GroupValueResponse,
            Payload::Bytes(vec![0x0C, 0x1A]),
        );
        let bytes = frame.encode();
        assert_eq!(&bytes[8..], &[0x03, 0x00, 0x40, 0x0C, 0x1A]);
        assert_eq!(Frame::decode(&bytes).unwrap(), frame);
    }

    #[test]
    fn indications_with_additional_info_and_a_source_decode() {
        // L_Data.ind from 1.1.5 with 2 bytes of additional info, read of 0/1/2.
        let bytes = [
            0x29, 0x02, 0xAA, 0xBB, 0xB4, 0xE0, 0x11, 0x05, 0x01, 0x02, 0x01, 0x00, 0x00,
        ];
        let frame = Frame::decode(&bytes).unwrap();
        assert_eq!(frame.source.to_string(), "1.1.5");
        assert_eq!(frame.group_address().unwrap().to_string(), "0/1/2");
        assert_eq!(frame.apci, Apci::GroupValueRead);
        assert_eq!(frame.priority, 1);
        assert!(Frame::decode(&bytes[..10]).is_err());
        assert!(Frame::decode(&[0x2B, 0]).is_err());
    }
}
