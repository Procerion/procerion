//! `procerion-ethercat`: Procerion's EtherCAT bus driver. The runtime starts it as a process
//! of its own and talks to it over stdin/stdout (the `procerion-driver` contract): it scans an
//! EtherCAT line, and runs one with its process data in the shared image the runtime reads.
//!
//! It is a small EtherCAT master of its own (our own code, like the runtime), with no vendor or GPL
//! code. On Linux it sends raw Ethernet frames on the interface the bus names and needs
//! CAP_NET_RAW for that; the interface `simulated` is a built-in line for trying it anywhere.
mod cyclic;
mod frame;
mod link;
mod master;
mod sim;

use procerion_driver::image::{SharedImage, State};
use procerion_driver::{parse_line, Event, ImageAt, Request, CONTRACT};
use std::io::{BufRead, Write};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

const NAME: &str = "ethercat";
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The bus cycle unless the bus says otherwise.
const DEFAULT_CYCLE_MS: u64 = 10;
/// A line that is lost this long is set up again from the start.
const RESTART_AFTER: Duration = Duration::from_secs(2);

fn send(event: &Event) {
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let _ = writeln!(out, "{}", event.line());
    let _ = out.flush();
}

fn status(state: &str, message: Option<String>) {
    send(&Event::Status { state: state.into(), message });
}

/// The interface: the request's or bus's, else the driver's environment.
fn interface(given: Option<&str>) -> Result<String, String> {
    given
        .map(str::to_owned)
        .or_else(|| std::env::var("PROCERION_ETHERCAT_INTERFACE").ok())
        .filter(|i| !i.is_empty())
        .ok_or_else(|| "EtherCAT needs the network interface the line is on (for example eth1)".into())
}

fn scan(request: &plc_runtime_client::bus::ScanRequest) -> Event {
    if request.protocol != NAME {
        return Event::Error { message: format!("this driver scans ethercat, not {}", request.protocol) };
    }
    let result = interface(request.interface.as_deref())
        .and_then(|interface| link::open(&interface))
        .and_then(|link| master::Master::new(link).scan());
    match result {
        Ok(result) => Event::Scanned { result },
        Err(message) => Event::Error { message },
    }
}

/// The devices the project expects on the line, from `fieldbus.json`: those whose description
/// gives an EtherCAT identity.
fn expected(bus: &serde_json::Value) -> Vec<cyclic::Expected> {
    let number = |v: &serde_json::Value| match v {
        serde_json::Value::Number(n) => n.as_u64(),
        serde_json::Value::String(s) => s
            .strip_prefix("0x")
            .and_then(|h| u64::from_str_radix(h, 16).ok())
            .or_else(|| s.parse().ok()),
        _ => None,
    };
    bus["devices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|device| {
            let identity = &device["identity"];
            // The terminals behind it that the project describes (driver 0.2.0): each with its
            // identity, its bytes and alignment; one without an identity ends the list.
            let terminals = device["modules"]
                .as_array()
                .into_iter()
                .flatten()
                .map_while(|module| {
                    let identity = &module["identity"];
                    let size = |key: &str| module[key].as_u64().unwrap_or(0) as usize;
                    Some(cyclic::Terminal {
                        name: module["module"].as_str().unwrap_or("?").to_owned(),
                        vendor_id: number(&identity["vendor_id"])? as u32,
                        product_code: number(&identity["product_code"])? as u32,
                        input_bytes: size("input_bytes"),
                        output_bytes: size("output_bytes"),
                        input_align: size("input_align").max(1),
                        output_align: size("output_align").max(1),
                    })
                })
                .collect();
            Some(cyclic::Expected {
                name: device["name"].as_str().unwrap_or("?").to_owned(),
                vendor_id: number(&identity["vendor_id"])? as u32,
                product_code: number(&identity["product_code"])? as u32,
                terminals,
            })
        })
        .collect()
}

/// Runs the bus until a stop comes or stdin closes.
fn run(bus: serde_json::Value, at: ImageAt, requests: &Receiver<Request>) {
    let image = match SharedImage::open(&at.path) {
        Ok(image) => image,
        Err(message) => {
            status("error", Some(message));
            return;
        }
    };
    let cycle = Duration::from_millis(bus["cycle_ms"].as_u64().unwrap_or(DEFAULT_CYCLE_MS).clamp(1, 1000));
    let expected = expected(&bus);
    let interface = interface(bus["interface"].as_str());
    let mut line: Option<cyclic::Line> = None;
    let mut reported = String::new();
    let mut lost_since: Option<Instant> = None;
    let mut next_try = Instant::now();
    let mut outputs = vec![0u8; at.outputs as usize];
    let report = |state: State, message: Option<String>, reported: &mut String| {
        let key = format!("{}{}", state.as_str(), message.as_deref().unwrap_or(""));
        if *reported != key {
            status(state.as_str(), message);
            *reported = key;
        }
    };
    loop {
        let started = Instant::now();
        match requests.try_recv() {
            Ok(Request::Stop) | Err(mpsc::TryRecvError::Disconnected) => break,
            Ok(Request::Scan { .. }) => send(&Event::Error { message: "the bus is running; stop it to scan".into() }),
            Ok(Request::Start { .. }) => send(&Event::Error { message: "the bus is already running".into() }),
            Ok(Request::Configure { .. }) => send(&Event::Error { message: "EtherCAT devices are not set up over the bus".into() }),
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if line.is_none() && Instant::now() >= next_try {
            let started_line = interface
                .clone()
                .and_then(|i| link::open(&i))
                .and_then(|link| cyclic::Line::start(link, &expected));
            match started_line {
                Ok(started_line) => {
                    let text = format!(
                        "{} slaves in OP, {} bytes in, {} bytes out",
                        started_line.slaves.len(),
                        started_line.input_bytes,
                        started_line.output_bytes
                    );
                    if started_line.input_bytes > at.inputs as usize || started_line.output_bytes > at.outputs as usize {
                        report(
                            State::Error,
                            Some(format!("{text}: more than the image's {} / {} bytes", at.inputs, at.outputs)),
                            &mut reported,
                        );
                        next_try = Instant::now() + RESTART_AFTER;
                    } else {
                        report(State::Online, Some(text), &mut reported);
                        line = Some(started_line);
                        lost_since = None;
                    }
                }
                Err(message) => {
                    report(State::Error, Some(message), &mut reported);
                    next_try = Instant::now() + RESTART_AFTER;
                }
            }
        }
        let state = match line.as_mut() {
            Some(running) => {
                image.read_outputs(&mut outputs);
                match running.exchange(&outputs) {
                    Ok((inputs, true)) => {
                        image.write_inputs(&inputs);
                        lost_since = None;
                        if reported.starts_with("lost") {
                            report(State::Online, Some("answering again".into()), &mut reported);
                        }
                        State::Online
                    }
                    // Not every slave answered: inputs keep their last values.
                    result => {
                        let since = *lost_since.get_or_insert_with(Instant::now);
                        let why = match result {
                            Err(e) => e,
                            _ => "not every slave answered (working counter)".into(),
                        };
                        report(State::Lost, Some(why), &mut reported);
                        if since.elapsed() > RESTART_AFTER {
                            line = None;
                            next_try = Instant::now();
                        }
                        State::Lost
                    }
                }
            }
            None => State::Error,
        };
        image.cycle(state);
        if let Some(rest) = cycle.checked_sub(started.elapsed()) {
            std::thread::sleep(rest);
        }
    }
    if let Some(mut running) = line {
        running.stop();
    }
    image.cycle(State::Error);
}

fn main() {
    send(&Event::Hello { name: NAME.into(), version: VERSION.into(), contract: CONTRACT });
    // Requests are read on their own thread, so a running bus keeps its cycle.
    let (sender, requests) = mpsc::channel();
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
                Err(error) => send(&Event::Error { message: format!("not a request: {error}") }),
            }
        }
    });
    while let Ok(request) = requests.recv() {
        match request {
            Request::Scan { request } => send(&scan(&request)),
            Request::Configure { .. } => send(&Event::Error { message: "EtherCAT devices are not set up over the bus".into() }),
            Request::Start { bus, image } => {
                run(bus, image, &requests);
                status("stopped", None);
                break;
            }
            Request::Stop => {
                status("stopped", None);
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan_of(interface: Option<&str>, protocol: &str) -> Event {
        scan(&plc_runtime_client::bus::ScanRequest {
            protocol: protocol.into(),
            address: None,
            unit: None,
            interface: interface.map(str::to_owned),
            communication: serde_json::Value::Null,
        })
    }

    #[test]
    fn the_driver_answers_a_scan_of_the_simulated_line() {
        match scan_of(Some("simulated"), "ethercat") {
            Event::Scanned { result } => assert_eq!(result.devices.len(), 2),
            other => panic!("{other:?}"),
        }
        assert!(matches!(scan_of(Some("simulated"), "modbus"), Event::Error { .. }));
    }

    #[test]
    fn a_running_bus_moves_the_process_image_until_it_is_stopped() {
        let dir = std::env::temp_dir().join(format!("procerion-ethercat-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bus.img");
        let runtime = SharedImage::create(&path, 64, 64).unwrap();
        let bus = serde_json::json!({
            "protocol": "ethercat",
            "interface": "simulated",
            "cycle_ms": 2,
            "devices": [{ "name": "BK1", "vendor": "beckhoff", "article": "BK1120",
                          "identity": { "vendor_id": 2, "product_code": "0x04602c22" } }]
        });
        let (stop, requests) = mpsc::channel();
        let at = ImageAt { path: path.clone(), inputs: 64, outputs: 64 };
        let driver = std::thread::spawn(move || run(bus, at, &requests));
        runtime.write_outputs(&[7, 8, 9, 10]);
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut inputs = [0u8; 6];
        while Instant::now() < deadline {
            runtime.read_inputs(&mut inputs);
            if inputs == [0, 0, 7, 8, 9, 10] {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(inputs, [0, 0, 7, 8, 9, 10], "the outputs came back through the simulated BK1120");
        assert_eq!(runtime.state(), State::Online);
        assert!(runtime.cycles() > 0);
        stop.send(Request::Stop).unwrap();
        driver.join().unwrap();
        assert_eq!(runtime.state(), State::Error, "a stopped driver is not online");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_projects_devices_come_from_their_identities() {
        let bus = serde_json::json!({ "devices": [
            { "name": "BK1", "identity": { "vendor_id": 2, "product_code": "0x04602c22" } },
            { "name": "Pump", "communication": {} }
        ]});
        let found = expected(&bus);
        assert_eq!(found.len(), 1, "a device without an EtherCAT identity is not checked");
        assert_eq!(found[0].product_code, 0x0460_2c22);
        assert!(found[0].terminals.is_empty());
        // An EK1100 with the EL terminals the project describes behind it (driver 0.2.0).
        let bus = serde_json::json!({ "devices": [{
            "name": "EK1", "identity": { "vendor_id": 2, "product_code": "0x044c2c52" },
            "modules": [
                { "slot": 1, "module": "EL1008", "identity": { "vendor_id": 2, "product_code": "0x03f03052" }, "input_bytes": 1, "input_align": 1 },
                { "slot": 2, "module": "EL3062", "identity": { "vendor_id": 2, "product_code": 200683602 }, "input_bytes": 8, "input_align": 2 },
                { "slot": 3, "module": "Unknown" },
                { "slot": 4, "module": "EL2008", "identity": { "vendor_id": 2, "product_code": "0x07d83052" }, "output_bytes": 1 }
            ]
        }]});
        let found = expected(&bus);
        let terminals: Vec<(&str, usize, usize)> = found[0].terminals.iter().map(|t| (t.name.as_str(), t.input_bytes, t.input_align)).collect();
        assert_eq!(terminals, [("EL1008", 1, 1), ("EL3062", 8, 2)], "the list ends at one without an identity");
    }
}
