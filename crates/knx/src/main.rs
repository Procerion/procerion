//! `procerion-knx`: listen to, read and write KNX group addresses through a KNX IP interface
//! (tunneling) or KNX IP routers (multicast routing). A lab tool; the gateway on the signal bus
//! uses the same library.
use procerion_knx::cemi::{Apci, Frame, Payload};
use procerion_knx::client::{RoutingClient, TunnelClient};
use procerion_knx::tunnel::Event;
use procerion_knx::{Dpt, GroupAddress, Value};
use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::{Duration, Instant};

const USAGE: &str = "procerion-knx: KNX over KNXnet/IP

  procerion-knx monitor (--tunnel HOST[:PORT] | --routing [--iface IP]) [--dpt GA=DPT]... [--seconds N]
  procerion-knx read --tunnel HOST[:PORT] GA DPT
  procerion-knx write (--tunnel HOST[:PORT] | --routing [--iface IP]) GA DPT VALUE

GA is a group address (1/2/3), DPT a datapoint type (1.001, 5.001, 9.001, 14.056 …).
VALUE: true/false/on/off for 1.x, numbers, text for 16.x, hex bytes (0C1A) for raw types.";

enum Link {
    Tunnel(SocketAddrV4),
    Routing(Ipv4Addr),
}

struct Args {
    command: String,
    link: Option<Link>,
    dpts: HashMap<GroupAddress, Dpt>,
    seconds: Option<u64>,
    rest: Vec<String>,
}

fn parse_host(text: &str) -> Result<SocketAddrV4, String> {
    use std::net::ToSocketAddrs;
    let with_port = if text.contains(':') {
        text.to_string()
    } else {
        format!("{text}:{}", procerion_knx::knxip::PORT)
    };
    with_port
        .to_socket_addrs()
        .map_err(|e| format!("{text}: {e}"))?
        .find_map(|a| match a {
            std::net::SocketAddr::V4(v4) => Some(v4),
            _ => None,
        })
        .ok_or_else(|| format!("{text}: no IPv4 address"))
}

fn parse_args() -> Result<Args, String> {
    let mut args = std::env::args().skip(1);
    let command = args.next().ok_or(USAGE)?;
    let mut parsed = Args {
        command,
        link: None,
        dpts: HashMap::new(),
        seconds: None,
        rest: Vec::new(),
    };
    let mut iface = Ipv4Addr::UNSPECIFIED;
    let mut routing = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--tunnel" => {
                let host = args.next().ok_or("--tunnel needs HOST[:PORT]")?;
                parsed.link = Some(Link::Tunnel(parse_host(&host)?));
            }
            "--routing" => routing = true,
            "--iface" => {
                iface = args
                    .next()
                    .ok_or("--iface needs an IPv4 address")?
                    .parse()
                    .map_err(|e| format!("--iface: {e}"))?;
            }
            "--dpt" => {
                let spec = args.next().ok_or("--dpt needs GA=DPT")?;
                let (ga, dpt) = spec.split_once('=').ok_or("--dpt needs GA=DPT")?;
                parsed.dpts.insert(ga.parse()?, dpt.parse()?);
            }
            "--seconds" => {
                parsed.seconds = Some(
                    args.next()
                        .ok_or("--seconds needs a number")?
                        .parse()
                        .map_err(|e| format!("--seconds: {e}"))?,
                );
            }
            "-h" | "--help" => return Err(USAGE.into()),
            _ => parsed.rest.push(arg),
        }
    }
    if routing {
        parsed.link = Some(Link::Routing(iface));
    }
    Ok(parsed)
}

fn parse_value(dpt: Dpt, text: &str) -> Result<Value, String> {
    let t = text.trim();
    Ok(match dpt {
        Dpt::Bool => match t.to_ascii_lowercase().as_str() {
            "1" | "true" | "on" => Value::Bool(true),
            "0" | "false" | "off" => Value::Bool(false),
            _ => return Err(format!("{t:?} is not true/false")),
        },
        Dpt::Text14 => Value::Text(t.to_string()),
        Dpt::Raw(_) => {
            let hex: String = t.chars().filter(|c| !c.is_whitespace()).collect();
            if !hex.len().is_multiple_of(2) {
                return Err(format!("{t:?} is not hex bytes"));
            }
            Value::Bytes(
                (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
                    .collect::<Result<_, _>>()
                    .map_err(|_| format!("{t:?} is not hex bytes"))?,
            )
        }
        Dpt::Percent | Dpt::Angle | Dpt::Float16 | Dpt::Float32 => {
            Value::Float(t.parse().map_err(|_| format!("{t:?} is not a number"))?)
        }
        _ => Value::Int(t.parse().map_err(|_| format!("{t:?} is not an integer"))?),
    })
}

fn describe(frame: &Frame, dpts: &HashMap<GroupAddress, Dpt>) -> String {
    let service = match frame.apci {
        Apci::GroupValueRead => "read",
        Apci::GroupValueResponse => "response",
        Apci::GroupValueWrite => "write",
        Apci::Other(_) => "other",
    };
    let to = match frame.group_address() {
        Some(ga) => ga.to_string(),
        None => procerion_knx::IndividualAddress(frame.destination).to_string(),
    };
    let value = match (
        frame.apci,
        frame.group_address().and_then(|ga| dpts.get(&ga)),
    ) {
        (Apci::GroupValueRead, _) => String::new(),
        (_, Some(dpt)) => match dpt.decode(&frame.payload) {
            Ok(v) => format!(" = {v}"),
            Err(e) => format!(" ({e})"),
        },
        _ => format!(" = {}", Value::Bytes(frame.payload.bytes())),
    };
    format!("{} {service} {to}{value}", frame.source)
}

fn connect(server: SocketAddrV4) -> Result<TunnelClient, String> {
    let mut client = TunnelClient::open(server)?;
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        for event in client.run(Duration::from_millis(200))? {
            match event {
                Event::Connected { channel, address } => {
                    let address = address
                        .map(|a| procerion_knx::IndividualAddress(a).to_string())
                        .unwrap_or_else(|| "?".into());
                    eprintln!("connected to {server}, channel {channel}, address {address}");
                    return Ok(client);
                }
                Event::Disconnected { reason } => return Err(format!("{server}: {reason}")),
                _ => {}
            }
        }
    }
    Err(format!("{server}: no answer"))
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    let link = args.link.ok_or("give --tunnel HOST or --routing")?;
    match args.command.as_str() {
        "monitor" => {
            let until = args
                .seconds
                .map(|s| Instant::now() + Duration::from_secs(s));
            let done = || until.is_some_and(|u| Instant::now() >= u);
            match link {
                Link::Tunnel(server) => {
                    let mut client = connect(server)?;
                    while !done() {
                        for event in client.run(Duration::from_millis(500))? {
                            match event {
                                Event::Telegram(frame) => {
                                    println!("{}", describe(&frame, &args.dpts))
                                }
                                Event::Disconnected { reason } => {
                                    eprintln!("disconnected: {reason}")
                                }
                                Event::Connected { .. } => eprintln!("connected again"),
                                _ => {}
                            }
                        }
                    }
                    client.close();
                }
                Link::Routing(iface) => {
                    let client = RoutingClient::open(iface)?;
                    while !done() {
                        if let Some(frame) = client.receive(Duration::from_millis(500))? {
                            println!("{}", describe(&frame, &args.dpts));
                        }
                    }
                }
            }
            Ok(())
        }
        "read" => {
            let [ga, dpt] = &args.rest[..] else {
                return Err(USAGE.into());
            };
            let (ga, dpt): (GroupAddress, Dpt) = (ga.parse()?, dpt.parse()?);
            let Link::Tunnel(server) = link else {
                return Err("read needs --tunnel".into());
            };
            let mut client = connect(server)?;
            client.read(ga)?;
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline {
                for event in client.run(Duration::from_millis(100))? {
                    if let Event::Telegram(frame) = event {
                        if frame.group_address() == Some(ga)
                            && frame.apci == Apci::GroupValueResponse
                        {
                            println!("{ga} = {}", dpt.decode(&frame.payload)?);
                            client.close();
                            return Ok(());
                        }
                    }
                }
            }
            client.close();
            Err(format!("{ga}: no response within 3 s"))
        }
        "write" => {
            let [ga, dpt, value] = &args.rest[..] else {
                return Err(USAGE.into());
            };
            let (ga, dpt): (GroupAddress, Dpt) = (ga.parse()?, dpt.parse()?);
            let payload: Payload = dpt.encode(&parse_value(dpt, value)?)?;
            match link {
                Link::Tunnel(server) => {
                    let mut client = connect(server)?;
                    client.write(ga, payload)?;
                    let deadline = Instant::now() + Duration::from_secs(4);
                    while Instant::now() < deadline {
                        for event in client.run(Duration::from_millis(100))? {
                            if let Event::Confirmed { failed, .. } = event {
                                client.close();
                                return if failed {
                                    Err(format!("{ga}: the interface could not send it"))
                                } else {
                                    println!("{ga} written");
                                    Ok(())
                                };
                            }
                        }
                    }
                    client.close();
                    Err(format!("{ga}: no confirmation within 4 s"))
                }
                Link::Routing(iface) => {
                    RoutingClient::open(iface)?.send(Frame::group(
                        procerion_knx::cemi::L_DATA_IND,
                        ga,
                        Apci::GroupValueWrite,
                        payload,
                    ))?;
                    println!("{ga} sent");
                    Ok(())
                }
            }
        }
        _ => Err(USAGE.into()),
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
