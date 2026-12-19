//! BACnet/IP field devices with points (runtime v0.55.0, F4): a controller, a room unit or a
//! meter whose objects (analog-input 3, binary-output 1 …) the project lists as points. Like the
//! Modbus field devices ([`crate::modbus_points`]) each point has its place in the device's
//! part of the process image, so the program reads `RoomTemp AT %ID1200 : REAL`.
//!
//! The bus `bacnet` in `fieldbus.json`:
//!
//! ```json
//! { "name": "RC1", "vendor": "generic", "article": "bacnet-ip", "address": "192.168.1.30",
//!   "input_offset": 1200, "output_offset": 1200,
//!   "communication": { "device_instance": 1030, "priority": 16, "on_stop": "hold" },
//!   "points": [ { "name": "RoomTemp", "direction": "input", "type": "REAL", "byte": 0,
//!                 "bacnet": { "object": "analog-input", "instance": 1 } } ] }
//! ```
//!
//! The runtime is a BACnet/IP client (ASHRAE 135 annex J, UDP 47808), written from the
//! standard's encoding rules: inputs are read every cycle with ReadPropertyMultiple, at most
//! `max_objects` properties a request (halved when the device aborts for want of segmentation),
//! or with ReadProperty one by one when the device rejects ReadPropertyMultiple. A property the
//! device answers with an error keeps its last value and makes the state `error`.
//!
//! Outputs are written with WriteProperty at the device's `priority` (default 16, the lowest,
//! so an operator's or a life safety command still wins) when the program's value changes, and
//! once after every (re)connection. When the program stops, the outputs are held (`on_stop:
//! "hold"`), or the runtime gives up its slot in the priority array (`"relinquish"`, writes
//! NULL) so the device falls back to its relinquish default. Routed devices (MS/TP behind a
//! BACnet router) are reached with `network` and `mac`.
//!
//! Change of value (runtime v0.56.0): with `"cov": true` the runtime subscribes to the input
//! objects (SubscribeCOV, unconfirmed notifications, `cov_lifetime` s, renewed at half of it)
//! and puts what the device sends into the inputs as it comes, between the cycles too. Only
//! present-value and status-flags follow a subscription; the objects are still all read every
//! ten seconds (a lost notification, a device that went away). An object the device refuses
//! is read every cycle, and the status says so. The subscriptions are taken again after the
//! device was lost and cancelled when the adapter goes.
//!
//! Status flags: `status-flags` read into a BYTE gives in-alarm %X0, fault %X1, overridden
//! %X2 and out-of-service %X3; an object in fault or out of service makes the state `error`.
//!
//! Not yet: segmentation, BBMD/foreign device registration, SubscribeCOVProperty, reading
//! STRING properties into the program.
use crate::io::{EmergencyOff, IoAdapter};
use crate::modbus_points::{get, put, type_bytes, Direction};
use serde::Deserialize;
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The BACnet/IP port.
pub const PORT: u16 = 47808;
/// Most points of one device.
pub const MAX_POINTS: usize = 1024;
/// Most properties in one ReadPropertyMultiple.
pub const MAX_OBJECTS: u16 = 64;
/// Most bytes of a device's part of the image.
pub const MAX_BYTES: u32 = 8192;
/// Most devices one scan lists.
pub const MAX_FOUND: usize = 255;

// Confirmed services.
const READ_PROPERTY: u8 = 12;
const READ_PROPERTY_MULTIPLE: u8 = 14;
const WRITE_PROPERTY: u8 = 15;
const SUBSCRIBE_COV: u8 = 5;
const CONFIRMED_COV_NOTIFICATION: u8 = 1;
const UNCONFIRMED_COV_NOTIFICATION: u8 = 2;
// Unconfirmed services.
const I_AM: u8 = 0;
const WHO_IS: u8 = 8;

/// Object types by the names the standard and EDE files give them.
pub const OBJECT_TYPES: [(&str, u16); 15] = [
    ("analog-input", 0),
    ("analog-output", 1),
    ("analog-value", 2),
    ("binary-input", 3),
    ("binary-output", 4),
    ("binary-value", 5),
    ("device", 8),
    ("multi-state-input", 13),
    ("multi-state-output", 14),
    ("multi-state-value", 19),
    ("accumulator", 23),
    ("pulse-converter", 24),
    ("integer-value", 45),
    ("large-analog-value", 46),
    ("positive-integer-value", 48),
];

/// Properties by name.
pub const PROPERTIES: [(&str, u32); 16] = [
    ("application-software-version", 12),
    ("cov-increment", 22),
    ("description", 28),
    ("event-state", 36),
    ("firmware-revision", 44),
    ("model-name", 70),
    ("object-name", 77),
    ("out-of-service", 81),
    ("present-value", 85),
    ("priority-array", 87),
    ("reliability", 103),
    ("relinquish-default", 104),
    ("status-flags", 111),
    ("units", 117),
    ("vendor-identifier", 120),
    ("vendor-name", 121),
];
const PRESENT_VALUE: u32 = 85;
const STATUS_FLAGS: u32 = 111;
const OBJECT_NAME: u32 = 77;
const MODEL_NAME: u32 = 70;
const VENDOR_NAME: u32 = 121;
const DEVICE: u16 = 8;

/// An object type from its name or number.
pub fn object_type(value: &serde_json::Value) -> Result<u16, String> {
    if let Some(n) = value.as_u64() {
        return u16::try_from(n)
            .ok()
            .filter(|n| *n < 1024)
            .ok_or_else(|| format!("object type {n} is not valid"));
    }
    let name = value.as_str().unwrap_or_default();
    OBJECT_TYPES
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, t)| *t)
        .ok_or_else(|| format!("unknown object type {value}"))
}

/// The name of an object type, or its number.
pub fn object_name(kind: u16) -> String {
    OBJECT_TYPES
        .iter()
        .find(|(_, t)| *t == kind)
        .map(|(n, _)| (*n).to_owned())
        .unwrap_or_else(|| kind.to_string())
}

/// A property from its name or number (default: present-value).
pub fn property(value: Option<&serde_json::Value>) -> Result<u32, String> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Ok(PRESENT_VALUE);
    };
    if let Some(n) = value.as_u64() {
        return u32::try_from(n)
            .ok()
            .filter(|n| *n < 4_194_304)
            .ok_or_else(|| format!("property {n} is not valid"));
    }
    let name = value.as_str().unwrap_or_default();
    PROPERTIES
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, p)| *p)
        .ok_or_else(|| format!("unknown property {value}"))
}

// ------------------------------------------------------------------------------------------
// Encoding (ASHRAE 135 clause 20.2).

/// A value with an application tag.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Boolean(bool),
    Unsigned(u64),
    Signed(i64),
    Real(f32),
    Double(f64),
    Text(String),
    Enumerated(u32),
    Object(u16, u32),
    /// A bit string, bit 0 first (status-flags: in-alarm, fault, overridden, out-of-service).
    Bits(Vec<bool>),
    /// Another application tag (octet string, date, time).
    Other(u8),
}

impl Value {
    /// As a number for the image; None for NULL, texts and other kinds.
    pub fn number(&self) -> Option<f64> {
        Some(match self {
            Value::Boolean(b) => f64::from(u8::from(*b)),
            Value::Unsigned(n) => *n as f64,
            Value::Signed(n) => *n as f64,
            Value::Real(r) => f64::from(*r),
            Value::Double(d) => *d,
            Value::Enumerated(n) => f64::from(*n),
            // Bit 0 of the string is bit 0 of the number: status-flags in a BYTE gives
            // in-alarm %X0, fault %X1, overridden %X2, out-of-service %X3.
            Value::Bits(bits) => bits
                .iter()
                .take(32)
                .enumerate()
                .filter(|(_, b)| **b)
                .map(|(i, _)| f64::from(1u32 << i))
                .sum(),
            _ => return None,
        })
    }
}

/// How an output's value is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Encoding {
    Real,
    Double,
    Unsigned,
    Signed,
    Enumerated,
    Boolean,
}

impl Encoding {
    /// What the present value of an object type is.
    pub fn of(object: u16) -> Self {
        match object {
            3..=5 => Encoding::Enumerated,
            13 | 14 | 19 | 23 | 48 => Encoding::Unsigned,
            45 => Encoding::Signed,
            46 => Encoding::Double,
            _ => Encoding::Real,
        }
    }
    pub fn value(self, value: f64) -> Value {
        let int = |min: f64, max: f64| {
            if value.is_nan() {
                0.0
            } else {
                value.round().clamp(min, max)
            }
        };
        match self {
            Encoding::Real => Value::Real(value as f32),
            Encoding::Double => Value::Double(value),
            Encoding::Unsigned => Value::Unsigned(int(0.0, 4294967295.0) as u64),
            Encoding::Signed => Value::Signed(int(-2147483648.0, 2147483647.0) as i64),
            Encoding::Enumerated => Value::Enumerated(int(0.0, 4294967295.0) as u32),
            Encoding::Boolean => Value::Boolean(value != 0.0 && !value.is_nan()),
        }
    }
}

fn header(out: &mut Vec<u8>, number: u8, context: bool, len: usize) {
    let class = if context { 0x08 } else { 0 };
    let first = if number <= 14 { number << 4 } else { 0xF0 };
    if len <= 4 {
        out.push(first | class | len as u8);
        if number > 14 {
            out.push(number);
        }
    } else {
        out.push(first | class | 5);
        if number > 14 {
            out.push(number);
        }
        if len <= 253 {
            out.push(len as u8);
        } else if len <= 0xFFFF {
            out.push(254);
            out.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            out.push(255);
            out.extend_from_slice(&(len as u32).to_be_bytes());
        }
    }
}

fn unsigned_bytes(value: u64) -> Vec<u8> {
    let bytes = value.to_be_bytes();
    let skip = bytes.iter().take(7).take_while(|b| **b == 0).count();
    bytes[skip..].to_vec()
}

fn signed_bytes(value: i64) -> Vec<u8> {
    let bytes = value.to_be_bytes();
    let mut skip = 0;
    while skip < 7
        && ((bytes[skip] == 0 && bytes[skip + 1] & 0x80 == 0)
            || (bytes[skip] == 0xFF && bytes[skip + 1] & 0x80 != 0))
    {
        skip += 1;
    }
    bytes[skip..].to_vec()
}

fn object_id(kind: u16, instance: u32) -> [u8; 4] {
    ((u32::from(kind) << 22) | (instance & 0x3F_FFFF)).to_be_bytes()
}

pub fn context_unsigned(out: &mut Vec<u8>, tag: u8, value: u64) {
    let bytes = unsigned_bytes(value);
    header(out, tag, true, bytes.len());
    out.extend_from_slice(&bytes);
}

pub fn context_object(out: &mut Vec<u8>, tag: u8, kind: u16, instance: u32) {
    header(out, tag, true, 4);
    out.extend_from_slice(&object_id(kind, instance));
}

pub fn opening(out: &mut Vec<u8>, tag: u8) {
    out.push((tag << 4) | 0x0E);
}

pub fn closing(out: &mut Vec<u8>, tag: u8) {
    out.push((tag << 4) | 0x0F);
}

/// A value with its application tag.
pub fn application(out: &mut Vec<u8>, value: &Value) {
    match value {
        Value::Null => out.push(0x00),
        Value::Boolean(b) => out.push(0x10 | u8::from(*b)),
        Value::Unsigned(n) => {
            let bytes = unsigned_bytes(*n);
            header(out, 2, false, bytes.len());
            out.extend_from_slice(&bytes);
        }
        Value::Signed(n) => {
            let bytes = signed_bytes(*n);
            header(out, 3, false, bytes.len());
            out.extend_from_slice(&bytes);
        }
        Value::Real(r) => {
            header(out, 4, false, 4);
            out.extend_from_slice(&r.to_be_bytes());
        }
        Value::Double(d) => {
            header(out, 5, false, 8);
            out.extend_from_slice(&d.to_be_bytes());
        }
        Value::Text(text) => {
            header(out, 7, false, text.len() + 1);
            out.push(0); // UTF-8
            out.extend_from_slice(text.as_bytes());
        }
        Value::Enumerated(n) => {
            let bytes = unsigned_bytes(u64::from(*n));
            header(out, 9, false, bytes.len());
            out.extend_from_slice(&bytes);
        }
        Value::Object(kind, instance) => {
            header(out, 12, false, 4);
            out.extend_from_slice(&object_id(*kind, *instance));
        }
        Value::Bits(bits) => {
            let bytes = bits.len().div_ceil(8);
            header(out, 8, false, bytes + 1);
            out.push((bytes * 8 - bits.len()) as u8);
            for chunk in bits.chunks(8) {
                out.push(
                    chunk
                        .iter()
                        .enumerate()
                        .filter(|(_, b)| **b)
                        .map(|(i, _)| 0x80u8 >> i)
                        .sum(),
                );
            }
        }
        Value::Other(tag) => header(out, *tag, false, 0),
    }
}

/// A tag read from the data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tag {
    pub number: u8,
    pub context: bool,
    pub len: usize,
    pub opening: bool,
    pub closing: bool,
}

/// Reads tags and values.
pub struct Reader<'a> {
    data: &'a [u8],
    pub at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }
    pub fn done(&self) -> bool {
        self.at >= self.data.len()
    }
    fn byte(&mut self) -> Result<u8, String> {
        let b = *self.data.get(self.at).ok_or("the answer ends too early")?;
        self.at += 1;
        Ok(b)
    }
    fn bytes(&mut self, n: usize) -> Result<&'a [u8], String> {
        let part = self
            .data
            .get(self.at..self.at + n)
            .ok_or("the answer ends too early")?;
        self.at += n;
        Ok(part)
    }
    pub fn peek(&mut self) -> Result<Tag, String> {
        let at = self.at;
        let tag = self.tag();
        self.at = at;
        tag
    }
    pub fn tag(&mut self) -> Result<Tag, String> {
        let first = self.byte()?;
        let mut number = first >> 4;
        let context = first & 0x08 != 0;
        let lvt = first & 0x07;
        if number == 15 {
            number = self.byte()?;
        }
        let (opening, closing) = (context && lvt == 6, context && lvt == 7);
        let len = if opening || closing {
            0
        } else if lvt == 5 {
            match self.byte()? {
                254 => usize::from(u16::from_be_bytes([self.byte()?, self.byte()?])),
                255 => {
                    let b = self.bytes(4)?;
                    u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize
                }
                n => usize::from(n),
            }
        } else {
            usize::from(lvt)
        };
        Ok(Tag {
            number,
            context,
            len,
            opening,
            closing,
        })
    }
    fn uint(&mut self, len: usize) -> Result<u64, String> {
        if len == 0 || len > 8 {
            return Err(format!("an unsigned value of {len} bytes"));
        }
        Ok(self
            .bytes(len)?
            .iter()
            .fold(0u64, |v, b| (v << 8) | u64::from(*b)))
    }
    /// A context tag `tag` with an unsigned value.
    pub fn context_unsigned(&mut self, tag: u8) -> Result<u64, String> {
        let t = self.tag()?;
        if !t.context || t.number != tag || t.opening || t.closing {
            return Err(format!("expected context tag {tag}"));
        }
        self.uint(t.len)
    }
    /// A context tag `tag` with an object identifier.
    pub fn context_object(&mut self, tag: u8) -> Result<(u16, u32), String> {
        let t = self.tag()?;
        if !t.context || t.number != tag || t.len != 4 {
            return Err(format!(
                "expected an object identifier in context tag {tag}"
            ));
        }
        let id = self.uint(4)? as u32;
        Ok(((id >> 22) as u16, id & 0x3F_FFFF))
    }
    /// An optional context tag `tag` with an unsigned value.
    pub fn optional_unsigned(&mut self, tag: u8) -> Result<Option<u64>, String> {
        if self.done() {
            return Ok(None);
        }
        let t = self.peek()?;
        if t.context && t.number == tag && !t.opening && !t.closing {
            return self.context_unsigned(tag).map(Some);
        }
        Ok(None)
    }
    pub fn expect_opening(&mut self, tag: u8) -> Result<(), String> {
        let t = self.tag()?;
        if t.opening && t.number == tag {
            Ok(())
        } else {
            Err(format!("expected opening tag {tag}"))
        }
    }
    pub fn expect_closing(&mut self, tag: u8) -> Result<(), String> {
        let t = self.tag()?;
        if t.closing && t.number == tag {
            Ok(())
        } else {
            Err(format!("expected closing tag {tag}"))
        }
    }
    /// One application-tagged value.
    pub fn value(&mut self) -> Result<Value, String> {
        let t = self.tag()?;
        if t.context {
            return Err("expected an application tag".into());
        }
        Ok(match t.number {
            0 => Value::Null,
            1 => Value::Boolean(t.len != 0),
            2 => Value::Unsigned(self.uint(t.len)?),
            3 => {
                let raw = self.uint(t.len)?;
                let shift = 64 - 8 * t.len as u32;
                Value::Signed(((raw << shift) as i64) >> shift)
            }
            4 if t.len == 4 => {
                let b = self.bytes(4)?;
                Value::Real(f32::from_be_bytes([b[0], b[1], b[2], b[3]]))
            }
            5 if t.len == 8 => {
                let b = self.bytes(8)?;
                Value::Double(f64::from_be_bytes(b.try_into().unwrap_or_default()))
            }
            7 => {
                let b = self.bytes(t.len)?;
                match b.split_first() {
                    // UTF-8 (and ANSI X3.4); ISO 8859-1 byte for byte.
                    Some((0, rest)) => Value::Text(String::from_utf8_lossy(rest).into_owned()),
                    Some((5, rest)) => Value::Text(rest.iter().map(|&c| c as char).collect()),
                    _ => Value::Other(7),
                }
            }
            8 if t.len > 0 => {
                let b = self.bytes(t.len)?;
                let unused = usize::from(b[0].min(7));
                let count = (b.len() - 1) * 8 - if b.len() > 1 { unused } else { 0 };
                Value::Bits(
                    (0..count)
                        .map(|i| b[1 + i / 8] & (0x80 >> (i % 8)) != 0)
                        .collect(),
                )
            }
            9 => Value::Enumerated(self.uint(t.len)? as u32),
            12 if t.len == 4 => {
                let id = self.uint(4)? as u32;
                Value::Object((id >> 22) as u16, id & 0x3F_FFFF)
            }
            other => {
                self.bytes(t.len)?;
                Value::Other(other)
            }
        })
    }
    /// Skips to the closing tag `tag`, over nested constructed data.
    pub fn skip_to_closing(&mut self, tag: u8) -> Result<(), String> {
        let mut depth = 0usize;
        loop {
            let t = self.tag()?;
            if t.opening {
                depth += 1;
            } else if t.closing {
                if depth == 0 {
                    return if t.number == tag {
                        Ok(())
                    } else {
                        Err(format!("expected closing tag {tag}"))
                    };
                }
                depth -= 1;
            } else if !(!t.context && t.number == 1) {
                // Application booleans carry their value in the tag.
                self.bytes(t.len)?;
            }
        }
    }
}

/// A device reached through a BACnet router: its network and its MAC on that network.
pub type Route = (u16, Vec<u8>);

fn npdu(expecting_reply: bool, route: Option<&Route>) -> Vec<u8> {
    let mut out = vec![
        0x01,
        if expecting_reply { 0x04 } else { 0 } | if route.is_some() { 0x20 } else { 0 },
    ];
    if let Some((network, mac)) = route {
        out.extend_from_slice(&network.to_be_bytes());
        out.push(mac.len() as u8);
        out.extend_from_slice(mac);
        out.push(255); // hop count
    }
    out
}

/// A BACnet/IP frame: BVLC (unicast 0x0A or broadcast 0x0B) around NPDU and APDU.
pub fn frame(
    broadcast: bool,
    expecting_reply: bool,
    route: Option<&Route>,
    apdu: &[u8],
) -> Vec<u8> {
    let mut body = npdu(expecting_reply, route);
    body.extend_from_slice(apdu);
    let mut out = vec![0x81, if broadcast { 0x0B } else { 0x0A }];
    out.extend_from_slice(&((body.len() + 4) as u16).to_be_bytes());
    out.extend_from_slice(&body);
    out
}

/// A received frame: where it came from on a remote network (SNET/SADR), and its APDU.
#[derive(Debug, PartialEq)]
pub struct Received<'a> {
    pub source: Option<Route>,
    pub apdu: &'a [u8],
}

/// Takes BVLC and NPDU off a frame; None for what is not an APDU (network layer messages,
/// BVLC results).
pub fn received(data: &[u8]) -> Option<Received<'_>> {
    if data.len() < 6 || data[0] != 0x81 {
        return None;
    }
    let length = usize::from(u16::from_be_bytes([data[2], data[3]]));
    let data = data.get(..length.min(data.len()))?;
    let mut at = match data[1] {
        0x0A | 0x0B => 4,
        0x04 => 10, // Forwarded-NPDU: the original source's address first
        _ => return None,
    };
    if *data.get(at)? != 0x01 {
        return None;
    }
    let control = *data.get(at + 1)?;
    at += 2;
    if control & 0x80 != 0 {
        return None;
    }
    if control & 0x20 != 0 {
        let len = usize::from(*data.get(at + 2)?);
        at += 3 + len;
    }
    let mut source = None;
    if control & 0x08 != 0 {
        let network = u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]);
        let len = usize::from(*data.get(at + 2)?);
        source = Some((network, data.get(at + 3..at + 3 + len)?.to_vec()));
        at += 3 + len;
    }
    if control & 0x20 != 0 {
        at += 1; // hop count
    }
    Some(Received {
        source,
        apdu: data.get(at..)?,
    })
}

/// A confirmed request's APDU: no segmentation, answers up to 1476 bytes.
pub fn confirmed(invoke: u8, service: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![0x00, 0x05, invoke, service];
    out.extend_from_slice(body);
    out
}

/// What a property is: object, instance, property and array index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub object: u16,
    pub instance: u32,
    pub property: u32,
    pub index: Option<u32>,
}

impl Target {
    pub fn present_value(object: u16, instance: u32) -> Self {
        Self {
            object,
            instance,
            property: PRESENT_VALUE,
            index: None,
        }
    }
    fn text(&self) -> String {
        let property = PROPERTIES
            .iter()
            .find(|(_, p)| *p == self.property)
            .map(|(n, _)| (*n).to_owned())
            .unwrap_or_else(|| self.property.to_string());
        format!("{} {} {property}", object_name(self.object), self.instance)
    }
}

pub fn read_property_body(target: &Target) -> Vec<u8> {
    let mut out = Vec::new();
    context_object(&mut out, 0, target.object, target.instance);
    context_unsigned(&mut out, 1, u64::from(target.property));
    if let Some(index) = target.index {
        context_unsigned(&mut out, 2, u64::from(index));
    }
    out
}

/// A ReadPropertyMultiple body: neighbouring targets of one object in one specification.
pub fn read_multiple_body(targets: &[Target]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut n = 0;
    while n < targets.len() {
        let first = targets[n];
        context_object(&mut out, 0, first.object, first.instance);
        opening(&mut out, 1);
        while n < targets.len()
            && targets[n].object == first.object
            && targets[n].instance == first.instance
        {
            context_unsigned(&mut out, 0, u64::from(targets[n].property));
            if let Some(index) = targets[n].index {
                context_unsigned(&mut out, 1, u64::from(index));
            }
            n += 1;
        }
        closing(&mut out, 1);
    }
    out
}

pub fn write_property_body(target: &Target, value: &Value, priority: Option<u8>) -> Vec<u8> {
    let mut out = read_property_body(target);
    opening(&mut out, 3);
    application(&mut out, value);
    closing(&mut out, 3);
    if let Some(priority) = priority {
        context_unsigned(&mut out, 4, u64::from(priority));
    }
    out
}

/// A SubscribeCOV body; without a lifetime it cancels the subscription.
pub fn subscribe_cov_body(
    process: u32,
    object: u16,
    instance: u32,
    lifetime: Option<u32>,
) -> Vec<u8> {
    let mut out = Vec::new();
    context_unsigned(&mut out, 0, u64::from(process));
    context_object(&mut out, 1, object, instance);
    if let Some(lifetime) = lifetime {
        // issueConfirmedNotifications FALSE: the device sends unconfirmed notifications.
        header(&mut out, 2, true, 1);
        out.push(0);
        context_unsigned(&mut out, 3, u64::from(lifetime));
    }
    out
}

/// A change of value notification (confirmed or unconfirmed).
#[derive(Clone, Debug, PartialEq)]
pub struct Notification {
    pub process: u32,
    pub device: (u16, u32),
    pub object: (u16, u32),
    pub remaining: u64,
    /// Property, array index and value.
    pub values: Vec<(u32, Option<u32>, Value)>,
}

impl Notification {
    pub fn parse(body: &[u8]) -> Result<Self, String> {
        let mut r = Reader::new(body);
        let process = r.context_unsigned(0)? as u32;
        let device = r.context_object(1)?;
        let object = r.context_object(2)?;
        let remaining = r.context_unsigned(3)?;
        r.expect_opening(4)?;
        let mut values = Vec::new();
        loop {
            let t = r.peek()?;
            if t.closing && t.number == 4 {
                r.tag()?;
                break;
            }
            let property = r.context_unsigned(0)? as u32;
            let index = r.optional_unsigned(1)?.map(|i| i as u32);
            r.expect_opening(2)?;
            let first = r.peek()?;
            let value = if first.context || (first.closing && first.number == 2) {
                Value::Null
            } else {
                r.value()?
            };
            r.skip_to_closing(2)?;
            r.optional_unsigned(3)?;
            values.push((property, index, value));
        }
        Ok(Self {
            process,
            device,
            object,
            remaining,
            values,
        })
    }

    pub fn body(&self) -> Vec<u8> {
        let mut out = Vec::new();
        context_unsigned(&mut out, 0, u64::from(self.process));
        context_object(&mut out, 1, self.device.0, self.device.1);
        context_object(&mut out, 2, self.object.0, self.object.1);
        context_unsigned(&mut out, 3, self.remaining);
        opening(&mut out, 4);
        for (property, index, value) in &self.values {
            context_unsigned(&mut out, 0, u64::from(*property));
            if let Some(index) = index {
                context_unsigned(&mut out, 1, u64::from(*index));
            }
            opening(&mut out, 2);
            application(&mut out, value);
            closing(&mut out, 2);
        }
        closing(&mut out, 4);
        out
    }
}

/// The value of a ReadProperty-ACK.
pub fn read_property_ack(data: &[u8]) -> Result<Value, String> {
    let mut r = Reader::new(data);
    r.context_object(0)?;
    r.context_unsigned(1)?;
    r.optional_unsigned(2)?;
    r.expect_opening(3)?;
    let value = r.value()?;
    Ok(value)
}

/// The results of a ReadPropertyMultiple-ACK, in the order of the targets asked for.
pub fn read_multiple_ack(
    data: &[u8],
    targets: &[Target],
) -> Result<Vec<Result<Value, String>>, String> {
    let mut r = Reader::new(data);
    let mut results = Vec::with_capacity(targets.len());
    while !r.done() {
        let (object, instance) = r.context_object(0)?;
        r.expect_opening(1)?;
        loop {
            let t = r.peek()?;
            if t.closing && t.number == 1 {
                r.tag()?;
                break;
            }
            let property = r.context_unsigned(2)? as u32;
            let index = r.optional_unsigned(3)?.map(|i| i as u32);
            let target = targets
                .get(results.len())
                .ok_or("the device answered more properties than asked for")?;
            if (
                target.object,
                target.instance,
                target.property,
                target.index,
            ) != (object, instance, property, index)
            {
                return Err(format!(
                    "the device answered {} for {}",
                    Target {
                        object,
                        instance,
                        property,
                        index
                    }
                    .text(),
                    target.text()
                ));
            }
            let t = r.tag()?;
            if t.opening && t.number == 4 {
                let value = r.value()?;
                r.skip_to_closing(4)?;
                results.push(Ok(value));
            } else if t.opening && t.number == 5 {
                let class = r.value()?;
                let code = r.value()?;
                r.expect_closing(5)?;
                results.push(Err(error_text(&class, &code)));
            } else {
                return Err("a property result without value or error".into());
            }
        }
    }
    if results.len() != targets.len() {
        return Err(format!(
            "the device answered {} of {} properties",
            results.len(),
            targets.len()
        ));
    }
    Ok(results)
}

/// The text of an error class and code.
pub fn error_text(class: &Value, code: &Value) -> String {
    let (Value::Enumerated(class), Value::Enumerated(code)) = (class, code) else {
        return "an error".into();
    };
    let code_text = match code {
        2 => "configuration-in-progress",
        9 => "invalid-data-type",
        25 => "operational-problem",
        31 => "unknown-object",
        32 => "unknown-property",
        37 => "value-out-of-range",
        40 => "write-access-denied",
        42 => "invalid-array-index",
        44 => "not-cov-property",
        _ => "",
    };
    let class_text = match class {
        0 => "device",
        1 => "object",
        2 => "property",
        3 => "resources",
        4 => "security",
        5 => "services",
        7 => "communication",
        _ => "",
    };
    match (class_text, code_text) {
        ("", "") => format!("error class {class} code {code}"),
        (class, "") => format!("{class} error {code}"),
        (_, code) => code.to_owned(),
    }
}

fn reject_text(reason: u8) -> String {
    match reason {
        1 => "rejected: buffer overflow".into(),
        2 => "rejected: inconsistent parameters".into(),
        3 => "rejected: invalid parameter data type".into(),
        4 => "rejected: invalid tag".into(),
        5 => "rejected: missing required parameter".into(),
        6 => "rejected: parameter out of range".into(),
        9 => "rejected: unrecognized service".into(),
        n => format!("rejected (reason {n})"),
    }
}

fn abort_text(reason: u8) -> String {
    match reason {
        1 => "aborted: buffer overflow".into(),
        4 => "aborted: segmentation not supported".into(),
        n => format!("aborted (reason {n})"),
    }
}

/// Why a confirmed request did not succeed.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// No answer, or a socket error: the device is lost.
    Link(String),
    /// A BACnet error (class, code).
    Error(Value, Value),
    Reject(u8),
    Abort(u8),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Link(text) => write!(f, "{text}"),
            Failure::Error(class, code) => write!(f, "{}", error_text(class, code)),
            Failure::Reject(reason) => write!(f, "{}", reject_text(*reason)),
            Failure::Abort(reason) => write!(f, "{}", abort_text(*reason)),
        }
    }
}

impl Failure {
    /// The device does not know ReadPropertyMultiple.
    fn unknown_service(&self) -> bool {
        matches!(self, Failure::Reject(9))
            || matches!(self, Failure::Error(Value::Enumerated(5), _))
    }
    /// The answer would not fit in one APDU.
    fn too_long(&self) -> bool {
        matches!(
            self,
            Failure::Abort(1) | Failure::Abort(4) | Failure::Reject(1)
        )
    }
}

/// `host` or `host:port`, the port 47808 by default.
pub fn resolve(address: &str) -> Result<SocketAddr, String> {
    let address = address.trim();
    let with_port = if address.parse::<SocketAddr>().is_ok()
        || address
            .rsplit_once(':')
            .is_some_and(|(h, p)| !h.contains(':') && p.parse::<u16>().is_ok())
    {
        address.to_owned()
    } else {
        format!("{address}:{PORT}")
    };
    with_port
        .to_socket_addrs()
        .map_err(|e| format!("{address}: {e}"))?
        .next()
        .ok_or_else(|| format!("{address}: no address"))
}

/// A client of one device.
pub struct Client {
    socket: UdpSocket,
    peer: SocketAddr,
    route: Option<Route>,
    invoke: u8,
    timeout: Duration,
    /// Change of value notifications received and not yet taken.
    notifications: Vec<Notification>,
}

/// Most notifications a client keeps until they are taken.
const MAX_NOTIFICATIONS: usize = 4096;

impl Client {
    pub fn new(peer: SocketAddr, route: Option<Route>, timeout: Duration) -> Result<Self, String> {
        let local: SocketAddr = if peer.is_ipv4() {
            "0.0.0.0:0".parse().unwrap()
        } else {
            "[::]:0".parse().unwrap()
        };
        let socket = UdpSocket::bind(local).map_err(|e| e.to_string())?;
        Ok(Self {
            socket,
            peer,
            route,
            invoke: 0,
            timeout,
            notifications: Vec::new(),
        })
    }

    /// Keeps a change of value notification from the device (and acknowledges a confirmed
    /// one); false for anything else.
    fn notice(&mut self, apdu: &[u8], source: Option<Route>, from: SocketAddr) -> bool {
        let (body, invoke) = match apdu {
            [0x10, UNCONFIRMED_COV_NOTIFICATION, body @ ..] => (body, None),
            [first, _, invoke, CONFIRMED_COV_NOTIFICATION, body @ ..] if first >> 4 == 0 => {
                (body, Some(*invoke))
            }
            _ => return false,
        };
        if let Some(invoke) = invoke {
            let ack = frame(
                false,
                false,
                source.as_ref(),
                &[0x20, invoke, CONFIRMED_COV_NOTIFICATION],
            );
            let _ = self.socket.send_to(&ack, from);
        }
        if let Ok(n) = Notification::parse(body) {
            if self.notifications.len() < MAX_NOTIFICATIONS {
                self.notifications.push(n);
            }
        }
        true
    }

    /// Receives notifications until `until`.
    pub fn listen(&mut self, until: Instant) {
        let mut buffer = [0u8; 1600];
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            let _ = self
                .socket
                .set_read_timeout(Some(left.max(Duration::from_millis(1))));
            let Ok((n, from)) = self.socket.recv_from(&mut buffer) else {
                if Instant::now() >= until {
                    return;
                }
                continue;
            };
            if from.ip() != self.peer.ip() {
                continue;
            }
            if let Some(Received { apdu, source }) = received(&buffer[..n]) {
                let apdu = apdu.to_vec();
                self.notice(&apdu, source, from);
            }
        }
    }

    pub fn take_notifications(&mut self) -> Vec<Notification> {
        std::mem::take(&mut self.notifications)
    }

    /// Subscribes to the changes of an object for `lifetime` seconds; None cancels.
    pub fn subscribe_cov(
        &mut self,
        process: u32,
        object: u16,
        instance: u32,
        lifetime: Option<u32>,
    ) -> Result<(), Failure> {
        self.request(
            SUBSCRIBE_COV,
            &subscribe_cov_body(process, object, instance, lifetime),
        )
        .map(|_| ())
    }

    /// Sends a confirmed request and waits for its answer (one more try after a timeout).
    /// Ok(None) for a SimpleACK, Ok(Some(data)) for a ComplexACK.
    pub fn request(&mut self, service: u8, body: &[u8]) -> Result<Option<Vec<u8>>, Failure> {
        self.invoke = self.invoke.wrapping_add(1);
        let invoke = self.invoke;
        let packet = frame(
            false,
            true,
            self.route.as_ref(),
            &confirmed(invoke, service, body),
        );
        let mut buffer = [0u8; 1600];
        for _ in 0..2 {
            self.socket
                .send_to(&packet, self.peer)
                .map_err(|e| Failure::Link(e.to_string()))?;
            let deadline = Instant::now() + self.timeout;
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                let _ = self
                    .socket
                    .set_read_timeout(Some(left.max(Duration::from_millis(1))));
                let (n, from) = match self.socket.recv_from(&mut buffer) {
                    Ok(answer) => answer,
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                        ) =>
                    {
                        break
                    }
                    // Windows reports an ICMP port unreachable as a reset on the next read.
                    Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => continue,
                    Err(e) => return Err(Failure::Link(e.to_string())),
                };
                if from.ip() != self.peer.ip() {
                    continue;
                }
                let Some(Received { apdu, source }) = received(&buffer[..n]) else {
                    continue;
                };
                let apdu = apdu.to_vec();
                if self.notice(&apdu, source, from) {
                    continue;
                }
                if apdu.len() < 3 || apdu[1] != invoke {
                    continue;
                }
                return match apdu[0] >> 4 {
                    2 => Ok(None),
                    3 if apdu[0] & 0x08 != 0 => Err(Failure::Abort(4)),
                    3 => Ok(Some(apdu.get(3..).unwrap_or_default().to_vec())),
                    5 => {
                        let mut r = Reader::new(&apdu[3..]);
                        let class = r.value().unwrap_or(Value::Null);
                        let code = r.value().unwrap_or(Value::Null);
                        Err(Failure::Error(class, code))
                    }
                    6 => Err(Failure::Reject(apdu[2])),
                    7 => Err(Failure::Abort(apdu[2])),
                    _ => continue,
                };
            }
        }
        Err(Failure::Link(format!(
            "no answer within {} ms",
            self.timeout.as_millis()
        )))
    }

    pub fn read_property(&mut self, target: &Target) -> Result<Value, Failure> {
        let data = self.request(READ_PROPERTY, &read_property_body(target))?;
        read_property_ack(&data.unwrap_or_default()).map_err(Failure::Link)
    }

    pub fn read_multiple(
        &mut self,
        targets: &[Target],
    ) -> Result<Vec<Result<Value, String>>, Failure> {
        let data = self.request(READ_PROPERTY_MULTIPLE, &read_multiple_body(targets))?;
        read_multiple_ack(&data.unwrap_or_default(), targets).map_err(Failure::Link)
    }

    pub fn write_property(
        &mut self,
        target: &Target,
        value: &Value,
        priority: Option<u8>,
    ) -> Result<(), Failure> {
        self.request(
            WRITE_PROPERTY,
            &write_property_body(target, value, priority),
        )
        .map(|_| ())
    }
}

// ------------------------------------------------------------------------------------------
// Points.

/// Where a point is on the device (the description's `[point.bacnet]`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    /// `analog-input` … or the type's number.
    pub object: serde_json::Value,
    pub instance: u32,
    /// Default present-value.
    #[serde(default)]
    pub property: Option<serde_json::Value>,
    #[serde(default)]
    pub index: Option<u32>,
    /// The output's priority (1–16) instead of the device's.
    #[serde(default)]
    pub priority: Option<u8>,
    /// How an output is written, when not as the object type's present value.
    #[serde(default)]
    pub value: Option<Encoding>,
}

/// One point and its place in the device's part of the image.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub name: String,
    pub direction: Direction,
    #[serde(rename = "type")]
    pub kind: String,
    pub byte: u32,
    #[serde(default)]
    pub bit: u8,
    #[serde(default)]
    pub scale: Option<f64>,
    #[serde(default)]
    pub offset: Option<f64>,
    pub bacnet: Reference,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OnStop {
    #[default]
    Hold,
    Relinquish,
}

/// How the device is reached and written.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Communication {
    /// The device object's instance; scanning shows it, the runtime does not need it.
    #[serde(default)]
    pub device_instance: Option<u32>,
    /// A device behind a BACnet router: its network number and its MAC address there (hex,
    /// for example "05" for MS/TP station 5).
    #[serde(default)]
    pub network: Option<u16>,
    #[serde(default)]
    pub mac: Option<String>,
    #[serde(default = "lowest_priority")]
    pub priority: u8,
    #[serde(default)]
    pub on_stop: OnStop,
    #[serde(default = "max_objects")]
    pub max_objects: u16,
    #[serde(default = "yes")]
    pub read_multiple: bool,
    /// Subscribes to the changes of the input objects (SubscribeCOV) instead of reading them
    /// every cycle; objects the device refuses are read as before.
    #[serde(default)]
    pub cov: bool,
    /// How long a subscription lasts (s); it is renewed at half of it.
    #[serde(default = "cov_lifetime")]
    pub cov_lifetime: u32,
}

fn cov_lifetime() -> u32 {
    300
}

fn lowest_priority() -> u8 {
    16
}
fn max_objects() -> u16 {
    20
}
fn yes() -> bool {
    true
}

impl Default for Communication {
    fn default() -> Self {
        serde_json::from_value(serde_json::json!({})).unwrap()
    }
}

impl Communication {
    /// The route to a device behind a router.
    pub fn route(&self) -> Result<Option<Route>, String> {
        match (&self.network, &self.mac) {
            (None, None) => Ok(None),
            (Some(network), Some(mac)) => {
                let mac = mac
                    .trim()
                    .trim_start_matches("0x")
                    .replace([':', ' ', '-'], "");
                if mac.is_empty() || mac.len() % 2 != 0 || mac.len() > 14 {
                    return Err(format!("mac {mac:?} must be 1–7 bytes in hex"));
                }
                let bytes = (0..mac.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&mac[i..i + 2], 16))
                    .collect::<Result<Vec<u8>, _>>()
                    .map_err(|_| format!("mac {mac:?} is not hex"))?;
                if *network == 0 || *network == 0xFFFF {
                    return Err(format!("network {network} is not a remote network"));
                }
                Ok(Some((*network, bytes)))
            }
            _ => Err("a routed device needs both network and mac".into()),
        }
    }
}

/// A point resolved: its target, priority and encoding.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    pub point: Point,
    pub target: Target,
    pub priority: u8,
    pub encoding: Encoding,
}

impl Resolved {
    fn scale(&self) -> f64 {
        self.point.scale.unwrap_or(1.0)
    }
    fn offset(&self) -> f64 {
        self.point.offset.unwrap_or(0.0)
    }
    /// Puts what the device reports into the image.
    pub fn store(&self, raw: f64, image: &mut [u8]) {
        let p = &self.point;
        put(
            &p.kind,
            p.byte,
            p.bit,
            raw * self.scale() + self.offset(),
            image,
        );
    }
    /// The value to write from the image.
    pub fn load(&self, image: &[u8]) -> Value {
        let p = &self.point;
        let value = (get(&p.kind, p.byte, p.bit, image) - self.offset()) / self.scale();
        self.encoding.value(value)
    }
}

/// A device's points and how to reach them, checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    pub communication: Communication,
    pub route: Option<Route>,
    pub points: Vec<Resolved>,
}

impl Setup {
    /// From the bus a device brings: `{"communication": {...}, "points": [...]}`.
    pub fn parse(value: &serde_json::Value) -> Result<Self, String> {
        let communication: Communication = match value.get("communication") {
            Some(c) if !c.is_null() => {
                serde_json::from_value(c.clone()).map_err(|e| format!("communication: {e}"))?
            }
            _ => Communication::default(),
        };
        if !(1..=16).contains(&communication.priority) {
            return Err("priority must be 1–16".into());
        }
        if !(1..=MAX_OBJECTS).contains(&communication.max_objects) {
            return Err(format!("max_objects must be 1–{MAX_OBJECTS}"));
        }
        if !(30..=86_400).contains(&communication.cov_lifetime) {
            return Err("cov_lifetime must be 30–86400 s".into());
        }
        if communication.device_instance.is_some_and(|i| i > 4_194_302) {
            return Err("device_instance must be 0–4194302".into());
        }
        let route = communication.route()?;
        let points: Vec<Point> =
            serde_json::from_value(value.get("points").cloned().unwrap_or_default())
                .map_err(|e| format!("points: {e}"))?;
        if points.is_empty() || points.len() > MAX_POINTS {
            return Err(format!("a device has 1–{MAX_POINTS} points"));
        }
        let mut names = std::collections::BTreeSet::new();
        let mut resolved = Vec::with_capacity(points.len());
        for point in points {
            let at = format!("point {}", point.name);
            let size = type_bytes(&point.kind)
                .ok_or_else(|| format!("{at}: type {} cannot be a point", point.kind))?;
            if size == 0 && point.bit > 7 {
                return Err(format!("{at}: bit {} is not in a byte", point.bit));
            }
            if size > 0 && point.byte % size != 0 {
                return Err(format!(
                    "{at}: byte {} is not a multiple of {size}",
                    point.byte
                ));
            }
            if point.byte + size.max(1) > MAX_BYTES {
                return Err(format!(
                    "{at}: byte {} is outside the device's part",
                    point.byte
                ));
            }
            if !names.insert((point.name.clone(), point.direction == Direction::Output)) {
                return Err(format!("{at} is there twice"));
            }
            if point.scale.is_some_and(|s| s == 0.0 || !s.is_finite())
                || point.offset.is_some_and(|o| !o.is_finite())
            {
                return Err(format!(
                    "{at}: scale and offset must be numbers, scale not 0"
                ));
            }
            let reference = &point.bacnet;
            let object = object_type(&reference.object).map_err(|e| format!("{at}: {e}"))?;
            if reference.instance > 4_194_302 {
                return Err(format!("{at}: instance must be 0–4194302"));
            }
            let property =
                property(reference.property.as_ref()).map_err(|e| format!("{at}: {e}"))?;
            if reference.priority.is_some_and(|p| !(1..=16).contains(&p)) {
                return Err(format!("{at}: priority must be 1–16"));
            }
            if point.direction == Direction::Output
                && matches!(object, 0 | 3 | 13 | 8)
                && property == PRESENT_VALUE
            {
                return Err(format!(
                    "{at}: the present value of an {} is not written",
                    object_name(object)
                ));
            }
            let encoding = reference.value.unwrap_or(Encoding::of(object));
            resolved.push(Resolved {
                target: Target {
                    object,
                    instance: reference.instance,
                    property,
                    index: reference.index,
                },
                priority: reference.priority.unwrap_or(communication.priority),
                encoding,
                point,
            });
        }
        Ok(Self {
            communication,
            route,
            points: resolved,
        })
    }

    /// The bytes of the device's input and output parts.
    pub fn sizes(&self) -> (usize, usize) {
        let mut sizes = (0usize, 0usize);
        for r in &self.points {
            let end = (r.point.byte + type_bytes(&r.point.kind).unwrap_or(0).max(1)) as usize;
            let size = match r.point.direction {
                Direction::Input => &mut sizes.0,
                Direction::Output => &mut sizes.1,
            };
            *size = (*size).max(end);
        }
        sizes
    }
}

#[derive(Default)]
struct Shared {
    inputs: Vec<u8>,
    /// The outputs of the scan before the last one: what is sent.
    outputs: Vec<u8>,
    latest: Vec<u8>,
    halted: bool,
    /// Scans since the program started: the outputs count from the second (see `latest`).
    fresh: u8,
    state: String,
    message: Option<String>,
}

/// The adapter for the scan loop; the exchange runs on its own thread.
pub struct BacnetIo {
    shared: Arc<Mutex<Shared>>,
    errors: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    name: String,
    address: String,
    inputs: Vec<u8>,
}

impl BacnetIo {
    pub fn open(
        name: &str,
        address: &str,
        bus: &serde_json::Value,
        cycle_ms: u64,
        timeout_ms: u64,
    ) -> Result<Self, String> {
        let setup = Setup::parse(bus).map_err(|e| format!("{name}: {e}"))?;
        let peer = resolve(address).map_err(|e| format!("{name}: {e}"))?;
        let (inputs, outputs) = setup.sizes();
        let shared = Arc::new(Mutex::new(Shared {
            inputs: vec![0; inputs],
            outputs: vec![0; outputs],
            latest: vec![0; outputs],
            halted: true,
            fresh: 0,
            state: "lost".into(),
            message: Some("not connected yet".into()),
        }));
        let errors = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let timeout = Duration::from_millis(timeout_ms.clamp(50, 10_000));
        let cycle = Duration::from_millis(cycle_ms.max(20));
        let thread = {
            let (shared, errors, stop) = (shared.clone(), errors.clone(), stop.clone());
            let label = name.to_owned();
            std::thread::Builder::new()
                .name("procerion-bacnet".into())
                .spawn(move || {
                    exchange(&label, setup, peer, timeout, &shared, &errors, &stop, cycle)
                })
                .map_err(|e| e.to_string())?
        };
        Ok(Self {
            shared,
            errors,
            stop,
            thread: Some(thread),
            name: name.to_owned(),
            address: address.to_owned(),
            inputs: vec![0; inputs],
        })
    }
}

/// What is known of a device's objects while it is exchanged with.
#[derive(Default)]
struct Known {
    /// The status-flags of an object, from a point or a notification.
    flags: std::collections::BTreeMap<(u16, u32), u8>,
    refused: Option<String>,
}

impl Known {
    fn store(&mut self, r: &Resolved, value: &Value, image: &mut [u8]) {
        if let Some(raw) = value.number() {
            r.store(raw, image);
            if r.target.property == STATUS_FLAGS {
                self.flags
                    .insert((r.target.object, r.target.instance), raw as u8);
            }
        }
    }

    /// Objects whose status-flags say fault or out of service.
    fn quality(&self) -> Option<String> {
        let bad: Vec<String> = self
            .flags
            .iter()
            .filter(|(_, f)| *f & 0b1010 != 0)
            .map(|((object, instance), f)| {
                let mut what = Vec::new();
                if f & 0b0010 != 0 {
                    what.push("fault");
                }
                if f & 0b1000 != 0 {
                    what.push("out-of-service");
                }
                format!("{} {instance}: {}", object_name(*object), what.join(", "))
            })
            .collect();
        (!bad.is_empty()).then(|| bad.join("; "))
    }
}

/// Reads the inputs; Err when the device is lost.
fn read_inputs(
    client: &mut Client,
    inputs: &[&Resolved],
    multiple: &mut bool,
    per_request: &mut usize,
    shared: &Mutex<Shared>,
    known: &mut Known,
    errors: &AtomicU64,
) -> Result<(), String> {
    let mut n = 0;
    while n < inputs.len() {
        if *multiple {
            let part = &inputs[n..(n + *per_request).min(inputs.len())];
            let targets: Vec<Target> = part.iter().map(|r| r.target).collect();
            match client.read_multiple(&targets) {
                Ok(results) => {
                    let mut shared = shared.lock().unwrap_or_else(|e| e.into_inner());
                    for (r, result) in part.iter().zip(results) {
                        match result {
                            Ok(value) => known.store(r, &value, &mut shared.inputs),
                            Err(text) => {
                                errors.fetch_add(1, Ordering::Relaxed);
                                known.refused = Some(format!("{}: {text}", r.target.text()));
                            }
                        }
                    }
                    n += part.len();
                }
                Err(f) if f.unknown_service() => *multiple = false,
                Err(f) if f.too_long() && *per_request > 1 => {
                    *per_request = (*per_request / 2).max(1)
                }
                Err(Failure::Link(text)) => return Err(text),
                Err(f) => {
                    errors.fetch_add(1, Ordering::Relaxed);
                    known.refused = Some(format!("ReadPropertyMultiple: {f}"));
                    n += part.len();
                }
            }
        } else {
            let r = inputs[n];
            match client.read_property(&r.target) {
                Ok(value) => {
                    let mut shared = shared.lock().unwrap_or_else(|e| e.into_inner());
                    known.store(r, &value, &mut shared.inputs);
                }
                Err(Failure::Link(text)) => return Err(text),
                Err(f) => {
                    errors.fetch_add(1, Ordering::Relaxed);
                    known.refused = Some(format!("{}: {f}", r.target.text()));
                }
            }
            n += 1;
        }
    }
    Ok(())
}

/// Gives up the runtime's slot in the priority array of every output it wrote.
fn relinquish(client: &mut Client, outputs: &[&Resolved], written: &mut [Option<Value>]) {
    for (r, w) in outputs.iter().zip(written.iter_mut()) {
        if w.take().is_some() {
            let _ = client.write_property(&r.target, &Value::Null, Some(r.priority));
        }
    }
}

/// How often the inputs are all read even when the device sends their changes: a lost
/// notification is mended and a device that went away is noticed.
const COV_READ_ALL: Duration = Duration::from_secs(10);

/// A change of value subscription to one object.
#[derive(Clone, Debug, PartialEq)]
enum Subscription {
    /// Subscribe at the next cycle.
    Due,
    /// Renew at the instant.
    Active(Instant),
    /// The device refused it: the object is read every cycle until the device is reconnected.
    Refused(String),
}

/// The subscriber process identifier of a device's subscriptions: different for every
/// adapter in this process, and for every process.
fn subscriber_process() -> u32 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
    (std::process::id() << 8) | (NEXT.fetch_add(1, Ordering::Relaxed) & 0xFF)
}

/// Whether an input can be followed by a subscription to its object.
fn follows_changes(r: &Resolved) -> bool {
    r.point.direction == Direction::Input
        && r.target.index.is_none()
        && r.target.object != DEVICE
        && matches!(r.target.property, PRESENT_VALUE | STATUS_FLAGS)
}

/// Puts the values of the notifications into the inputs.
fn apply_notifications(
    notifications: Vec<Notification>,
    process: u32,
    inputs: &[&Resolved],
    subscriptions: &[((u16, u32), Subscription)],
    shared: &Mutex<Shared>,
    known: &mut Known,
) -> usize {
    let mut applied = 0;
    if notifications.is_empty() {
        return 0;
    }
    let mut shared = shared.lock().unwrap_or_else(|e| e.into_inner());
    for n in notifications {
        if n.process != process || !subscriptions.iter().any(|(o, _)| *o == n.object) {
            continue;
        }
        applied += 1;
        for (property, index, value) in &n.values {
            for r in inputs.iter().filter(|r| {
                (r.target.object, r.target.instance) == n.object
                    && r.target.property == *property
                    && r.target.index == *index
                    && follows_changes(r)
            }) {
                known.store(r, value, &mut shared.inputs);
            }
        }
    }
    applied
}

#[allow(clippy::too_many_arguments)]
fn exchange(
    name: &str,
    setup: Setup,
    peer: SocketAddr,
    timeout: Duration,
    shared: &Mutex<Shared>,
    errors: &AtomicU64,
    stop: &AtomicBool,
    cycle: Duration,
) {
    let inputs: Vec<&Resolved> = setup
        .points
        .iter()
        .filter(|r| r.point.direction == Direction::Input)
        .collect();
    let outputs: Vec<&Resolved> = setup
        .points
        .iter()
        .filter(|r| r.point.direction == Direction::Output)
        .collect();
    let communication = &setup.communication;
    let relinquishes = communication.on_stop == OnStop::Relinquish;
    let mut multiple = communication.read_multiple;
    let mut per_request = usize::from(communication.max_objects);
    // What the runtime last wrote to each output; None: write it (again).
    let mut written: Vec<Option<Value>> = vec![None; outputs.len()];
    let process = subscriber_process();
    let lifetime = communication.cov_lifetime;
    let mut subscriptions: Vec<((u16, u32), Subscription)> = Vec::new();
    if communication.cov {
        for r in inputs.iter().filter(|r| follows_changes(r)) {
            let object = (r.target.object, r.target.instance);
            if !subscriptions.iter().any(|(o, _)| *o == object) {
                subscriptions.push((object, Subscription::Due));
            }
        }
    }
    let mut known = Known::default();
    let mut client: Option<Client> = None;
    let mut reported = Instant::now() - Duration::from_secs(60);
    let mut read_all = Instant::now();
    let set_state = |state: &str, message: Option<String>| {
        let mut shared = shared.lock().unwrap_or_else(|e| e.into_inner());
        shared.state = state.into();
        shared.message = message;
    };
    while !stop.load(Ordering::SeqCst) {
        let began = Instant::now();
        let mut lost: Option<String> = None;
        known.refused = None;
        if client.is_none() {
            match Client::new(peer, setup.route.clone(), timeout) {
                Ok(c) => client = Some(c),
                Err(e) => lost = Some(e),
            }
        }
        if let Some(c) = client.as_mut() {
            // Subscriptions first: what a new one reports is read right after.
            let mut subscribed = false;
            for (object, subscription) in subscriptions.iter_mut() {
                let due = match subscription {
                    Subscription::Due => true,
                    Subscription::Active(renew) => *renew <= began,
                    Subscription::Refused(_) => false,
                };
                if !due {
                    continue;
                }
                match c.subscribe_cov(process, object.0, object.1, Some(lifetime)) {
                    Ok(()) => {
                        subscribed = true;
                        *subscription = Subscription::Active(
                            Instant::now() + Duration::from_secs(u64::from(lifetime / 2)),
                        );
                    }
                    Err(Failure::Link(text)) => {
                        lost = Some(text);
                        break;
                    }
                    Err(f) => {
                        *subscription = Subscription::Refused(format!(
                            "{} {}: {f}",
                            object_name(object.0),
                            object.1
                        ))
                    }
                }
            }
            if lost.is_none() {
                let all = subscribed || read_all.elapsed() >= COV_READ_ALL;
                let polled: Vec<&Resolved> = inputs
                    .iter()
                    .copied()
                    .filter(|r| {
                        all || !follows_changes(r)
                            || !subscriptions.iter().any(|(o, s)| {
                                *o == (r.target.object, r.target.instance)
                                    && matches!(s, Subscription::Active(_))
                            })
                    })
                    .collect();
                if all {
                    read_all = Instant::now();
                }
                if let Err(text) = read_inputs(
                    c,
                    &polled,
                    &mut multiple,
                    &mut per_request,
                    shared,
                    &mut known,
                    errors,
                ) {
                    lost = Some(text);
                }
            }
            if lost.is_none() {
                let (image, halted, fresh) = {
                    let shared = shared.lock().unwrap_or_else(|e| e.into_inner());
                    (shared.outputs.clone(), shared.halted, shared.fresh)
                };
                if halted {
                    if relinquishes {
                        relinquish(c, &outputs, &mut written);
                    }
                } else if fresh >= 2 {
                    for (n, r) in outputs.iter().enumerate() {
                        let value = r.load(&image);
                        if written[n].as_ref() == Some(&value) {
                            continue;
                        }
                        match c.write_property(&r.target, &value, Some(r.priority)) {
                            Ok(()) => written[n] = Some(value),
                            Err(Failure::Link(text)) => {
                                lost = Some(text);
                                break;
                            }
                            Err(f) => {
                                errors.fetch_add(1, Ordering::Relaxed);
                                known.refused = Some(format!("writing {}: {f}", r.point.name));
                                // Not again until the value changes.
                                written[n] = Some(value);
                            }
                        }
                    }
                }
            }
            apply_notifications(
                c.take_notifications(),
                process,
                &inputs,
                &subscriptions,
                shared,
                &mut known,
            );
        }
        if let Some(text) = &lost {
            errors.fetch_add(1, Ordering::Relaxed);
            if reported.elapsed() > Duration::from_secs(60) {
                eprintln!("bacnet {name}: {text}");
                reported = Instant::now();
            }
        }
        let refused_cov: Vec<&str> = subscriptions
            .iter()
            .filter_map(|(_, s)| match s {
                Subscription::Refused(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        match (&lost, &known.refused, known.quality()) {
            (Some(text), _, _) => {
                written.iter_mut().for_each(|w| *w = None);
                multiple = communication.read_multiple;
                // The device may have restarted and forgotten its subscriptions.
                subscriptions
                    .iter_mut()
                    .for_each(|(_, s)| *s = Subscription::Due);
                set_state("lost", Some(text.clone()));
            }
            (None, Some(text), _) => set_state("error", Some(text.clone())),
            (None, None, Some(quality)) => set_state("error", Some(quality)),
            (None, None, None) if !refused_cov.is_empty() => set_state(
                "online",
                Some(format!(
                    "read every cycle, no COV: {}",
                    refused_cov.join("; ")
                )),
            ),
            (None, None, None) => set_state("online", None),
        }
        let pause = if lost.is_some() {
            cycle.max(Duration::from_secs(1))
        } else {
            cycle
        };
        let end = began + pause;
        while !stop.load(Ordering::SeqCst) {
            let now = Instant::now();
            if now >= end {
                break;
            }
            let slice = (now + Duration::from_millis(50)).min(end);
            match client.as_mut() {
                // Changes come in between the cycles, straight into the inputs.
                Some(c) if lost.is_none() => {
                    c.listen(slice);
                    apply_notifications(
                        c.take_notifications(),
                        process,
                        &inputs,
                        &subscriptions,
                        shared,
                        &mut known,
                    );
                }
                _ => std::thread::sleep(slice - now),
            }
        }
    }
    if let Some(c) = client.as_mut() {
        for (object, subscription) in &subscriptions {
            if matches!(subscription, Subscription::Active(_)) {
                let _ = c.subscribe_cov(process, object.0, object.1, None);
            }
        }
        if relinquishes {
            relinquish(c, &outputs, &mut written);
        }
    }
}

impl Drop for BacnetIo {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl IoAdapter for BacnetIo {
    fn read_inputs(&mut self, inputs: &mut [u8]) {
        if let Ok(shared) = self.shared.try_lock() {
            self.inputs.clone_from(&shared.inputs);
        }
        let n = self.inputs.len().min(inputs.len());
        inputs[..n].copy_from_slice(&self.inputs[..n]);
        inputs[n..].fill(0);
    }

    fn write_outputs(&mut self, outputs: &[u8]) {
        let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        // Send the scan before this one: the zeros of a stopping loop never go out.
        let latest = std::mem::take(&mut shared.latest);
        shared.outputs = latest;
        let mut next = vec![0; shared.outputs.len()];
        let n = next.len().min(outputs.len());
        next[..n].copy_from_slice(&outputs[..n]);
        shared.latest = next;
        shared.fresh = shared.fresh.saturating_add(1);
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn started(&mut self, _watchdog_ns: u64) {
        let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        shared.halted = false;
        shared.fresh = 0;
    }

    fn emergency_off(&mut self) -> Option<EmergencyOff> {
        let shared = self.shared.clone();
        Some(Box::new(move || {
            shared.lock().unwrap_or_else(|e| e.into_inner()).halted = true;
            Ok(())
        }))
    }

    fn stopped(&mut self) {
        self.shared.lock().unwrap_or_else(|e| e.into_inner()).halted = true;
    }

    fn errors(&self) -> u64 {
        self.errors.load(Ordering::Relaxed)
    }

    fn modules(&self) -> Option<plc_runtime_client::IoBus> {
        let shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        Some(plc_runtime_client::IoBus {
            kind: "bacnet".into(),
            modules: Vec::new(),
            address: Some(self.address.clone()),
            sizes: None,
            name: Some(self.name.clone()),
            state: Some(shared.state.clone()),
            message: shared.message.clone(),
        })
    }
}

// ------------------------------------------------------------------------------------------
// Scanning (Who-Is / I-Am).

/// A Who-Is APDU, for the device instances `range` or all.
pub fn who_is(range: Option<(u32, u32)>) -> Vec<u8> {
    let mut out = vec![0x10, WHO_IS];
    if let Some((low, high)) = range {
        context_unsigned(&mut out, 0, u64::from(low));
        context_unsigned(&mut out, 1, u64::from(high));
    }
    out
}

/// An I-Am APDU of a device.
pub fn i_am(instance: u32, max_apdu: u32, segmentation: u32, vendor: u32) -> Vec<u8> {
    let mut out = vec![0x10, I_AM];
    application(&mut out, &Value::Object(DEVICE, instance));
    application(&mut out, &Value::Unsigned(u64::from(max_apdu)));
    application(&mut out, &Value::Enumerated(segmentation));
    application(&mut out, &Value::Unsigned(u64::from(vendor)));
    out
}

/// What an I-Am says: device instance, largest APDU, segmentation and vendor.
pub fn read_i_am(apdu: &[u8]) -> Option<(u32, u64, u32, u64)> {
    if apdu.len() < 2 || apdu[0] != 0x10 || apdu[1] != I_AM {
        return None;
    }
    let mut r = Reader::new(&apdu[2..]);
    let Ok(Value::Object(DEVICE, instance)) = r.value() else {
        return None;
    };
    let Ok(Value::Unsigned(max_apdu)) = r.value() else {
        return None;
    };
    let Ok(Value::Enumerated(segmentation)) = r.value() else {
        return None;
    };
    let Ok(Value::Unsigned(vendor)) = r.value() else {
        return None;
    };
    Some((instance, max_apdu, segmentation, vendor))
}

/// A device that answered.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub address: SocketAddr,
    pub route: Option<Route>,
    pub instance: u32,
    pub max_apdu: u64,
    pub segmentation: u32,
    pub vendor: u64,
}

/// Sends Who-Is to `target` (a device, or a broadcast address) from `socket` and collects the
/// I-Am answers for `wait`. A broadcast also asks every network behind routers.
pub fn discover(
    socket: &UdpSocket,
    target: SocketAddr,
    broadcast: bool,
    range: Option<(u32, u32)>,
    wait: Duration,
) -> Result<Vec<Found>, String> {
    let route: Option<Route> = broadcast.then(|| (0xFFFF, Vec::new()));
    let packet = frame(broadcast, false, route.as_ref(), &who_is(range));
    socket.set_broadcast(broadcast).map_err(|e| e.to_string())?;
    socket
        .send_to(&packet, target)
        .map_err(|e| format!("{target}: {e}"))?;
    let deadline = Instant::now() + wait;
    let mut found: Vec<Found> = Vec::new();
    let mut buffer = [0u8; 1600];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        let _ = socket.set_read_timeout(Some(left.max(Duration::from_millis(1))));
        let (n, from) = match socket.recv_from(&mut buffer) {
            Ok(answer) => answer,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                break
            }
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => continue,
            Err(e) => return Err(e.to_string()),
        };
        let Some(r) = received(&buffer[..n]) else {
            continue;
        };
        let Some((instance, max_apdu, segmentation, vendor)) = read_i_am(r.apdu) else {
            continue;
        };
        if range.is_some_and(|(low, high)| instance < low || instance > high) {
            continue;
        }
        if found.iter().any(|f| f.instance == instance) || found.len() >= MAX_FOUND {
            continue;
        }
        // A device behind a router answers from the router (BBMDs forward with Forwarded-NPDU
        // and the original address; that address is not used here).
        found.push(Found {
            address: from,
            route: r.source,
            instance,
            max_apdu,
            segmentation,
            vendor,
        });
    }
    found.sort_by_key(|f| f.instance);
    Ok(found)
}

/// `bus.scan` for `bacnet`: Who-Is to the device at `address`, or to every device on the
/// network (`address` empty or a broadcast address like `192.168.1.255`), then the name, vendor
/// and model of each device that answers.
pub fn scan(
    request: &plc_runtime_client::bus::ScanRequest,
) -> Result<plc_runtime_client::bus::ScanResult, String> {
    let address = request
        .address
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty());
    let target = match address {
        Some(a) => resolve(a)?,
        None => SocketAddr::from(([255, 255, 255, 255], PORT)),
    };
    let broadcast = address.is_none()
        || matches!(target.ip(), std::net::IpAddr::V4(ip) if ip.is_broadcast() || ip.octets()[3] == 255);
    let instance = request
        .communication
        .get("device_instance")
        .and_then(|i| i.as_u64())
        .and_then(|i| u32::try_from(i).ok());
    // Devices answer a broadcast Who-Is with a broadcast I-Am to the BACnet port: listen there
    // when it is free, else on any port (devices that answer to the sender are still heard).
    let socket = UdpSocket::bind(("0.0.0.0", PORT))
        .or_else(|_| UdpSocket::bind("0.0.0.0:0"))
        .map_err(|e| e.to_string())?;
    let wait = Duration::from_millis(
        request
            .communication
            .get("wait_ms")
            .and_then(|w| w.as_u64())
            .unwrap_or(3000)
            .clamp(200, 10_000),
    );
    let found = discover(&socket, target, broadcast, instance.map(|i| (i, i)), wait)?;
    Ok(plc_runtime_client::bus::ScanResult {
        protocol: "bacnet".into(),
        devices: describe(&found),
    })
}

/// The scan's devices, with the name, vendor and model each reports.
pub fn describe(found: &[Found]) -> Vec<plc_runtime_client::bus::ScannedDevice> {
    found
        .iter()
        .enumerate()
        .map(|(n, f)| {
            let mut identity = std::collections::BTreeMap::new();
            identity.insert("device_instance".into(), f.instance.into());
            identity.insert("vendor_id".into(), f.vendor.into());
            identity.insert("max_apdu".into(), f.max_apdu.into());
            identity.insert("segmentation".into(), f.segmentation.into());
            if let Some((network, mac)) = &f.route {
                identity.insert("network".into(), (*network).into());
                identity.insert(
                    "mac".into(),
                    mac.iter()
                        .map(|b| format!("{b:02x}"))
                        .collect::<String>()
                        .into(),
                );
            }
            let mut label = None;
            if let Ok(mut client) =
                Client::new(f.address, f.route.clone(), Duration::from_millis(1000))
            {
                for (property, key) in [
                    (OBJECT_NAME, "object_name"),
                    (VENDOR_NAME, "vendor_name"),
                    (MODEL_NAME, "model_name"),
                ] {
                    let target = Target {
                        object: DEVICE,
                        instance: f.instance,
                        property,
                        index: None,
                    };
                    match client.read_property(&target) {
                        Ok(Value::Text(text)) => {
                            if property == OBJECT_NAME {
                                label = Some(text.clone());
                            }
                            identity.insert(key.into(), text.into());
                        }
                        Err(Failure::Link(_)) => break,
                        _ => {}
                    }
                }
            }
            plc_runtime_client::bus::ScannedDevice {
                position: (n + 1) as u16,
                address: Some(f.address.to_string()),
                identity,
                label,
                modules: Vec::new(),
            }
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// A BACnet device on the loopback, answering ReadProperty, ReadPropertyMultiple,
    /// WriteProperty (with a priority array for commandable objects) and Who-Is.
    pub struct Device {
        pub address: SocketAddr,
        pub state: Arc<Mutex<DeviceState>>,
        stop: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    #[derive(Default)]
    pub struct DeviceState {
        pub instance: u32,
        pub values: BTreeMap<(u16, u32, u32), Value>,
        pub priorities: BTreeMap<(u16, u32), [Option<Value>; 16]>,
        pub relinquish_default: BTreeMap<(u16, u32), Value>,
        /// Writes in order: target, value, priority.
        pub writes: Vec<(Target, Value, Option<u8>)>,
        pub rpm: bool,
        /// Most properties one ReadPropertyMultiple may ask for (abort beyond).
        pub max_properties: usize,
        pub silent: bool,
        pub reads: usize,
        /// Objects that take a change of value subscription (None: all).
        pub cov: Option<Vec<(u16, u32)>>,
        /// Subscriptions: subscriber, process, object, lifetime.
        pub subscribers: Vec<(SocketAddr, u32, (u16, u32), u64)>,
        pub cancelled: Vec<(u16, u32)>,
        /// Frames to send (notifications).
        outbox: Vec<(SocketAddr, Vec<u8>)>,
    }

    impl DeviceState {
        /// Sends the object's present value and status flags to its subscribers.
        fn notify(&mut self, object: (u16, u32)) {
            let present = self.present(object.0, object.1).unwrap_or(Value::Null);
            let flags = self
                .values
                .get(&(object.0, object.1, STATUS_FLAGS))
                .cloned()
                .unwrap_or(Value::Bits(vec![false; 4]));
            let instance = self.instance;
            let mut out = Vec::new();
            for (to, process, o, remaining) in &self.subscribers {
                if *o != object {
                    continue;
                }
                let n = Notification {
                    process: *process,
                    device: (DEVICE, instance),
                    object,
                    remaining: *remaining,
                    values: vec![
                        (PRESENT_VALUE, None, present.clone()),
                        (STATUS_FLAGS, None, flags.clone()),
                    ],
                };
                let mut apdu = vec![0x10, UNCONFIRMED_COV_NOTIFICATION];
                apdu.extend(n.body());
                out.push((*to, frame(false, false, None, &apdu)));
            }
            self.outbox.extend(out);
        }
        fn present(&self, object: u16, instance: u32) -> Option<Value> {
            if let Some(array) = self.priorities.get(&(object, instance)) {
                return array
                    .iter()
                    .flatten()
                    .next()
                    .cloned()
                    .or_else(|| self.relinquish_default.get(&(object, instance)).cloned());
            }
            self.values.get(&(object, instance, PRESENT_VALUE)).cloned()
        }
        fn read(&self, t: &Target) -> Result<Value, (u32, u32)> {
            if t.property == PRESENT_VALUE {
                if let Some(v) = self.present(t.object, t.instance) {
                    return Ok(v);
                }
            }
            if let Some(v) = self.values.get(&(t.object, t.instance, t.property)) {
                return Ok(v.clone());
            }
            if self
                .values
                .keys()
                .any(|(o, i, _)| (*o, *i) == (t.object, t.instance))
                || self.priorities.contains_key(&(t.object, t.instance))
            {
                Err((2, 32))
            } else {
                Err((1, 31))
            }
        }
    }

    impl Device {
        pub fn start(instance: u32) -> Self {
            let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
            socket
                .set_read_timeout(Some(Duration::from_millis(20)))
                .unwrap();
            let address = socket.local_addr().unwrap();
            let state = Arc::new(Mutex::new(DeviceState {
                instance,
                rpm: true,
                max_properties: 64,
                ..Default::default()
            }));
            state.lock().unwrap().values.insert(
                (DEVICE, instance, OBJECT_NAME),
                Value::Text(format!("Room controller {instance}")),
            );
            state.lock().unwrap().values.insert(
                (DEVICE, instance, VENDOR_NAME),
                Value::Text("Example Controls".into()),
            );
            state
                .lock()
                .unwrap()
                .values
                .insert((DEVICE, instance, MODEL_NAME), Value::Text("RC-100".into()));
            let stop = Arc::new(AtomicBool::new(false));
            let thread = {
                let (state, stop) = (state.clone(), stop.clone());
                std::thread::spawn(move || {
                    let mut buffer = [0u8; 1600];
                    while !stop.load(Ordering::SeqCst) {
                        let Ok((n, from)) = socket.recv_from(&mut buffer) else {
                            let mut state = state.lock().unwrap();
                            for (to, data) in std::mem::take(&mut state.outbox) {
                                let _ = socket.send_to(&data, to);
                            }
                            continue;
                        };
                        let mut state = state.lock().unwrap();
                        if state.silent {
                            continue;
                        }
                        let Some(r) = received(&buffer[..n]) else {
                            continue;
                        };
                        if let Some(answer) = handle(&mut state, r.apdu, from) {
                            let _ = socket.send_to(&frame(false, false, None, &answer), from);
                        }
                        for (to, data) in std::mem::take(&mut state.outbox) {
                            let _ = socket.send_to(&data, to);
                        }
                    }
                })
            };
            Self {
                address,
                state,
                stop,
                thread: Some(thread),
            }
        }
        pub fn set(&self, object: u16, instance: u32, value: Value) {
            self.state
                .lock()
                .unwrap()
                .values
                .insert((object, instance, PRESENT_VALUE), value);
        }
        /// Sets a value and sends it to the object's subscribers.
        pub fn change(&self, object: u16, instance: u32, property: u32, value: Value) {
            let mut state = self.state.lock().unwrap();
            state.values.insert((object, instance, property), value);
            state.notify((object, instance));
        }
        pub fn commandable(&self, object: u16, instance: u32, default: Value) {
            let mut state = self.state.lock().unwrap();
            state
                .priorities
                .insert((object, instance), Default::default());
            state.relinquish_default.insert((object, instance), default);
        }
    }

    impl Drop for Device {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    fn error(invoke: u8, service: u8, (class, code): (u32, u32)) -> Vec<u8> {
        let mut out = vec![0x50, invoke, service];
        application(&mut out, &Value::Enumerated(class));
        application(&mut out, &Value::Enumerated(code));
        out
    }

    fn handle(state: &mut DeviceState, apdu: &[u8], from: SocketAddr) -> Option<Vec<u8>> {
        if apdu.len() >= 2 && apdu[0] == 0x10 && apdu[1] == WHO_IS {
            let mut r = Reader::new(&apdu[2..]);
            if let (Ok(Some(low)), Ok(Some(high))) =
                (r.optional_unsigned(0), r.optional_unsigned(1))
            {
                if u64::from(state.instance) < low || u64::from(state.instance) > high {
                    return None;
                }
            }
            return Some(i_am(state.instance, 1476, 3, 999));
        }
        if apdu.len() < 4 || apdu[0] >> 4 != 0 {
            return None;
        }
        let (invoke, service, body) = (apdu[2], apdu[3], &apdu[4..]);
        let mut r = Reader::new(body);
        match service {
            READ_PROPERTY => {
                state.reads += 1;
                let (object, instance) = r.context_object(0).ok()?;
                let property = r.context_unsigned(1).ok()? as u32;
                let index = r.optional_unsigned(2).ok()?.map(|i| i as u32);
                let target = Target {
                    object,
                    instance,
                    property,
                    index,
                };
                match state.read(&target) {
                    Ok(value) => {
                        let mut out = vec![0x30, invoke, service];
                        out.extend_from_slice(&read_property_body(&target));
                        opening(&mut out, 3);
                        application(&mut out, &value);
                        closing(&mut out, 3);
                        Some(out)
                    }
                    Err(e) => Some(error(invoke, service, e)),
                }
            }
            READ_PROPERTY_MULTIPLE if !state.rpm => Some(vec![0x60, invoke, 9]),
            READ_PROPERTY_MULTIPLE => {
                state.reads += 1;
                type Spec = (u16, u32, Vec<(u32, Option<u32>)>);
                let mut specs: Vec<Spec> = Vec::new();
                while !r.done() {
                    let (object, instance) = r.context_object(0).ok()?;
                    r.expect_opening(1).ok()?;
                    let mut properties = Vec::new();
                    loop {
                        let t = r.peek().ok()?;
                        if t.closing {
                            r.tag().ok()?;
                            break;
                        }
                        let property = r.context_unsigned(0).ok()? as u32;
                        let index = r.optional_unsigned(1).ok()?.map(|i| i as u32);
                        properties.push((property, index));
                    }
                    specs.push((object, instance, properties));
                }
                if specs.iter().map(|s| s.2.len()).sum::<usize>() > state.max_properties {
                    return Some(vec![0x71, invoke, 4]);
                }
                let mut out = vec![0x30, invoke, service];
                for (object, instance, properties) in specs {
                    context_object(&mut out, 0, object, instance);
                    opening(&mut out, 1);
                    for (property, index) in properties {
                        context_unsigned(&mut out, 2, u64::from(property));
                        if let Some(i) = index {
                            context_unsigned(&mut out, 3, u64::from(i));
                        }
                        match state.read(&Target {
                            object,
                            instance,
                            property,
                            index,
                        }) {
                            Ok(value) => {
                                opening(&mut out, 4);
                                application(&mut out, &value);
                                closing(&mut out, 4);
                            }
                            Err((class, code)) => {
                                opening(&mut out, 5);
                                application(&mut out, &Value::Enumerated(class));
                                application(&mut out, &Value::Enumerated(code));
                                closing(&mut out, 5);
                            }
                        }
                    }
                    closing(&mut out, 1);
                }
                Some(out)
            }
            WRITE_PROPERTY => {
                let (object, instance) = r.context_object(0).ok()?;
                let property = r.context_unsigned(1).ok()? as u32;
                let index = r.optional_unsigned(2).ok()?.map(|i| i as u32);
                r.expect_opening(3).ok()?;
                let value = r.value().ok()?;
                r.expect_closing(3).ok()?;
                let priority = r.optional_unsigned(4).ok()?.map(|p| p as u8);
                let target = Target {
                    object,
                    instance,
                    property,
                    index,
                };
                state.writes.push((target, value.clone(), priority));
                if matches!(object, 0 | 3 | 13) && property == PRESENT_VALUE {
                    return Some(error(invoke, service, (2, 40)));
                }
                if let Some(array) = state.priorities.get_mut(&(object, instance)) {
                    let slot = usize::from(priority.unwrap_or(16).clamp(1, 16)) - 1;
                    array[slot] = (value != Value::Null).then_some(value);
                } else if value == Value::Null {
                    return Some(error(invoke, service, (2, 9)));
                } else if let Some(held) = state.values.get_mut(&(object, instance, property)) {
                    *held = value;
                } else {
                    return Some(error(invoke, service, (1, 31)));
                }
                Some(vec![0x20, invoke, service])
            }
            SUBSCRIBE_COV => {
                let process = r.context_unsigned(0).ok()? as u32;
                let object = r.context_object(1).ok()?;
                if state.cov.as_ref().is_some_and(|c| !c.contains(&object)) {
                    // services, optional-functionality-not-supported
                    return Some(error(invoke, service, (5, 45)));
                }
                state
                    .subscribers
                    .retain(|(to, p, o, _)| (*to, *p, *o) != (from, process, object));
                if r.done() {
                    state.cancelled.push(object);
                } else {
                    r.tag().ok()?; // issueConfirmedNotifications
                    r.byte().ok()?;
                    let lifetime = r.context_unsigned(3).ok()?;
                    state.subscribers.push((from, process, object, lifetime));
                    // The standard: the current values follow the subscription.
                    state.notify(object);
                }
                Some(vec![0x20, invoke, service])
            }
            _ => Some(vec![0x60, invoke, 9]),
        }
    }

    #[test]
    fn a_read_property_is_encoded_and_answered_as_the_standard_shows() {
        // ASHRAE 135 annex F: ReadProperty of the present value of analog input 5.
        let target = Target::present_value(0, 5);
        assert_eq!(
            read_property_body(&target),
            [0x0C, 0x00, 0x00, 0x00, 0x05, 0x19, 0x55]
        );
        assert_eq!(
            confirmed(1, READ_PROPERTY, &read_property_body(&target))[..4],
            [0x00, 0x05, 0x01, 0x0C]
        );
        let ack = [
            0x0C, 0x00, 0x00, 0x00, 0x05, 0x19, 0x55, 0x3E, 0x44, 0x42, 0x90, 0xCC, 0xCD, 0x3F,
        ];
        assert_eq!(read_property_ack(&ack), Ok(Value::Real(72.4)));
        // Values round-trip with their tags.
        for value in [
            Value::Null,
            Value::Boolean(true),
            Value::Unsigned(0),
            Value::Unsigned(70000),
            Value::Signed(-1),
            Value::Signed(-200),
            Value::Signed(40000),
            Value::Real(-3.5),
            Value::Double(1.0e10),
            Value::Enumerated(1),
            Value::Text("Rom 101 – æøå".into()),
            Value::Object(8, 4_194_302),
            Value::Bits(vec![false, true, false, true]),
            Value::Bits(vec![true; 9]),
        ] {
            let mut out = Vec::new();
            application(&mut out, &value);
            assert_eq!(Reader::new(&out).value(), Ok(value.clone()), "{out:02x?}");
        }
        let mut out = Vec::new();
        application(&mut out, &Value::Signed(-200));
        assert_eq!(out, [0x32, 0xFF, 0x38]);
        // Who-Is with a range and a routed frame.
        assert_eq!(who_is(Some((3, 3))), [0x10, 0x08, 0x09, 0x03, 0x19, 0x03]);
        let routed = frame(false, true, Some(&(5, vec![0x07])), &[0x00]);
        assert_eq!(
            routed,
            [0x81, 0x0A, 0x00, 0x0C, 0x01, 0x24, 0x00, 0x05, 0x01, 0x07, 0xFF, 0x00]
        );
        // An answer from a router carries the source network and MAC.
        let answer = [
            0x81, 0x0A, 0x00, 0x0B, 0x01, 0x08, 0x00, 0x05, 0x01, 0x07, 0x20,
        ];
        assert_eq!(
            received(&answer),
            Some(Received {
                source: Some((5, vec![7])),
                apdu: &[0x20]
            })
        );
    }

    #[test]
    fn a_notification_is_encoded_and_read_back() {
        let n = Notification {
            process: 0x1234,
            device: (DEVICE, 1030),
            object: (0, 1),
            remaining: 300,
            values: vec![
                (PRESENT_VALUE, None, Value::Real(21.5)),
                (
                    STATUS_FLAGS,
                    None,
                    Value::Bits(vec![false, true, false, false]),
                ),
            ],
        };
        assert_eq!(Notification::parse(&n.body()), Ok(n));
        // Status flags as a number: fault is bit 1.
        assert_eq!(
            Value::Bits(vec![false, true, false, true]).number(),
            Some(10.0)
        );
        // SubscribeCOV of analog input 10 for 5 minutes, process 18 (ASHRAE 135 annex F).
        assert_eq!(
            subscribe_cov_body(18, 0, 10, Some(300)),
            [0x09, 0x12, 0x1C, 0x00, 0x00, 0x00, 0x0A, 0x29, 0x00, 0x3A, 0x01, 0x2C]
        );
        assert_eq!(
            subscribe_cov_body(18, 0, 10, None),
            [0x09, 0x12, 0x1C, 0x00, 0x00, 0x00, 0x0A]
        );
    }

    fn real(inputs: &[u8], at: usize) -> f32 {
        f32::from_le_bytes(inputs[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn changes_come_by_cov_and_an_object_without_cov_is_read_every_cycle() {
        let device = Device::start(40);
        device.set(0, 1, Value::Real(20.0));
        device.set(0, 2, Value::Real(1.0));
        device.state.lock().unwrap().cov = Some(vec![(0, 1)]);
        let setup = serde_json::json!({
            "communication": {"cov": true, "cov_lifetime": 120},
            "points": [
                {"name": "Supply", "direction": "input", "type": "REAL", "byte": 0,
                 "bacnet": {"object": "analog-input", "instance": 1}},
                {"name": "SupplyStatus", "direction": "input", "type": "BYTE", "byte": 4,
                 "bacnet": {"object": "analog-input", "instance": 1, "property": "status-flags"}},
                {"name": "Outdoor", "direction": "input", "type": "REAL", "byte": 8,
                 "bacnet": {"object": "analog-input", "instance": 2}}
            ]
        });
        let mut io = BacnetIo::open("AHU", &device.address.to_string(), &setup, 400, 300).unwrap();
        wait_for(&io, "online");
        let message = io.modules().unwrap().message.unwrap_or_default();
        assert!(message.contains("no COV: analog-input 2"), "{message}");
        {
            let state = device.state.lock().unwrap();
            assert_eq!(state.subscribers.len(), 1);
            assert_eq!(state.subscribers[0].2, (0, 1));
            assert_eq!(state.subscribers[0].3, 120);
        }
        let mut inputs = vec![0u8; 12];
        io.read_inputs(&mut inputs);
        assert_eq!(real(&inputs, 0), 20.0);
        // A change the device does not send is not read: the subscribed object is not polled.
        // The object without COV is.
        device.set(0, 1, Value::Real(99.0));
        device.set(0, 2, Value::Real(5.0));
        std::thread::sleep(Duration::from_millis(1000));
        io.read_inputs(&mut inputs);
        assert_eq!(real(&inputs, 0), 20.0);
        assert_eq!(real(&inputs, 8), 5.0);
        // A change the device sends is in the inputs before the next cycle.
        // (Only the notification brings it: the object is read again after COV_READ_ALL.)
        device.change(0, 1, PRESENT_VALUE, Value::Real(22.5));
        eventually("the change sent", || {
            io.read_inputs(&mut inputs);
            real(&inputs, 0) == 22.5
        });
        assert_eq!(inputs[4], 0);
        // The status flags come with it; a fault is the device's error.
        device.change(
            0,
            1,
            STATUS_FLAGS,
            Value::Bits(vec![false, true, false, false]),
        );
        eventually("the status flags sent", || {
            io.read_inputs(&mut inputs);
            inputs[4] == 2
        });
        wait_for(&io, "error");
        assert!(io
            .modules()
            .unwrap()
            .message
            .unwrap()
            .contains("analog-input 1: fault"));
        device.change(0, 1, STATUS_FLAGS, Value::Bits(vec![false; 4]));
        wait_for(&io, "online");
        // The subscription is cancelled when the device is let go.
        drop(io);
        assert_eq!(device.state.lock().unwrap().cancelled, [(0, 1)]);
        assert!(device.state.lock().unwrap().subscribers.is_empty());
    }

    fn points() -> serde_json::Value {
        serde_json::json!({
            "communication": {"device_instance": 1030, "priority": 12, "on_stop": "relinquish", "max_objects": 4},
            "points": [
                {"name": "RoomTemp", "direction": "input", "type": "REAL", "byte": 0, "bacnet": {"object": "analog-input", "instance": 1}},
                {"name": "Occupied", "direction": "input", "type": "BOOL", "byte": 4, "bacnet": {"object": "binary-input", "instance": 2}},
                {"name": "Mode", "direction": "input", "type": "INT", "byte": 6, "bacnet": {"object": "multi-state-value", "instance": 3}},
                {"name": "Flow", "direction": "input", "type": "DINT", "byte": 8, "scale": 10.0, "bacnet": {"object": 2, "instance": 4}},
                {"name": "Missing", "direction": "input", "type": "REAL", "byte": 12, "bacnet": {"object": "analog-input", "instance": 99}},
                {"name": "Setpoint", "direction": "output", "type": "REAL", "byte": 0, "bacnet": {"object": "analog-output", "instance": 1}},
                {"name": "Fan", "direction": "output", "type": "BOOL", "byte": 4, "bacnet": {"object": "binary-output", "instance": 1, "priority": 8}}
            ]
        })
    }

    #[test]
    fn a_setup_names_its_objects_and_refuses_what_cannot_be() {
        let setup = Setup::parse(&points()).unwrap();
        assert_eq!(setup.points.len(), 7);
        assert_eq!(setup.points[1].target, Target::present_value(3, 2));
        assert_eq!(
            (setup.points[5].priority, setup.points[5].encoding),
            (12, Encoding::Real)
        );
        assert_eq!(
            (setup.points[6].priority, setup.points[6].encoding),
            (8, Encoding::Enumerated)
        );
        assert_eq!(setup.sizes(), (16, 5));
        assert_eq!(setup.communication.on_stop, OnStop::Relinquish);
        let bad = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut value = points();
            change(&mut value);
            Setup::parse(&value).unwrap_err()
        };
        assert!(
            bad(&|v| v["points"][0]["bacnet"]["object"] = "analogue".into())
                .contains("unknown object type")
        );
        assert!(
            bad(&|v| v["points"][5]["bacnet"]["object"] = "analog-input".into())
                .contains("is not written")
        );
        assert!(bad(&|v| v["points"][0]["byte"] = 2.into()).contains("multiple of 4"));
        assert!(bad(&|v| v["communication"]["priority"] = 17.into()).contains("priority"));
        assert!(bad(&|v| v["communication"]["network"] = 5.into()).contains("both network and mac"));
        assert!(bad(&|v| v["points"][0]["type"] = "STRING".into()).contains("cannot be a point"));
        let mut routed = points();
        routed["communication"]["network"] = 5.into();
        routed["communication"]["mac"] = "0x0A".into();
        assert_eq!(Setup::parse(&routed).unwrap().route, Some((5, vec![10])));
        assert_eq!(resolve("127.0.0.1").unwrap().port(), PORT);
        assert_eq!(resolve("127.0.0.1:47809").unwrap().port(), 47809);
    }

    fn wait_for(io: &BacnetIo, state: &str) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while io.modules().unwrap().state.as_deref() != Some(state) {
            assert!(
                Instant::now() < deadline,
                "state {:?}",
                io.modules().unwrap()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Waits up to 5 s for a condition (the exchange runs on its own thread).
    fn eventually(what: &str, mut condition: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !condition() {
            assert!(Instant::now() < deadline, "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn scans(io: &mut BacnetIo, outputs: &[u8], n: usize) {
        for _ in 0..n {
            io.write_outputs(outputs);
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    #[test]
    fn a_device_is_read_written_at_its_priority_and_relinquished() {
        let device = Device::start(1030);
        device.set(0, 1, Value::Real(21.5));
        device.set(3, 2, Value::Enumerated(1));
        device.set(19, 3, Value::Unsigned(3));
        device.set(2, 4, Value::Real(12.34));
        device.commandable(1, 1, Value::Real(18.0));
        device.commandable(4, 1, Value::Enumerated(0));
        let mut io =
            BacnetIo::open("RC1", &device.address.to_string(), &points(), 20, 300).unwrap();
        // The missing object answers an error: the rest is read.
        wait_for(&io, "error");
        assert!(io
            .modules()
            .unwrap()
            .message
            .unwrap()
            .contains("analog-input 99 present-value: unknown-object"));
        let mut inputs = vec![0u8; 16];
        io.read_inputs(&mut inputs);
        assert_eq!(f32::from_le_bytes(inputs[0..4].try_into().unwrap()), 21.5);
        assert_eq!(inputs[4] & 1, 1);
        assert_eq!(i16::from_le_bytes(inputs[6..8].try_into().unwrap()), 3);
        assert_eq!(i32::from_le_bytes(inputs[8..12].try_into().unwrap()), 123);
        // Five inputs with at most four properties a request: the device aborted, the runtime
        // asked for two at a time.
        device.state.lock().unwrap().max_properties = 2;
        std::thread::sleep(Duration::from_millis(150));
        device.set(0, 1, Value::Real(22.0));
        eventually("22.0 read in parts", || {
            io.read_inputs(&mut inputs);
            f32::from_le_bytes(inputs[0..4].try_into().unwrap()) == 22.0
        });
        // Nothing is written before the program runs.
        assert!(device.state.lock().unwrap().writes.is_empty());
        io.started(0);
        let mut outputs = vec![0u8; 5];
        outputs[0..4].copy_from_slice(&20.5f32.to_le_bytes());
        outputs[4] = 1;
        scans(&mut io, &outputs, 6);
        eventually("both outputs written", || {
            let state = device.state.lock().unwrap();
            state.present(1, 1) == Some(Value::Real(20.5))
                && state.present(4, 1) == Some(Value::Enumerated(1))
        });
        {
            let state = device.state.lock().unwrap();
            assert_eq!(state.present(1, 1), Some(Value::Real(20.5)));
            assert_eq!(state.present(4, 1), Some(Value::Enumerated(1)));
            assert_eq!(state.writes.len(), 2, "written once: {:?}", state.writes);
            assert_eq!(state.writes[0].2, Some(12));
            assert_eq!(state.writes[1].2, Some(8));
        }
        // A change is written; the same value is not written again.
        outputs[0..4].copy_from_slice(&19.0f32.to_le_bytes());
        scans(&mut io, &outputs, 6);
        eventually("19.0 written", || {
            device.state.lock().unwrap().present(1, 1) == Some(Value::Real(19.0))
        });
        scans(&mut io, &outputs, 3);
        assert_eq!(device.state.lock().unwrap().writes.len(), 3);
        assert_eq!(
            device.state.lock().unwrap().present(1, 1),
            Some(Value::Real(19.0))
        );
        // Stopping gives the slots back: the device falls back to its relinquish default.
        io.stopped();
        eventually("relinquished", || {
            device.state.lock().unwrap().present(4, 1) == Some(Value::Enumerated(0))
                && device.state.lock().unwrap().present(1, 1) == Some(Value::Real(18.0))
        });
        {
            let state = device.state.lock().unwrap();
            assert_eq!(state.present(1, 1), Some(Value::Real(18.0)));
            assert_eq!(state.present(4, 1), Some(Value::Enumerated(0)));
            assert_eq!(
                state.writes.iter().filter(|w| w.1 == Value::Null).count(),
                2
            );
        }
        // A silent device is lost; it is written again when it answers.
        io.started(0);
        scans(&mut io, &outputs, 6);
        eventually("written after the start", || {
            let state = device.state.lock().unwrap();
            state.present(1, 1) == Some(Value::Real(19.0))
                && state.present(4, 1) == Some(Value::Enumerated(1))
        });
        let writes = device.state.lock().unwrap().writes.len();
        device.state.lock().unwrap().silent = true;
        wait_for(&io, "lost");
        device.state.lock().unwrap().silent = false;
        device.set(0, 99, Value::Real(1.0));
        wait_for(&io, "online");
        scans(&mut io, &outputs, 6);
        eventually("written again", || {
            device.state.lock().unwrap().writes.len() == writes + 2
        });
        assert!(io.errors() > 0);
    }

    #[test]
    fn a_device_without_read_property_multiple_is_read_property_by_property() {
        let device = Device::start(7);
        device.state.lock().unwrap().rpm = false;
        device.set(0, 1, Value::Real(5.0));
        device.set(3, 2, Value::Enumerated(0));
        device.set(19, 3, Value::Unsigned(2));
        device.set(2, 4, Value::Real(1.0));
        device.set(0, 99, Value::Real(-4.0));
        let mut setup = points();
        setup["communication"]["on_stop"] = "hold".into();
        let mut io = BacnetIo::open("RC2", &device.address.to_string(), &setup, 20, 300).unwrap();
        wait_for(&io, "online");
        let mut inputs = vec![0u8; 16];
        io.read_inputs(&mut inputs);
        assert_eq!(f32::from_le_bytes(inputs[12..16].try_into().unwrap()), -4.0);
        assert!(device.state.lock().unwrap().reads >= 5);
        // Holding: stopping writes nothing.
        io.started(0);
        scans(&mut io, &[0, 0, 0, 0, 0], 4);
        let writes = device.state.lock().unwrap().writes.len();
        io.stopped();
        drop(io);
        assert_eq!(device.state.lock().unwrap().writes.len(), writes);
    }

    #[test]
    fn who_is_finds_the_device_with_its_name_vendor_and_model() {
        let device = Device::start(1030);
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let found = discover(
            &socket,
            device.address,
            false,
            None,
            Duration::from_millis(300),
        )
        .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].instance, found[0].vendor, found[0].max_apdu),
            (1030, 999, 1476)
        );
        let devices = describe(&found);
        assert_eq!(devices[0].label.as_deref(), Some("Room controller 1030"));
        assert_eq!(devices[0].identity["model_name"], "RC-100");
        assert_eq!(devices[0].identity["vendor_id"], 999);
        // Another instance range: no answer.
        assert!(discover(
            &socket,
            device.address,
            false,
            Some((1, 5)),
            Duration::from_millis(200)
        )
        .unwrap()
        .is_empty());
        // Through bus.scan at the device's address.
        let request = plc_runtime_client::bus::ScanRequest {
            protocol: "bacnet".into(),
            address: Some(device.address.to_string()),
            unit: None,
            interface: None,
            communication: serde_json::json!({"wait_ms": 300}),
        };
        let result = scan(&request).unwrap();
        assert_eq!(result.devices.len(), 1);
        assert_eq!(result.devices[0].identity["device_instance"], 1030);
    }
}
