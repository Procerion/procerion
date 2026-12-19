//! KNXnet/IP frames over UDP (port 3671). Every frame starts with a 6-byte header:
//! `06 10 <service type (2)> <total length (2)>`, big endian.
//!
//! Tunneling: CONNECT (with a HPAI for control and data and a CRI asking for a link layer
//! tunnel), TUNNELING_REQUEST/ACK with a channel and sequence number, CONNECTIONSTATE as the
//! heartbeat, DISCONNECT. Routing: ROUTING_INDICATION to multicast 224.0.23.12.
use std::net::{Ipv4Addr, SocketAddrV4};

pub const PORT: u16 = 3671;
pub const MULTICAST: Ipv4Addr = Ipv4Addr::new(224, 0, 23, 12);

pub const SEARCH_REQUEST: u16 = 0x0201;
pub const SEARCH_RESPONSE: u16 = 0x0202;
pub const CONNECT_REQUEST: u16 = 0x0205;
pub const CONNECT_RESPONSE: u16 = 0x0206;
pub const CONNECTIONSTATE_REQUEST: u16 = 0x0207;
pub const CONNECTIONSTATE_RESPONSE: u16 = 0x0208;
pub const DISCONNECT_REQUEST: u16 = 0x0209;
pub const DISCONNECT_RESPONSE: u16 = 0x020A;
pub const TUNNELING_REQUEST: u16 = 0x0420;
pub const TUNNELING_ACK: u16 = 0x0421;
pub const ROUTING_INDICATION: u16 = 0x0530;
pub const ROUTING_LOST_MESSAGE: u16 = 0x0531;
pub const ROUTING_BUSY: u16 = 0x0532;

/// Status codes in responses and acks.
pub const E_NO_ERROR: u8 = 0x00;
pub const E_CONNECTION_ID: u8 = 0x21;
pub const E_CONNECTION_TYPE: u8 = 0x22;
pub const E_CONNECTION_OPTION: u8 = 0x23;
pub const E_NO_MORE_CONNECTIONS: u8 = 0x24;
pub const E_DATA_CONNECTION: u8 = 0x26;
pub const E_KNX_CONNECTION: u8 = 0x27;
pub const E_TUNNELLING_LAYER: u8 = 0x29;

const TUNNEL_CONNECTION: u8 = 0x04;
const TUNNEL_LINKLAYER: u8 = 0x02;

pub fn status_text(status: u8) -> &'static str {
    match status {
        E_NO_ERROR => "no error",
        E_CONNECTION_ID => "unknown connection",
        E_CONNECTION_TYPE => "connection type not supported",
        E_CONNECTION_OPTION => "connection option not supported",
        E_NO_MORE_CONNECTIONS => "no free tunnel on the interface",
        E_DATA_CONNECTION => "error in the data connection",
        E_KNX_CONNECTION => "error in the KNX connection",
        E_TUNNELLING_LAYER => "tunnelling layer not supported",
        _ => "unknown error",
    }
}

/// Host protocol address information: where the other side sends to. `0.0.0.0:0` asks it to
/// answer to the address the datagram came from (needed behind NAT).
fn hpai(endpoint: SocketAddrV4) -> [u8; 8] {
    let ip = endpoint.ip().octets();
    let port = endpoint.port().to_be_bytes();
    [0x08, 0x01, ip[0], ip[1], ip[2], ip[3], port[0], port[1]]
}

fn read_hpai(data: &[u8]) -> Option<SocketAddrV4> {
    if data.len() < 8 || data[0] != 0x08 {
        return None;
    }
    Some(SocketAddrV4::new(
        Ipv4Addr::new(data[2], data[3], data[4], data[5]),
        u16::from_be_bytes([data[6], data[7]]),
    ))
}

fn frame(service: u16, body: &[u8]) -> Vec<u8> {
    let total = (6 + body.len()) as u16;
    let mut out = vec![0x06, 0x10];
    out.extend_from_slice(&service.to_be_bytes());
    out.extend_from_slice(&total.to_be_bytes());
    out.extend_from_slice(body);
    out
}

/// A received KNXnet/IP frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    ConnectResponse {
        channel: u8,
        status: u8,
        data: Option<SocketAddrV4>,
        /// The individual address the interface gave the tunnel.
        address: Option<u16>,
    },
    ConnectionStateResponse {
        channel: u8,
        status: u8,
    },
    DisconnectRequest {
        channel: u8,
    },
    DisconnectResponse {
        channel: u8,
        status: u8,
    },
    TunnelingRequest {
        channel: u8,
        sequence: u8,
        cemi: Vec<u8>,
    },
    TunnelingAck {
        channel: u8,
        sequence: u8,
        status: u8,
    },
    RoutingIndication {
        cemi: Vec<u8>,
    },
    RoutingBusy {
        wait_ms: u16,
    },
    RoutingLostMessage {
        lost: u16,
    },
    /// A frame this crate does not act on.
    Other {
        service: u16,
    },
}

pub fn connect_request(control: SocketAddrV4, data: SocketAddrV4) -> Vec<u8> {
    let mut body = Vec::with_capacity(20);
    body.extend_from_slice(&hpai(control));
    body.extend_from_slice(&hpai(data));
    body.extend_from_slice(&[0x04, TUNNEL_CONNECTION, TUNNEL_LINKLAYER, 0x00]);
    frame(CONNECT_REQUEST, &body)
}

pub fn connectionstate_request(channel: u8, control: SocketAddrV4) -> Vec<u8> {
    let mut body = vec![channel, 0];
    body.extend_from_slice(&hpai(control));
    frame(CONNECTIONSTATE_REQUEST, &body)
}

pub fn disconnect_request(channel: u8, control: SocketAddrV4) -> Vec<u8> {
    let mut body = vec![channel, 0];
    body.extend_from_slice(&hpai(control));
    frame(DISCONNECT_REQUEST, &body)
}

pub fn disconnect_response(channel: u8, status: u8) -> Vec<u8> {
    frame(DISCONNECT_RESPONSE, &[channel, status])
}

pub fn tunneling_request(channel: u8, sequence: u8, cemi: &[u8]) -> Vec<u8> {
    let mut body = vec![0x04, channel, sequence, 0];
    body.extend_from_slice(cemi);
    frame(TUNNELING_REQUEST, &body)
}

pub fn tunneling_ack(channel: u8, sequence: u8, status: u8) -> Vec<u8> {
    frame(TUNNELING_ACK, &[0x04, channel, sequence, status])
}

pub fn routing_indication(cemi: &[u8]) -> Vec<u8> {
    frame(ROUTING_INDICATION, cemi)
}

/// Decodes a datagram. Errors for anything that is not a well-formed KNXnet/IP frame.
pub fn decode(data: &[u8]) -> Result<Message, String> {
    if data.len() < 6 || data[0] != 0x06 || data[1] != 0x10 {
        return Err("not a KNXnet/IP frame".into());
    }
    let service = u16::from_be_bytes([data[2], data[3]]);
    let total = usize::from(u16::from_be_bytes([data[4], data[5]]));
    if total != data.len() {
        return Err(format!(
            "KNXnet/IP length {total} does not match {} bytes",
            data.len()
        ));
    }
    let body = &data[6..];
    let short = || format!("KNXnet/IP frame {service:#06x} too short");
    let need = |n: usize| {
        if body.len() >= n {
            Ok(())
        } else {
            Err(short())
        }
    };
    Ok(match service {
        CONNECT_RESPONSE => {
            need(2)?;
            let (channel, status) = (body[0], body[1]);
            let data = body.get(2..).and_then(read_hpai);
            // CRD: length 4, connection type, individual address.
            let address = body
                .get(10..14)
                .filter(|crd| crd[0] == 4 && crd[1] == TUNNEL_CONNECTION)
                .map(|crd| u16::from_be_bytes([crd[2], crd[3]]));
            Message::ConnectResponse {
                channel,
                status,
                data,
                address,
            }
        }
        CONNECTIONSTATE_RESPONSE => {
            need(2)?;
            Message::ConnectionStateResponse {
                channel: body[0],
                status: body[1],
            }
        }
        DISCONNECT_REQUEST => {
            need(1)?;
            Message::DisconnectRequest { channel: body[0] }
        }
        DISCONNECT_RESPONSE => {
            need(2)?;
            Message::DisconnectResponse {
                channel: body[0],
                status: body[1],
            }
        }
        TUNNELING_REQUEST => {
            need(4)?;
            let header = usize::from(body[0]);
            if header < 4 || body.len() < header {
                return Err(short());
            }
            Message::TunnelingRequest {
                channel: body[1],
                sequence: body[2],
                cemi: body[header..].to_vec(),
            }
        }
        TUNNELING_ACK => {
            need(4)?;
            Message::TunnelingAck {
                channel: body[1],
                sequence: body[2],
                status: body[3],
            }
        }
        ROUTING_INDICATION => Message::RoutingIndication {
            cemi: body.to_vec(),
        },
        ROUTING_BUSY => {
            need(6)?;
            Message::RoutingBusy {
                wait_ms: u16::from_be_bytes([body[2], body[3]]),
            }
        }
        ROUTING_LOST_MESSAGE => {
            need(4)?;
            Message::RoutingLostMessage {
                lost: u16::from_be_bytes([body[2], body[3]]),
            }
        }
        service => Message::Other { service },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connect_request_asks_for_a_link_layer_tunnel() {
        let nat = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0);
        let bytes = connect_request(nat, nat);
        assert_eq!(
            bytes,
            [
                0x06, 0x10, 0x02, 0x05, 0x00, 0x1A, 0x08, 0x01, 0, 0, 0, 0, 0, 0, 0x08, 0x01, 0, 0,
                0, 0, 0, 0, 0x04, 0x04, 0x02, 0x00
            ]
        );
    }

    #[test]
    fn a_connect_response_gives_channel_endpoint_and_address() {
        let bytes = [
            0x06, 0x10, 0x02, 0x06, 0x00, 0x14, 0x15, 0x00, 0x08, 0x01, 192, 168, 1, 50, 0x0E,
            0x57, 0x04, 0x04, 0x11, 0xFF,
        ];
        assert_eq!(
            decode(&bytes).unwrap(),
            Message::ConnectResponse {
                channel: 0x15,
                status: 0,
                data: Some(SocketAddrV4::new(Ipv4Addr::new(192, 168, 1, 50), 3671)),
                address: Some(0x11FF),
            }
        );
        // Refused: no free tunnel, no endpoint.
        let refused = [0x06, 0x10, 0x02, 0x06, 0x00, 0x08, 0x00, 0x24];
        assert!(matches!(
            decode(&refused).unwrap(),
            Message::ConnectResponse {
                status: E_NO_MORE_CONNECTIONS,
                data: None,
                ..
            }
        ));
    }

    #[test]
    fn tunneling_frames_round_trip() {
        let cemi = [
            0x29, 0x00, 0xBC, 0xE0, 0x11, 0x05, 0x0A, 0x03, 0x01, 0x00, 0x81,
        ];
        let request = tunneling_request(7, 200, &cemi);
        assert_eq!(
            &request[..10],
            &[0x06, 0x10, 0x04, 0x20, 0x00, 0x15, 0x04, 7, 200, 0]
        );
        assert_eq!(
            decode(&request).unwrap(),
            Message::TunnelingRequest {
                channel: 7,
                sequence: 200,
                cemi: cemi.to_vec()
            }
        );
        assert_eq!(
            decode(&tunneling_ack(7, 200, 0)).unwrap(),
            Message::TunnelingAck {
                channel: 7,
                sequence: 200,
                status: 0
            }
        );
        assert_eq!(
            decode(&routing_indication(&cemi)).unwrap(),
            Message::RoutingIndication {
                cemi: cemi.to_vec()
            }
        );
    }

    #[test]
    fn malformed_datagrams_are_rejected() {
        assert!(decode(&[0x06, 0x10, 0x04, 0x20]).is_err());
        assert!(decode(&[0x06, 0x10, 0x04, 0x20, 0x00, 0x09, 0x04, 1, 2]).is_err());
        assert!(decode(&[0x06, 0x10, 0x04, 0x21, 0x00, 0x07, 0x04]).is_err());
        assert!(decode(b"hello!").is_err());
    }
}
