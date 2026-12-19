//! KNXnet/IP over UDP sockets: [`TunnelClient`] to a KNX IP interface or router (one tunnel),
//! [`RoutingClient`] for multicast routing between KNX IP routers.
use crate::address::GroupAddress;
use crate::cemi::{self, Apci, Frame, Payload};
use crate::knxip::{self, Message};
use crate::tunnel::{Event, Target, Tunnel};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

/// On Windows the socket is non-blocking and polled: a blocking receive that times out leaves a
/// Windows socket in an indeterminate state (SO_RCVTIMEO), and a datagram arriving just then can
/// be lost. Elsewhere a read timeout is used.
fn prepare(socket: &UdpSocket) -> std::io::Result<()> {
    if cfg!(windows) {
        socket.set_nonblocking(true)?;
    }
    Ok(())
}

/// One datagram within `wait`, or `None`.
fn receive(
    socket: &UdpSocket,
    buffer: &mut [u8],
    wait: Duration,
) -> std::io::Result<Option<(usize, SocketAddr)>> {
    use std::io::ErrorKind;
    let quiet = |e: &std::io::Error| {
        // Windows reports an ICMP "port unreachable" as a receive error.
        matches!(
            e.kind(),
            ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::ConnectionReset
        )
    };
    if cfg!(windows) {
        let until = Instant::now() + wait;
        loop {
            match socket.recv_from(buffer) {
                Ok(got) => return Ok(Some(got)),
                Err(e) if quiet(&e) => {
                    if Instant::now() >= until {
                        return Ok(None);
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(e) => return Err(e),
            }
        }
    }
    socket.set_read_timeout(Some(wait.max(Duration::from_millis(1))))?;
    match socket.recv_from(buffer) {
        Ok(got) => Ok(Some(got)),
        Err(e) if quiet(&e) => Ok(None),
        Err(e) => Err(e),
    }
}

pub struct TunnelClient {
    socket: UdpSocket,
    server: SocketAddrV4,
    tunnel: Tunnel,
}

impl TunnelClient {
    /// Opens a socket and starts connecting to `server` (port 3671 unless given).
    pub fn open(server: SocketAddrV4) -> Result<Self, String> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
            .map_err(|e| format!("KNX: cannot open a UDP socket: {e}"))?;
        prepare(&socket).map_err(|e| format!("KNX: socket: {e}"))?;
        Ok(Self {
            socket,
            server,
            tunnel: Tunnel::new(Tunnel::nat(), Instant::now()),
        })
    }

    pub fn is_connected(&self) -> bool {
        self.tunnel.is_connected()
    }

    pub fn send(&mut self, frame: Frame) -> Result<(), String> {
        self.tunnel.send(frame)
    }

    pub fn write(&mut self, ga: GroupAddress, payload: Payload) -> Result<(), String> {
        self.send(Frame::group(
            cemi::L_DATA_REQ,
            ga,
            Apci::GroupValueWrite,
            payload,
        ))
    }

    pub fn read(&mut self, ga: GroupAddress) -> Result<(), String> {
        self.send(Frame::group(
            cemi::L_DATA_REQ,
            ga,
            Apci::GroupValueRead,
            Payload::Small(0),
        ))
    }

    fn flush(&mut self) -> Result<(), String> {
        while let Some((target, bytes)) = self.tunnel.transmit() {
            let to = match target {
                Target::Control => self.server,
                Target::Data(endpoint) => endpoint,
            };
            self.socket
                .send_to(&bytes, to)
                .map_err(|e| format!("KNX: send to {to}: {e}"))?;
        }
        Ok(())
    }

    /// Runs the connection for up to `wait` (timers, sending, receiving) and returns what
    /// happened. Returns early when there are events.
    pub fn run(&mut self, wait: Duration) -> Result<Vec<Event>, String> {
        let until = Instant::now() + wait;
        let mut events = Vec::new();
        let mut buffer = [0u8; 512];
        loop {
            let now = Instant::now();
            self.tunnel.poll(now);
            self.flush()?;
            while let Some(event) = self.tunnel.event() {
                events.push(event);
            }
            if !events.is_empty() || now >= until {
                return Ok(events);
            }
            let slice = (until - now).min(Duration::from_millis(50));
            match receive(&self.socket, &mut buffer, slice) {
                Ok(Some((n, SocketAddr::V4(from)))) if *from.ip() == *self.server.ip() => {
                    self.tunnel.receive(&buffer[..n], Instant::now());
                }
                Ok(_) => {}
                Err(e) => return Err(format!("KNX: receive: {e}")),
            }
        }
    }

    /// Closes the tunnel (DISCONNECT_REQUEST) so the interface frees it at once.
    pub fn close(mut self) {
        self.tunnel
            .disconnect(Instant::now(), Duration::from_secs(3600));
        let _ = self.flush();
    }
}

pub struct RoutingClient {
    socket: UdpSocket,
}

impl RoutingClient {
    /// Joins 224.0.23.12 on `interface` (0.0.0.0 for the default) and binds port 3671.
    pub fn open(interface: Ipv4Addr) -> Result<Self, String> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, knxip::PORT))
            .map_err(|e| format!("KNX routing: cannot bind port {}: {e}", knxip::PORT))?;
        socket
            .join_multicast_v4(&knxip::MULTICAST, &interface)
            .map_err(|e| format!("KNX routing: cannot join {}: {e}", knxip::MULTICAST))?;
        socket
            .set_multicast_loop_v4(false)
            .map_err(|e| e.to_string())?;
        prepare(&socket).map_err(|e| format!("KNX routing: socket: {e}"))?;
        Ok(Self { socket })
    }

    pub fn send(&self, mut frame: Frame) -> Result<(), String> {
        frame.code = cemi::L_DATA_IND;
        let bytes = knxip::routing_indication(&frame.encode());
        self.socket
            .send_to(&bytes, SocketAddrV4::new(knxip::MULTICAST, knxip::PORT))
            .map_err(|e| format!("KNX routing: send: {e}"))?;
        Ok(())
    }

    /// The next telegram within `wait`, if any.
    pub fn receive(&self, wait: Duration) -> Result<Option<Frame>, String> {
        let mut buffer = [0u8; 512];
        match receive(&self.socket, &mut buffer, wait) {
            Ok(Some((n, _))) => match knxip::decode(&buffer[..n]) {
                Ok(Message::RoutingIndication { cemi }) => Ok(Frame::decode(&cemi).ok()),
                _ => Ok(None),
            },
            Ok(None) => Ok(None),
            Err(e) => Err(format!("KNX routing: receive: {e}")),
        }
    }
}
