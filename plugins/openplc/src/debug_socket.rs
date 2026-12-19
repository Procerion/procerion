//! OpenPLC debug commands (Socket.IO / Engine.IO v4) over a persistent, verified WebSocket:
//! reads, and forcing or releasing one variable at a time.
use reqwest::Url;
use serde_json::{json, Value};
use std::{
    net::{TcpStream, ToSocketAddrs},
    time::{Duration, Instant},
};
use tungstenite::{
    protocol::WebSocketConfig, stream::MaybeTlsStream, Connector, Message, WebSocket,
};

#[derive(Debug)]
pub enum DebugError {
    Transport,
    Rejected,
    Protocol,
    Identity,
    /// The runtime answered a command with this status instead of success.
    Refused(u8),
}
impl std::fmt::Display for DebugError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Transport => "Debug WebSocket disconnected or timed out; reconnect to retry",
            Self::Rejected => "Runtime rejected debug access; reconnect and authenticate again",
            Self::Protocol => "Invalid debug WebSocket response",
            Self::Identity => "Runtime program identity does not match the build",
            Self::Refused(STATUS_OUT_OF_BOUNDS) => "Runtime rejected the variable address",
            Self::Refused(STATUS_OUT_OF_MEMORY) => "Runtime change queue is full; try again",
            Self::Refused(STATUS_NOT_LOADED) => "Runtime has no program loaded",
            Self::Refused(_) => "Runtime refused the change",
        })
    }
}

const STATUS_SUCCESS: u8 = 0x7e;
pub const STATUS_OUT_OF_BOUNDS: u8 = 0x81;
pub const STATUS_OUT_OF_MEMORY: u8 = 0x82;
pub const STATUS_NOT_LOADED: u8 = 0x83;

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

pub struct DebugSocket {
    socket: WebSocket<MaybeTlsStream<TcpStream>>,
    last_read: Instant,
}
impl DebugSocket {
    pub fn expired(&self) -> bool {
        self.last_read.elapsed() > Duration::from_secs(15)
    }
    pub fn connect(base: &Url, token: &str, ca: Option<&str>) -> Result<Self, DebugError> {
        let mut url = base
            .join("../socket.io/?EIO=4&transport=websocket")
            .map_err(|_| DebugError::Protocol)?;
        let secure = base.scheme() == "https";
        url.set_scheme(if secure { "wss" } else { "ws" })
            .map_err(|_| DebugError::Protocol)?;
        let host = base
            .host_str()
            .ok_or(DebugError::Protocol)?
            .trim_matches(['[', ']']);
        let port = base.port_or_known_default().ok_or(DebugError::Protocol)?;
        let mut stream = None;
        for address in (host, port)
            .to_socket_addrs()
            .map_err(|_| DebugError::Transport)?
            .take(4)
        {
            if let Ok(connected) = TcpStream::connect_timeout(&address, Duration::from_secs(2)) {
                stream = Some(connected);
                break;
            }
        }
        let stream = stream.ok_or(DebugError::Transport)?;
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .map_err(|_| DebugError::Transport)?;
        stream
            .set_write_timeout(Some(Duration::from_secs(2)))
            .map_err(|_| DebugError::Transport)?;
        let _ = stream.set_nodelay(true);
        let connector = if secure {
            let mut builder = native_tls::TlsConnector::builder();
            if let Some(ca) = ca.filter(|s| !s.trim().is_empty()) {
                builder.add_root_certificate(
                    native_tls::Certificate::from_pem(ca.as_bytes())
                        .map_err(|_| DebugError::Protocol)?,
                );
            }
            Some(Connector::NativeTls(
                builder.build().map_err(|_| DebugError::Protocol)?,
            ))
        } else {
            Some(Connector::Plain)
        };
        let config = WebSocketConfig::default()
            .max_message_size(Some(65536))
            .max_frame_size(Some(65536));
        let (socket, _) =
            tungstenite::client_tls_with_config(url.as_str(), stream, Some(config), connector)
                .map_err(|_| DebugError::Transport)?;
        let mut result = Self {
            socket,
            last_read: Instant::now(),
        };
        let hello = result.packet()?;
        let hello: Value =
            serde_json::from_str(hello.strip_prefix('0').ok_or(DebugError::Protocol)?)
                .map_err(|_| DebugError::Protocol)?;
        if !hello["sid"].is_string() {
            return Err(DebugError::Protocol);
        }
        // Send auth in the payload, never a URL or log. Production endpoints require WSS.
        result.send(format!("40/api/debug,{}", json!({"token":token})))?;
        let connected = result.packet()?;
        if connected.starts_with("44/api/debug,") {
            return Err(DebugError::Rejected);
        }
        if !connected.starts_with("40/api/debug,") {
            return Err(DebugError::Protocol);
        }
        Ok(result)
    }
    fn send(&mut self, text: String) -> Result<(), DebugError> {
        self.socket
            .send(Message::Text(text.into()))
            .map_err(|_| DebugError::Transport)
    }
    fn packet(&mut self) -> Result<String, DebugError> {
        // Bound control traffic as well as frame sizes to avoid unbounded waits.
        let started = Instant::now();
        for _ in 0..16 {
            if started.elapsed() > Duration::from_secs(3) {
                return Err(DebugError::Transport);
            }
            match self.socket.read().map_err(|_| DebugError::Transport)? {
                Message::Text(text) if text == "2" => self.send("3".into())?,
                Message::Text(text) if is_connected_notice(&text) => {
                    // Flask-SocketIO may emit this application event before the namespace ACK.
                    // It is informational, not an authentication ACK or a debug response.
                }
                Message::Text(text) => return Ok(text.to_string()),
                Message::Ping(_) | Message::Pong(_) => {
                    self.socket.flush().map_err(|_| DebugError::Transport)?
                }
                Message::Close(_) => return Err(DebugError::Transport),
                _ => return Err(DebugError::Protocol),
            }
        }
        Err(DebugError::Protocol)
    }
    fn command(&mut self, command: String) -> Result<Vec<u8>, DebugError> {
        self.send(format!(
            "42/api/debug,{}",
            json!(["debug_command", {"command":command}])
        ))?;
        let packet = self.packet()?;
        let event: Value = serde_json::from_str(
            packet
                .strip_prefix("42/api/debug,")
                .ok_or(DebugError::Protocol)?,
        )
        .map_err(|_| DebugError::Protocol)?;
        if event[0] != "debug_response" {
            return Err(DebugError::Protocol);
        }
        if event[1]["success"] != true {
            return Err(DebugError::Rejected);
        }
        event[1]["data"]
            .as_str()
            .ok_or(DebugError::Protocol)?
            .split_whitespace()
            .map(|s| u8::from_str_radix(s, 16).map_err(|_| DebugError::Protocol))
            .collect()
    }
    /// The runtime must run `md5`, and store values little-endian as hosts encode them.
    fn check_identity(&mut self, md5: &str) -> Result<(), DebugError> {
        let identity = self.command("45 DE AD".into())?;
        if identity.len() != 36
            || identity[..2] != [0x45, 0x7e]
            || &identity[2..34] != md5.as_bytes()
            || identity[34..] != [0xad, 0xde]
        {
            return Err(DebugError::Identity);
        }
        Ok(())
    }
    pub fn read_variables(
        &mut self,
        md5: &str,
        variables: &[(u8, u16)],
    ) -> Result<Vec<u8>, DebugError> {
        self.check_identity(md5)?;
        let mut request = vec![0x44, 0, variables.len() as u8];
        for (array, element) in variables {
            request.push(*array);
            request.extend(element.to_be_bytes());
        }
        let bytes = self.command(hex(&request))?;
        if bytes.len() < 10
            || bytes[..2] != [0x44, 0x7e]
            || u16::from_be_bytes([bytes[8], bytes[9]]) as usize != bytes.len() - 10
            || u16::from_be_bytes([bytes[2], bytes[3]]) as usize != variables.len() - 1
        {
            return Err(DebugError::Protocol);
        }
        self.last_read = Instant::now();
        Ok(bytes)
    }
    /// Forces `(array, element)` to the little-endian `value`, or releases it when
    /// `value` is `None`. The runtime queues the change and applies it about one scan later.
    pub fn force(
        &mut self,
        md5: &str,
        (array, element): (u8, u16),
        value: Option<&[u8]>,
    ) -> Result<(), DebugError> {
        self.check_identity(md5)?;
        let bytes = value.unwrap_or_default();
        let mut request = vec![0x42, array];
        request.extend(element.to_be_bytes());
        request.push(value.is_some().into());
        request.extend((bytes.len() as u16).to_be_bytes());
        request.extend(bytes);
        let reply = self.command(hex(&request))?;
        self.last_read = Instant::now();
        match reply[..] {
            [0x42, STATUS_SUCCESS] => Ok(()),
            [0x42, status] => Err(DebugError::Refused(status)),
            _ => Err(DebugError::Protocol),
        }
    }
}

fn is_connected_notice(packet: &str) -> bool {
    packet
        .strip_prefix("42/api/debug,")
        .and_then(|body| serde_json::from_str::<Value>(body).ok())
        .is_some_and(|event| event[0] == "connected" && event[1]["status"] == "ok")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    const MD5: &str = "0123456789abcdef0123456789abcdef";
    fn receive(socket: &mut WebSocket<TcpStream>) -> String {
        socket.read().unwrap().into_text().unwrap().to_string()
    }
    fn send(socket: &mut WebSocket<TcpStream>, text: String) {
        socket.send(Message::Text(text.into())).unwrap();
    }
    fn login(socket: &mut WebSocket<TcpStream>) {
        send(
            socket,
            "0{\"sid\":\"test\",\"pingInterval\":25000,\"pingTimeout\":20000}".into(),
        );
        assert_eq!(receive(socket), "40/api/debug,{\"token\":\"test-token\"}");
        send(
            socket,
            "42/api/debug,[\"connected\",{\"status\":\"ok\"}]".into(),
        );
        send(socket, "40/api/debug,{\"sid\":\"debug\"}".into());
        // Also accept a delayed informational event while awaiting the first command response.
        send(
            socket,
            "42/api/debug,[\"connected\",{\"status\":\"ok\"}]".into(),
        );
    }
    fn identity(socket: &mut WebSocket<TcpStream>) {
        assert!(receive(socket).contains("45 DE AD"));
        send(socket, "2".into());
        assert_eq!(receive(socket), "3");
        let mut bytes = vec![0x45, 0x7e];
        bytes.extend(MD5.bytes());
        bytes.extend([0xad, 0xde]);
        response(socket, &bytes);
    }
    fn response(socket: &mut WebSocket<TcpStream>, bytes: &[u8]) {
        send(
            socket,
            format!(
                "42/api/debug,{}",
                json!(["debug_response", {"success":true,"data":hex(bytes)}])
            ),
        );
    }
    fn accept(listener: &TcpListener) -> WebSocket<TcpStream> {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        tungstenite::accept(stream).unwrap()
    }
    #[test]
    fn rejected_authentication_is_not_a_retryable_transport_failure() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = Url::parse(&format!("http://{}/api/", listener.local_addr().unwrap())).unwrap();
        let server = std::thread::spawn(move || {
            let mut socket = accept(&listener);
            send(&mut socket, "0{\"sid\":\"test\"}".into());
            assert!(receive(&mut socket).starts_with("40/api/debug,"));
            send(
                &mut socket,
                "44/api/debug,{\"message\":\"Unauthorized\"}".into(),
            );
        });
        assert!(matches!(
            DebugSocket::connect(&base, "invalid-test-token", None),
            Err(DebugError::Rejected)
        ));
        server.join().unwrap();
    }
    #[test]
    #[ignore = "Requires the local runtime and its public CA; sends no credentials or PLC commands"]
    fn local_runtime_tls_and_authentication_gate() {
        let ca =
            std::fs::read_to_string(std::env::var("PROCERION_TEST_RUNTIME_CA").unwrap()).unwrap();
        let base = Url::parse("https://localhost:8443/api/").unwrap();
        assert!(matches!(
            DebugSocket::connect(&base, "invalid-test-token", Some(&ca)),
            Err(DebugError::Rejected)
        ));
        assert!(DebugSocket::connect(
            &Url::parse("https://127.0.0.1:8443/api/").unwrap(),
            "invalid-test-token",
            None
        )
        .is_err());
    }
    #[test]
    fn persistent_reads_and_reconnection_recheck_identity() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = Url::parse(&format!("http://{}/api/", listener.local_addr().unwrap())).unwrap();
        let server = std::thread::spawn(move || {
            let mut socket = accept(&listener);
            login(&mut socket);
            for _ in 0..2 {
                identity(&mut socket);
                assert!(receive(&mut socket).contains("44 00 01 00 00 07"));
                response(&mut socket, &[0x44, 0x7e, 0, 0, 0, 0, 0, 0, 0, 1, 1]);
            }
            // Drop a read-only request midway; the client may retry it once.
            assert!(receive(&mut socket).contains("45 DE AD"));
            drop(socket);
            let mut socket = accept(&listener);
            login(&mut socket);
            identity(&mut socket);
            assert!(receive(&mut socket).contains("44 00 01 00 00 07"));
            response(&mut socket, &[0x44, 0x7e, 0, 0, 0, 0, 0, 0, 0, 1, 0]);
        });
        let mut session = crate::Session {
            client: reqwest::blocking::Client::new(),
            base,
            token: Some("test-token".into()),
            version: "v4.3.1".into(),
            test_server: true,
            debug: None,
            debug_ca: None,
        };
        for expected in [1, 1, 0] {
            assert_eq!(
                session.read_variables(MD5, &[(0, 7)]).unwrap()[10],
                expected
            );
        }
        server.join().unwrap();
    }
    #[test]
    fn forcing_and_releasing_send_the_set_command_after_the_identity_check() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = Url::parse(&format!("http://{}/api/", listener.local_addr().unwrap())).unwrap();
        let server = std::thread::spawn(move || {
            let mut socket = accept(&listener);
            login(&mut socket);
            identity(&mut socket);
            assert!(receive(&mut socket).contains("\"42 03 01 02 01 00 02 EC FF\""));
            response(&mut socket, &[0x42, 0x7e]);
            identity(&mut socket);
            assert!(receive(&mut socket).contains("\"42 03 01 02 00 00 00\""));
            response(&mut socket, &[0x42, 0x82]);
            identity(&mut socket);
        });
        let mut socket = DebugSocket::connect(&base, "test-token", None).unwrap();
        socket
            .force(MD5, (3, 0x0102), Some(&(-20i16).to_le_bytes()))
            .unwrap();
        assert!(matches!(
            socket.force(MD5, (3, 0x0102), None),
            Err(DebugError::Refused(STATUS_OUT_OF_MEMORY))
        ));
        assert!(matches!(
            socket.force("ffffffffffffffffffffffffffffffff", (3, 0x0102), None),
            Err(DebugError::Identity)
        ));
        drop(socket);
        server.join().unwrap();
    }
    #[test]
    fn mismatched_program_never_requests_values() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = Url::parse(&format!("http://{}/api/", listener.local_addr().unwrap())).unwrap();
        let server = std::thread::spawn(move || {
            let mut socket = accept(&listener);
            login(&mut socket);
            identity(&mut socket);
            assert!(socket.read().is_err());
        });
        let mut socket = DebugSocket::connect(&base, "test-token", None).unwrap();
        assert!(matches!(
            socket.read_variables("ffffffffffffffffffffffffffffffff", &[(0, 7)]),
            Err(DebugError::Identity)
        ));
        drop(socket);
        server.join().unwrap();
    }
}
