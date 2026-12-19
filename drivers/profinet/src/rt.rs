//! PROFINET real-time frames of RT class 1 (docs/PROFINET.md, P5): the frame ID, the cyclic
//! data with its provider and consumer status bytes, the cycle counter, the data status and
//! the transfer status. Written from the protocol's public descriptions.
use crate::cm::{LT, MIN_DATA};

/// The VLAN tag the IO CRs announce (`IOCR_TAG`): priority 6, VLAN 0.
pub const VLAN: u16 = 0x8100;
pub const TAG: u16 = crate::cm::IOCR_TAG;

/// A provider or consumer status byte: good (data valid, from the state "run").
pub const GOOD: u8 = 0x80;
pub const BAD: u8 = 0x00;

/// Data status bits.
pub const STATE_PRIMARY: u8 = 0x01;
pub const DATA_VALID: u8 = 0x04;
pub const PROVIDER_RUN: u8 = 0x10;
/// Set while the station has no problem (the bit is "normal" when 1).
pub const STATION_NORMAL: u8 = 0x20;
/// What a running provider without problems sends.
pub const RUNNING: u8 = STATE_PRIMARY | DATA_VALID | PROVIDER_RUN | STATION_NORMAL;

/// One received frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Received {
    pub source: [u8; 6],
    pub frame_id: u16,
    pub data: Vec<u8>,
    pub cycle: u16,
    pub status: u8,
    pub transfer: u8,
}

/// A cyclic frame to `destination`: the data is padded to the 40 bytes a frame carries at least.
pub fn encode(
    destination: [u8; 6],
    source: [u8; 6],
    frame_id: u16,
    data: &[u8],
    cycle: u16,
    status: u8,
) -> Vec<u8> {
    let mut f = Vec::with_capacity(22 + data.len().max(MIN_DATA));
    f.extend_from_slice(&destination);
    f.extend_from_slice(&source);
    f.extend_from_slice(&VLAN.to_be_bytes());
    f.extend_from_slice(&TAG.to_be_bytes());
    f.extend_from_slice(&LT.to_be_bytes());
    f.extend_from_slice(&frame_id.to_be_bytes());
    f.extend_from_slice(data);
    f.resize(f.len() + MIN_DATA.saturating_sub(data.len()), 0);
    f.extend_from_slice(&cycle.to_be_bytes());
    f.push(status);
    f.push(0);
    f
}

/// A cyclic frame of `length` data bytes, with or without its VLAN tag; none for another
/// EtherType or a frame ID outside cyclic RT (DCP and alarms have their own).
pub fn decode(frame: &[u8], length: usize) -> Option<Received> {
    if frame.len() < 14 {
        return None;
    }
    let mut at = 12;
    if u16::from_be_bytes([frame[at], frame[at + 1]]) == VLAN {
        at += 4;
    }
    if frame.len() < at + 2 || u16::from_be_bytes([frame[at], frame[at + 1]]) != LT {
        return None;
    }
    at += 2;
    let frame_id = u16::from_be_bytes([*frame.get(at)?, *frame.get(at + 1)?]);
    if !cyclic(frame_id) {
        return None;
    }
    at += 2;
    let data = frame.get(at..at + length)?.to_vec();
    let tail = frame.get(at + length..at + length + 4)?;
    Some(Received {
        source: frame[6..12].try_into().expect("6 bytes"),
        frame_id,
        data,
        cycle: u16::from_be_bytes([tail[0], tail[1]]),
        status: tail[2],
        transfer: tail[3],
    })
}

/// The frame ID of a frame with a frame ID at all: none for another EtherType.
pub fn frame_id(frame: &[u8]) -> Option<u16> {
    let mut at = 12;
    if u16::from_be_bytes([*frame.get(at)?, *frame.get(at + 1)?]) == VLAN {
        at += 4;
    }
    if u16::from_be_bytes([*frame.get(at)?, *frame.get(at + 1)?]) != LT {
        return None;
    }
    Some(u16::from_be_bytes([
        *frame.get(at + 2)?,
        *frame.get(at + 3)?,
    ]))
}

/// RT class 1 and 2 frame IDs (0x8000–0xFBFF); DCP, alarms and RT class 3 lie outside.
pub fn cyclic(frame_id: u16) -> bool {
    (0x8000..0xfc00).contains(&frame_id)
}

/// What a data status says, for the log; empty when all is well.
pub fn status_text(status: u8) -> String {
    let mut problems = Vec::new();
    if status & DATA_VALID == 0 {
        problems.push("data not valid");
    }
    if status & PROVIDER_RUN == 0 {
        problems.push("provider in STOP");
    }
    if status & STATION_NORMAL == 0 {
        problems.push("station problem (look at its diagnosis)");
    }
    problems.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_goes_out_tagged_and_padded_and_comes_back() {
        let to = [0, 0x30, 0xde, 1, 2, 3];
        let from = [2, 0, 0, 0, 0, 1];
        let f = encode(to, from, 0xc001, &[1, 2, 3], 0x1234, RUNNING);
        assert_eq!(
            f.len(),
            14 + 4 + 2 + 40 + 4,
            "40 data bytes at least: 64 with the tag"
        );
        assert_eq!(&f[12..18], &[0x81, 0x00, 0xc0, 0x00, 0x88, 0x92]);
        assert_eq!(frame_id(&f), Some(0xc001));
        let r = decode(&f, 40).unwrap();
        assert_eq!(r.source, from);
        assert_eq!(&r.data[..4], &[1, 2, 3, 0]);
        assert_eq!((r.cycle, r.status, r.transfer), (0x1234, RUNNING, 0));
        // Without the tag (a switch or the kernel may take it away).
        let mut untagged = f[..12].to_vec();
        untagged.extend_from_slice(&f[16..]);
        assert_eq!(decode(&untagged, 40).unwrap().data, r.data);
        // A DCP frame is not cyclic data.
        let mut dcp = untagged.clone();
        dcp[14..16].copy_from_slice(&0xfefdu16.to_be_bytes());
        assert!(decode(&dcp, 40).is_none());
        assert!(decode(&f[..30], 40).is_none(), "too short");
    }

    #[test]
    fn the_data_status_is_explained() {
        assert_eq!(status_text(RUNNING), "");
        assert_eq!(
            status_text(STATE_PRIMARY | DATA_VALID),
            "provider in STOP, station problem (look at its diagnosis)"
        );
    }
}
