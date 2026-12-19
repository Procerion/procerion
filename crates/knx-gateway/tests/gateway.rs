//! The gateway process end to end: a simulated KNX IP interface on 127.0.0.1 and a signal bus
//! in a temporary directory. KNX writes and read responses appear in the input group; changes
//! the "runtime" publishes in the output group are written to KNX; reads of an output address
//! are answered.
use procerion_bus::{create_all, Layout, Published, Quality, Reader, Value, Writer};
use procerion_knx::cemi::{self, Apci, Frame, Payload};
use procerion_knx::knxip::{self, Message};
use procerion_knx::{Dpt, GroupAddress, IndividualAddress, Value as KnxValue};
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::process::{Child, Command};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const LAYOUT: &str = r#"{"format":1,"groups":[
 {"name":"KnxIn","owner":"edge.knx","period_ms":100,"stale_ms":300,"signals":[
   {"name":"RoomTemp","type":"REAL"},{"name":"Window","type":"BOOL"},{"name":"Level","type":"INT"}]},
 {"name":"KnxOut","owner":"runtime","period_ms":50,"stale_ms":500,"signals":[
   {"name":"Light","type":"BOOL"},{"name":"Setpoint","type":"REAL"}]}]}"#;

/// A KNX IP interface: one tunnel, confirms every request, answers a read of 1/1/1 with
/// 21.5 °C. Telegrams the gateway sends are reported; `inject` sends L_Data.ind to it. Like a
/// real interface it sends a request again when the ack has not come within 1 s.
struct Interface {
    socket: UdpSocket,
    client: Option<SocketAddr>,
    sequence: u8,
    /// Requests waiting for an ack: sequence, datagram, when sent, repeated.
    pending: Vec<(u8, Vec<u8>, Instant, bool)>,
}

impl Interface {
    fn send(&mut self, bytes: Vec<u8>) {
        if let Some(to) = self.client {
            self.socket.send_to(&bytes, to).unwrap();
        }
    }

    fn indicate(&mut self, frame: &Frame) {
        let request = knxip::tunneling_request(4, self.sequence, &frame.encode());
        self.pending
            .push((self.sequence, request.clone(), Instant::now(), false));
        self.sequence = self.sequence.wrapping_add(1);
        self.send(request);
    }

    fn run(mut self, seen: mpsc::Sender<Frame>, inject: mpsc::Receiver<Frame>) {
        let mut buffer = [0u8; 512];
        // Polled: a Windows socket whose blocking receive timed out can lose datagrams.
        self.socket.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            while let Ok(frame) = inject.try_recv() {
                self.indicate(&frame);
            }
            let mut repeat = Vec::new();
            for (_, request, sent, repeated) in &mut self.pending {
                if !*repeated && sent.elapsed() >= Duration::from_secs(1) {
                    *repeated = true;
                    repeat.push(request.clone());
                }
            }
            for request in repeat {
                self.send(request);
            }
            let Ok((n, from)) = self.socket.recv_from(&mut buffer) else {
                std::thread::sleep(Duration::from_millis(1));
                continue;
            };
            self.client = Some(from);
            let data = buffer[..n].to_vec();
            match knxip::decode(&data) {
                Ok(Message::TunnelingRequest {
                    channel: 4,
                    sequence,
                    cemi: bytes,
                }) => {
                    self.send(knxip::tunneling_ack(4, sequence, 0));
                    let mut frame = Frame::decode(&bytes).unwrap();
                    frame.code = cemi::L_DATA_CON;
                    frame.source = IndividualAddress(0x11FA);
                    self.indicate(&frame);
                    if frame.apci == Apci::GroupValueRead
                        && frame.group_address() == Some("1/1/1".parse().unwrap())
                    {
                        let mut response = Frame::group(
                            cemi::L_DATA_IND,
                            "1/1/1".parse().unwrap(),
                            Apci::GroupValueResponse,
                            Dpt::Float16.encode(&KnxValue::Float(21.5)).unwrap(),
                        );
                        response.source = IndividualAddress(0x1107);
                        self.indicate(&response);
                    }
                    if seen.send(frame).is_err() {
                        return;
                    }
                }
                Ok(Message::TunnelingAck { sequence, .. }) => {
                    self.pending.retain(|(s, ..)| *s != sequence);
                }
                _ if u16::from_be_bytes([data[2], data[3]]) == knxip::CONNECT_REQUEST => {
                    self.send(vec![
                        0x06, 0x10, 0x02, 0x06, 0x00, 0x14, 4, 0, 0x08, 0x01, 0, 0, 0, 0, 0, 0,
                        0x04, 0x04, 0x11, 0xFA,
                    ]);
                }
                _ if u16::from_be_bytes([data[2], data[3]]) == knxip::CONNECTIONSTATE_REQUEST => {
                    self.send(vec![0x06, 0x10, 0x02, 0x08, 0x00, 0x08, 4, 0]);
                }
                _ => {}
            }
        }
    }
}

struct Kill(Child);

impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_for(seen: &mpsc::Receiver<Frame>, what: &str, matches: impl Fn(&Frame) -> bool) -> Frame {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut other = Vec::new();
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match seen.recv_timeout(left) {
            Ok(frame) if matches(&frame) => return frame,
            Ok(frame) => other.push(frame),
            Err(_) => break,
        }
    }
    panic!("no {what}; saw {other:?}");
}

fn input(reader: &mut Reader, signal: &str, expected: Value) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let sample = reader.read().unwrap();
        let value = sample.values(reader.layout()).get(signal).unwrap();
        if value == expected && sample.quality == Quality::Good {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{signal}: {value:?} ({:?}), expected {expected:?}",
            sample.quality
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn the_gateway_moves_values_between_knx_and_the_bus() {
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout::parse(LAYOUT).unwrap();
    std::fs::write(dir.path().join("bus.json"), LAYOUT).unwrap();
    std::fs::create_dir(dir.path().join("regions")).unwrap();
    create_all(&dir.path().join("regions"), &layout).unwrap();

    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = socket.local_addr().unwrap().port();
    let (seen_tx, seen) = mpsc::channel();
    let (inject, inject_rx) = mpsc::channel();
    let interface = Interface {
        socket,
        client: None,
        sequence: 0,
        pending: Vec::new(),
    };
    std::thread::spawn(move || interface.run(seen_tx, inject_rx));

    let config = format!(
        r#"{{
  "bus": {{"dir": "regions", "layout": "bus.json"}},
  "knx": {{"tunnel": "127.0.0.1:{port}"}},
  "input_group": "KnxIn",
  "inputs": [
    {{"signal": "RoomTemp", "address": "1/1/1", "dpt": "9.001", "read_at_start": true}},
    {{"signal": "Window", "address": "1/1/2", "dpt": "1.019"}},
    {{"signal": "Level", "address": "1/1/3", "dpt": "5.001"}}
  ],
  "output_group": "KnxOut",
  "outputs": [
    {{"signal": "Light", "address": "2/0/1", "dpt": "1.001", "answer_reads": true}},
    {{"signal": "Setpoint", "address": "2/0/2", "dpt": "9.001"}}
  ]
}}"#
    );
    let config_path = dir.path().join("knx-gateway.json");
    std::fs::write(&config_path, config).unwrap();

    // The "runtime" publishes the outputs before the gateway starts.
    let regions = dir.path().join("regions");
    let mut runtime = Writer::open(&regions, &layout, "KnxOut", "runtime").unwrap();
    runtime
        .publish(Published::Good, |p| {
            p.set("Light", Value::Bool(true))?;
            p.set("Setpoint", Value::Real(22.0))
        })
        .unwrap();
    let _gateway = Kill(
        Command::new(env!("CARGO_BIN_EXE_procerion-knx-gateway"))
            .arg("--config")
            .arg(&config_path)
            .spawn()
            .unwrap(),
    );
    let mut inputs = Reader::open(&regions, &layout, "KnxIn").unwrap();

    // At start: the read of 1/1/1, its response on the bus, and both outputs written.
    let ga = |s: &str| s.parse::<GroupAddress>().unwrap();
    wait_for(&seen, "read of 1/1/1", |f| {
        f.apci == Apci::GroupValueRead && f.group_address() == Some(ga("1/1/1"))
    });
    input(&mut inputs, "RoomTemp", Value::Real(21.5));
    let light = wait_for(&seen, "write of 2/0/1", |f| {
        f.apci == Apci::GroupValueWrite && f.group_address() == Some(ga("2/0/1"))
    });
    assert_eq!(light.payload, Payload::Small(1));
    let setpoint = wait_for(&seen, "write of 2/0/2", |f| {
        f.group_address() == Some(ga("2/0/2"))
    });
    assert_eq!(setpoint.payload, Payload::Bytes(vec![0x0C, 0x4C]));

    // KNX writes from devices: window open, level 100 %.
    let mut window = Frame::group(
        cemi::L_DATA_IND,
        ga("1/1/2"),
        Apci::GroupValueWrite,
        Payload::Small(1),
    );
    window.source = IndividualAddress(0x1108);
    inject.send(window).unwrap();
    inject
        .send(Frame::group(
            cemi::L_DATA_IND,
            ga("1/1/3"),
            Apci::GroupValueWrite,
            Payload::Bytes(vec![255]),
        ))
        .unwrap();
    input(&mut inputs, "Window", Value::Bool(true));
    input(&mut inputs, "Level", Value::Int(100));

    // A change in the output group is written; an unchanged value is not written again.
    runtime
        .publish(Published::Good, |p| p.set("Light", Value::Bool(false)))
        .unwrap();
    let light = wait_for(&seen, "new write of 2/0/1", |f| {
        f.apci == Apci::GroupValueWrite && f.group_address() == Some(ga("2/0/1"))
    });
    assert_eq!(light.payload, Payload::Small(0));
    std::thread::sleep(Duration::from_millis(200));
    while let Ok(frame) = seen.try_recv() {
        assert_ne!(frame.group_address(), Some(ga("2/0/2")), "{frame:?}");
    }

    // A KNX read of the light is answered with the last value written.
    inject
        .send(Frame::group(
            cemi::L_DATA_IND,
            ga("2/0/1"),
            Apci::GroupValueRead,
            Payload::Small(0),
        ))
        .unwrap();
    let answer = wait_for(&seen, "response for 2/0/1", |f| {
        f.apci == Apci::GroupValueResponse
    });
    assert_eq!(answer.group_address(), Some(ga("2/0/1")));
    assert_eq!(answer.payload, Payload::Small(0));
}
