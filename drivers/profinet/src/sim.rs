//! A simulated PROFINET network for tests and for trying the driver without hardware: devices
//! that answer DCP as real ones do (Identify, Get, Set of name and IP address, Signal).
use crate::dcp::{self, Block, Identity, Packet};
use crate::link::Link;
use std::collections::VecDeque;
use std::net::Ipv4Addr;
use std::time::Instant;

pub struct Device {
    pub identity: Identity,
    /// How often it was asked to flash its LEDs.
    pub signals: u32,
    /// A controller is connected: Sets are refused, as on a running device.
    pub in_operation: bool,
}

pub struct Network {
    pub devices: Vec<Device>,
    answers: VecDeque<Vec<u8>>,
}

impl Network {
    /// A WAGO 750-375 coupler as it comes from the factory (no name, no address) and a named
    /// device with an address. The device IDs are made up for the simulation; the real ones
    /// come from the vendors' GSDML files.
    pub fn lab() -> Self {
        let coupler = Identity {
            mac: [0x00, 0x30, 0xde, 0x00, 0x03, 0x75],
            vendor_text: "WAGO 750-375 (simulated)".into(),
            vendor_id: Some(0x011d),
            device_id: Some(0x0375),
            role: Some(1),
            ip: Some(Ipv4Addr::UNSPECIFIED),
            mask: Some(Ipv4Addr::UNSPECIFIED),
            gateway: Some(Ipv4Addr::UNSPECIFIED),
            ip_info: Some(0),
            ..Default::default()
        };
        let named = Identity {
            mac: [0x02, 0x00, 0x00, 0x00, 0x00, 0x42],
            name: "sim-io".into(),
            vendor_text: "Procerion simulated device".into(),
            vendor_id: Some(0xfffe),
            device_id: Some(0x0001),
            role: Some(1),
            ip: Some(Ipv4Addr::new(192, 168, 0, 42)),
            mask: Some(Ipv4Addr::new(255, 255, 255, 0)),
            gateway: Some(Ipv4Addr::UNSPECIFIED),
            ip_info: Some(1),
            ..Default::default()
        };
        Network {
            devices: [coupler, named]
                .into_iter()
                .map(|identity| Device {
                    identity,
                    signals: 0,
                    in_operation: false,
                })
                .collect(),
            answers: VecDeque::new(),
        }
    }

    fn answer(&mut self, frame: &[u8]) {
        let Some((from, request)) = dcp::decode(frame) else {
            return;
        };
        if request.service_type != dcp::TYPE_REQUEST {
            return;
        }
        let destination: [u8; 6] = frame[..6].try_into().unwrap_or_default();
        for device in &mut self.devices {
            let mac = device.identity.mac;
            let reply = match (request.frame_id, request.service_id) {
                (dcp::FRAME_IDENTIFY_REQUEST, dcp::SERVICE_IDENTIFY)
                    if destination == dcp::MULTICAST =>
                {
                    let wanted = match request.blocks.first() {
                        Some(Block {
                            option: dcp::OPTION_ALL,
                            ..
                        }) => true,
                        Some(Block {
                            option: dcp::OPTION_DEVICE,
                            suboption: dcp::DEVICE_NAME,
                            data,
                        }) => {
                            !device.identity.name.is_empty()
                                && data == device.identity.name.as_bytes()
                        }
                        _ => false,
                    };
                    wanted.then(|| {
                        reply(
                            &request,
                            dcp::FRAME_IDENTIFY_RESPONSE,
                            device.identity.blocks(),
                        )
                    })
                }
                (dcp::FRAME_GET_SET, dcp::SERVICE_GET) if destination == mac => {
                    let all = device.identity.blocks();
                    let blocks = request
                        .get
                        .iter()
                        .filter_map(|(o, s)| {
                            all.iter()
                                .find(|b| b.option == *o && b.suboption == *s)
                                .cloned()
                        })
                        .collect();
                    Some(reply(&request, dcp::FRAME_GET_SET, blocks))
                }
                (dcp::FRAME_GET_SET, dcp::SERVICE_SET) if destination == mac => {
                    let blocks = request
                        .blocks
                        .iter()
                        .map(|block| device.set(block))
                        .collect();
                    Some(reply(&request, dcp::FRAME_GET_SET, blocks))
                }
                _ => None,
            };
            if let Some(reply) = reply {
                self.answers.push_back(reply.encode(from, mac));
            }
        }
    }
}

fn reply(request: &Packet, frame_id: u16, blocks: Vec<Block>) -> Packet {
    Packet {
        frame_id,
        service_id: request.service_id,
        service_type: dcp::TYPE_SUCCESS,
        xid: request.xid,
        delay: 0,
        blocks,
        get: vec![],
    }
}

impl Device {
    fn set(&mut self, block: &Block) -> Block {
        let value = dcp::set_value(block);
        let code = if self.in_operation {
            6
        } else {
            match (block.option, block.suboption) {
                (dcp::OPTION_DEVICE, dcp::DEVICE_NAME) => {
                    let name = String::from_utf8_lossy(value).into_owned();
                    if dcp::check_name(&name).is_ok() || name.is_empty() {
                        self.identity.name = name;
                        0
                    } else {
                        5
                    }
                }
                (dcp::OPTION_IP, dcp::IP_PARAMETER) if value.len() >= 12 => {
                    let at = |i: usize| {
                        Ipv4Addr::new(value[i], value[i + 1], value[i + 2], value[i + 3])
                    };
                    self.identity.ip = Some(at(0));
                    self.identity.mask = Some(at(4));
                    self.identity.gateway = Some(at(8));
                    self.identity.ip_info = Some(1);
                    0
                }
                (dcp::OPTION_CONTROL, dcp::CONTROL_SIGNAL) => {
                    self.signals += 1;
                    0
                }
                (dcp::OPTION_DEVICE | dcp::OPTION_IP | dcp::OPTION_CONTROL, _) => 2,
                _ => 1,
            }
        };
        dcp::response_block(block.option, block.suboption, code)
    }
}

impl Link for Network {
    fn send(&mut self, frame: &[u8]) -> Result<(), String> {
        self.answer(frame);
        Ok(())
    }

    fn receive(&mut self, _until: Instant) -> Result<Option<Vec<u8>>, String> {
        Ok(self.answers.pop_front())
    }
}
