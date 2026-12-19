//! Sending and receiving PROFINET frames (EtherType 0x8892): a raw socket on a Linux network
//! interface, or the simulated network for trying the driver anywhere.
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub trait Link: Send {
    fn send(&mut self, frame: &[u8]) -> Result<(), String>;
    /// The next PROFINET frame that comes before `until`, or none.
    fn receive(&mut self, until: Instant) -> Result<Option<Vec<u8>>, String>;
    /// The address frames are sent from.
    fn source(&self) -> [u8; 6] {
        // A locally administered unicast address.
        [0x02, 0x50, 0x52, 0x43, 0x00, 0x02]
    }
}

/// `simulated` for the built-in network, a Linux interface name otherwise.
pub fn open(interface: &str) -> Result<Box<dyn Link>, String> {
    if interface == "simulated" {
        return Ok(Box::new(crate::sim::Network::lab()));
    }
    raw::open(interface)
}

/// An in-memory Ethernet segment for the simulated devices: each end has its own address and
/// gets the frames sent to it or to a multicast address by the other ends.
#[derive(Clone, Default)]
pub struct Hub {
    ends: Arc<Mutex<Vec<HubPort>>>,
}

/// An end's address and the way to its frames.
type HubPort = ([u8; 6], Sender<Vec<u8>>);

pub struct HubEnd {
    hub: Hub,
    mac: [u8; 6],
    frames: Receiver<Vec<u8>>,
}

impl Hub {
    pub fn join(&self, mac: [u8; 6]) -> HubEnd {
        let (sender, frames) = mpsc::channel();
        let mut ends = self.ends.lock().unwrap_or_else(|e| e.into_inner());
        ends.retain(|(m, _)| *m != mac);
        ends.push((mac, sender));
        HubEnd {
            hub: self.clone(),
            mac,
            frames,
        }
    }
}

impl Link for HubEnd {
    fn send(&mut self, frame: &[u8]) -> Result<(), String> {
        let Some(to) = frame.get(..6) else {
            return Err("frame too short".into());
        };
        let ends = self.hub.ends.lock().unwrap_or_else(|e| e.into_inner());
        for (mac, sender) in ends.iter() {
            if *mac != self.mac && (to == mac || to[0] & 1 == 1) {
                let _ = sender.send(frame.to_vec());
            }
        }
        Ok(())
    }

    fn receive(&mut self, until: Instant) -> Result<Option<Vec<u8>>, String> {
        match self
            .frames
            .recv_timeout(until.saturating_duration_since(Instant::now()))
        {
            Ok(frame) => Ok(Some(frame)),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => Ok(None),
        }
    }

    fn source(&self) -> [u8; 6] {
        self.mac
    }
}

#[cfg(target_os = "linux")]
mod raw {
    use super::*;
    use crate::dcp::ETHERTYPE;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    pub struct RawSocket {
        fd: OwnedFd,
        /// Frames with a VLAN tag the kernel left in place: cyclic frames have one (priority 6),
        /// and a socket bound to 0x8892 does not see them.
        tagged: OwnedFd,
        index: libc::c_int,
        source: [u8; 6],
    }

    /// The interface's hardware address, read from sysfs.
    fn mac(interface: &str) -> Option<[u8; 6]> {
        let text = std::fs::read_to_string(format!("/sys/class/net/{interface}/address")).ok()?;
        crate::dcp::parse_mac(text.trim())
    }

    pub fn open(interface: &str) -> Result<Box<dyn Link>, String> {
        if interface.is_empty()
            || interface.len() >= libc::IFNAMSIZ
            || !interface
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        {
            return Err(format!("{interface:?} is not a network interface name"));
        }
        let name = std::ffi::CString::new(interface).map_err(|e| e.to_string())?;
        // SAFETY: plain libc calls with checked results; the descriptor is owned below.
        let index = unsafe { libc::if_nametoindex(name.as_ptr()) } as libc::c_int;
        if index == 0 {
            return Err(format!("no network interface {interface}"));
        }
        let fd = bound(interface, index, ETHERTYPE)?;
        let tagged = bound(interface, index, crate::rt::VLAN)?;
        // The DCP multicast address, so Identify requests from other controllers and Hello
        // frames are seen too (answers to our own requests are unicast).
        let mut membership: libc::packet_mreq = unsafe { std::mem::zeroed() };
        membership.mr_ifindex = index;
        membership.mr_type = libc::PACKET_MR_MULTICAST as u16;
        membership.mr_alen = 6;
        membership.mr_address[..6].copy_from_slice(&crate::dcp::MULTICAST);
        unsafe {
            libc::setsockopt(
                fd.as_raw_fd(),
                libc::SOL_PACKET,
                libc::PACKET_ADD_MEMBERSHIP,
                &membership as *const libc::packet_mreq as *const libc::c_void,
                std::mem::size_of::<libc::packet_mreq>() as libc::socklen_t,
            )
        };
        let source =
            mac(interface).ok_or_else(|| format!("{interface} has no hardware address"))?;
        Ok(Box::new(RawSocket {
            fd,
            tagged,
            index,
            source,
        }))
    }

    /// A raw socket on the interface for one EtherType.
    fn bound(interface: &str, index: libc::c_int, ethertype: u16) -> Result<OwnedFd, String> {
        // SAFETY: plain libc calls with checked results; the descriptor is owned below.
        let fd = unsafe {
            libc::socket(
                libc::AF_PACKET,
                libc::SOCK_RAW,
                ethertype.to_be() as libc::c_int,
            )
        };
        if fd < 0 {
            return Err(format!(
                "raw socket on {interface}: {} (the driver needs CAP_NET_RAW, run it as root)",
                std::io::Error::last_os_error()
            ));
        }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let mut address: libc::sockaddr_ll = unsafe { std::mem::zeroed() };
        address.sll_family = libc::AF_PACKET as u16;
        address.sll_protocol = ethertype.to_be();
        address.sll_ifindex = index;
        let bound = unsafe {
            libc::bind(
                fd.as_raw_fd(),
                &address as *const libc::sockaddr_ll as *const libc::sockaddr,
                std::mem::size_of::<libc::sockaddr_ll>() as libc::socklen_t,
            )
        };
        if bound < 0 {
            return Err(format!(
                "bind {interface}: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(fd)
    }

    impl Link for RawSocket {
        fn source(&self) -> [u8; 6] {
            self.source
        }

        fn send(&mut self, frame: &[u8]) -> Result<(), String> {
            let sent = unsafe {
                libc::send(
                    self.fd.as_raw_fd(),
                    frame.as_ptr() as *const libc::c_void,
                    frame.len(),
                    0,
                )
            };
            if sent < 0 {
                return Err(format!("send: {}", std::io::Error::last_os_error()));
            }
            Ok(())
        }

        fn receive(&mut self, until: Instant) -> Result<Option<Vec<u8>>, String> {
            let mut buffer = vec![0u8; 1600];
            loop {
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Ok(None);
                }
                let mut polls =
                    [self.fd.as_raw_fd(), self.tagged.as_raw_fd()].map(|fd| libc::pollfd {
                        fd,
                        events: libc::POLLIN,
                        revents: 0,
                    });
                let ready = unsafe {
                    libc::poll(
                        polls.as_mut_ptr(),
                        2,
                        left.as_millis().clamp(1, 1000) as libc::c_int,
                    )
                };
                if ready < 0 {
                    let error = std::io::Error::last_os_error();
                    if error.kind() == std::io::ErrorKind::Interrupted {
                        continue;
                    }
                    return Err(format!("poll: {error}"));
                }
                let Some(fd) = polls
                    .iter()
                    .find(|p| p.revents & libc::POLLIN != 0)
                    .map(|p| p.fd)
                else {
                    continue;
                };
                if ready == 0 {
                    continue;
                }
                let mut from: libc::sockaddr_ll = unsafe { std::mem::zeroed() };
                let mut size = std::mem::size_of::<libc::sockaddr_ll>() as libc::socklen_t;
                let got = unsafe {
                    libc::recvfrom(
                        fd,
                        buffer.as_mut_ptr() as *mut libc::c_void,
                        buffer.len(),
                        0,
                        &mut from as *mut libc::sockaddr_ll as *mut libc::sockaddr,
                        &mut size,
                    )
                };
                // Our own frames on their way out are seen too.
                if got <= 0
                    || from.sll_pkttype == libc::PACKET_OUTGOING
                    || from.sll_ifindex != self.index
                {
                    continue;
                }
                let frame = &buffer[..got as usize];
                // A tagged frame of another protocol is not ours.
                if fd == self.tagged.as_raw_fd()
                    && frame.get(16..18) != Some(&ETHERTYPE.to_be_bytes()[..])
                {
                    continue;
                }
                return Ok(Some(frame.to_vec()));
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod raw {
    use super::*;

    pub fn open(interface: &str) -> Result<Box<dyn Link>, String> {
        Err(format!(
            "PROFINET on {interface} needs Linux (a raw socket on the network interface); \
             use the interface \"simulated\" to try the driver here"
        ))
    }
}
