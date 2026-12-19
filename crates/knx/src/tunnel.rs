//! A KNXnet/IP tunneling connection as a state machine without I/O. Feed it received datagrams
//! ([`Tunnel::receive`]) and the time ([`Tunnel::poll`]); take the datagrams to send
//! ([`Tunnel::transmit`]) and what happened ([`Tunnel::event`]).
//!
//! Timing from the KNXnet/IP tunneling description: a TUNNELING_ACK within 1 s, else the
//! request is sent once more and then the connection is given up; a CONNECTIONSTATE_REQUEST
//! (heartbeat) every 60 s, answered within 10 s, three misses end the connection; CONNECT is
//! answered within 10 s. After the request is acknowledged the interface reports the result on
//! the bus with `L_Data.con`; the next telegram waits for it (at most 3 s).
use crate::cemi::{self, Frame};
use crate::knxip::{self, Message};
use std::collections::VecDeque;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::{Duration, Instant};

pub const ACK_TIMEOUT: Duration = Duration::from_secs(1);
pub const CONFIRM_TIMEOUT: Duration = Duration::from_secs(3);
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub const HEARTBEAT: Duration = Duration::from_secs(60);
pub const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(10);
pub const RECONNECT_DELAY: Duration = Duration::from_secs(5);
/// Telegrams waiting to be sent; more are refused.
pub const QUEUE_LIMIT: usize = 256;

/// Where a datagram goes: the interface's control endpoint (the address configured) or the
/// data endpoint from its CONNECT_RESPONSE.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Control,
    Data(SocketAddrV4),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Connected {
        channel: u8,
        /// The tunnel's individual address on the bus.
        address: Option<u16>,
    },
    Disconnected {
        reason: String,
    },
    /// A telegram from the bus (`L_Data.ind`).
    Telegram(Frame),
    /// The result of a telegram we sent (`L_Data.con`); `failed` if it did not reach the bus.
    Confirmed {
        frame: Frame,
        failed: bool,
    },
    /// Telegrams that were queued when the connection was lost.
    Dropped(usize),
    /// The interface answers the heartbeat but reports that its own KNX bus connection has
    /// failed (`E_KNX_CONNECTION`), or that it works again. The tunnel stays open meanwhile.
    BusStatus {
        ok: bool,
    },
}

#[derive(Debug)]
enum State {
    /// Waiting until `at` before connecting.
    Idle {
        at: Instant,
    },
    Connecting {
        since: Instant,
    },
    Connected(Connection),
}

#[derive(Debug)]
struct Connection {
    channel: u8,
    data: Target,
    send_sequence: u8,
    receive_sequence: u8,
    /// The telegram waiting for its ack: bytes, when sent, whether it was repeated.
    in_flight: Option<(Vec<u8>, Instant, bool)>,
    /// Acked, waiting for L_Data.con since this time.
    confirming: Option<Instant>,
    heartbeat_due: Instant,
    heartbeat_sent: Option<Instant>,
    heartbeat_misses: u32,
    /// The interface reported a KNX bus fault in its last heartbeat answer.
    bus_fault: bool,
}

#[derive(Debug)]
pub struct Tunnel {
    /// Our HPAI for control and data; 0.0.0.0:0 lets the interface answer to the sender.
    local: SocketAddrV4,
    state: State,
    queue: VecDeque<Vec<u8>>,
    outbox: VecDeque<(Target, Vec<u8>)>,
    events: VecDeque<Event>,
}

impl Tunnel {
    /// Starts connecting at once. `local` is the address the interface should answer to;
    /// use [`Tunnel::nat`] unless the interface needs the real address.
    pub fn new(local: SocketAddrV4, now: Instant) -> Self {
        Self {
            local,
            state: State::Idle { at: now },
            queue: VecDeque::new(),
            outbox: VecDeque::new(),
            events: VecDeque::new(),
        }
    }

    pub fn nat() -> SocketAddrV4 {
        SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)
    }

    pub fn is_connected(&self) -> bool {
        matches!(self.state, State::Connected(_))
    }

    /// Queues a telegram (as `L_Data.req`). Refused while the queue is full.
    pub fn send(&mut self, mut frame: Frame) -> Result<(), String> {
        if self.queue.len() >= QUEUE_LIMIT {
            return Err("the KNX send queue is full".into());
        }
        frame.code = cemi::L_DATA_REQ;
        self.queue.push_back(frame.encode());
        Ok(())
    }

    /// Ends the connection (DISCONNECT_REQUEST) and stays idle until `reconnect_at`.
    pub fn disconnect(&mut self, now: Instant, reconnect_after: Duration) {
        if let State::Connected(c) = &self.state {
            let request = knxip::disconnect_request(c.channel, self.local);
            self.outbox.push_back((Target::Control, request));
        }
        self.lose("disconnected", now + reconnect_after);
    }

    pub fn transmit(&mut self) -> Option<(Target, Vec<u8>)> {
        self.outbox.pop_front()
    }

    pub fn event(&mut self) -> Option<Event> {
        self.events.pop_front()
    }

    fn lose(&mut self, reason: &str, reconnect_at: Instant) {
        let was_connected = !matches!(self.state, State::Idle { .. });
        self.state = State::Idle { at: reconnect_at };
        if was_connected {
            self.events.push_back(Event::Disconnected {
                reason: reason.into(),
            });
        }
        if !self.queue.is_empty() {
            self.events.push_back(Event::Dropped(self.queue.len()));
            self.queue.clear();
        }
    }

    /// Timers: connecting, repeats, heartbeat, and the next queued telegram.
    pub fn poll(&mut self, now: Instant) {
        match &mut self.state {
            State::Idle { at } => {
                if now >= *at {
                    let request = knxip::connect_request(self.local, self.local);
                    self.outbox.push_back((Target::Control, request));
                    self.state = State::Connecting { since: now };
                }
            }
            State::Connecting { since } => {
                if now.duration_since(*since) >= CONNECT_TIMEOUT {
                    self.state = State::Idle { at: now };
                    self.events.push_back(Event::Disconnected {
                        reason: "no answer to CONNECT_REQUEST".into(),
                    });
                }
            }
            State::Connected(c) => {
                // Ack timeout: repeat once, then give up.
                if let Some((bytes, sent, repeated)) = &mut c.in_flight {
                    if now.duration_since(*sent) >= ACK_TIMEOUT {
                        if *repeated {
                            let channel = c.channel;
                            self.outbox.push_back((
                                Target::Control,
                                knxip::disconnect_request(channel, self.local),
                            ));
                            self.lose("no TUNNELING_ACK", now + RECONNECT_DELAY);
                            return;
                        }
                        *sent = now;
                        *repeated = true;
                        self.outbox.push_back((c.data, bytes.clone()));
                    }
                }
                if c.confirming
                    .is_some_and(|since| now.duration_since(since) >= CONFIRM_TIMEOUT)
                {
                    c.confirming = None;
                }
                // Heartbeat.
                if let Some(sent) = c.heartbeat_sent {
                    if now.duration_since(sent) >= HEARTBEAT_TIMEOUT {
                        c.heartbeat_misses += 1;
                        c.heartbeat_sent = None;
                        if c.heartbeat_misses >= 3 {
                            let channel = c.channel;
                            self.outbox.push_back((
                                Target::Control,
                                knxip::disconnect_request(channel, self.local),
                            ));
                            self.lose("no answer to the heartbeat", now + RECONNECT_DELAY);
                            return;
                        }
                        c.heartbeat_due = now;
                    }
                }
                if c.heartbeat_sent.is_none() && now >= c.heartbeat_due {
                    self.outbox.push_back((
                        Target::Control,
                        knxip::connectionstate_request(c.channel, self.local),
                    ));
                    c.heartbeat_sent = Some(now);
                }
                // Next telegram.
                if c.in_flight.is_none() && c.confirming.is_none() {
                    if let Some(cemi) = self.queue.pop_front() {
                        let bytes = knxip::tunneling_request(c.channel, c.send_sequence, &cemi);
                        self.outbox.push_back((c.data, bytes.clone()));
                        c.in_flight = Some((bytes, now, false));
                    }
                }
            }
        }
    }

    /// A datagram from the interface.
    pub fn receive(&mut self, datagram: &[u8], now: Instant) {
        let Ok(message) = knxip::decode(datagram) else {
            return;
        };
        match message {
            Message::ConnectResponse {
                channel,
                status,
                data,
                address,
            } => {
                if !matches!(self.state, State::Connecting { .. }) {
                    return;
                }
                if status != knxip::E_NO_ERROR {
                    self.state = State::Idle {
                        at: now + RECONNECT_DELAY,
                    };
                    // All tunnels taken: by another program (ETS, a visualisation), or by a
                    // tunnel an earlier gateway left without DISCONNECT, which the interface
                    // drops after two minutes without heartbeat (KNXnet/IP). Say so.
                    let hint = if status == knxip::E_NO_MORE_CONNECTIONS {
                        "; another program uses the interface's tunnels, or one is left from an earlier connection (the interface frees it within 2 minutes); trying again"
                    } else {
                        ""
                    };
                    self.events.push_back(Event::Disconnected {
                        reason: format!("CONNECT refused: {}{hint}", knxip::status_text(status)),
                    });
                    return;
                }
                let data = match data {
                    Some(endpoint) if !endpoint.ip().is_unspecified() && endpoint.port() != 0 => {
                        Target::Data(endpoint)
                    }
                    _ => Target::Control,
                };
                self.state = State::Connected(Connection {
                    channel,
                    data,
                    send_sequence: 0,
                    receive_sequence: 0,
                    in_flight: None,
                    confirming: None,
                    heartbeat_due: now + HEARTBEAT,
                    heartbeat_sent: None,
                    heartbeat_misses: 0,
                    bus_fault: false,
                });
                self.events.push_back(Event::Connected { channel, address });
            }
            Message::ConnectionStateResponse { channel, status } => {
                if let State::Connected(c) = &mut self.state {
                    if channel != c.channel {
                        return;
                    }
                    // E_KNX_CONNECTION: the interface still knows the tunnel and answers, but its
                    // link to the KNX bus has failed (for example no bus voltage). Reconnecting
                    // would not help and only churns tunnels; keep it and report the bus state.
                    if status == knxip::E_NO_ERROR || status == knxip::E_KNX_CONNECTION {
                        c.heartbeat_sent = None;
                        c.heartbeat_misses = 0;
                        c.heartbeat_due = now + HEARTBEAT;
                        let fault = status == knxip::E_KNX_CONNECTION;
                        if fault != c.bus_fault {
                            c.bus_fault = fault;
                            self.events.push_back(Event::BusStatus { ok: !fault });
                        }
                    } else {
                        self.lose(
                            &format!("heartbeat: {}", knxip::status_text(status)),
                            now + RECONNECT_DELAY,
                        );
                    }
                }
            }
            Message::DisconnectRequest { channel } => {
                if let State::Connected(c) = &self.state {
                    if channel == c.channel {
                        self.outbox.push_back((
                            Target::Control,
                            knxip::disconnect_response(channel, knxip::E_NO_ERROR),
                        ));
                        self.lose("the interface closed the tunnel", now + RECONNECT_DELAY);
                    }
                }
            }
            Message::TunnelingAck {
                channel,
                sequence,
                status,
            } => {
                if let State::Connected(c) = &mut self.state {
                    if channel != c.channel || sequence != c.send_sequence || c.in_flight.is_none()
                    {
                        return;
                    }
                    if status != knxip::E_NO_ERROR {
                        // Treated like a missing ack: the timer repeats it.
                        return;
                    }
                    c.in_flight = None;
                    c.send_sequence = c.send_sequence.wrapping_add(1);
                    c.confirming = Some(now);
                }
            }
            Message::TunnelingRequest {
                channel,
                sequence,
                cemi,
            } => {
                let State::Connected(c) = &mut self.state else {
                    return;
                };
                if channel != c.channel {
                    return;
                }
                if sequence == c.receive_sequence.wrapping_sub(1) {
                    // Our ack was lost: acknowledge again, do not deliver twice.
                    self.outbox.push_back((
                        c.data,
                        knxip::tunneling_ack(channel, sequence, knxip::E_NO_ERROR),
                    ));
                    return;
                }
                if sequence != c.receive_sequence {
                    return;
                }
                self.outbox.push_back((
                    c.data,
                    knxip::tunneling_ack(channel, sequence, knxip::E_NO_ERROR),
                ));
                c.receive_sequence = c.receive_sequence.wrapping_add(1);
                match Frame::decode(&cemi) {
                    Ok(frame) if frame.code == cemi::L_DATA_CON => {
                        c.confirming = None;
                        let failed = frame.failed;
                        self.events.push_back(Event::Confirmed { frame, failed });
                    }
                    Ok(frame) if frame.code == cemi::L_DATA_IND => {
                        self.events.push_back(Event::Telegram(frame));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::address::GroupAddress;
    use crate::cemi::{Apci, Payload};

    const CHANNEL: u8 = 9;

    fn connect_response(status: u8) -> Vec<u8> {
        vec![
            0x06, 0x10, 0x02, 0x06, 0x00, 0x14, CHANNEL, status, 0x08, 0x01, 0, 0, 0, 0, 0, 0,
            0x04, 0x04, 0x11, 0xF0,
        ]
    }

    fn write(ga: &str, value: u8) -> Frame {
        Frame::group(
            cemi::L_DATA_REQ,
            ga.parse::<GroupAddress>().unwrap(),
            Apci::GroupValueWrite,
            Payload::Small(value),
        )
    }

    fn sent(tunnel: &mut Tunnel) -> Vec<Message> {
        std::iter::from_fn(|| tunnel.transmit())
            .map(|(_, bytes)| knxip::decode(&bytes).unwrap())
            .collect()
    }

    fn connected(now: Instant) -> Tunnel {
        let mut tunnel = Tunnel::new(Tunnel::nat(), now);
        tunnel.poll(now);
        assert!(matches!(
            sent(&mut tunnel)[..],
            [Message::Other { service: 0x0205 }]
        ));
        tunnel.receive(&connect_response(0), now);
        assert_eq!(
            tunnel.event(),
            Some(Event::Connected {
                channel: CHANNEL,
                address: Some(0x11F0)
            })
        );
        tunnel
    }

    #[test]
    fn telegrams_are_sent_one_at_a_time_with_acks_and_confirmations() {
        let t0 = Instant::now();
        let mut tunnel = connected(t0);
        tunnel.send(write("1/2/3", 1)).unwrap();
        tunnel.send(write("1/2/4", 0)).unwrap();
        tunnel.poll(t0);
        let out = sent(&mut tunnel);
        assert_eq!(out.len(), 1);
        let Message::TunnelingRequest {
            channel,
            sequence,
            cemi,
        } = &out[0]
        else {
            panic!("{out:?}")
        };
        assert_eq!((*channel, *sequence), (CHANNEL, 0));
        assert_eq!(Frame::decode(cemi).unwrap().destination, 0x0A03);
        // Nothing more until the ack and the confirmation.
        tunnel.poll(t0);
        assert!(sent(&mut tunnel).is_empty());
        tunnel.receive(&knxip::tunneling_ack(CHANNEL, 0, 0), t0);
        tunnel.poll(t0);
        assert!(sent(&mut tunnel).is_empty());
        let mut con = write("1/2/3", 1);
        con.code = cemi::L_DATA_CON;
        tunnel.receive(&knxip::tunneling_request(CHANNEL, 0, &con.encode()), t0);
        assert!(matches!(
            sent(&mut tunnel)[..],
            [Message::TunnelingAck { sequence: 0, .. }]
        ));
        assert!(matches!(
            tunnel.event(),
            Some(Event::Confirmed { failed: false, .. })
        ));
        tunnel.poll(t0);
        assert!(matches!(
            sent(&mut tunnel)[..],
            [Message::TunnelingRequest { sequence: 1, .. }]
        ));
    }

    #[test]
    fn a_missing_ack_repeats_once_then_reconnects() {
        let t0 = Instant::now();
        let mut tunnel = connected(t0);
        tunnel.send(write("1/2/3", 1)).unwrap();
        tunnel.send(write("1/2/3", 0)).unwrap();
        tunnel.poll(t0);
        sent(&mut tunnel);
        tunnel.poll(t0 + ACK_TIMEOUT);
        assert!(matches!(
            sent(&mut tunnel)[..],
            [Message::TunnelingRequest { sequence: 0, .. }]
        ));
        tunnel.poll(t0 + ACK_TIMEOUT * 2);
        assert!(matches!(
            sent(&mut tunnel)[..],
            [Message::DisconnectRequest { channel: CHANNEL }]
        ));
        assert!(matches!(tunnel.event(), Some(Event::Disconnected { .. })));
        assert_eq!(tunnel.event(), Some(Event::Dropped(1)));
        assert!(!tunnel.is_connected());
        // Connects again after the delay.
        tunnel.poll(t0 + ACK_TIMEOUT * 2 + RECONNECT_DELAY);
        assert!(matches!(
            sent(&mut tunnel)[..],
            [Message::Other { service: 0x0205 }]
        ));
    }

    #[test]
    fn bus_telegrams_are_acked_and_delivered_once_in_sequence() {
        let t0 = Instant::now();
        let mut tunnel = connected(t0);
        let mut ind = write("0/0/1", 1);
        ind.code = cemi::L_DATA_IND;
        let request = knxip::tunneling_request(CHANNEL, 0, &ind.encode());
        tunnel.receive(&request, t0);
        assert!(matches!(tunnel.event(), Some(Event::Telegram(_))));
        // The same sequence again (our ack got lost): acked, not delivered.
        tunnel.receive(&request, t0);
        assert_eq!(sent(&mut tunnel).len(), 2);
        assert_eq!(tunnel.event(), None);
        // Out of sequence: ignored.
        tunnel.receive(&knxip::tunneling_request(CHANNEL, 5, &ind.encode()), t0);
        assert!(sent(&mut tunnel).is_empty());
        // Another channel: ignored.
        tunnel.receive(&knxip::tunneling_request(3, 1, &ind.encode()), t0);
        assert!(sent(&mut tunnel).is_empty());
    }

    #[test]
    fn the_heartbeat_keeps_the_tunnel_and_three_misses_end_it() {
        let t0 = Instant::now();
        let mut tunnel = connected(t0);
        tunnel.poll(t0 + HEARTBEAT);
        assert!(matches!(
            sent(&mut tunnel)[..],
            [Message::Other { service: 0x0207 }]
        ));
        let ok = [0x06, 0x10, 0x02, 0x08, 0x00, 0x08, CHANNEL, 0];
        tunnel.receive(&ok, t0 + HEARTBEAT);
        let mut now = t0 + HEARTBEAT * 2;
        tunnel.poll(now);
        assert_eq!(sent(&mut tunnel).len(), 1);
        for _ in 0..3 {
            now += HEARTBEAT_TIMEOUT;
            tunnel.poll(now);
        }
        assert!(!tunnel.is_connected());
        assert!(matches!(tunnel.event(), Some(Event::Disconnected { .. })));
    }

    #[test]
    fn a_bus_fault_in_the_heartbeat_keeps_the_tunnel_and_is_reported_once() {
        let t0 = Instant::now();
        let mut tunnel = connected(t0);
        let answer = |status| [0x06, 0x10, 0x02, 0x08, 0x00, 0x08, CHANNEL, status];
        let mut now = t0;
        for round in 0..3 {
            now += HEARTBEAT;
            tunnel.poll(now);
            assert!(matches!(
                sent(&mut tunnel)[..],
                [Message::Other { service: 0x0207 }]
            ));
            tunnel.receive(&answer(knxip::E_KNX_CONNECTION), now);
            assert!(tunnel.is_connected(), "round {round}");
            let expected = (round == 0).then_some(Event::BusStatus { ok: false });
            assert_eq!(tunnel.event(), expected, "round {round}");
        }
        now += HEARTBEAT;
        tunnel.poll(now);
        sent(&mut tunnel);
        tunnel.receive(&answer(knxip::E_NO_ERROR), now);
        assert_eq!(tunnel.event(), Some(Event::BusStatus { ok: true }));
        // Another error still ends the tunnel.
        now += HEARTBEAT;
        tunnel.poll(now);
        sent(&mut tunnel);
        tunnel.receive(&answer(knxip::E_CONNECTION_ID), now);
        assert!(!tunnel.is_connected());
    }

    #[test]
    fn a_refused_connect_and_a_closed_tunnel_are_reported() {
        let t0 = Instant::now();
        let mut tunnel = Tunnel::new(Tunnel::nat(), t0);
        tunnel.poll(t0);
        sent(&mut tunnel);
        tunnel.receive(&connect_response(knxip::E_NO_MORE_CONNECTIONS), t0);
        let Some(Event::Disconnected { reason }) = tunnel.event() else {
            panic!()
        };
        assert!(reason.contains("no free tunnel"), "{reason}");

        let mut tunnel = connected(t0);
        tunnel.receive(
            &[
                0x06, 0x10, 0x02, 0x09, 0x00, 0x10, CHANNEL, 0, 8, 1, 0, 0, 0, 0, 0, 0,
            ],
            t0,
        );
        assert!(matches!(
            sent(&mut tunnel)[..],
            [Message::DisconnectResponse { status: 0, .. }]
        ));
        assert!(!tunnel.is_connected());
    }
}
