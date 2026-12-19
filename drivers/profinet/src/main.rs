//! `procerion-profinet`: Procerion's PROFINET bus driver (ROADMAP F5, docs/PROFINET.md). The
//! runtime starts it as a process of its own and talks to it over stdin/stdout (the
//! `procerion-driver` contract): DCP finds the devices on the network (a scan) and names them
//! and gives them addresses, and a bus from `fieldbus.json` runs as an IO controller with one
//! AR per device and its cyclic data in the shared process image (`bus.rs`).
//!
//! Run by hand it is a small DCP tool for commissioning (as root on the PLC):
//!
//! ```text
//! procerion-profinet identify --interface br0
//! procerion-profinet set-name 00:30:de:01:02:03 ahu-1 --interface br0
//! procerion-profinet set-ip ahu-1 192.168.10.60 255.255.255.0 --interface br0
//! procerion-profinet signal ahu-1 --interface br0
//! ```
//!
//! It is written from the protocol's public descriptions (our own code, like the runtime), with no code
//! from other stacks. On Linux it sends raw Ethernet frames and needs CAP_NET_RAW; the
//! interface `simulated` is a built-in network for trying it anywhere.
mod alarm;
mod ar;
mod bus;
mod cm;
mod commission;
mod controller;
mod cyclic;
mod dcp;
mod gsdml;
mod identify;
mod link;
mod plan;
mod rpc;
mod rt;
mod sim;
mod sim_device;

use plc_runtime_client::bus::{
    ConfigureAction, ConfigureRequest, ConfigureResult, ScanRequest, ScanResult, ScannedDevice,
};
use procerion_driver::{parse_line, Event, Request, CONTRACT};
use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::net::Ipv4Addr;
use std::time::Duration;

const NAME: &str = "profinet";
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn send(event: &Event) {
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let _ = writeln!(out, "{}", event.line());
    let _ = out.flush();
}

/// The interface: the one given, else the driver's environment.
fn interface(given: Option<&str>) -> Result<String, String> {
    given
        .map(str::to_owned)
        .or_else(|| std::env::var("PROCERION_PROFINET_INTERFACE").ok())
        .filter(|i| !i.is_empty())
        .ok_or_else(|| {
            "PROFINET needs the network interface the devices are on (for example br0 or eth0)"
                .into()
        })
}

/// A scan's devices as the plugin API reports them; the identity keys are those of the
/// catalog's `[identity.profinet]`.
fn scanned_device(position: usize, device: &dcp::Identity) -> ScannedDevice {
    let mut identity = BTreeMap::new();
    if let Some(vendor) = device.vendor_id {
        identity.insert("vendor_id".to_owned(), vendor.into());
    }
    if let Some(id) = device.device_id {
        identity.insert("device_id".to_owned(), id.into());
    }
    identity.insert("name_of_station".to_owned(), device.name.clone().into());
    identity.insert("mac".to_owned(), device.mac_text().into());
    if device.role.is_some() {
        identity.insert("role".to_owned(), device.role_text().into());
    }
    for (key, value) in [
        ("ip", device.ip),
        ("mask", device.mask),
        ("gateway", device.gateway),
    ] {
        if let Some(value) = value {
            identity.insert(key.to_owned(), value.to_string().into());
        }
    }
    ScannedDevice {
        position: position.min(u16::MAX as usize) as u16,
        address: device
            .ip
            .filter(|ip| !ip.is_unspecified())
            .map(|ip| ip.to_string()),
        identity,
        label: (!device.vendor_text.is_empty()).then(|| device.vendor_text.clone()),
        modules: vec![],
    }
}

fn scanned(devices: &[dcp::Identity]) -> ScanResult {
    let devices = devices
        .iter()
        .enumerate()
        .map(|(index, device)| scanned_device(index + 1, device))
        .collect();
    ScanResult {
        protocol: NAME.into(),
        devices,
    }
}

/// `bus.configure`: the device by its MAC address; after the change it is read again.
fn configure(request: &ConfigureRequest) -> Event {
    if request.protocol != NAME {
        return Event::Error {
            message: format!(
                "this driver sets up profinet devices, not {}",
                request.protocol
            ),
        };
    }
    let Some(mac) = dcp::parse_mac(&request.device) else {
        return Event::Error {
            message: format!("{} is not a MAC address", request.device),
        };
    };
    let ip = |text: &str| {
        text.parse::<Ipv4Addr>()
            .map_err(|_| format!("{text} is not an IPv4 address"))
    };
    let result = interface(request.interface.as_deref())
        .and_then(|interface| link::open(&interface))
        .and_then(|mut link| {
            let link = link.as_mut();
            let lasting = |permanent: bool| {
                if permanent {
                    "permanent"
                } else {
                    "until it is switched off"
                }
            };
            let message = match &request.action {
                ConfigureAction::Name { name, permanent } => {
                    controller::set_name(link, mac, name, *permanent)?;
                    if name.is_empty() {
                        format!("{} has no name now", request.device)
                    } else {
                        format!(
                            "{} is named {name} ({})",
                            request.device,
                            lasting(*permanent)
                        )
                    }
                }
                ConfigureAction::Ip {
                    ip: address,
                    mask,
                    gateway,
                    permanent,
                } => {
                    let gateway = if gateway.is_empty() {
                        Ipv4Addr::UNSPECIFIED
                    } else {
                        ip(gateway)?
                    };
                    controller::set_ip(link, mac, ip(address)?, ip(mask)?, gateway, *permanent)?;
                    format!(
                        "{} has {address}/{mask} ({})",
                        request.device,
                        lasting(*permanent)
                    )
                }
                ConfigureAction::Signal => {
                    controller::signal(link, mac)?;
                    format!("{} flashes its LEDs", request.device)
                }
            };
            let device = controller::read(link, mac)
                .ok()
                .map(|device| scanned_device(1, &device));
            Ok(ConfigureResult {
                protocol: NAME.into(),
                message,
                device,
            })
        });
    match result {
        Ok(result) => Event::Configured { result },
        Err(message) => Event::Error { message },
    }
}

fn scan(request: &ScanRequest) -> Event {
    if request.protocol != NAME {
        return Event::Error {
            message: format!("this driver scans profinet, not {}", request.protocol),
        };
    }
    // With a name of station: that device's real modules, named from the catalog tables.
    if let Some(name) = request
        .address
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        let result = interface(request.interface.as_deref())
            .and_then(|interface| link::open(&interface))
            .and_then(|mut link| {
                commission::read_device(link.as_mut(), name, &request.communication)
            });
        return match result {
            Ok(device) => Event::Scanned {
                result: ScanResult {
                    protocol: NAME.into(),
                    devices: vec![device],
                },
            },
            Err(message) => Event::Error { message },
        };
    }
    let result = interface(request.interface.as_deref())
        .and_then(|interface| link::open(&interface))
        .and_then(|mut link| controller::identify(link.as_mut(), None, controller::IDENTIFY_WAIT));
    match result {
        Ok(devices) => Event::Scanned {
            result: scanned(&devices),
        },
        Err(message) => Event::Error { message },
    }
}

/// The driver side of the contract: scans, sets devices up, and runs a bus.
fn serve() {
    send(&Event::Hello {
        name: NAME.into(),
        version: VERSION.into(),
        contract: CONTRACT,
    });
    // Requests are read on their own thread, so a running bus keeps its cycle.
    let (sender, requests) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            match parse_line::<Request>(&line) {
                Ok(request) => {
                    if sender.send(request).is_err() {
                        break;
                    }
                }
                Err(error) => send(&Event::Error {
                    message: format!("not a request: {error}"),
                }),
            }
        }
    });
    while let Ok(request) = requests.recv() {
        match request {
            Request::Scan { request } => send(&scan(&request)),
            Request::Configure { request } => send(&configure(&request)),
            Request::Start { bus, image } => {
                bus::run(bus, image, &requests);
                send(&Event::Status {
                    state: "stopped".into(),
                    message: None,
                });
                break;
            }
            Request::Stop => {
                send(&Event::Status {
                    state: "stopped".into(),
                    message: None,
                });
                break;
            }
        }
    }
}

const USAGE: &str = "procerion-profinet: PROFINET DCP for commissioning

  identify                                   list the devices on the network
  read     <mac|name>                        read a device's name and address
  set-name <mac|name> <new-name>             give a device its name of station
  set-ip   <mac|name> <ip> <mask> [gateway]  give a device its IP address
  signal   <mac|name>                        make a device flash its LEDs
  clear-name <mac|name>                      take a device's name away
  gsdml    <file> [--dap <id|order>] [--catalog]
                                             read a GSDML file; --catalog writes the
                                             [identity.profinet] and [communication.profinet]
                                             tables of a catalog entry
  modules  <mac|name> [--gsdml <file>]       what the device has: I&M0 and its real modules
                                             (named from the GSDML), read without an AR
  connect  <mac|name> --gsdml <file> [--dap <id>] [--module SLOT=MODULE[:SUBMODULE]]...
           [--cycle-ms 4] [--hold <s>] [--outputs <hex>]
                                             a start-up of an AR (Connect, parameters, PrmEnd,
                                             ApplicationReady), its cyclic data while it is held
                                             (outputs: all submodules' bytes in slot order), the
                                             inputs at the end, then Release

options: --interface <name> (or PROCERION_PROFINET_INTERFACE; \"simulated\" to try it)
         --temporary (a name or address that lasts until the device is switched off)
         --wait <ms> (how long identify listens, 1500)
Without a command the driver serves the runtime on stdin/stdout.";

/// Runs a command; the text to print, or why it failed.
fn command(args: &[String]) -> Result<String, String> {
    let mut words = Vec::new();
    let mut interface_name = None;
    let mut permanent = true;
    let mut wait = controller::IDENTIFY_WAIT;
    let mut dap = None;
    let mut catalog = false;
    let mut options = commission::Options {
        gsdml: None,
        dap: None,
        placements: Vec::new(),
        cycle_ms: 4,
        hold: Duration::ZERO,
        simulated: false,
        outputs: Vec::new(),
    };
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--dap" => dap = Some(rest.next().ok_or("--dap needs an ID")?.clone()),
            "--catalog" => catalog = true,
            "--gsdml" => options.gsdml = Some(rest.next().ok_or("--gsdml needs a file")?.clone()),
            "--module" => options.placements.push(plan::Placement::parse(
                rest.next().ok_or("--module needs SLOT=MODULE")?,
            )?),
            "--cycle-ms" => {
                options.cycle_ms = rest
                    .next()
                    .and_then(|v| v.parse().ok())
                    .filter(|ms| (1..=512).contains(ms))
                    .ok_or("--cycle-ms needs 1–512 milliseconds")?
            }
            "--outputs" => {
                options.outputs =
                    commission::parse_hex(rest.next().ok_or("--outputs needs hex bytes")?)?
            }
            "--hold" => {
                let seconds: u64 = rest
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or("--hold needs seconds")?;
                options.hold = Duration::from_secs(seconds.min(3600));
            }
            "--interface" => {
                interface_name = Some(rest.next().ok_or("--interface needs a name")?.clone())
            }
            "--temporary" => permanent = false,
            "--wait" => {
                let ms: u64 = rest
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or("--wait needs milliseconds")?;
                wait = Duration::from_millis(ms.clamp(100, 30_000));
            }
            other => words.push(other.to_owned()),
        }
    }
    let ip = |text: &String| {
        text.parse::<Ipv4Addr>()
            .map_err(|_| format!("{text} is not an IPv4 address"))
    };
    if let ["gsdml", file] = words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        return gsdml_command(file, dap.as_deref(), catalog);
    }
    let interface_name = interface(interface_name.as_deref())?;
    options.simulated = interface_name == "simulated";
    options.dap = dap.clone();
    let mut link = link::open(&interface_name)?;
    if let ["connect", target] = words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        return commission::connect(link, target, wait, &options);
    }
    let link = link.as_mut();
    let lasting = if permanent { "permanent" } else { "temporary" };
    match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["modules", target] => commission::modules(link, target, wait, &options),
        ["identify"] => {
            let devices = controller::identify(link, None, wait)?;
            if devices.is_empty() {
                return Ok("No PROFINET device answered.".into());
            }
            Ok(devices.iter().map(describe).collect::<Vec<_>>().join("\n"))
        }
        ["read", target] => {
            let device = controller::find(link, target, wait)?;
            Ok(describe(&controller::read(link, device.mac)?))
        }
        ["set-name", target, name] => {
            let device = controller::find(link, target, wait)?;
            controller::set_name(link, device.mac, name, permanent)?;
            Ok(format!(
                "{} is now named {name} ({lasting}).",
                device.mac_text()
            ))
        }
        ["clear-name", target] => {
            let device = controller::find(link, target, wait)?;
            controller::set_name(link, device.mac, "", permanent)?;
            Ok(format!("{} has no name now.", device.mac_text()))
        }
        ["set-ip", target, address, mask] | ["set-ip", target, address, mask, _] => {
            let gateway = words
                .get(4)
                .map(ip)
                .transpose()?
                .unwrap_or(Ipv4Addr::UNSPECIFIED);
            let device = controller::find(link, target, wait)?;
            controller::set_ip(
                link,
                device.mac,
                ip(&address.to_owned())?,
                ip(&mask.to_owned())?,
                gateway,
                permanent,
            )?;
            Ok(format!(
                "{} now has {address}/{mask} ({lasting}).",
                device.mac_text()
            ))
        }
        ["signal", target] => {
            let device = controller::find(link, target, wait)?;
            controller::signal(link, device.mac)?;
            Ok(format!("{} flashes its LEDs.", device.mac_text()))
        }
        _ => Err(USAGE.into()),
    }
}

/// `gsdml <file>`: a summary of the file, or with `--catalog` the catalog tables of one access point.
fn gsdml_command(file: &str, dap: Option<&str>, catalog: bool) -> Result<String, String> {
    let path = std::path::Path::new(file);
    let size = std::fs::metadata(path)
        .map_err(|e| format!("{file}: {e}"))?
        .len();
    if size > gsdml::MAX_BYTES as u64 {
        return Err(format!("{file} is larger than 32 MiB."));
    }
    let text = gsdml::decode(&std::fs::read(path).map_err(|e| format!("{file}: {e}"))?);
    let parsed = gsdml::Gsdml::parse(&text).map_err(|e| format!("{file}: {e}"))?;
    if !catalog {
        return Ok(parsed.summary());
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(parsed.catalog(parsed.dap(dap)?, &name))
}

/// One device on one line.
fn describe(device: &dcp::Identity) -> String {
    let name = if device.name.is_empty() {
        "(no name)"
    } else {
        &device.name
    };
    let ip = match (device.ip, device.mask) {
        (Some(ip), Some(mask)) if !ip.is_unspecified() => {
            let gateway = device
                .gateway
                .filter(|g| !g.is_unspecified())
                .map(|g| format!(" via {g}"))
                .unwrap_or_default();
            format!("{ip}/{}{gateway}", u32::from(mask).leading_ones())
        }
        _ => "no IP address".into(),
    };
    let id = match (device.vendor_id, device.device_id) {
        (Some(vendor), Some(device)) => format!("vendor 0x{vendor:04x} device 0x{device:04x}"),
        _ => "no device ID".into(),
    };
    format!(
        "{}  {name}  {ip}  {id}  {}  {}",
        device.mac_text(),
        device.vendor_text,
        device.role_text()
    )
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => serve(),
        Some("--version") => println!("procerion-profinet {VERSION}"),
        Some("--help" | "-h") => println!("{USAGE}"),
        Some(_) => match command(&args) {
            Ok(text) => println!("{text}"),
            Err(message) => {
                eprintln!("{message}");
                std::process::exit(1);
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scan_of_the_simulated_network_reports_each_device() {
        let request = ScanRequest {
            protocol: NAME.into(),
            address: None,
            unit: None,
            interface: Some("simulated".into()),
            communication: serde_json::Value::Null,
        };
        let Event::Scanned { result } = scan(&request) else {
            panic!("no scan")
        };
        result.check(&request).unwrap();
        assert_eq!(result.devices.len(), 2);
        let coupler = &result.devices[1];
        assert_eq!(coupler.position, 2);
        assert_eq!(coupler.address, None, "no address yet");
        assert_eq!(coupler.identity["vendor_id"], 0x011d);
        assert_eq!(coupler.identity["name_of_station"], "");
        assert_eq!(coupler.label.as_deref(), Some("WAGO 750-375 (simulated)"));
        assert_eq!(result.devices[0].address.as_deref(), Some("192.168.0.42"));
        let other = ScanRequest {
            protocol: "ethercat".into(),
            ..request
        };
        assert!(matches!(scan(&other), Event::Error { .. }));
    }

    #[test]
    fn a_device_is_named_addressed_and_signalled_through_the_contract() {
        let request = |action| ConfigureRequest {
            protocol: NAME.into(),
            interface: Some("simulated".into()),
            device: "00:30:de:00:03:75".into(),
            action,
        };
        let Event::Configured { result } = configure(&request(ConfigureAction::Name {
            name: "ahu-1".into(),
            permanent: true,
        })) else {
            panic!("not named")
        };
        assert!(
            result.message.contains("is named ahu-1 (permanent)"),
            "{}",
            result.message
        );
        assert_eq!(result.device.unwrap().identity["name_of_station"], "ahu-1");
        let ip = ConfigureAction::Ip {
            ip: "192.168.10.61".into(),
            mask: "255.255.255.0".into(),
            gateway: String::new(),
            permanent: false,
        };
        let Event::Configured { result } = configure(&request(ip)) else {
            panic!("no address")
        };
        assert_eq!(
            result.device.unwrap().address.as_deref(),
            Some("192.168.10.61")
        );
        assert!(matches!(
            configure(&request(ConfigureAction::Signal)),
            Event::Configured { .. }
        ));
        let bad = ConfigureAction::Ip {
            ip: "192.168.10.61".into(),
            mask: "255.0.255.0".into(),
            gateway: String::new(),
            permanent: true,
        };
        assert!(
            matches!(configure(&request(bad)), Event::Error { message } if message.contains("not a network mask"))
        );
        let mut nobody = request(ConfigureAction::Signal);
        nobody.device = "nobody".into();
        assert!(matches!(configure(&nobody), Event::Error { .. }));
    }

    #[test]
    fn the_commands_run_against_the_simulated_network() {
        let run = |line: &str| command(&line.split(' ').map(str::to_owned).collect::<Vec<_>>());
        let listed = run("identify --interface simulated --wait 100").unwrap();
        assert!(
            listed.contains("sim-io  192.168.0.42/24") && listed.contains("(no name)"),
            "{listed}"
        );
        assert!(
            run("set-name 00:30:de:00:03:75 ahu-1 --interface simulated")
                .unwrap()
                .contains("is now named ahu-1 (permanent)")
        );
        assert!(run("set-ip sim-io 192.168.0.43 255.255.255.0 192.168.0.1 --interface simulated --temporary").unwrap().contains("(temporary)"));
        assert!(run("signal sim-io --interface simulated")
            .unwrap()
            .contains("flashes"));
        assert!(run("set-name sim-io Bad_Name --interface simulated")
            .unwrap_err()
            .contains("small letters"));
        assert!(run("frobnicate --interface simulated")
            .unwrap_err()
            .contains("set-name"));
    }
}
