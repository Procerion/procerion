//! DCE/RPC over UDP (connectionless, port 34964), which PROFINET's context management (CM)
//! uses to connect to a device, write its parameters and release it (docs/PROFINET.md, P4).
//!
//! Written from the public DCE 1.1 RPC description (the connectionless PDU header, NDR) and
//! PROFINET's use of it: the PNIO interfaces, the object UUID made of the device's vendor and
//! device ID, and the NDR arguments around the big-endian PROFINET blocks. Integers of the RPC
//! header and the NDR arguments follow the data representation (`drep`) of the sender; this
//! side always sends little-endian and reads both.
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

/// The UDP port of PROFINET's RPC (the endpoint mapper's well-known port).
pub const PORT: u16 = 34964;

/// Packet types.
pub const REQUEST: u8 = 0;
pub const RESPONSE: u8 = 2;
pub const FAULT: u8 = 3;
pub const REJECT: u8 = 6;

/// Flags 1.
pub const LAST_FRAGMENT: u8 = 0x02;
pub const FRAGMENT: u8 = 0x04;
pub const NO_FACK: u8 = 0x08;
pub const IDEMPOTENT: u8 = 0x20;

/// Operations of the PNIO interfaces.
pub const CONNECT: u16 = 0;
pub const RELEASE: u16 = 1;
pub const READ: u16 = 2;
pub const WRITE: u16 = 3;
pub const CONTROL: u16 = 4;
pub const READ_IMPLICIT: u16 = 5;

/// The header is 80 bytes; one UDP datagram carries at most this much body unfragmented.
pub const HEADER: usize = 80;
pub const MAX_BODY: usize = 1392;
/// The size of the NDR argument buffer this side offers in a request.
pub const ARGS_MAXIMUM: u32 = 16696;

/// A UUID as its 16 bytes in the order they are written (the first three fields big-endian).
#[derive(Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Uuid(pub [u8; 16]);

impl Uuid {
    pub const NIL: Uuid = Uuid([0; 16]);
    /// The PNIO device interface (the device serves Connect, Read, Write, Control, Release).
    pub const DEVICE_INTERFACE: Uuid = Uuid([
        0xde, 0xa0, 0x00, 0x01, 0x6c, 0x97, 0x11, 0xd1, 0x82, 0x71, 0x00, 0xa0, 0x24, 0x42, 0xdf,
        0x7d,
    ]);
    /// The PNIO controller interface (the device calls the controller's ApplicationReady).
    pub const CONTROLLER_INTERFACE: Uuid = Uuid([
        0xde, 0xa0, 0x00, 0x02, 0x6c, 0x97, 0x11, 0xd1, 0x82, 0x71, 0x00, 0xa0, 0x24, 0x42, 0xdf,
        0x7d,
    ]);

    /// The object UUID of a PNIO instance: DEA00000-6C97-11D1-8271- then the instance, the
    /// device ID and the vendor ID.
    pub fn object(instance: u16, device_id: u16, vendor_id: u16) -> Uuid {
        let mut bytes = [
            0xde, 0xa0, 0x00, 0x00, 0x6c, 0x97, 0x11, 0xd1, 0x82, 0x71, 0, 0, 0, 0, 0, 0,
        ];
        bytes[10..12].copy_from_slice(&instance.to_be_bytes());
        bytes[12..14].copy_from_slice(&device_id.to_be_bytes());
        bytes[14..16].copy_from_slice(&vendor_id.to_be_bytes());
        Uuid(bytes)
    }

    /// A new random UUID (version 4), from the clock, the process and a counter mixed with
    /// SplitMix64: unique enough for activities and application relations.
    pub fn new() -> Uuid {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        let mut state = nanos
            ^ (u64::from(std::process::id()) << 32)
            ^ COUNTER
                .fetch_add(1, Ordering::Relaxed)
                .wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut next = || {
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        };
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(&next().to_le_bytes());
        bytes[8..].copy_from_slice(&next().to_le_bytes());
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        Uuid(bytes)
    }

    /// Written in the order `drep` asks: little-endian swaps the first three fields.
    fn write(&self, out: &mut Vec<u8>, little: bool) {
        if little {
            let b = &self.0;
            out.extend_from_slice(&[b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6]]);
            out.extend_from_slice(&b[8..]);
        } else {
            out.extend_from_slice(&self.0);
        }
    }

    fn read(bytes: &[u8], little: bool) -> Uuid {
        let mut b = [0u8; 16];
        b.copy_from_slice(&bytes[..16]);
        if little {
            b.swap(0, 3);
            b.swap(1, 2);
            b.swap(4, 5);
            b.swap(6, 7);
        }
        Uuid(b)
    }
}

impl fmt::Display for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let b = &self.0;
        write!(
            f,
            "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
        )
    }
}

impl fmt::Debug for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// One connectionless RPC packet.
#[derive(Clone, Debug, PartialEq)]
pub struct Packet {
    pub ptype: u8,
    pub flags1: u8,
    pub object: Uuid,
    pub interface: Uuid,
    pub activity: Uuid,
    pub boot_time: u32,
    pub sequence: u32,
    pub opnum: u16,
    pub fragment: u16,
    pub body: Vec<u8>,
}

impl Packet {
    pub fn request(
        object: Uuid,
        interface: Uuid,
        activity: Uuid,
        sequence: u32,
        opnum: u16,
        body: Vec<u8>,
    ) -> Packet {
        Packet {
            ptype: REQUEST,
            flags1: IDEMPOTENT,
            object,
            interface,
            activity,
            boot_time: 0,
            sequence,
            opnum,
            fragment: 0,
            body,
        }
    }

    /// The response to this request, with the same activity, sequence and operation.
    pub fn response(&self, body: Vec<u8>) -> Packet {
        Packet {
            ptype: RESPONSE,
            flags1: LAST_FRAGMENT | NO_FACK,
            body,
            fragment: 0,
            ..self.clone()
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER + self.body.len());
        out.extend_from_slice(&[4, self.ptype, self.flags1, 0, 0x10, 0x00, 0x00, 0x00]);
        self.object.write(&mut out, true);
        self.interface.write(&mut out, true);
        self.activity.write(&mut out, true);
        out.extend_from_slice(&self.boot_time.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes()); // interface version 1.0
        out.extend_from_slice(&self.sequence.to_le_bytes());
        out.extend_from_slice(&self.opnum.to_le_bytes());
        out.extend_from_slice(&0xffffu16.to_le_bytes()); // interface hint
        out.extend_from_slice(&0xffffu16.to_le_bytes()); // activity hint
        out.extend_from_slice(&(self.body.len() as u16).to_le_bytes());
        out.extend_from_slice(&self.fragment.to_le_bytes());
        out.extend_from_slice(&[0, 0]); // no authentication, serial low
        out.extend_from_slice(&self.body);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Packet, String> {
        if bytes.len() < HEADER || bytes[0] != 4 {
            return Err("not a DCE/RPC connectionless packet".into());
        }
        let little = bytes[4] & 0xf0 == 0x10;
        let u16_at = |i: usize| {
            let b = [bytes[i], bytes[i + 1]];
            if little {
                u16::from_le_bytes(b)
            } else {
                u16::from_be_bytes(b)
            }
        };
        let u32_at = |i: usize| {
            let b = [bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]];
            if little {
                u32::from_le_bytes(b)
            } else {
                u32::from_be_bytes(b)
            }
        };
        let length = u16_at(74) as usize;
        let body = bytes
            .get(HEADER..HEADER + length)
            .ok_or("the RPC packet is shorter than its fragment length")?;
        Ok(Packet {
            ptype: bytes[1],
            flags1: bytes[2],
            object: Uuid::read(&bytes[8..], little),
            interface: Uuid::read(&bytes[24..], little),
            activity: Uuid::read(&bytes[40..], little),
            boot_time: u32_at(56),
            sequence: u32_at(64),
            opnum: u16_at(68),
            fragment: u16_at(76),
            body: body.to_vec(),
        })
    }
}

/// The body of a request: the NDR arguments (maximum, length, conformant array header) and
/// the PROFINET blocks.
pub fn request_body(blocks: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(20 + blocks.len());
    let length = blocks.len() as u32;
    for value in [ARGS_MAXIMUM, length, ARGS_MAXIMUM, 0, length] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(blocks);
    out
}

/// The blocks of a request body, read either way round.
pub fn request_blocks(body: &[u8], little: bool) -> Result<&[u8], String> {
    ndr_array(
        body.get(4..).ok_or("the request has no NDR arguments")?,
        little,
    )
}

/// The body of a response: the PNIO status, then the NDR array of blocks.
pub fn response_body(status: [u8; 4], blocks: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(20 + blocks.len());
    out.extend_from_slice(&status);
    let length = blocks.len() as u32;
    for value in [length, length, 0, length] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(blocks);
    out
}

/// A response's PNIO status and blocks.
pub fn response_blocks(body: &[u8], little: bool) -> Result<([u8; 4], &[u8]), String> {
    let status: [u8; 4] = body
        .get(..4)
        .ok_or("the response has no PNIO status")?
        .try_into()
        .expect("four bytes");
    Ok((status, ndr_array(&body[4..], little).unwrap_or(&[])))
}

/// ArgsLength, then the conformant varying array (maximum, offset, actual count) of bytes.
fn ndr_array(bytes: &[u8], little: bool) -> Result<&[u8], String> {
    let word = |i: usize| -> Result<u32, String> {
        let b: [u8; 4] = bytes
            .get(i..i + 4)
            .ok_or("the NDR arguments are cut short")?
            .try_into()
            .expect("four bytes");
        Ok(if little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    };
    let actual = word(12)? as usize;
    let offset = word(8)? as usize;
    bytes
        .get(16 + offset..16 + offset + actual)
        .ok_or_else(|| "the NDR array is longer than the packet".into())
}

/// Whether a packet's integers are little-endian.
pub fn little_endian(bytes: &[u8]) -> bool {
    bytes.get(4).is_some_and(|d| d & 0xf0 == 0x10)
}

/// A PNIO status in words: zero is OK.
pub fn status_text(status: [u8; 4]) -> String {
    if status == [0; 4] {
        return "OK".into();
    }
    let [code, decode, code1, code2] = status;
    let what = match code {
        0xdb => "Connect",
        0xdc => "Release",
        0xdd => "Control",
        0xde => "Read",
        0xdf => "Write",
        0x81 => "PNIO",
        _ => "error",
    };
    let detail = match (decode, code1) {
        (0x81, 0x01..=0x0f) => format!(" (wrong field in block {code1}, field {code2})"),
        (0x81, 0x40) => " (the device refused the connection: RMPM)".into(),
        (0x81, 0x3c) => format!(" (wrong field in an IOCR, field {code2})"),
        (0x80, 0xa9) => " (record not supported)".into(),
        (0x80, 0xb0) => " (invalid index)".into(),
        (0x80, 0xb2) => " (invalid slot or subslot)".into(),
        (0x80, 0xb6) => " (access denied)".into(),
        (0x80, 0xb8) => " (invalid parameter)".into(),
        (0x80, 0xc3) => " (resource busy)".into(),
        _ => String::new(),
    };
    format!("{what} error {code:02X} {decode:02X} {code1:02X} {code2:02X}{detail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_packet_goes_round_and_its_uuids_are_swapped_on_the_wire() {
        let object = Uuid::object(1, 0x02ee, 0x011d);
        assert_eq!(object.to_string(), "dea00000-6c97-11d1-8271-000102ee011d");
        let packet = Packet::request(
            object,
            Uuid::DEVICE_INTERFACE,
            Uuid::new(),
            7,
            CONNECT,
            request_body(&[1, 2, 3]),
        );
        let bytes = packet.encode();
        assert_eq!(bytes.len(), HEADER + 23);
        // drep little-endian, the interface UUID's first field reversed.
        assert_eq!(&bytes[4..7], &[0x10, 0, 0]);
        assert_eq!(&bytes[24..28], &[0x01, 0x00, 0xa0, 0xde]);
        let back = Packet::decode(&bytes).unwrap();
        assert_eq!(back, packet);
        assert_eq!(request_blocks(&back.body, true).unwrap(), &[1, 2, 3]);
        // A big-endian sender is read too.
        let mut big = bytes.clone();
        big[4] = 0x00;
        big[74..76].copy_from_slice(&23u16.to_be_bytes());
        big[64..68].copy_from_slice(&7u32.to_be_bytes());
        big[68..70].copy_from_slice(&0u16.to_be_bytes());
        big[24..40].copy_from_slice(&Uuid::DEVICE_INTERFACE.0);
        let read = Packet::decode(&big).unwrap();
        assert_eq!((read.sequence, read.interface), (7, Uuid::DEVICE_INTERFACE));
    }

    #[test]
    fn responses_carry_the_status_and_the_blocks() {
        let body = response_body([0xdb, 0x81, 0x40, 0x04], &[9, 9]);
        let (status, blocks) = response_blocks(&body, true).unwrap();
        assert_eq!(blocks, &[9, 9]);
        assert!(status_text(status).contains("RMPM"));
        assert_eq!(status_text([0; 4]), "OK");
        assert!(Packet::decode(&[4, 0, 0]).is_err());
    }

    #[test]
    fn new_uuids_differ_and_are_version_4() {
        let a = Uuid::new();
        let b = Uuid::new();
        assert_ne!(a, b);
        assert_eq!(a.0[6] >> 4, 4);
    }
}
