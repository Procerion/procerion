//! MQTT 3.1.1 (OASIS standard, 2014): the packets a client sends and receives, for the data
//! sources on the PLC (plugin API v1.36). Only what a subscriber needs: CONNECT, SUBSCRIBE,
//! PUBACK, PINGREQ and DISCONNECT out; CONNACK, PUBLISH, SUBACK, PINGRESP in. PUBLISH can be
//! written too, for tests and for publishing later. No I/O here: the runtime and Studio bring
//! their own connections, and [`Framer`] cuts the bytes they read into packets.

/// The usual port without TLS.
pub const PORT: u16 = 1883;
/// The usual port with TLS.
pub const TLS_PORT: u16 = 8883;
/// The longest topic filter a data source may have.
pub const MAX_FILTER: usize = 256;
/// The longest client identifier (3.1.1 asks a server to take at least 23 bytes).
pub const MAX_CLIENT_ID: usize = 23;

const CONNECT: u8 = 1;
const CONNACK: u8 = 2;
const PUBLISH: u8 = 3;
const PUBACK: u8 = 4;
const SUBSCRIBE: u8 = 8;
const SUBACK: u8 = 9;
const PINGREQ: u8 = 12;
const PINGRESP: u8 = 13;
const DISCONNECT: u8 = 14;

/// What a client sends to connect. A clean session: the broker keeps nothing between two
/// connections, and the client subscribes again each time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connect<'a> {
    pub client_id: &'a str,
    pub username: Option<&'a str>,
    pub password: Option<&'a str>,
    pub keepalive_s: u16,
    /// The last will: (topic, message, retain), published by the broker with QoS 1 when the
    /// connection is lost without DISCONNECT.
    pub will: Option<(&'a str, &'a [u8], bool)>,
}

fn remaining_length(mut length: usize, out: &mut Vec<u8>) {
    loop {
        let mut byte = (length % 128) as u8;
        length /= 128;
        if length > 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if length == 0 {
            break;
        }
    }
}

fn packet(first: u8, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 5);
    out.push(first);
    remaining_length(body.len(), &mut out);
    out.extend_from_slice(body);
    out
}

fn text(value: &str, out: &mut Vec<u8>) {
    let bytes = value.as_bytes();
    let length = bytes.len().min(u16::MAX as usize);
    out.extend_from_slice(&(length as u16).to_be_bytes());
    out.extend_from_slice(&bytes[..length]);
}

/// CONNECT.
pub fn connect(request: &Connect) -> Vec<u8> {
    let mut body = Vec::new();
    text("MQTT", &mut body);
    body.push(4); // protocol level 3.1.1
    let mut flags = 0x02; // clean session
    if let Some((_, _, retain)) = request.will {
        flags |= 0x04 | (1 << 3) | if retain { 0x20 } else { 0 };
    }
    if request.username.is_some() {
        flags |= 0x80;
        if request.password.is_some() {
            flags |= 0x40;
        }
    }
    body.push(flags);
    body.extend_from_slice(&request.keepalive_s.to_be_bytes());
    text(request.client_id, &mut body);
    if let Some((topic, message, _)) = request.will {
        text(topic, &mut body);
        let length = message.len().min(u16::MAX as usize);
        body.extend_from_slice(&(length as u16).to_be_bytes());
        body.extend_from_slice(&message[..length]);
    }
    if let Some(username) = request.username {
        text(username, &mut body);
        if let Some(password) = request.password {
            text(password, &mut body);
        }
    }
    packet(CONNECT << 4, &body)
}

/// SUBSCRIBE with one or more filters and the QoS asked for each.
pub fn subscribe(packet_id: u16, filters: &[(&str, u8)]) -> Vec<u8> {
    let mut body = packet_id.to_be_bytes().to_vec();
    for (filter, qos) in filters {
        text(filter, &mut body);
        body.push(*qos);
    }
    packet((SUBSCRIBE << 4) | 0x02, &body)
}

/// PUBACK for a PUBLISH with QoS 1.
pub fn puback(packet_id: u16) -> Vec<u8> {
    packet(PUBACK << 4, &packet_id.to_be_bytes())
}

/// PINGREQ.
pub fn pingreq() -> Vec<u8> {
    vec![PINGREQ << 4, 0]
}

/// DISCONNECT.
pub fn disconnect() -> Vec<u8> {
    vec![DISCONNECT << 4, 0]
}

/// PUBLISH; `packet_id` only with QoS 1 or 2.
pub fn publish(
    topic: &str,
    payload: &[u8],
    qos: u8,
    retain: bool,
    packet_id: Option<u16>,
) -> Vec<u8> {
    let mut body = Vec::with_capacity(topic.len() + payload.len() + 4);
    text(topic, &mut body);
    if qos > 0 {
        body.extend_from_slice(&packet_id.unwrap_or(1).to_be_bytes());
    }
    body.extend_from_slice(payload);
    packet((PUBLISH << 4) | ((qos & 3) << 1) | u8::from(retain), &body)
}

/// A packet read from the other side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Packet {
    ConnAck {
        session_present: bool,
        code: u8,
    },
    Publish {
        topic: String,
        payload: Vec<u8>,
        qos: u8,
        retain: bool,
        packet_id: Option<u16>,
    },
    PubAck(u16),
    SubAck {
        packet_id: u16,
        codes: Vec<u8>,
    },
    PingResp,
    /// Any other packet, whole: the type, the flags of the first byte and the body.
    Other {
        kind: u8,
        flags: u8,
        body: Vec<u8>,
    },
}

fn read_text(body: &[u8], at: &mut usize) -> Result<String, String> {
    let length = body
        .get(*at..*at + 2)
        .map(|b| u16::from_be_bytes([b[0], b[1]]) as usize)
        .ok_or("a packet ended inside a text")?;
    let bytes = body
        .get(*at + 2..*at + 2 + length)
        .ok_or("a packet ended inside a text")?;
    *at += 2 + length;
    String::from_utf8(bytes.to_vec()).map_err(|_| "a text in a packet is not UTF-8".to_string())
}

fn read_id(body: &[u8], at: usize) -> Result<u16, String> {
    body.get(at..at + 2)
        .map(|b| u16::from_be_bytes([b[0], b[1]]))
        .ok_or_else(|| "a packet has no packet identifier".to_string())
}

/// Reads one packet from its first byte and body.
pub fn decode(first: u8, body: &[u8]) -> Result<Packet, String> {
    let kind = first >> 4;
    let flags = first & 0x0F;
    Ok(match kind {
        CONNACK => {
            if body.len() != 2 {
                return Err("CONNACK has two bytes".into());
            }
            Packet::ConnAck {
                session_present: body[0] & 1 == 1,
                code: body[1],
            }
        }
        PUBLISH => {
            let qos = (flags >> 1) & 3;
            if qos == 3 {
                return Err("PUBLISH with QoS 3".into());
            }
            let mut at = 0;
            let topic = read_text(body, &mut at)?;
            let packet_id = if qos > 0 {
                let id = read_id(body, at)?;
                at += 2;
                Some(id)
            } else {
                None
            };
            Packet::Publish {
                topic,
                payload: body[at..].to_vec(),
                qos,
                retain: flags & 1 == 1,
                packet_id,
            }
        }
        PUBACK => Packet::PubAck(read_id(body, 0)?),
        SUBACK => Packet::SubAck {
            packet_id: read_id(body, 0)?,
            codes: body[2..].to_vec(),
        },
        PINGRESP => Packet::PingResp,
        _ => Packet::Other {
            kind,
            flags,
            body: body.to_vec(),
        },
    })
}

/// Cuts the bytes read from a connection into packets; a read may end anywhere in a packet.
#[derive(Debug, Default)]
pub struct Framer {
    buffer: Vec<u8>,
}

impl Framer {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    /// The next whole packet, if the bytes so far hold one. A packet larger than `max_bytes`
    /// is an error (the connection should be closed).
    pub fn next(&mut self, max_bytes: usize) -> Result<Option<Packet>, String> {
        let Some(&first) = self.buffer.first() else {
            return Ok(None);
        };
        let mut length = 0usize;
        let mut at = 1;
        loop {
            let Some(&byte) = self.buffer.get(at) else {
                return Ok(None);
            };
            length += ((byte & 0x7F) as usize) << (7 * (at - 1));
            at += 1;
            if byte & 0x80 == 0 {
                break;
            }
            if at > 4 {
                return Err("a packet's length has more than four bytes".into());
            }
        }
        if length > max_bytes {
            return Err(format!(
                "a packet of {length} bytes is larger than the {max_bytes} allowed"
            ));
        }
        if self.buffer.len() < at + length {
            return Ok(None);
        }
        let body: Vec<u8> = self.buffer[at..at + length].to_vec();
        self.buffer.drain(..at + length);
        decode(first, &body).map(Some)
    }
}

/// Whether a topic filter may be subscribed: `+` stands alone for one level, `#` alone and last
/// for the rest.
pub fn valid_filter(filter: &str) -> bool {
    if filter.is_empty() || filter.len() > MAX_FILTER || filter.contains('\0') {
        return false;
    }
    let levels: Vec<&str> = filter.split('/').collect();
    levels.iter().enumerate().all(|(index, level)| {
        if level.contains('#') {
            *level == "#" && index == levels.len() - 1
        } else {
            !level.contains('+') || *level == "+"
        }
    })
}

/// Whether a topic may be published to: no wildcards.
pub fn valid_topic(topic: &str) -> bool {
    !topic.is_empty() && topic.len() <= MAX_FILTER && !topic.contains(['\0', '+', '#'])
}

/// Whether `topic` matches `filter` (3.1.1 section 4.7). A topic starting with `$` matches only
/// a filter that does not start with a wildcard.
pub fn matches(filter: &str, topic: &str) -> bool {
    if topic.starts_with('$') && (filter.starts_with('+') || filter.starts_with('#')) {
        return false;
    }
    let mut topic_levels = topic.split('/');
    for level in filter.split('/') {
        if level == "#" {
            return true;
        }
        match topic_levels.next() {
            Some(part) if level == "+" || level == part => {}
            _ => return false,
        }
    }
    topic_levels.next().is_none()
}

/// What a CONNACK return code means.
pub fn connack_text(code: u8) -> &'static str {
    match code {
        0 => "accepted",
        1 => "the broker does not take MQTT 3.1.1",
        2 => "the broker refused the client identifier",
        3 => "the broker is not available",
        4 => "the user name or password was refused",
        5 => "not authorised",
        _ => "refused",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_all(bytes: &[u8]) -> Packet {
        let mut framer = Framer::default();
        framer.push(bytes);
        framer.next(1 << 20).unwrap().unwrap()
    }

    #[test]
    fn a_connect_is_written_as_the_standard_shows() {
        let bytes = connect(&Connect {
            client_id: "plc",
            username: Some("u"),
            password: Some("p"),
            keepalive_s: 60,
            will: None,
        });
        assert_eq!(
            bytes,
            [
                0x10, 21, 0, 4, b'M', b'Q', b'T', b'T', 4, 0xC2, 0, 60, 0, 3, b'p', b'l', b'c', 0,
                1, b'u', 0, 1, b'p'
            ]
        );
        assert_eq!(
            subscribe(10, &[("a/+", 1)]),
            [0x82, 8, 0, 10, 0, 3, b'a', b'/', b'+', 1]
        );
        assert_eq!(puback(258), [0x40, 2, 1, 2]);
        let with_will = connect(&Connect {
            client_id: "c",
            username: None,
            password: None,
            keepalive_s: 30,
            will: Some(("s", b"offline", true)),
        });
        // Clean session, will, will QoS 1, will retain.
        assert_eq!(with_will[9], 0x02 | 0x04 | 0x08 | 0x20);
        assert!(with_will.ends_with(b"\0\x01s\0\x07offline"));
        assert_eq!(pingreq(), [0xC0, 0]);
    }

    #[test]
    fn packets_are_cut_out_of_reads_that_end_anywhere() {
        let payload = vec![b'x'; 300];
        let mut stream = publish("t/1", &payload, 1, true, Some(7));
        stream.extend_from_slice(&[0x20, 2, 0, 0, 0xD0, 0, 0x90, 3, 0, 5, 0x80]);
        let mut framer = Framer::default();
        let mut packets = Vec::new();
        for chunk in stream.chunks(3) {
            framer.push(chunk);
            while let Some(packet) = framer.next(1024).unwrap() {
                packets.push(packet);
            }
        }
        assert_eq!(
            packets,
            [
                Packet::Publish {
                    topic: "t/1".into(),
                    payload,
                    qos: 1,
                    retain: true,
                    packet_id: Some(7)
                },
                Packet::ConnAck {
                    session_present: false,
                    code: 0
                },
                Packet::PingResp,
                Packet::SubAck {
                    packet_id: 5,
                    codes: vec![0x80]
                },
            ]
        );
        let mut framer = Framer::default();
        framer.push(&publish("t", &[0; 2000], 0, false, None));
        assert!(framer.next(1024).unwrap_err().contains("larger"));
        assert_eq!(
            read_all(&publish("t", b"1", 0, false, None)),
            Packet::Publish {
                topic: "t".into(),
                payload: b"1".to_vec(),
                qos: 0,
                retain: false,
                packet_id: None
            }
        );
    }

    #[test]
    fn filters_match_topics_as_the_standard_says() {
        assert!(matches("sport/tennis/#", "sport/tennis"));
        assert!(matches("sport/tennis/#", "sport/tennis/player1/ranking"));
        assert!(matches("sport/+/player1", "sport/tennis/player1"));
        assert!(!matches("sport/+", "sport/tennis/player1"));
        assert!(matches("+/+", "/finance"));
        assert!(matches("#", "a/b"));
        assert!(!matches("#", "$SYS/uptime"));
        assert!(matches("$SYS/#", "$SYS/uptime"));
        assert!(!matches("a/b", "a/b/c"));
        assert!(valid_filter("a/+/#") && valid_filter("+") && valid_filter("#"));
        assert!(!valid_filter("a/#/b") && !valid_filter("a+") && !valid_filter("a/b#"));
        assert!(!valid_filter(""));
        assert!(valid_topic("a/b") && !valid_topic("a/+"));
    }
}
