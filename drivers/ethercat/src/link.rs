//! Sending a frame round the EtherCAT line and getting it back: a raw socket on a Linux network
//! interface (the master needs its own interface; the frames are not IP), or a simulated line.

use std::time::Duration;

/// Sends one frame and returns it after it has passed the slaves.
pub trait Link {
    fn exchange(&mut self, frame: &[u8], timeout: Duration) -> Result<Vec<u8>, String>;
    /// The source address frames are sent from.
    fn source(&self) -> [u8; 6] {
        // A locally administered unicast address.
        [0x02, 0x50, 0x52, 0x43, 0x00, 0x01]
    }
}

/// Opens the interface for EtherCAT: `simulated` for the built-in line, a Linux interface name
/// otherwise.
pub fn open(interface: &str) -> Result<Box<dyn Link>, String> {
    if interface == "simulated" {
        return Ok(Box::new(crate::sim::Line::lab()));
    }
    raw::open(interface)
}

#[cfg(target_os = "linux")]
mod raw {
    use super::*;
    use crate::frame;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    pub struct RawSocket {
        fd: OwnedFd,
        index: libc::c_int,
        source: [u8; 6],
    }

    /// The interface's hardware address, read from sysfs.
    fn mac(interface: &str) -> Option<[u8; 6]> {
        let text = std::fs::read_to_string(format!("/sys/class/net/{interface}/address")).ok()?;
        let bytes: Vec<u8> = text
            .trim()
            .split(':')
            .filter_map(|b| u8::from_str_radix(b, 16).ok())
            .collect();
        bytes.try_into().ok()
    }

    pub fn open(interface: &str) -> Result<Box<dyn Link>, String> {
        if interface.is_empty()
            || interface.len() >= libc::IFNAMSIZ
            || !interface.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        {
            return Err(format!("{interface:?} is not a network interface name"));
        }
        let name = std::ffi::CString::new(interface).map_err(|e| e.to_string())?;
        // SAFETY: plain libc calls with checked results; the descriptor is owned below.
        let index = unsafe { libc::if_nametoindex(name.as_ptr()) } as libc::c_int;
        if index == 0 {
            return Err(format!("no network interface {interface}"));
        }
        let protocol = (frame::ETHERTYPE).to_be() as libc::c_int;
        let fd = unsafe { libc::socket(libc::AF_PACKET, libc::SOCK_RAW, protocol) };
        if fd < 0 {
            return Err(format!(
                "raw socket on {interface}: {} (the driver needs CAP_NET_RAW)",
                std::io::Error::last_os_error()
            ));
        }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let mut address: libc::sockaddr_ll = unsafe { std::mem::zeroed() };
        address.sll_family = libc::AF_PACKET as u16;
        address.sll_protocol = (frame::ETHERTYPE).to_be();
        address.sll_ifindex = index;
        let bound = unsafe {
            libc::bind(
                fd.as_raw_fd(),
                &address as *const libc::sockaddr_ll as *const libc::sockaddr,
                std::mem::size_of::<libc::sockaddr_ll>() as libc::socklen_t,
            )
        };
        if bound < 0 {
            return Err(format!("bind {interface}: {}", std::io::Error::last_os_error()));
        }
        Ok(Box::new(RawSocket {
            fd,
            index,
            source: mac(interface).unwrap_or([0x02, 0x50, 0x52, 0x43, 0x00, 0x01]),
        }))
    }

    impl Link for RawSocket {
        fn source(&self) -> [u8; 6] {
            self.source
        }

        fn exchange(&mut self, frame: &[u8], timeout: Duration) -> Result<Vec<u8>, String> {
            let index = frame.get(17).copied();
            let sent = unsafe {
                libc::send(self.fd.as_raw_fd(), frame.as_ptr() as *const libc::c_void, frame.len(), 0)
            };
            if sent < 0 {
                return Err(format!("send: {}", std::io::Error::last_os_error()));
            }
            let deadline = std::time::Instant::now() + timeout;
            let mut buffer = vec![0u8; 1600];
            loop {
                let left = deadline.saturating_duration_since(std::time::Instant::now());
                if left.is_zero() {
                    return Err("no EtherCAT answer (is the line connected to this interface?)".into());
                }
                let mut poll = libc::pollfd { fd: self.fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
                let ready = unsafe { libc::poll(&mut poll, 1, left.as_millis().max(1) as libc::c_int) };
                if ready <= 0 {
                    continue;
                }
                let mut from: libc::sockaddr_ll = unsafe { std::mem::zeroed() };
                let mut size = std::mem::size_of::<libc::sockaddr_ll>() as libc::socklen_t;
                let got = unsafe {
                    libc::recvfrom(
                        self.fd.as_raw_fd(),
                        buffer.as_mut_ptr() as *mut libc::c_void,
                        buffer.len(),
                        0,
                        &mut from as *mut libc::sockaddr_ll as *mut libc::sockaddr,
                        &mut size,
                    )
                };
                if got <= 0 {
                    continue;
                }
                // Our own frame on its way out is seen too; only the returning one counts,
                // with the same index in its first datagram.
                if from.sll_pkttype == libc::PACKET_OUTGOING || from.sll_ifindex != self.index {
                    continue;
                }
                let received = &buffer[..got as usize];
                if received.get(17).copied() == index && frame::decode(received).is_some() {
                    return Ok(received.to_vec());
                }
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod raw {
    use super::*;

    pub fn open(interface: &str) -> Result<Box<dyn Link>, String> {
        Err(format!(
            "EtherCAT on {interface} needs Linux (a raw socket on its own network interface); \
             use the interface \"simulated\" to try the driver here"
        ))
    }
}
