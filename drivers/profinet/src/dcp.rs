//! PROFINET DCP (Discovery and basic Configuration Protocol): finding the devices on the
//! network (Identify), reading and setting their name of station and IP address (Get/Set),
//! and flashing their LEDs (Control/Signal). DCP runs directly on Ethernet (EtherType 0x8892),
//! without IP, which is how a new device with no name and no address is found and named.
//!
//! A frame: Ethernet header, FrameID (2), then the DCP header (ServiceID, ServiceType, Xid,
//! ResponseDelay, DCPDataLength) and blocks (Option, Suboption, DCPBlockLength, data, padded to
//! an even length). Blocks in responses start with two bytes BlockInfo; blocks in a Set start
//! with two bytes BlockQualifier (permanent or temporary).
//!
//! Written from the protocol's public descriptions; no code from other stacks.
use std::net::Ipv4Addr;

pub const ETHERTYPE: u16 = 0x8892;
const VLAN: u16 = 0x8100;
/// The multicast address Identify requests are sent to.
pub const MULTICAST: [u8; 6] = [0x01, 0x0e, 0xcf, 0x00, 0x00, 0x00];

pub const FRAME_HELLO: u16 = 0xfefc;
pub const FRAME_GET_SET: u16 = 0xfefd;
pub const FRAME_IDENTIFY_REQUEST: u16 = 0xfefe;
pub const FRAME_IDENTIFY_RESPONSE: u16 = 0xfeff;

pub const SERVICE_GET: u8 = 3;
pub const SERVICE_SET: u8 = 4;
pub const SERVICE_IDENTIFY: u8 = 5;

pub const TYPE_REQUEST: u8 = 0;
pub const TYPE_SUCCESS: u8 = 1;
pub const TYPE_UNSUPPORTED: u8 = 5;

pub const OPTION_IP: u8 = 1;
pub const OPTION_DEVICE: u8 = 2;
pub const OPTION_CONTROL: u8 = 5;
pub const OPTION_ALL: u8 = 0xff;

pub const IP_PARAMETER: u8 = 2;
pub const DEVICE_VENDOR: u8 = 1;
pub const DEVICE_NAME: u8 = 2;
pub const DEVICE_ID: u8 = 3;
pub const DEVICE_ROLE: u8 = 4;
pub const DEVICE_ALIAS: u8 = 6;
pub const DEVICE_INSTANCE: u8 = 7;
pub const CONTROL_SIGNAL: u8 = 3;
pub const CONTROL_RESPONSE: u8 = 4;

/// BlockQualifier in a Set: kept over a power cycle, or until it.
pub const PERMANENT: u16 = 1;
pub const TEMPORARY: u16 = 0;
/// Control/Signal: flash once (the device flashes its LEDs for a few seconds).
const SIGNAL_FLASH: u16 = 0x0100;

/// The smallest Ethernet frame without its checksum.
const MIN_FRAME: usize = 60;
/// The longest name of station.
pub const MAX_NAME: usize = 240;

/// One DCP block. `data` is what follows the block length, without the padding; in a
/// response it starts with BlockInfo, in a Set with BlockQualifier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub option: u8,
    pub suboption: u8,
    pub data: Vec<u8>,
}

/// A DCP message, request or response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    pub frame_id: u16,
    pub service_id: u8,
    pub service_type: u8,
    pub xid: u32,
    /// Identify request: how far the devices spread their answers (× 10 ms); else 0.
    pub delay: u16,
    pub blocks: Vec<Block>,
    /// A Get request names options instead of carrying blocks.
    pub get: Vec<(u8, u8)>,
}

impl Packet {
    fn new(frame_id: u16, service_id: u8, xid: u32) -> Self {
        Packet {
            frame_id,
            service_id,
            service_type: TYPE_REQUEST,
            xid,
            delay: 0,
            blocks: vec![],
            get: vec![],
        }
    }

    /// The whole Ethernet frame, padded to the smallest frame.
    pub fn encode(&self, destination: [u8; 6], source: [u8; 6]) -> Vec<u8> {
        let mut data = Vec::new();
        if self.service_id == SERVICE_GET && self.service_type == TYPE_REQUEST {
            for (option, suboption) in &self.get {
                data.extend([*option, *suboption]);
            }
        } else {
            for block in &self.blocks {
                data.extend([block.option, block.suboption]);
                data.extend((block.data.len() as u16).to_be_bytes());
                data.extend(&block.data);
                if block.data.len() % 2 == 1 {
                    data.push(0);
                }
            }
        }
        let mut frame = Vec::with_capacity(MIN_FRAME.max(26 + data.len()));
        frame.extend(destination);
        frame.extend(source);
        frame.extend(ETHERTYPE.to_be_bytes());
        frame.extend(self.frame_id.to_be_bytes());
        frame.extend([self.service_id, self.service_type]);
        frame.extend(self.xid.to_be_bytes());
        frame.extend(self.delay.to_be_bytes());
        frame.extend((data.len() as u16).to_be_bytes());
        frame.extend(data);
        frame.resize(frame.len().max(MIN_FRAME), 0);
        frame
    }
}

/// Reads a frame: the sender's MAC address and the DCP message, or none when the frame is not
/// DCP or is cut short.
pub fn decode(frame: &[u8]) -> Option<([u8; 6], Packet)> {
    let source: [u8; 6] = frame.get(6..12)?.try_into().ok()?;
    let mut at = 12;
    let mut ethertype = u16::from_be_bytes(frame.get(at..at + 2)?.try_into().ok()?);
    if ethertype == VLAN {
        at += 4;
        ethertype = u16::from_be_bytes(frame.get(at..at + 2)?.try_into().ok()?);
    }
    if ethertype != ETHERTYPE {
        return None;
    }
    at += 2;
    let header = frame.get(at..at + 12)?;
    let frame_id = u16::from_be_bytes([header[0], header[1]]);
    if !(FRAME_HELLO..=FRAME_IDENTIFY_RESPONSE).contains(&frame_id) {
        return None;
    }
    let mut packet = Packet::new(
        frame_id,
        header[2],
        u32::from_be_bytes(header[4..8].try_into().ok()?),
    );
    packet.service_type = header[3];
    packet.delay = u16::from_be_bytes([header[8], header[9]]);
    let length = u16::from_be_bytes([header[10], header[11]]) as usize;
    let data = frame.get(at + 12..at + 12 + length)?;
    if packet.service_id == SERVICE_GET && packet.service_type == TYPE_REQUEST {
        packet.get = data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[option, suboption]| (*option, *suboption))
            .collect();
        return Some((source, packet));
    }
    let mut at = 0;
    while at + 4 <= data.len() {
        let size = u16::from_be_bytes([data[at + 2], data[at + 3]]) as usize;
        let block = data.get(at + 4..at + 4 + size)?;
        packet.blocks.push(Block {
            option: data[at],
            suboption: data[at + 1],
            data: block.to_vec(),
        });
        at += 4 + size + size % 2;
    }
    Some((source, packet))
}

/// A device as DCP tells it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    pub mac: [u8; 6],
    /// The name the controller finds it by (`ahu-1`); empty when it has none yet.
    pub name: String,
    /// What the vendor calls the product («type of station»).
    pub vendor_text: String,
    pub vendor_id: Option<u16>,
    pub device_id: Option<u16>,
    /// IO device, IO controller, multidevice, supervisor (bits 1, 2, 4, 8).
    pub role: Option<u8>,
    pub ip: Option<Ipv4Addr>,
    pub mask: Option<Ipv4Addr>,
    pub gateway: Option<Ipv4Addr>,
    /// BlockInfo of the IP block: bit 0 set, bit 1 by DHCP, bit 7 address conflict.
    pub ip_info: Option<u16>,
    pub alias: String,
    pub instance: Option<u16>,
}

fn text(data: &[u8]) -> String {
    String::from_utf8_lossy(data)
        .trim_end_matches('\0')
        .trim()
        .to_owned()
}

fn address(data: &[u8]) -> Option<Ipv4Addr> {
    let bytes: [u8; 4] = data.get(..4)?.try_into().ok()?;
    Some(Ipv4Addr::from(bytes))
}

impl Identity {
    /// From the blocks of an Identify or Get response (each starts with BlockInfo).
    pub fn from_blocks(mac: [u8; 6], blocks: &[Block]) -> Self {
        let mut identity = Identity {
            mac,
            ..Default::default()
        };
        for block in blocks {
            let Some(value) = block.data.get(2..) else {
                continue;
            };
            let info = u16::from_be_bytes([block.data[0], block.data[1]]);
            match (block.option, block.suboption) {
                (OPTION_IP, IP_PARAMETER) if value.len() >= 12 => {
                    identity.ip = address(value);
                    identity.mask = address(&value[4..]);
                    identity.gateway = address(&value[8..]);
                    identity.ip_info = Some(info);
                }
                (OPTION_DEVICE, DEVICE_VENDOR) => identity.vendor_text = text(value),
                (OPTION_DEVICE, DEVICE_NAME) => identity.name = text(value),
                (OPTION_DEVICE, DEVICE_ID) if value.len() >= 4 => {
                    identity.vendor_id = Some(u16::from_be_bytes([value[0], value[1]]));
                    identity.device_id = Some(u16::from_be_bytes([value[2], value[3]]));
                }
                (OPTION_DEVICE, DEVICE_ROLE) if !value.is_empty() => identity.role = Some(value[0]),
                (OPTION_DEVICE, DEVICE_ALIAS) => identity.alias = text(value),
                (OPTION_DEVICE, DEVICE_INSTANCE) if value.len() >= 2 => {
                    identity.instance = Some(u16::from_be_bytes([value[0], value[1]]));
                }
                _ => {}
            }
        }
        identity
    }

    /// The blocks a device answers an Identify with (BlockInfo first), for the simulation.
    pub fn blocks(&self) -> Vec<Block> {
        let block = |option, suboption, info: u16, value: &[u8]| {
            let mut data = info.to_be_bytes().to_vec();
            data.extend(value);
            Block {
                option,
                suboption,
                data,
            }
        };
        let mut blocks = vec![block(
            OPTION_DEVICE,
            DEVICE_VENDOR,
            0,
            self.vendor_text.as_bytes(),
        )];
        blocks.push(block(OPTION_DEVICE, DEVICE_NAME, 0, self.name.as_bytes()));
        if let (Some(vendor), Some(device)) = (self.vendor_id, self.device_id) {
            let mut value = vendor.to_be_bytes().to_vec();
            value.extend(device.to_be_bytes());
            blocks.push(block(OPTION_DEVICE, DEVICE_ID, 0, &value));
        }
        blocks.push(block(
            OPTION_DEVICE,
            DEVICE_ROLE,
            0,
            &[self.role.unwrap_or(1), 0],
        ));
        let mut ip = Vec::new();
        for part in [self.ip, self.mask, self.gateway] {
            ip.extend(part.unwrap_or(Ipv4Addr::UNSPECIFIED).octets());
        }
        blocks.push(block(
            OPTION_IP,
            IP_PARAMETER,
            self.ip_info.unwrap_or(0),
            &ip,
        ));
        blocks
    }

    pub fn mac_text(&self) -> String {
        mac_text(&self.mac)
    }

    /// The role as words.
    pub fn role_text(&self) -> String {
        let Some(role) = self.role else {
            return String::new();
        };
        let names = [
            (1, "IO device"),
            (2, "IO controller"),
            (4, "IO multidevice"),
            (8, "supervisor"),
        ];
        names
            .iter()
            .filter(|(bit, _)| role & bit != 0)
            .map(|(_, name)| *name)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

pub fn mac_text(mac: &[u8; 6]) -> String {
    mac.iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// Reads `00:30:de:01:02:03` (or with `-`).
pub fn parse_mac(text: &str) -> Option<[u8; 6]> {
    let bytes: Vec<u8> = text
        .split([':', '-'])
        .map(|part| {
            (part.len() == 2)
                .then(|| u8::from_str_radix(part, 16).ok())
                .flatten()
        })
        .collect::<Option<_>>()?;
    bytes.try_into().ok()
}

/// Whether `name` is a valid name of station: at most 240 characters, labels of 1–63
/// characters separated by dots, each of a–z, 0–9 and `-`, not starting or ending with `-`;
/// not `port-nnn…` and not written like an IP address.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > MAX_NAME {
        return Err(format!("a name of station has 1–{MAX_NAME} characters"));
    }
    for label in name.split('.') {
        if label.is_empty() || label.len() > 63 {
            return Err(format!(
                "{name:?}: each part between dots has 1–63 characters"
            ));
        }
        if !label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(format!(
                "{name:?}: only a–z, 0–9, '-' and '.' (small letters)"
            ));
        }
        if label.starts_with('-') || label.ends_with('-') {
            return Err(format!("{name:?}: a part cannot start or end with '-'"));
        }
    }
    let first = name.split('.').next().unwrap_or("");
    if first.len() >= 8
        && first.starts_with("port-")
        && first[5..8].bytes().all(|b| b.is_ascii_digit())
    {
        return Err(format!(
            "{name:?}: names starting with port-nnn are kept for ports"
        ));
    }
    if name.split('.').count() == 4 && name.split('.').all(|part| part.parse::<u8>().is_ok()) {
        return Err(format!("{name:?}: a name cannot look like an IP address"));
    }
    Ok(())
}

/// Checks an IP setting: a host address, a contiguous mask, and a gateway in the same network
/// (or 0.0.0.0 for none).
pub fn check_ip(ip: Ipv4Addr, mask: Ipv4Addr, gateway: Ipv4Addr) -> Result<(), String> {
    let bits = u32::from(mask);
    if bits == 0 || bits.leading_ones() + bits.trailing_zeros() != 32 {
        return Err(format!("{mask} is not a network mask"));
    }
    let host = u32::from(ip) & !bits;
    if ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast() || host == 0 || host == !bits {
        return Err(format!("{ip} is not a device address in its network"));
    }
    if !gateway.is_unspecified() && (u32::from(gateway) & bits) != (u32::from(ip) & bits) {
        return Err(format!(
            "the gateway {gateway} is not in the network of {ip}/{}",
            bits.leading_ones()
        ));
    }
    Ok(())
}

/// Identify all devices.
pub fn identify_all(xid: u32, delay: u16) -> Packet {
    let mut packet = Packet::new(FRAME_IDENTIFY_REQUEST, SERVICE_IDENTIFY, xid);
    packet.delay = delay;
    packet.blocks.push(Block {
        option: OPTION_ALL,
        suboption: OPTION_ALL,
        data: vec![],
    });
    packet
}

/// Identify the device with this name of station.
pub fn identify_name(xid: u32, delay: u16, name: &str) -> Packet {
    let mut packet = Packet::new(FRAME_IDENTIFY_REQUEST, SERVICE_IDENTIFY, xid);
    packet.delay = delay;
    packet.blocks.push(Block {
        option: OPTION_DEVICE,
        suboption: DEVICE_NAME,
        data: name.as_bytes().to_vec(),
    });
    packet
}

/// Read options from one device.
pub fn get(xid: u32, options: &[(u8, u8)]) -> Packet {
    let mut packet = Packet::new(FRAME_GET_SET, SERVICE_GET, xid);
    packet.get = options.to_vec();
    packet
}

fn set(xid: u32, option: u8, suboption: u8, qualifier: u16, value: &[u8]) -> Packet {
    let mut packet = Packet::new(FRAME_GET_SET, SERVICE_SET, xid);
    let mut data = qualifier.to_be_bytes().to_vec();
    data.extend(value);
    packet.blocks.push(Block {
        option,
        suboption,
        data,
    });
    packet
}

/// Give the device a name of station.
pub fn set_name(xid: u32, name: &str, qualifier: u16) -> Packet {
    set(xid, OPTION_DEVICE, DEVICE_NAME, qualifier, name.as_bytes())
}

/// Give the device an IP address, mask and gateway.
pub fn set_ip(xid: u32, ip: Ipv4Addr, mask: Ipv4Addr, gateway: Ipv4Addr, qualifier: u16) -> Packet {
    let mut value = ip.octets().to_vec();
    value.extend(mask.octets());
    value.extend(gateway.octets());
    set(xid, OPTION_IP, IP_PARAMETER, qualifier, &value)
}

/// Make the device flash its LEDs, to find it in the cabinet.
pub fn signal(xid: u32) -> Packet {
    set(
        xid,
        OPTION_CONTROL,
        CONTROL_SIGNAL,
        0,
        &SIGNAL_FLASH.to_be_bytes(),
    )
}

/// A Set request's value without its BlockQualifier.
pub fn set_value(block: &Block) -> &[u8] {
    block.data.get(2..).unwrap_or(&[])
}

/// What a Control/Response block's error code means.
pub fn error_text(code: u8) -> &'static str {
    match code {
        0 => "done",
        1 => "the device does not know the option",
        2 => "the device does not know the suboption",
        3 => "the suboption is not set",
        4 => "the device had no room for it (resource error)",
        5 => "the device cannot do it now (local reasons)",
        6 => "the device is in operation (a controller is connected)",
        _ => "unknown error",
    }
}

/// The answer to a Set: done, or why not.
pub fn set_result(packet: &Packet) -> Result<(), String> {
    if packet.service_id != SERVICE_SET {
        return Err("the answer is not to a Set".into());
    }
    if packet.service_type == TYPE_UNSUPPORTED {
        return Err("the device does not support this Set".into());
    }
    let mut answered = false;
    for block in packet
        .blocks
        .iter()
        .filter(|b| b.option == OPTION_CONTROL && b.suboption == CONTROL_RESPONSE)
    {
        answered = true;
        if let [option, suboption, code, ..] = block.data[..] {
            if code != 0 {
                return Err(format!("option {option}/{suboption}: {}", error_text(code)));
            }
        }
    }
    if answered {
        Ok(())
    } else {
        Err("the answer has no result".into())
    }
}

/// The Control/Response block a device answers a Set block with.
pub fn response_block(option: u8, suboption: u8, code: u8) -> Block {
    Block {
        option: OPTION_CONTROL,
        suboption: CONTROL_RESPONSE,
        data: vec![option, suboption, code],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: [u8; 6] = [0x02, 0x50, 0x52, 0x43, 0x00, 0x01];

    #[test]
    fn an_identify_request_is_laid_out_as_the_protocol_says() {
        let frame = identify_all(0x0102_0304, 0x0080).encode(MULTICAST, SOURCE);
        assert_eq!(frame.len(), 60, "padded to the smallest frame");
        assert_eq!(&frame[..6], &MULTICAST);
        assert_eq!(&frame[12..14], &[0x88, 0x92]);
        assert_eq!(&frame[14..16], &[0xfe, 0xfe], "FrameID");
        assert_eq!(&frame[16..18], &[SERVICE_IDENTIFY, TYPE_REQUEST]);
        assert_eq!(&frame[18..22], &[1, 2, 3, 4], "Xid");
        assert_eq!(&frame[22..24], &[0x00, 0x80], "ResponseDelay");
        assert_eq!(&frame[24..26], &[0, 4], "DCPDataLength");
        assert_eq!(&frame[26..30], &[0xff, 0xff, 0, 0], "All selector");
        let (from, packet) = decode(&frame).unwrap();
        assert_eq!(from, SOURCE);
        assert_eq!(packet, identify_all(0x0102_0304, 0x0080));
    }

    #[test]
    fn a_set_and_its_answer_go_both_ways() {
        let set = set_name(7, "ahu-1", PERMANENT);
        let frame = set.encode([0x00, 0x30, 0xde, 1, 2, 3], SOURCE);
        assert_eq!(&frame[14..16], &[0xfe, 0xfd]);
        // Option 2/2, length 7 (qualifier + "ahu-1"), qualifier 1, the name, one pad byte.
        assert_eq!(&frame[24..26], &[0, 12]);
        assert_eq!(
            &frame[26..37],
            &[2, 2, 0, 7, 0, 1, b'a', b'h', b'u', b'-', b'1']
        );
        assert_eq!(frame[37], 0, "padding to an even length");
        let (_, decoded) = decode(&frame).unwrap();
        assert_eq!(set_value(&decoded.blocks[0]), b"ahu-1");
        let mut answer = Packet::new(FRAME_GET_SET, SERVICE_SET, 7);
        answer.service_type = TYPE_SUCCESS;
        answer
            .blocks
            .push(response_block(OPTION_DEVICE, DEVICE_NAME, 0));
        let (_, answer) = decode(&answer.encode(SOURCE, SOURCE)).unwrap();
        assert_eq!(set_result(&answer), Ok(()));
        let mut refused = answer.clone();
        refused.blocks[0].data[2] = 6;
        assert!(set_result(&refused).unwrap_err().contains("in operation"));
    }

    #[test]
    fn a_device_is_read_from_its_identify_answer() {
        let device = Identity {
            mac: [0x00, 0x30, 0xde, 0x0a, 0x0b, 0x0c],
            name: "ahu-1".into(),
            vendor_text: "WAGO-I/O-SYSTEM 750".into(),
            vendor_id: Some(0x011d),
            device_id: Some(0x1234),
            role: Some(1),
            ip: Some(Ipv4Addr::new(192, 168, 41, 50)),
            mask: Some(Ipv4Addr::new(255, 255, 255, 0)),
            gateway: Some(Ipv4Addr::UNSPECIFIED),
            ip_info: Some(1),
            ..Default::default()
        };
        let mut answer = Packet::new(FRAME_IDENTIFY_RESPONSE, SERVICE_IDENTIFY, 9);
        answer.service_type = TYPE_SUCCESS;
        answer.blocks = device.blocks();
        let (mac, packet) = decode(&answer.encode(SOURCE, device.mac)).unwrap();
        assert_eq!(Identity::from_blocks(mac, &packet.blocks), device);
        assert_eq!(device.role_text(), "IO device");
        assert_eq!(device.mac_text(), "00:30:de:0a:0b:0c");
        assert_eq!(parse_mac("00-30-DE-0A-0B-0C"), Some(device.mac));
        assert_eq!(parse_mac("00:30:de:0a:0b"), None);
    }

    #[test]
    fn a_vlan_tag_is_read_past_and_other_frames_are_not_dcp() {
        let mut frame = identify_all(1, 1).encode(MULTICAST, SOURCE);
        frame.splice(12..12, [0x81, 0x00, 0x00, 0x00]);
        assert!(decode(&frame).is_some());
        let mut ip = identify_all(1, 1).encode(MULTICAST, SOURCE);
        ip[12..14].copy_from_slice(&[0x08, 0x00]);
        assert!(decode(&ip).is_none());
        // RT data (FrameID below 0xFEFC) is not DCP.
        let mut cyclic = identify_all(1, 1).encode(MULTICAST, SOURCE);
        cyclic[14..16].copy_from_slice(&[0x80, 0x00]);
        assert!(decode(&cyclic).is_none());
        assert!(decode(&frame[..20]).is_none(), "cut short");
    }

    #[test]
    fn names_and_addresses_are_checked_before_they_are_sent() {
        for good in ["ahu-1", "plant.hall-2.io1", "750-375", "a"] {
            assert_eq!(check_name(good), Ok(()), "{good}");
        }
        for bad in [
            "",
            "AHU-1",
            "ahu_1",
            "-ahu",
            "ahu-",
            "a..b",
            "port-001",
            "192.168.0.1",
            &"a".repeat(64),
        ] {
            assert!(check_name(bad).is_err(), "{bad}");
        }
        let ip = |text: &str| text.parse::<Ipv4Addr>().unwrap();
        assert!(check_ip(ip("192.168.10.50"), ip("255.255.255.0"), ip("192.168.10.1")).is_ok());
        assert!(check_ip(ip("192.168.10.50"), ip("255.255.255.0"), ip("0.0.0.0")).is_ok());
        assert!(check_ip(ip("192.168.10.50"), ip("255.0.255.0"), ip("0.0.0.0")).is_err());
        assert!(check_ip(ip("192.168.10.0"), ip("255.255.255.0"), ip("0.0.0.0")).is_err());
        assert!(check_ip(ip("192.168.10.50"), ip("255.255.255.0"), ip("10.0.0.1")).is_err());
    }
}
