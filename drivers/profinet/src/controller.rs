//! What the driver does with DCP over a [`Link`]: find the devices, give one a name of station
//! or an IP address, make one flash its LEDs.
use crate::dcp::{self, Identity};
use crate::link::Link;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// How long an Identify waits for answers unless told otherwise.
pub const IDENTIFY_WAIT: Duration = Duration::from_millis(1500);
/// The spread the devices answer an Identify within (× 10 ms), well inside the wait.
const IDENTIFY_DELAY: u16 = 0x0040;
/// How long a Get or Set waits for its answer, and how often it is tried.
const ANSWER_WAIT: Duration = Duration::from_millis(1000);
const TRIES: u32 = 3;
/// The most devices one Identify collects.
const MAX_DEVICES: usize = 512;

fn next_xid() -> u32 {
    static XID: AtomicU32 = AtomicU32::new(0);
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(1);
    let _ = XID.compare_exchange(0, seed | 1, Ordering::Relaxed, Ordering::Relaxed);
    XID.fetch_add(1, Ordering::Relaxed)
}

/// The devices that answer an Identify within `wait`, sorted by name and MAC address; with
/// `name`, only the device with that name of station.
pub fn identify(
    link: &mut dyn Link,
    name: Option<&str>,
    wait: Duration,
) -> Result<Vec<Identity>, String> {
    let xid = next_xid();
    let request = match name {
        Some(name) => dcp::identify_name(xid, IDENTIFY_DELAY, name),
        None => dcp::identify_all(xid, IDENTIFY_DELAY),
    };
    link.send(&request.encode(dcp::MULTICAST, link.source()))?;
    let until = Instant::now() + wait;
    let mut found: Vec<Identity> = Vec::new();
    while let Some(frame) = link.receive(until)? {
        let Some((mac, packet)) = dcp::decode(&frame) else {
            continue;
        };
        if packet.frame_id != dcp::FRAME_IDENTIFY_RESPONSE
            || packet.xid != xid
            || packet.service_type != dcp::TYPE_SUCCESS
        {
            continue;
        }
        if found.iter().any(|d| d.mac == mac) || found.len() >= MAX_DEVICES {
            continue;
        }
        found.push(Identity::from_blocks(mac, &packet.blocks));
    }
    found.sort_by(|a, b| {
        (a.name.is_empty(), &a.name, a.mac).cmp(&(b.name.is_empty(), &b.name, b.mac))
    });
    Ok(found)
}

/// The device a command is for: a MAC address, or the name of station it has now.
pub fn find(link: &mut dyn Link, target: &str, wait: Duration) -> Result<Identity, String> {
    if let Some(mac) = dcp::parse_mac(target) {
        return identify(link, None, wait)?
            .into_iter()
            .find(|d| d.mac == mac)
            .ok_or_else(|| format!("no PROFINET device {target} answers"));
    }
    dcp::check_name(target)?;
    let mut found = identify(link, Some(target), wait)?;
    match found.len() {
        0 => Err(format!("no PROFINET device is named {target}")),
        1 => Ok(found.remove(0)),
        n => Err(format!(
            "{n} devices are named {target}; give the MAC address instead"
        )),
    }
}

/// Sends a request to one device and waits for the answer with the same Xid.
fn ask(
    link: &mut dyn Link,
    mac: [u8; 6],
    make: impl Fn(u32) -> dcp::Packet,
) -> Result<dcp::Packet, String> {
    for _ in 0..TRIES {
        let xid = next_xid();
        link.send(&make(xid).encode(mac, link.source()))?;
        let until = Instant::now() + ANSWER_WAIT;
        while let Some(frame) = link.receive(until)? {
            if let Some((from, packet)) = dcp::decode(&frame) {
                if from == mac
                    && packet.frame_id == dcp::FRAME_GET_SET
                    && packet.xid == xid
                    && packet.service_type != dcp::TYPE_REQUEST
                {
                    return Ok(packet);
                }
            }
        }
    }
    Err(format!("{} did not answer", dcp::mac_text(&mac)))
}

/// Reads the device's name, identity and IP setting.
pub fn read(link: &mut dyn Link, mac: [u8; 6]) -> Result<Identity, String> {
    let options = [
        (dcp::OPTION_DEVICE, dcp::DEVICE_VENDOR),
        (dcp::OPTION_DEVICE, dcp::DEVICE_NAME),
        (dcp::OPTION_DEVICE, dcp::DEVICE_ID),
        (dcp::OPTION_DEVICE, dcp::DEVICE_ROLE),
        (dcp::OPTION_IP, dcp::IP_PARAMETER),
    ];
    let packet = ask(link, mac, |xid| dcp::get(xid, &options))?;
    Ok(Identity::from_blocks(mac, &packet.blocks))
}

/// Gives the device a name of station (empty: takes its name away).
pub fn set_name(
    link: &mut dyn Link,
    mac: [u8; 6],
    name: &str,
    permanent: bool,
) -> Result<(), String> {
    if !name.is_empty() {
        dcp::check_name(name)?;
    }
    let qualifier = if permanent {
        dcp::PERMANENT
    } else {
        dcp::TEMPORARY
    };
    dcp::set_result(&ask(link, mac, |xid| dcp::set_name(xid, name, qualifier))?)
}

/// Gives the device an IP address (0.0.0.0 for the gateway when there is none).
pub fn set_ip(
    link: &mut dyn Link,
    mac: [u8; 6],
    ip: Ipv4Addr,
    mask: Ipv4Addr,
    gateway: Ipv4Addr,
    permanent: bool,
) -> Result<(), String> {
    dcp::check_ip(ip, mask, gateway)?;
    let qualifier = if permanent {
        dcp::PERMANENT
    } else {
        dcp::TEMPORARY
    };
    dcp::set_result(&ask(link, mac, |xid| {
        dcp::set_ip(xid, ip, mask, gateway, qualifier)
    })?)
}

/// Makes the device flash its LEDs.
pub fn signal(link: &mut dyn Link, mac: [u8; 6]) -> Result<(), String> {
    dcp::set_result(&ask(link, mac, dcp::signal)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Network;

    const WAIT: Duration = Duration::from_millis(10);

    #[test]
    fn a_new_coupler_is_found_named_and_given_an_address() {
        let mut network = Network::lab();
        let found = identify(&mut network, None, WAIT).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "sim-io", "named devices first");
        let coupler = found[1].clone();
        assert_eq!(
            (coupler.name.as_str(), coupler.vendor_id),
            ("", Some(0x011d))
        );
        assert_eq!(coupler.ip, Some(Ipv4Addr::UNSPECIFIED));
        set_name(&mut network, coupler.mac, "ahu-1", true).unwrap();
        let ip = Ipv4Addr::new(192, 168, 41, 60);
        set_ip(
            &mut network,
            coupler.mac,
            ip,
            Ipv4Addr::new(255, 255, 255, 0),
            Ipv4Addr::UNSPECIFIED,
            true,
        )
        .unwrap();
        let again = find(&mut network, "ahu-1", WAIT).unwrap();
        assert_eq!((again.mac, again.ip), (coupler.mac, Some(ip)));
        assert_eq!(read(&mut network, coupler.mac).unwrap().name, "ahu-1");
        signal(&mut network, coupler.mac).unwrap();
        assert_eq!(network.devices[0].signals, 1);
        // By MAC address too.
        assert_eq!(
            find(&mut network, &coupler.mac_text(), WAIT).unwrap().name,
            "ahu-1"
        );
    }

    #[test]
    fn wrong_names_and_refusals_are_reported() {
        let mut network = Network::lab();
        let mac = network.devices[0].identity.mac;
        assert!(set_name(&mut network, mac, "AHU 1", true)
            .unwrap_err()
            .contains("small letters"));
        assert!(find(&mut network, "nobody", WAIT)
            .unwrap_err()
            .contains("no PROFINET device"));
        network.devices[0].in_operation = true;
        assert!(set_name(&mut network, mac, "ahu-1", true)
            .unwrap_err()
            .contains("in operation"));
        assert!(signal(&mut network, [2, 0, 0, 0, 0, 9])
            .unwrap_err()
            .contains("did not answer"));
    }
}
