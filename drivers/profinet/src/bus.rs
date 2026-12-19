//! A PROFINET bus as the runtime runs it (docs/PROFINET.md, P5): the devices of `fieldbus.json`
//! with their catalog tables and placed modules, one AR each, their cyclic data in the shared
//! process image. Each device's inputs lie from its `input_offset` and its outputs from its
//! `output_offset`: all its submodules' data one after the other in slot order, without the
//! status bytes. A device that is lost or does not come up is tried again every few seconds.
//! Its alarms go to the runtime as `alarm` events (P6); after a diagnosis, plug or pull alarm
//! the AR's diagnosis is read again, and it stands in the status with the modules that are not
//! as expected.
use crate::ar::{Ar, Rpc};
use crate::commission::{SIMULATED_CONTROLLER, WATCHDOG};
use crate::cyclic::{Cyclic, Peer};
use crate::link::{self, Hub, Link};
use crate::plan::{self, Placement};
use crate::{controller, sim_device};
use procerion_driver::image::{SharedImage, State};
use procerion_driver::{Event, ImageAt, Request};
use serde_json::Value;
use std::net::{SocketAddr, UdpSocket};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

/// The bus cycle unless the bus says otherwise.
pub const DEFAULT_CYCLE_MS: u64 = 4;
/// A device that is lost or failed to come up is tried again after this.
pub const RETRY: Duration = Duration::from_secs(5);
/// How long DCP looks for a device by its name.
const FIND_WAIT: Duration = Duration::from_millis(1500);

/// One device of the bus as the project describes it.
#[derive(Clone, Debug)]
pub struct Device {
    pub name: String,
    /// The name of station the device has on the network.
    pub station: String,
    pub plan: crate::cm::Plan,
    pub input_offset: usize,
    pub output_offset: usize,
    pub input_bytes: usize,
    pub output_bytes: usize,
}

/// The devices of a bus object, with their plans and places in the image. Devices without an
/// offset follow the one before.
pub fn devices(
    bus: &Value,
    controller_mac: [u8; 6],
    image: (usize, usize),
) -> Result<Vec<Device>, String> {
    let cycle_ms = bus["cycle_ms"]
        .as_u64()
        .unwrap_or(DEFAULT_CYCLE_MS)
        .clamp(1, 512) as u32;
    let mut list: Vec<Device> = Vec::new();
    let (mut next_in, mut next_out) = (0usize, 0usize);
    for d in bus["devices"].as_array().into_iter().flatten() {
        let name = d["name"].as_str().unwrap_or("?").to_owned();
        let station = d["address"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(&name)
            .to_owned();
        let placements = d["modules"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| {
                Ok(Placement {
                    slot: m["slot"]
                        .as_u64()
                        .filter(|s| *s <= u64::from(u16::MAX))
                        .ok_or_else(|| format!("{name}: a module without its slot"))?
                        as u16,
                    // Slot 0 (the head) carries only its parameter records.
                    module: match m["module"].as_str() {
                        Some(module) => module.to_owned(),
                        None if m["slot"].as_u64() == Some(0) => String::new(),
                        None => return Err(format!("{name}: a module without its name")),
                    },
                    submodule: m["submodule"].as_str().map(str::to_owned),
                    records: m["records"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|r| plan::RecordData::from_json(r, &name))
                        .collect::<Result<Vec<_>, String>>()?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let settings = plan::Settings {
            station: station.clone(),
            controller: crate::commission::CONTROLLER.into(),
            controller_mac,
            cycle_ms,
            watchdog: WATCHDOG,
        };
        let plan = plan::plan(&d["identity"], &d["communication"], &placements, &settings)
            .map_err(|e| format!("{name}: {e}"))?;
        let (input, output) = plan.image().map_err(|e| format!("{name}: {e}"))?;
        let (input_bytes, output_bytes) = (input.bytes, output.bytes);
        // Without an offset after the device before, at the multiple its numbers need.
        let offset = |key: &str, next: usize, align: usize| -> Result<usize, String> {
            match d[key].as_u64() {
                None => Ok(next.div_ceil(align) * align),
                Some(o) if (o as usize).is_multiple_of(align) => Ok(o as usize),
                Some(o) => Err(format!(
                    "{name}: {key} {o} is not a multiple of {align}, which its {align}-byte values need"
                )),
            }
        };
        let input_offset = offset("input_offset", next_in, input.align)?;
        let output_offset = offset("output_offset", next_out, output.align)?;
        if input_offset + input_bytes > image.0 || output_offset + output_bytes > image.1 {
            return Err(format!(
                "{name}: {input_bytes} input bytes from {input_offset} and {output_bytes} output bytes from {output_offset} do not fit in the image ({} / {})",
                image.0, image.1
            ));
        }
        if let Some(other) = list.iter().find(|o| {
            overlaps(o.input_offset, o.input_bytes, input_offset, input_bytes)
                || overlaps(o.output_offset, o.output_bytes, output_offset, output_bytes)
        }) {
            return Err(format!(
                "{name} and {} use the same image bytes",
                other.name
            ));
        }
        if list.iter().any(|o| o.station == station) {
            return Err(format!("Two devices are named {station} on the network"));
        }
        (next_in, next_out) = (input_offset + input_bytes, output_offset + output_bytes);
        list.push(Device {
            name,
            station,
            plan,
            input_offset,
            output_offset,
            input_bytes,
            output_bytes,
        });
    }
    if list.is_empty() {
        return Err("The bus has no PROFINET devices".into());
    }
    Ok(list)
}

fn overlaps(a: usize, a_len: usize, b: usize, b_len: usize) -> bool {
    a_len > 0 && b_len > 0 && a < b + b_len && b < a + a_len
}

/// Where a device is, and its AR while it has one.
struct Running {
    device: Device,
    ar: Option<Ar>,
    next_try: Instant,
    problem: String,
    /// Modules that are not as the project expects, from Connect.
    differences: Vec<String>,
    /// The AR's diagnosis as last read, and whether it must be read again.
    diagnosis: Vec<String>,
    diagnosis_due: bool,
    /// The simulated device, on the simulated network.
    simulated: Option<sim_device::Device>,
}

fn send(event: &Event) {
    use std::io::Write;
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let _ = writeln!(out, "{}", event.line());
    let _ = out.flush();
}

/// Sends a status when it differs from the last one sent.
fn report(state: State, message: String, reported: &mut String) {
    let key = format!("{}{message}", state.as_str());
    if *reported != key {
        send(&Event::Status {
            state: state.as_str().into(),
            message: (!message.is_empty()).then_some(message),
        });
        *reported = key;
    }
}

/// The device's RPC address from DCP, checked against the plan's identity.
fn find(interface: &str, device: &Device) -> Result<SocketAddr, String> {
    let mut link = link::open(interface)?;
    let found = controller::find(link.as_mut(), &device.station, FIND_WAIT)?;
    if let (Some(vendor), Some(id)) = (found.vendor_id, found.device_id) {
        if (vendor, id) != (device.plan.vendor_id, device.plan.device_id) {
            return Err(format!(
                "{} is vendor 0x{vendor:04x} device 0x{id:04x}, not the 0x{:04x}/0x{:04x} the project names",
                device.station, device.plan.vendor_id, device.plan.device_id
            ));
        }
    }
    let ip = found.ip.filter(|ip| !ip.is_unspecified()).ok_or_else(|| {
        format!(
            "{} has no IP address; give it one in Studio (PROFINET: find and name devices)",
            device.station
        )
    })?;
    Ok(SocketAddr::from((ip, crate::rpc::PORT)))
}

/// Brings one device's AR up.
fn bring_up(
    interface: &str,
    rpc: &mut Rpc,
    cyclic: &Cyclic,
    running: &mut Running,
) -> Result<(), String> {
    let device = &running.device;
    let address = match &running.simulated {
        Some(sim) => sim.address,
        None => find(interface, device)?,
    };
    let mut log = Vec::new();
    let ar = Ar::establish(
        rpc,
        &device.plan,
        address,
        &mut |line| log.push(line),
        &mut |c| {
            cyclic.add(Peer::new(&device.name, &device.plan, c)?);
            Ok(())
        },
    );
    match ar {
        Ok(ar) => {
            cyclic.with(&device.name, |p| p.make_ready());
            running.differences = ar
                .connected
                .differences
                .iter()
                .flat_map(|d| d.text())
                .map(|line| format!("{}: {line}", device.name))
                .collect();
            running.diagnosis_due = true;
            running.ar = Some(ar);
            Ok(())
        }
        Err(e) => {
            cyclic.remove(&device.name);
            let differences: Vec<&String> = log
                .iter()
                .filter(|l| l.starts_with("Not as expected"))
                .collect();
            Err(match differences.first() {
                Some(first) => format!("{e} ({first})"),
                None => e,
            })
        }
    }
}

/// Runs the bus until a stop comes or stdin closes; requests that come meanwhile are answered.
pub fn run(bus: Value, at: ImageAt, requests: &Receiver<Request>) {
    let image = match SharedImage::open(&at.path) {
        Ok(image) => image,
        Err(message) => {
            send(&Event::Status {
                state: "error".into(),
                message: Some(message),
            });
            return;
        }
    };
    let mut reported = String::new();
    let interface = match crate::interface(bus["interface"].as_str()) {
        Ok(i) => i,
        Err(e) => return idle(&image, e, requests, &mut reported),
    };
    let simulated = interface == "simulated";
    let hub = Hub::default();
    let link: Result<Box<dyn Link>, String> = if simulated {
        Ok(Box::new(hub.join(SIMULATED_CONTROLLER)))
    } else {
        link::open(&interface)
    };
    let link = match link {
        Ok(link) => link,
        Err(e) => return idle(&image, e, requests, &mut reported),
    };
    let list = match devices(
        &bus,
        link.source(),
        (at.inputs as usize, at.outputs as usize),
    ) {
        Ok(list) => list,
        Err(e) => return idle(&image, e, requests, &mut reported),
    };
    let rpc = if simulated {
        UdpSocket::bind("127.0.0.1:0")
            .map(Rpc::new)
            .map_err(|e| e.to_string())
    } else {
        Rpc::bind()
    };
    let mut rpc = match rpc {
        Ok(rpc) => rpc,
        Err(e) => return idle(&image, e, requests, &mut reported),
    };
    let cyclic = match Cyclic::start(link) {
        Ok(c) => c,
        Err(e) => return idle(&image, e, requests, &mut reported),
    };
    let mut running: Vec<Running> = Vec::new();
    for (n, device) in list.into_iter().enumerate() {
        let simulated = if simulated {
            let modules = device
                .plan
                .modules
                .iter()
                .map(|m| {
                    (
                        m.slot,
                        m.ident,
                        m.submodules.iter().map(|s| (s.subslot, s.ident)).collect(),
                    )
                })
                .collect();
            let mac = [0x02, 0x30, 0xde, 0, 4, n as u8];
            match sim_device::start_on(
                device.plan.vendor_id,
                device.plan.device_id,
                modules,
                Some(Box::new(hub.join(mac))),
            ) {
                Ok(sim) => Some(sim),
                Err(e) => return idle(&image, e, requests, &mut reported),
            }
        } else {
            None
        };
        running.push(Running {
            device,
            ar: None,
            next_try: Instant::now(),
            problem: String::new(),
            differences: Vec::new(),
            diagnosis: Vec::new(),
            diagnosis_due: false,
            simulated,
        });
    }
    let cycle = Duration::from_millis(
        bus["cycle_ms"]
            .as_u64()
            .unwrap_or(DEFAULT_CYCLE_MS)
            .clamp(1, 512),
    );
    let mut outputs = vec![0u8; at.outputs as usize];
    let mut inputs = vec![0u8; at.inputs as usize];
    'bus: loop {
        let started = Instant::now();
        loop {
            match requests.try_recv() {
                Ok(Request::Stop) | Err(mpsc::TryRecvError::Disconnected) => break 'bus,
                Ok(Request::Scan { .. }) => send(&Event::Error {
                    message: "the bus is running; stop it to scan".into(),
                }),
                Ok(Request::Start { .. }) => send(&Event::Error {
                    message: "the bus is already running".into(),
                }),
                Ok(Request::Configure { .. }) => send(&Event::Error {
                    message: "the bus is running; stop it to set devices up".into(),
                }),
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        // One device that is down is tried per pass, so the image keeps moving for the others.
        if let Some(r) = running
            .iter_mut()
            .find(|r| r.ar.is_none() && Instant::now() >= r.next_try)
        {
            match bring_up(&interface, &mut rpc, &cyclic, r) {
                Ok(()) => r.problem.clear(),
                Err(e) => {
                    r.problem = format!("{}: {e}", r.device.name);
                    r.next_try = Instant::now() + RETRY;
                }
            }
        }
        // Alarms, and the diagnosis after those that change it.
        for r in running.iter_mut().filter(|r| r.ar.is_some()) {
            let alarms = cyclic
                .with(&r.device.name, |p| std::mem::take(&mut p.alarms))
                .unwrap_or_default();
            for n in alarms {
                send(&Event::Alarm {
                    device: r.device.name.clone(),
                    text: n.text(),
                    raised: n.raised(),
                });
                r.diagnosis_due |= changes_diagnosis(n.alarm_type);
            }
            if r.diagnosis_due {
                r.diagnosis_due = false;
                if let Some(ar) = &r.ar {
                    r.diagnosis = match ar.diagnosis(&mut rpc) {
                        Ok(list) => list
                            .iter()
                            .map(|d| format!("{}: {}", r.device.name, d.text()))
                            .collect(),
                        Err(e) => {
                            eprintln!("profinet {}: diagnosis not read: {e}", r.device.name);
                            Vec::new()
                        }
                    };
                }
            }
        }
        image.read_outputs(&mut outputs);
        let mut problems = Vec::new();
        let mut up = 0;
        let mut lost = false;
        for r in running.iter_mut() {
            let d = &r.device;
            if r.ar.is_some() {
                let peer = cyclic.with(&d.name, |p| {
                    p.set_outputs(&outputs[d.output_offset..d.output_offset + d.output_bytes]);
                    (p.lost, p.received > 0, p.inputs(), p.problem())
                });
                match peer {
                    Some((false, received, data, problem)) => {
                        if received {
                            inputs[d.input_offset..d.input_offset + d.input_bytes]
                                .copy_from_slice(&data);
                        }
                        up += 1;
                        if !problem.is_empty() {
                            problems.push(problem);
                        }
                        problems.extend(r.differences.iter().cloned());
                        problems.extend(r.diagnosis.iter().cloned());
                    }
                    other => {
                        // Lost: the inputs keep their last values; the AR is ended and tried again.
                        lost = true;
                        r.problem = other
                            .map(|p| p.3)
                            .unwrap_or_else(|| format!("{}: lost", d.name));
                        cyclic.remove(&d.name);
                        if let Some(ar) = r.ar.take() {
                            let _ = ar.release(&mut rpc);
                        }
                        r.next_try = Instant::now() + Duration::from_secs(1);
                        r.diagnosis.clear();
                        r.differences.clear();
                    }
                }
            }
            if r.ar.is_none() && !r.problem.is_empty() {
                problems.push(r.problem.clone());
            }
        }
        image.write_inputs(&inputs);
        let total = running.len();
        // Online while every device exchanges data; what is wrong with them stands in the text.
        let state = if up == total {
            State::Online
        } else if up > 0 || lost {
            State::Lost
        } else {
            State::Error
        };
        let mut message = format!("{up} of {total} devices in data exchange");
        if !problems.is_empty() {
            message.push_str(": ");
            message.push_str(&problems.join("; "));
        }
        report(state, message, &mut reported);
        image.cycle(state);
        if let Some(rest) = cycle.checked_sub(started.elapsed()) {
            std::thread::sleep(rest);
        }
    }
    // Stopping: the outputs go off with the frames; each AR is ended.
    for r in running.iter_mut() {
        cyclic.remove(&r.device.name);
        if let Some(ar) = r.ar.take() {
            let _ = ar.release(&mut rpc);
        }
    }
    drop(cyclic);
    image.cycle(State::Error);
}

/// Whether an alarm of this type changes the diagnosis (diagnosis, gone, pulled, plugged,
/// wrong submodule, back, module pulled).
fn changes_diagnosis(alarm_type: u16) -> bool {
    matches!(alarm_type, 0x01 | 0x03 | 0x04 | 0x0a | 0x0b | 0x0c | 0x1f)
}

/// A bus that cannot run: the error, then waits for the stop.
fn idle(image: &SharedImage, message: String, requests: &Receiver<Request>, reported: &mut String) {
    report(State::Error, message, reported);
    image.cycle(State::Error);
    while let Ok(request) = requests.recv() {
        match request {
            Request::Stop => break,
            _ => send(&Event::Error {
                message: "the bus could not start; stop it first".into(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The synthetic GSDML's catalog tables, as Studio puts them in fieldbus.json.
    fn tables() -> (Value, Value) {
        let text = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/synthetic-gsdml.xml"
        ))
        .unwrap();
        let g = crate::gsdml::Gsdml::parse(&crate::gsdml::decode(&text)).unwrap();
        let dap = g.dap(None).unwrap();
        (g.identity(), g.communication(dap))
    }

    fn bus(interface: &str) -> Value {
        let (identity, communication) = tables();
        serde_json::json!({
            "protocol": "profinet",
            "interface": interface,
            "cycle_ms": 4,
            "devices": [
                { "name": "IO1", "vendor": "example", "article": "EX-100", "address": "io-1",
                  "identity": identity, "communication": communication, "input_offset": 0, "output_offset": 0,
                  "modules": [{ "slot": 1, "module": "EX-DO8" }, { "slot": 2, "module": "EX-DI8" }] },
                { "name": "IO2", "vendor": "example", "article": "EX-100", "address": "io-2",
                  "identity": identity, "communication": communication,
                  "modules": [{ "slot": 1, "module": "EX-DO8" }, { "slot": 2, "module": "EX-AI2" }] }
            ]
        })
    }

    #[test]
    fn the_devices_get_their_places_in_the_image() {
        let list = devices(&bus("simulated"), [0; 6], (64, 64)).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].input_bytes, list[0].output_bytes), (1, 1));
        // IO2 follows IO1, its inputs on an even byte for the Integer16 of its EX-AI2.
        assert_eq!((list[1].input_offset, list[1].output_offset), (2, 1));
        let mut odd = bus("simulated");
        odd["devices"][1]["input_offset"] = 3.into();
        assert!(devices(&odd, [0; 6], (64, 64))
            .unwrap_err()
            .contains("not a multiple of 2"));
        assert_eq!(list[1].station, "io-2");
        let mut same = bus("simulated");
        same["devices"][1]["input_offset"] = 0.into();
        assert!(devices(&same, [0; 6], (64, 64))
            .unwrap_err()
            .contains("same image bytes"));
        assert!(devices(&bus("simulated"), [0; 6], (2, 64))
            .unwrap_err()
            .contains("do not fit"));
        // Records set in the project replace the default bytes (Studio sends them per module).
        let mut set = bus("simulated");
        set["devices"][1]["modules"][1]["records"] =
            serde_json::json!([{ "subslot": 1, "index": 128, "data": "10000064" }]);
        let list = devices(&set, [0; 6], (64, 64)).unwrap();
        assert_eq!(
            list[1].plan.modules[2].submodules[0].records[0].2,
            [0x10, 0, 0, 0x64]
        );
        set["devices"][1]["modules"][1]["records"][0]["data"] = "10".into();
        assert!(devices(&set, [0; 6], (64, 64))
            .unwrap_err()
            .contains("has 4 bytes, not 1"));
        let mut wrong = bus("simulated");
        wrong["devices"][0]["modules"][0]["module"] = "EX-NOTHING".into();
        assert!(devices(&wrong, [0; 6], (64, 64))
            .unwrap_err()
            .starts_with("IO1: "));
    }

    #[test]
    fn a_running_bus_moves_the_process_image_until_it_is_stopped() {
        let dir =
            std::env::temp_dir().join(format!("procerion-profinet-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bus.img");
        let runtime = SharedImage::create(&path, 64, 64).unwrap();
        let (stop, requests) = mpsc::channel();
        let at = ImageAt {
            path: path.clone(),
            inputs: 64,
            outputs: 64,
        };
        let bus = bus("simulated");
        let driver = std::thread::spawn(move || run(bus, at, &requests));
        // IO1's output byte comes back as its DI8 input, IO2's as the first byte of its first
        // Integer16 on the bus, so the high byte of the value in the image (from byte 2).
        runtime.write_outputs(&[0x11, 0x22]);
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut inputs = [0u8; 7];
        let wanted = [0x11, 0, 0, 0x22, 0, 0, 0];
        while Instant::now() < deadline {
            runtime.read_inputs(&mut inputs);
            if inputs == wanted && runtime.state() == State::Online {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(inputs, wanted);
        assert_eq!(runtime.state(), State::Online);
        stop.send(Request::Stop).unwrap();
        driver.join().unwrap();
        assert_eq!(
            runtime.state(),
            State::Error,
            "a stopped driver is not online"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
