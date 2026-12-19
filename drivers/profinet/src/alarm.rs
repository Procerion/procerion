//! PROFINET alarms (docs/PROFINET.md, P6): the acyclic real-time frames of the alarm CR (RTA
//! over layer 2: data, acknowledgement and error PDUs with their sequence numbers), the alarm
//! notification a device sends and the alarm acknowledgement the controller answers with, and
//! channel diagnosis in plain text, both from alarms and from the diagnosis records. Written
//! from the protocol's public descriptions.
use crate::cm::{self, Reader, LT};

/// The alarm frame IDs: high priority (process alarms) and low priority (the others).
pub const HIGH: u16 = 0xfc01;
pub const LOW: u16 = 0xfe01;

/// The VLAN tags the alarm CR announces for each priority.
pub const TAG_HIGH: u16 = 0xc000;
pub const TAG_LOW: u16 = 0xa000;

/// PDU types (version 1 in the high nibble).
pub const DATA: u8 = 0x11;
pub const NACK: u8 = 0x12;
pub const ACK: u8 = 0x13;
pub const ERR: u8 = 0x14;

/// Window size 1, with or without an immediate acknowledgement asked for.
const FLAGS_DATA: u8 = 0x11;
const FLAGS_ACK: u8 = 0x01;

/// The sequence number before the first one sent, and the acknowledgement before the first
/// one received.
pub const NONE_SENT: u16 = 0xffff;
pub const NONE_RECEIVED: u16 = 0xfffe;

pub const ALARM_NOTIFICATION_HIGH: u16 = 0x0001;
pub const ALARM_NOTIFICATION_LOW: u16 = 0x0002;
pub const ALARM_ACK_HIGH: u16 = 0x8001;
pub const ALARM_ACK_LOW: u16 = 0x8002;
pub const DIAGNOSIS_DATA: u16 = 0x0010;

/// The diagnosis of a whole AR in channel coding (Read Record).
pub const INDEX_AR_DIAGNOSIS: u16 = 0xe00a;

/// User structure identifiers of channel diagnosis.
pub const CHANNEL_DIAGNOSIS: u16 = 0x8000;
pub const EXT_CHANNEL_DIAGNOSIS: u16 = 0x8002;
pub const QUALIFIED_CHANNEL_DIAGNOSIS: u16 = 0x8003;

/// One RTA PDU.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pdu {
    pub frame_id: u16,
    pub destination: u16,
    pub source: u16,
    pub kind: u8,
    pub send: u16,
    pub ack: u16,
    pub data: Vec<u8>,
}

impl Pdu {
    /// The frame to `to`, tagged with the priority's VLAN tag.
    pub fn frame(&self, to: [u8; 6], from: [u8; 6]) -> Vec<u8> {
        let mut f = Vec::with_capacity(64);
        f.extend_from_slice(&to);
        f.extend_from_slice(&from);
        f.extend_from_slice(&crate::rt::VLAN.to_be_bytes());
        let tag = if self.frame_id == HIGH {
            TAG_HIGH
        } else {
            TAG_LOW
        };
        f.extend_from_slice(&tag.to_be_bytes());
        f.extend_from_slice(&LT.to_be_bytes());
        f.extend_from_slice(&self.frame_id.to_be_bytes());
        f.extend_from_slice(&self.destination.to_be_bytes());
        f.extend_from_slice(&self.source.to_be_bytes());
        f.push(self.kind);
        f.push(if self.kind == DATA {
            FLAGS_DATA
        } else {
            FLAGS_ACK
        });
        f.extend_from_slice(&self.send.to_be_bytes());
        f.extend_from_slice(&self.ack.to_be_bytes());
        f.extend_from_slice(&(self.data.len() as u16).to_be_bytes());
        f.extend_from_slice(&self.data);
        // An Ethernet frame without its check sequence is 60 bytes at least (64 with the tag).
        if f.len() < 64 {
            f.resize(64, 0);
        }
        f
    }

    /// An alarm frame, with or without its VLAN tag; none for anything else.
    pub fn decode(frame: &[u8]) -> Option<Pdu> {
        let mut at = 12;
        if u16::from_be_bytes([*frame.get(at)?, *frame.get(at + 1)?]) == crate::rt::VLAN {
            at += 4;
        }
        if u16::from_be_bytes([*frame.get(at)?, *frame.get(at + 1)?]) != LT {
            return None;
        }
        let mut r = Reader::new(frame.get(at + 2..)?);
        let frame_id = r.u16().ok()?;
        if frame_id != HIGH && frame_id != LOW {
            return None;
        }
        let destination = r.u16().ok()?;
        let source = r.u16().ok()?;
        let kind = r.u8().ok()?;
        r.u8().ok()?;
        let send = r.u16().ok()?;
        let ack = r.u16().ok()?;
        let length = r.u16().ok()?;
        let data = r.take(usize::from(length)).ok()?.to_vec();
        Some(Pdu {
            frame_id,
            destination,
            source,
            kind,
            send,
            ack,
            data,
        })
    }
}

/// The next sequence number (15 bits).
pub fn next(seq: u16) -> u16 {
    if seq >= 0x7fff {
        0
    } else {
        seq + 1
    }
}

/// One alarm a device sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    /// High (process alarms) or low priority, from the block type.
    pub high: bool,
    pub alarm_type: u16,
    pub api: u32,
    pub slot: u16,
    pub subslot: u16,
    pub module_ident: u32,
    pub submodule_ident: u32,
    pub specifier: u16,
    pub items: Vec<Item>,
}

/// What an alarm or a diagnosis record carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Channel(Channel),
    /// Manufacturer data: its user structure identifier and bytes.
    Other(u16, Vec<u8>),
}

/// One channel's diagnosis.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Channel {
    /// 0x8000 is the whole submodule.
    pub number: u16,
    pub properties: u16,
    pub error: u16,
    pub ext_error: Option<u16>,
    pub add_value: Option<u32>,
}

impl Channel {
    /// Appears (1), disappears (2), disappears with others remaining (3), all disappear (0).
    pub fn specifier(&self) -> u16 {
        (self.properties >> 11) & 0x03
    }

    pub fn text(&self) -> String {
        let mut text = match self.number {
            0x8000 => "submodule".to_owned(),
            n => format!("channel {n}"),
        };
        let direction = match (self.properties >> 13) & 0x07 {
            1 => " (input)",
            2 => " (output)",
            3 => " (input/output)",
            _ => "",
        };
        text.push_str(direction);
        text.push_str(": ");
        text.push_str(&channel_error_text(self.error));
        if let Some(ext) = self.ext_error.filter(|e| *e != 0) {
            text.push_str(&format!(", detail 0x{ext:04x}"));
        }
        if let Some(value) = self.add_value.filter(|v| *v != 0) {
            text.push_str(&format!(" ({value})"));
        }
        match (self.properties >> 9) & 0x03 {
            1 => text.push_str(", maintenance required"),
            2 => text.push_str(", maintenance demanded"),
            _ => {}
        }
        match self.specifier() {
            1 => text.push_str(" — appears"),
            2 | 3 => text.push_str(" — gone"),
            _ => {}
        }
        text
    }
}

/// The items after a user structure identifier: channel entries, or manufacturer data.
fn items(r: &mut Reader, rest: usize) -> Result<Vec<Item>, String> {
    if rest < 2 {
        return Ok(Vec::new());
    }
    let usi = r.u16()?;
    let mut left = rest - 2;
    let size = match usi {
        CHANNEL_DIAGNOSIS => 6,
        EXT_CHANNEL_DIAGNOSIS => 12,
        QUALIFIED_CHANNEL_DIAGNOSIS => 16,
        _ => return Ok(vec![Item::Other(usi, r.take(left)?.to_vec())]),
    };
    let mut list = Vec::new();
    while left >= size {
        let mut c = Channel {
            number: r.u16()?,
            properties: r.u16()?,
            error: r.u16()?,
            ..Channel::default()
        };
        if size >= 12 {
            c.ext_error = Some(r.u16()?);
            c.add_value = Some(r.u32()?);
        }
        if size == 16 {
            r.u32()?;
        }
        list.push(Item::Channel(c));
        left -= size;
    }
    r.take(left)?;
    Ok(list)
}

/// The alarm notification in a data PDU.
pub fn notification(data: &[u8]) -> Result<Notification, String> {
    let blocks = cm::blocks(data)?;
    let (kind, _, body) = blocks
        .iter()
        .find(|b| b.0 == ALARM_NOTIFICATION_HIGH || b.0 == ALARM_NOTIFICATION_LOW)
        .copied()
        .ok_or("The alarm PDU has no alarm notification.")?;
    let mut r = Reader::new(body);
    let mut n = Notification {
        high: kind == ALARM_NOTIFICATION_HIGH,
        alarm_type: r.u16()?,
        api: r.u32()?,
        slot: r.u16()?,
        subslot: r.u16()?,
        module_ident: r.u32()?,
        submodule_ident: r.u32()?,
        specifier: r.u16()?,
        items: Vec::new(),
    };
    n.items = items(&mut r, body.len().saturating_sub(20))?;
    Ok(n)
}

impl Notification {
    /// The sequence number the device gave the alarm.
    #[cfg(test)]
    pub fn sequence(&self) -> u16 {
        self.specifier & 0x07ff
    }

    /// The controller's acknowledgement of this alarm.
    pub fn ack(&self) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&self.alarm_type.to_be_bytes());
        b.extend_from_slice(&self.api.to_be_bytes());
        b.extend_from_slice(&self.slot.to_be_bytes());
        b.extend_from_slice(&self.subslot.to_be_bytes());
        b.extend_from_slice(&self.specifier.to_be_bytes());
        b.extend_from_slice(&[0; 4]);
        cm::block(
            if self.high {
                ALARM_ACK_HIGH
            } else {
                ALARM_ACK_LOW
            },
            0,
            &b,
        )
    }

    /// One line: where, what, and the channels.
    pub fn text(&self) -> String {
        let mut text = format!(
            "slot {} subslot 0x{:04x}: {}",
            self.slot,
            self.subslot,
            alarm_type_text(self.alarm_type)
        );
        let details: Vec<String> = self.items.iter().map(item_text).collect();
        if !details.is_empty() {
            text.push_str(": ");
            text.push_str(&details.join("; "));
        }
        text
    }

    /// Whether something comes (true) or goes (false): a diagnosis whose channels all
    /// disappear, a return of a submodule, or "diagnosis disappears" goes.
    pub fn raised(&self) -> bool {
        if matches!(self.alarm_type, 0x0b | 0x0c) {
            return false;
        }
        let mut channels = self.items.iter().filter_map(|i| match i {
            Item::Channel(c) => Some(c),
            Item::Other(..) => None,
        });
        let first = channels.next();
        first.is_none()
            || first
                .into_iter()
                .chain(channels)
                .any(|c| c.specifier() == 1)
    }
}

fn item_text(item: &Item) -> String {
    match item {
        Item::Channel(c) => c.text(),
        Item::Other(usi, bytes) => format!(
            "manufacturer data 0x{usi:04x}: {}",
            crate::commission::hex(&bytes[..bytes.len().min(16)])
        ),
    }
}

/// One submodule's diagnosis as a record gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnosis {
    pub api: u32,
    pub slot: u16,
    pub subslot: u16,
    pub items: Vec<Item>,
}

impl Diagnosis {
    pub fn text(&self) -> String {
        let details: Vec<String> = self.items.iter().map(item_text).collect();
        format!(
            "slot {} subslot 0x{:04x}: {}",
            self.slot,
            self.subslot,
            details.join("; ")
        )
    }
}

/// The DiagnosisData blocks of a diagnosis record (version 1.1 with the API, 1.0 without).
pub fn diagnosis(data: &[u8]) -> Result<Vec<Diagnosis>, String> {
    let mut list = Vec::new();
    for (kind, version_low, body) in cm::blocks(data)? {
        if kind != DIAGNOSIS_DATA {
            continue;
        }
        let mut r = Reader::new(body);
        let api = if version_low >= 1 { r.u32()? } else { 0 };
        let slot = r.u16()?;
        let subslot = r.u16()?;
        let header = if version_low >= 1 { 12 } else { 8 };
        // The channel number and properties of the block as a whole.
        r.u16()?;
        r.u16()?;
        let items = items(&mut r, body.len().saturating_sub(header))?;
        list.push(Diagnosis {
            api,
            slot,
            subslot,
            items,
        });
    }
    Ok(list)
}

pub fn alarm_type_text(kind: u16) -> String {
    match kind {
        0x01 => "diagnosis".into(),
        0x02 => "process alarm".into(),
        0x03 => "submodule pulled".into(),
        0x04 => "submodule plugged".into(),
        0x05 => "status".into(),
        0x06 => "update".into(),
        0x07 => "redundancy".into(),
        0x08 => "controlled by supervisor".into(),
        0x09 => "released".into(),
        0x0a => "wrong submodule plugged".into(),
        0x0b => "submodule back".into(),
        0x0c => "diagnosis gone".into(),
        0x0d => "multicast communication mismatch".into(),
        0x0e => "port data changed".into(),
        0x0f => "sync data changed".into(),
        0x10 => "isochronous mode problem".into(),
        0x11 => "network component problem".into(),
        0x12 => "time data changed".into(),
        0x1e => "upload and retrieval".into(),
        0x1f => "module pulled".into(),
        other => format!("alarm type 0x{other:04x}"),
    }
}

pub fn channel_error_text(error: u16) -> String {
    match error {
        0x0001 => "short circuit".into(),
        0x0002 => "undervoltage".into(),
        0x0003 => "overvoltage".into(),
        0x0004 => "overload".into(),
        0x0005 => "overtemperature".into(),
        0x0006 => "line break".into(),
        0x0007 => "upper limit exceeded".into(),
        0x0008 => "lower limit exceeded".into(),
        0x0009 => "error".into(),
        0x000a => "simulation active".into(),
        0x000f => "parameter missing".into(),
        0x0010 => "parameterization fault".into(),
        0x0011 => "power supply fault".into(),
        0x0012 => "fuse blown".into(),
        0x0013 => "communication fault".into(),
        0x0014 => "ground fault".into(),
        0x0015 => "reference point lost".into(),
        0x0016 => "process event lost".into(),
        0x0017 => "threshold warning".into(),
        0x0018 => "output disabled".into(),
        0x0019 => "safety event".into(),
        0x001a => "external fault".into(),
        0x001f => "temporary fault".into(),
        e if (0x0100..0x8000).contains(&e) => format!("manufacturer error 0x{e:04x}"),
        e => format!("error 0x{e:04x}"),
    }
}

/// The ARs alarm transport on one side: for each priority (0 low, 1 high), the last sequence
/// number sent and the last received.
#[derive(Clone, Debug)]
pub struct Transport {
    pub local: u16,
    pub remote: u16,
    pub sent: [u16; 2],
    pub received: [u16; 2],
}

impl Transport {
    pub fn new(local: u16, remote: u16) -> Transport {
        Transport {
            local,
            remote,
            sent: [NONE_SENT; 2],
            received: [NONE_RECEIVED; 2],
        }
    }

    fn priority(frame_id: u16) -> usize {
        usize::from(frame_id == HIGH)
    }

    /// The acknowledgement of a data PDU, and whether it is new (not a repeat).
    pub fn acknowledge(&mut self, pdu: &Pdu) -> (Pdu, bool) {
        let p = Self::priority(pdu.frame_id);
        let new = self.received[p] != pdu.send;
        self.received[p] = pdu.send;
        (
            Pdu {
                frame_id: pdu.frame_id,
                destination: self.remote,
                source: self.local,
                kind: ACK,
                send: self.sent[p],
                ack: pdu.send,
                data: Vec::new(),
            },
            new,
        )
    }

    /// A data PDU with `data` on the priority of `frame_id`, with the next sequence number.
    pub fn data(&mut self, frame_id: u16, data: Vec<u8>) -> Pdu {
        let p = Self::priority(frame_id);
        self.sent[p] = next(self.sent[p]);
        Pdu {
            frame_id,
            destination: self.remote,
            source: self.local,
            kind: DATA,
            send: self.sent[p],
            ack: self.received[p],
            data,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A diagnosis alarm as a device sends it: line break on channel 2 of an input module.
    pub fn line_break(appears: bool) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&1u16.to_be_bytes()); // diagnosis
        b.extend_from_slice(&0u32.to_be_bytes());
        b.extend_from_slice(&3u16.to_be_bytes());
        b.extend_from_slice(&1u16.to_be_bytes());
        b.extend_from_slice(&0x201u32.to_be_bytes());
        b.extend_from_slice(&3u32.to_be_bytes());
        b.extend_from_slice(&(0x0800u16 | 5).to_be_bytes()); // channel diagnosis, sequence 5
        b.extend_from_slice(&CHANNEL_DIAGNOSIS.to_be_bytes());
        b.extend_from_slice(&2u16.to_be_bytes());
        let specifier: u16 = if appears { 1 } else { 2 };
        b.extend_from_slice(&((1u16 << 13) | (specifier << 11)).to_be_bytes());
        b.extend_from_slice(&6u16.to_be_bytes());
        cm::block(ALARM_NOTIFICATION_LOW, 0, &b)
    }

    #[test]
    fn an_alarm_pdu_goes_both_ways() {
        let pdu = Pdu {
            frame_id: LOW,
            destination: 1,
            source: 0x10,
            kind: DATA,
            send: 0,
            ack: NONE_RECEIVED,
            data: line_break(true),
        };
        let frame = pdu.frame([2, 0, 0, 0, 0, 1], [2, 0, 0, 0, 0, 2]);
        assert_eq!(&frame[12..16], &[0x81, 0x00, 0xa0, 0x00]);
        assert_eq!(Pdu::decode(&frame).unwrap(), pdu);
        assert!(crate::rt::decode(&frame, 40).is_none(), "not cyclic data");
    }

    #[test]
    fn a_diagnosis_alarm_is_read_explained_and_acknowledged() {
        let n = notification(&line_break(true)).unwrap();
        assert!(!n.high);
        assert_eq!((n.slot, n.subslot, n.sequence()), (3, 1, 5));
        assert_eq!(
            n.text(),
            "slot 3 subslot 0x0001: diagnosis: channel 2 (input): line break — appears"
        );
        assert!(n.raised());
        assert!(!notification(&line_break(false)).unwrap().raised());
        let ack = n.ack();
        let blocks = cm::blocks(&ack).unwrap();
        assert_eq!(blocks[0].0, ALARM_ACK_LOW);
        assert_eq!(&blocks[0].2[..2], &[0, 1]);
        assert_eq!(&blocks[0].2[10..12], &(0x0805u16).to_be_bytes());
    }

    #[test]
    fn the_transport_counts_and_acknowledges() {
        let mut controller = Transport::new(1, 0x10);
        let mut device = Transport::new(0x10, 1);
        let first = device.data(LOW, line_break(true));
        assert_eq!((first.send, first.ack), (0, NONE_RECEIVED));
        let (ack, new) = controller.acknowledge(&first);
        assert!(new);
        assert_eq!(
            (ack.kind, ack.send, ack.ack, ack.destination),
            (ACK, NONE_SENT, 0, 0x10)
        );
        assert!(!controller.acknowledge(&first).1, "a repeat is not new");
        let answer = controller.data(LOW, Vec::new());
        assert_eq!((answer.send, answer.ack), (0, 0));
        assert_eq!(next(0x7fff), 0);
    }

    /// A diagnosis record: short circuit on the output submodule in slot 2.
    pub fn short_circuit() -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&0u32.to_be_bytes());
        b.extend_from_slice(&2u16.to_be_bytes());
        b.extend_from_slice(&1u16.to_be_bytes());
        b.extend_from_slice(&0x8000u16.to_be_bytes());
        b.extend_from_slice(&0u16.to_be_bytes());
        b.extend_from_slice(&EXT_CHANNEL_DIAGNOSIS.to_be_bytes());
        for v in [0x8000u16, 0x0800 | (2 << 13), 0x0001, 0x8001] {
            b.extend_from_slice(&v.to_be_bytes());
        }
        b.extend_from_slice(&0u32.to_be_bytes());
        cm::block(DIAGNOSIS_DATA, 1, &b)
    }

    #[test]
    fn a_diagnosis_record_is_read() {
        let record = short_circuit();
        let list = diagnosis(&record).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(
            list[0].text(),
            "slot 2 subslot 0x0001: submodule (output): short circuit, detail 0x8001 — appears"
        );
    }
}
