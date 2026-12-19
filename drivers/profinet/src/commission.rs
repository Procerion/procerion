//! The commands `modules` and `connect`: what a device really has (I&M0 and
//! RealIdentificationData, without an AR) and a trial start-up of an AR from its GSDML
//! (docs/PROFINET.md, P4) with its cyclic data while it is held (P5). With the interface
//! `simulated` both run against the simulated device on this machine.
use crate::ar::{self, Ar, Rpc};
use crate::cm;
use crate::cyclic::{Cyclic, Peer};
use crate::gsdml::{self, Gsdml};
use crate::link::{Hub, Link};
use crate::plan::{self, Placement};
use crate::rpc::Uuid;
use crate::{controller, sim_device};
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

/// The controller's name of station in the ARs it makes by hand.
pub const CONTROLLER: &str = "procerion-controller";

pub struct Options {
    pub gsdml: Option<String>,
    pub dap: Option<String>,
    pub placements: Vec<Placement>,
    pub cycle_ms: u32,
    pub hold: Duration,
    pub simulated: bool,
    /// The output bytes sent while the AR is held, all submodules in slot order.
    pub outputs: Vec<u8>,
}

/// The device's watchdog in cycles: the frames come from a thread of a general-purpose system,
/// so a few late cycles must not end the AR (40 ms at 4 ms).
pub const WATCHDOG: u16 = 10;

/// The controller's address on the simulated network.
pub const SIMULATED_CONTROLLER: [u8; 6] = [0x02, 0x50, 0x52, 0x43, 0x00, 0x02];

/// Bytes as hex pairs.
pub fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Hex text, with or without spaces, into bytes.
pub fn parse_hex(text: &str) -> Result<Vec<u8>, String> {
    let digits: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ':')
        .collect();
    if !digits.len().is_multiple_of(2) || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!(
            "{text} is not hex bytes (for example 01ff or \"01 ff\")"
        ));
    }
    Ok((0..digits.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&digits[i..i + 2], 16).expect("hex"))
        .collect())
}

fn read_gsdml(file: &str) -> Result<Gsdml, String> {
    let bytes = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    if bytes.len() > gsdml::MAX_BYTES {
        return Err(format!("{file} is larger than 32 MiB."));
    }
    Gsdml::parse(&gsdml::decode(&bytes)).map_err(|e| format!("{file}: {e}"))
}

/// The device's RPC address, vendor and device ID from DCP.
fn locate(
    link: &mut dyn Link,
    target: &str,
    wait: Duration,
) -> Result<(SocketAddr, u16, u16, String), String> {
    let device = controller::find(link, target, wait)?;
    let ip = device.ip.filter(|ip| !ip.is_unspecified()).ok_or_else(|| {
        format!(
            "{} has no IP address; give it one with set-ip.",
            device.mac_text()
        )
    })?;
    let (Some(vendor), Some(id)) = (device.vendor_id, device.device_id) else {
        return Err(format!(
            "{} did not say its vendor and device ID.",
            device.mac_text()
        ));
    };
    Ok((
        SocketAddr::from((ip, crate::rpc::PORT)),
        vendor,
        id,
        device.name,
    ))
}

/// `bus.scan` for one device: found by its name of station with DCP, its I&M0 and real
/// modules read without an AR and named from the catalog's `[communication.profinet]`.
pub fn read_device(
    link: &mut dyn Link,
    name: &str,
    communication: &serde_json::Value,
) -> Result<plc_runtime_client::bus::ScannedDevice, String> {
    let (address, vendor, id, station) = locate(link, name, controller::IDENTIFY_WAIT)?;
    let mut rpc = Rpc::new(UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?);
    let found = crate::identify::read(&mut rpc, address, vendor, id, communication)?;
    Ok(found.scanned(&station, address, vendor, id))
}

/// The access points of a GSDML whose ident is the device's own (slot 0), plain ones first.
fn matching_daps(g: &Gsdml, ident: u32) -> Vec<&gsdml::Dap> {
    let mut list: Vec<&gsdml::Dap> = g.daps.iter().filter(|d| d.ident == ident).collect();
    list.sort_by_key(|d| d.name.contains("PE-DAP"));
    list
}

/// `modules <target>`: I&M0 and the real modules, named from the GSDML when one is given.
pub fn modules(
    link: &mut dyn Link,
    target: &str,
    wait: Duration,
    options: &Options,
) -> Result<String, String> {
    let g = options.gsdml.as_deref().map(read_gsdml).transpose()?;
    let (_device, address, vendor, id, mut rpc) = if options.simulated {
        let g = g.as_ref().ok_or("The simulated device needs --gsdml.")?;
        let dap = g.dap(options.dap.as_deref())?;
        let plan = plan_for(g, dap, &options.placements, "sim", [0; 6], options.cycle_ms)?;
        let device = sim_device::start(plan.vendor_id, plan.device_id, modules_of(&plan))?;
        let address = device.address;
        let rpc = Rpc::new(UdpSocket::bind("127.0.0.1:0").map_err(|e| e.to_string())?);
        (Some(device), address, plan.vendor_id, plan.device_id, rpc)
    } else {
        let (address, vendor, id, _) = locate(link, target, wait)?;
        // Reading needs no fixed port.
        let rpc = Rpc::new(UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?);
        (None, address, vendor, id, rpc)
    };
    let instance = g
        .as_ref()
        .and_then(|g| g.daps.first())
        .map_or(1, |d| d.object_index);
    let object = Uuid::object(instance, id, vendor);
    let mut out = Vec::new();
    match ar::read_implicit(&mut rpc, address, object, 0, 1, cm::INDEX_I_AND_M_0)
        .and_then(|d| cm::identification(&d))
    {
        Ok(i) => out.push(format!(
            "{} serial {} hardware {} firmware {} (vendor 0x{:04x})",
            i.order, i.serial, i.hardware, i.software, i.vendor_id
        )),
        Err(e) => out.push(format!("I&M0: {e}")),
    }
    let real = cm::real_identification(&ar::read_implicit(
        &mut rpc,
        address,
        object,
        0,
        1,
        cm::INDEX_REAL_IDENTIFICATION,
    )?)?;
    for (api, slot, ident, subs) in &real {
        let mut line = format!("slot {slot}: 0x{ident:08x}");
        if let Some(g) = &g {
            if *slot == 0 {
                let daps: Vec<String> = matching_daps(g, *ident)
                    .iter()
                    .map(|d| format!("{} ({})", d.id, d.name))
                    .collect();
                line.push_str(&match daps.is_empty() {
                    true => " — no access point of the GSDML has this ident".into(),
                    false => format!(" = {}", daps.join(", ")),
                });
            } else {
                let names: Vec<String> = g
                    .modules
                    .iter()
                    .filter(|m| m.ident == *ident)
                    .map(|m| {
                        if m.order.is_empty() {
                            m.id.clone()
                        } else {
                            m.order.clone()
                        }
                    })
                    .collect();
                if !names.is_empty() {
                    line.push_str(&format!(" = {}", names.join(" / ")));
                }
            }
        }
        if *api != 0 {
            line.push_str(&format!(" (API {api})"));
        }
        out.push(line);
        for (subslot, sub) in subs {
            out.push(format!("    subslot 0x{subslot:04x}: 0x{sub:08x}"));
        }
    }
    Ok(out.join("\n"))
}

fn plan_for(
    g: &Gsdml,
    dap: &gsdml::Dap,
    placements: &[Placement],
    station: &str,
    mac: [u8; 6],
    cycle_ms: u32,
) -> Result<cm::Plan, String> {
    let settings = plan::Settings {
        station: station.to_owned(),
        controller: CONTROLLER.into(),
        controller_mac: mac,
        cycle_ms,
        watchdog: WATCHDOG,
    };
    plan::plan(&g.identity(), &g.communication(dap), placements, &settings)
}

fn modules_of(plan: &cm::Plan) -> sim_device::Modules {
    plan.modules
        .iter()
        .map(|m| {
            (
                m.slot,
                m.ident,
                m.submodules.iter().map(|s| (s.subslot, s.ident)).collect(),
            )
        })
        .collect()
}

/// `connect <target>`: a start-up of an AR with its cyclic data, held for a while with the
/// given outputs, then released.
pub fn connect(
    mut link: Box<dyn Link>,
    target: &str,
    wait: Duration,
    options: &Options,
) -> Result<String, String> {
    let file = options
        .gsdml
        .as_deref()
        .ok_or("connect needs --gsdml FILE")?;
    let g = read_gsdml(file)?;
    let mut out = Vec::new();
    let hub = Hub::default();
    let (device, address, station, mut rpc, dap) = if options.simulated {
        let dap = g.dap(options.dap.as_deref())?;
        let plan = plan_for(
            &g,
            dap,
            &options.placements,
            "sim",
            [0; 6],
            options.cycle_ms,
        )?;
        let device = sim_device::start_on(
            plan.vendor_id,
            plan.device_id,
            modules_of(&plan),
            Some(Box::new(hub.join(sim_device::MAC))),
        )?;
        link = Box::new(hub.join(SIMULATED_CONTROLLER));
        let address = device.address;
        let rpc = Rpc::new(UdpSocket::bind("127.0.0.1:0").map_err(|e| e.to_string())?);
        (Some(device), address, "sim".to_owned(), rpc, dap)
    } else {
        let (address, vendor, id, name) = locate(link.as_mut(), target, wait)?;
        if (vendor, id) != (g.vendor_id, g.device_id) {
            return Err(format!(
                "The device is vendor 0x{vendor:04x} device 0x{id:04x}; the GSDML describes 0x{:04x}/0x{:04x}.",
                g.vendor_id, g.device_id
            ));
        }
        let mut rpc = ar::Rpc::bind()?;
        let dap = match options.dap.as_deref() {
            Some(wanted) => g.dap(Some(wanted))?,
            None => {
                // The access point the device has, read before connecting.
                let object = Uuid::object(g.daps[0].object_index, id, vendor);
                let real = cm::real_identification(&ar::read_implicit(
                    &mut rpc,
                    address,
                    object,
                    0,
                    1,
                    cm::INDEX_REAL_IDENTIFICATION,
                )?)?;
                let ident = real
                    .iter()
                    .find(|m| m.1 == 0)
                    .map(|m| m.2)
                    .ok_or("The device lists no slot 0.")?;
                let dap = *matching_daps(&g, ident).first().ok_or_else(|| {
                    format!("No access point of the GSDML has the device's ident 0x{ident:08x}.")
                })?;
                out.push(format!(
                    "The device's access point: {} ({}).",
                    dap.id, dap.name
                ));
                dap
            }
        };
        (None, address, name, rpc, dap)
    };
    let plan = plan_for(
        &g,
        dap,
        &options.placements,
        &station,
        link.source(),
        options.cycle_ms,
    )?;
    let cyclic = Cyclic::start(link)?;
    let mut log = Vec::new();
    let result = Ar::establish(
        &mut rpc,
        &plan,
        address,
        &mut |line| log.push(line),
        &mut |c| {
            cyclic.add(Peer::new(&station, &plan, c)?);
            Ok(())
        },
    );
    out.append(&mut log);
    let ar = match result {
        Ok(ar) => ar,
        Err(e) => {
            out.push(e);
            return Err(out.join("\n"));
        }
    };
    cyclic.with(&station, |p| {
        p.make_ready();
        p.set_outputs(&options.outputs);
        out.push(format!(
            "Cyclic data every {} ms: {} input bytes, {} output bytes (outputs {}).",
            p.period.as_secs_f64() * 1000.0,
            p.input_bytes(),
            p.output_bytes(),
            match p.output_bytes() {
                0 => "none".to_owned(),
                n => hex(&options
                    .outputs
                    .iter()
                    .copied()
                    .chain(std::iter::repeat(0))
                    .take(n)
                    .collect::<Vec<_>>()),
            }
        ));
    });
    // Held at least long enough to see the inputs.
    let until = Instant::now() + options.hold.max(Duration::from_secs(1));
    let mut problems: Vec<String> = Vec::new();
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(100));
        let (problem, lost) = cyclic
            .with(&station, |p| (p.problem(), p.lost))
            .unwrap_or_default();
        if !problem.is_empty() && problems.last() != Some(&problem) {
            problems.push(problem);
        }
        for n in cyclic
            .with(&station, |p| std::mem::take(&mut p.alarms))
            .unwrap_or_default()
        {
            problems.push(format!("Alarm: {}", n.text()));
        }
        if lost {
            break;
        }
    }
    let summary = cyclic.with(&station, |p| {
        format!(
            "{} frames out, {} in; inputs {}{}",
            p.sent,
            p.received,
            match p.input_bytes() {
                0 => "none".to_owned(),
                _ => hex(&p.inputs()),
            },
            if p.lost { " (lost)" } else { "" }
        )
    });
    out.extend(problems);
    out.extend(summary);
    let lost = cyclic.with(&station, |p| p.lost).unwrap_or(true);
    if !lost {
        match ar.diagnosis(&mut rpc) {
            Ok(list) if list.is_empty() => out.push("Diagnosis: none.".into()),
            Ok(list) => out.extend(list.iter().map(|d| format!("Diagnosis: {}", d.text()))),
            Err(e) => out.push(format!("Diagnosis not read: {e}")),
        }
    }
    cyclic.remove(&station);
    match ar.release(&mut rpc) {
        Ok(()) => out.push("Released.".into()),
        Err(e) if lost => out.push(format!("Release: {e} (the AR was already lost)")),
        Err(e) => out.push(format!("Release: {e}")),
    }
    drop(cyclic);
    drop(device);
    Ok(out.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> Options {
        Options {
            gsdml: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/synthetic-gsdml.xml").into()),
            dap: None,
            placements: vec![
                Placement::parse("1=EX-DI8").unwrap(),
                Placement::parse("2=EX-AI2").unwrap(),
                Placement::parse("3=EX-DO8").unwrap(),
            ],
            cycle_ms: 4,
            hold: Duration::ZERO,
            simulated: true,
            outputs: vec![0xa5],
        }
    }

    #[test]
    fn connect_runs_a_whole_start_up_against_the_simulated_device() {
        let link = crate::link::open("simulated").unwrap();
        let text = connect(link, "ignored", Duration::from_millis(100), &options()).unwrap();
        assert!(text.contains("Connected"), "{text}");
        assert!(text.contains("1 parameter records written"), "{text}");
        assert!(text.contains("ApplicationReady"), "{text}");
        assert!(text.contains("Cyclic data every 4 ms"), "{text}");
        // The simulated device gives the outputs back as its first input bytes (the DI8).
        assert!(text.contains("in; inputs a5 00"), "{text}");
        assert!(text.ends_with("Released."), "{text}");
    }

    #[test]
    fn modules_names_the_access_point_and_the_modules_from_the_gsdml() {
        let mut link = crate::link::open("simulated").unwrap();
        let text = modules(
            link.as_mut(),
            "ignored",
            Duration::from_millis(100),
            &options(),
        )
        .unwrap();
        assert!(text.contains("SIM-DEVICE"), "{text}");
        assert!(
            text.contains("slot 0: 0x00000001 = DAP 1 (Example coupler)"),
            "{text}"
        );
        assert!(text.contains("slot 2: 0x00000201 = EX-AI2"), "{text}");
    }
}
