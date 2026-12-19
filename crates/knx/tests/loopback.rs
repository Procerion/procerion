//! The UDP tunnel client against a simulated KNX IP interface on 127.0.0.1: connect, write
//! with ack and confirmation, read answered by a "device", and disconnect.
use procerion_knx::cemi::{self, Apci, Frame, Payload};
use procerion_knx::client::TunnelClient;
use procerion_knx::knxip::{self, Message};
use procerion_knx::tunnel::Event;
use procerion_knx::{Dpt, GroupAddress, IndividualAddress, Value};
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Answers like a KNX IP interface with one tunnel (channel 4, address 1.1.250). A read of
/// 1/1/1 is answered with 21.0 °C from device 1.1.7. Reports writes it confirmed and the
/// disconnect.
fn interface(socket: UdpSocket, report: mpsc::Sender<String>) {
    let mut sequence = 0u8;
    let mut buffer = [0u8; 512];
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    while let Ok((n, from)) = socket.recv_from(&mut buffer) {
        let send = |bytes: Vec<u8>| {
            socket.send_to(&bytes, from).unwrap();
        };
        let data = &buffer[..n];
        let service = u16::from_be_bytes([data[2], data[3]]);
        match service {
            knxip::CONNECT_REQUEST => send(vec![
                0x06, 0x10, 0x02, 0x06, 0x00, 0x14, 4, 0, 0x08, 0x01, 0, 0, 0, 0, 0, 0, 0x04, 0x04,
                0x11, 0xFA,
            ]),
            knxip::DISCONNECT_REQUEST => {
                send(knxip::disconnect_response(4, 0));
                report.send("disconnect".into()).unwrap();
                return;
            }
            _ => {}
        }
        if let Ok(Message::TunnelingRequest {
            channel: 4,
            sequence: s,
            cemi: bytes,
        }) = knxip::decode(data)
        {
            send(knxip::tunneling_ack(4, s, 0));
            let mut frame = Frame::decode(&bytes).unwrap();
            frame.code = cemi::L_DATA_CON;
            frame.source = IndividualAddress(0x11FA);
            send(knxip::tunneling_request(4, sequence, &frame.encode()));
            sequence = sequence.wrapping_add(1);
            match frame.apci {
                Apci::GroupValueWrite => report
                    .send(format!(
                        "write {} {:?}",
                        frame.group_address().unwrap(),
                        frame.payload
                    ))
                    .unwrap(),
                Apci::GroupValueRead => {
                    let mut response = Frame::group(
                        cemi::L_DATA_IND,
                        frame.group_address().unwrap(),
                        Apci::GroupValueResponse,
                        Dpt::Float16.encode(&Value::Float(21.0)).unwrap(),
                    );
                    response.source = IndividualAddress(0x1107);
                    send(knxip::tunneling_request(4, sequence, &response.encode()));
                    sequence = sequence.wrapping_add(1);
                }
                _ => {}
            }
        }
    }
}

fn wait_for(
    client: &mut TunnelClient,
    what: &str,
    mut matches: impl FnMut(&Event) -> bool,
) -> Event {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        for event in client.run(Duration::from_millis(100)).unwrap() {
            if matches(&event) {
                return event;
            }
        }
    }
    panic!("no {what}");
}

#[test]
fn the_tunnel_client_writes_and_reads_through_a_knx_ip_interface() {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = socket.local_addr().unwrap().port();
    let (tx, rx) = mpsc::channel();
    let server = std::thread::spawn(move || interface(socket, tx));

    let mut client = TunnelClient::open(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)).unwrap();
    let connected = wait_for(&mut client, "connection", |e| {
        matches!(e, Event::Connected { .. })
    });
    assert_eq!(
        connected,
        Event::Connected {
            channel: 4,
            address: Some(0x11FA)
        }
    );

    let light: GroupAddress = "1/2/3".parse().unwrap();
    client.write(light, Payload::Small(1)).unwrap();
    wait_for(&mut client, "confirmation", |e| {
        matches!(e, Event::Confirmed { failed: false, .. })
    });
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        "write 1/2/3 Small(1)"
    );

    let temperature: GroupAddress = "1/1/1".parse().unwrap();
    client.read(temperature).unwrap();
    let Event::Telegram(response) = wait_for(
        &mut client,
        "response",
        |e| matches!(e, Event::Telegram(f) if f.apci == Apci::GroupValueResponse),
    ) else {
        unreachable!()
    };
    assert_eq!(response.group_address(), Some(temperature));
    assert_eq!(response.source.to_string(), "1.1.7");
    assert_eq!(
        Dpt::Float16.decode(&response.payload).unwrap(),
        Value::Float(21.0)
    );

    client.close();
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        "disconnect"
    );
    server.join().unwrap();
}
