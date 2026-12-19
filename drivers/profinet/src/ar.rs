//! An application relation (AR) with one device over UDP: the calls of a start-up and the
//! release (docs/PROFINET.md, P4). The cyclic frames that follow are P5.
use crate::cm::{self, Connected, Plan};
use crate::rpc::{self, Packet, Uuid};
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

/// How long one call waits for its answer before it is sent again, and how often.
pub const RESEND: Duration = Duration::from_millis(1000);
pub const TRIES: u32 = 4;
/// How long the controller waits for the device's ApplicationReady after PrmEnd.
pub const APPLICATION_READY_WAIT: Duration = Duration::from_secs(20);

/// The RPC side of the controller: one UDP socket for its calls to devices and the devices'
/// calls back (ApplicationReady), so it is bound to port 34964 on the PLC.
pub struct Rpc {
    socket: UdpSocket,
    activity: Uuid,
    sequence: u32,
    /// Calls from devices that came while this side waited for an answer.
    pending: Vec<(Packet, bool, SocketAddr)>,
}

impl Rpc {
    pub fn new(socket: UdpSocket) -> Rpc {
        Rpc {
            socket,
            activity: Uuid::new(),
            sequence: 0,
            pending: Vec::new(),
        }
    }

    /// Binds the PNIO port on every interface.
    pub fn bind() -> Result<Rpc, String> {
        UdpSocket::bind(("0.0.0.0", rpc::PORT))
            .map(Rpc::new)
            .map_err(|e| format!("UDP port {} for PROFINET RPC: {e}", rpc::PORT))
    }

    fn send(&self, packet: &Packet, to: SocketAddr) -> Result<(), String> {
        // One datagram, or fragments of at most MAX_BODY that need no acknowledgement.
        if packet.body.len() <= rpc::MAX_BODY {
            return self
                .socket
                .send_to(&packet.encode(), to)
                .map(drop)
                .map_err(|e| format!("send to {to}: {e}"));
        }
        let parts: Vec<&[u8]> = packet.body.chunks(rpc::MAX_BODY).collect();
        for (n, part) in parts.iter().enumerate() {
            let mut fragment = packet.clone();
            fragment.body = part.to_vec();
            fragment.fragment = n as u16;
            fragment.flags1 |= rpc::FRAGMENT | rpc::NO_FACK;
            if n + 1 == parts.len() {
                fragment.flags1 |= rpc::LAST_FRAGMENT;
            }
            self.socket
                .send_to(&fragment.encode(), to)
                .map_err(|e| format!("send to {to}: {e}"))?;
        }
        Ok(())
    }

    /// The next packet before `until`, with whether its integers are little-endian.
    fn receive(&self, until: Instant) -> Result<Option<(Packet, bool, SocketAddr)>, String> {
        let mut buffer = [0u8; 2048];
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            self.socket
                .set_read_timeout(Some(left.max(Duration::from_millis(1))))
                .map_err(|e| e.to_string())?;
            match self.socket.recv_from(&mut buffer) {
                Ok((n, from)) => {
                    if let Ok(packet) = Packet::decode(&buffer[..n]) {
                        return Ok(Some((packet, rpc::little_endian(&buffer[..n]), from)));
                    }
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    return Ok(None)
                }
                // Windows reports an ICMP port unreachable from an earlier send here.
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => continue,
                Err(e) => return Err(e.to_string()),
            }
        }
    }

    /// Calls `opnum` on a device and returns the answer's PNIO status and blocks.
    pub fn call(
        &mut self,
        to: SocketAddr,
        object: Uuid,
        opnum: u16,
        blocks: &[u8],
    ) -> Result<([u8; 4], Vec<u8>), String> {
        self.sequence = self.sequence.wrapping_add(1);
        let request = Packet::request(
            object,
            Uuid::DEVICE_INTERFACE,
            self.activity,
            self.sequence,
            opnum,
            rpc::request_body(blocks),
        );
        let mut fragments: Vec<(u16, Vec<u8>)> = Vec::new();
        for _ in 0..TRIES {
            self.send(&request, to)?;
            let until = Instant::now() + RESEND;
            while let Some((packet, little, from)) = self.receive(until)? {
                if packet.ptype == rpc::REQUEST {
                    self.pending.push((packet, little, from));
                    continue;
                }
                if packet.activity != self.activity || packet.sequence != self.sequence {
                    continue;
                }
                match packet.ptype {
                    rpc::RESPONSE => {
                        let last = packet.flags1 & rpc::FRAGMENT == 0
                            || packet.flags1 & rpc::LAST_FRAGMENT != 0;
                        if !fragments.iter().any(|(n, _)| *n == packet.fragment) {
                            fragments.push((packet.fragment, packet.body));
                        }
                        if !last
                            || fragments.len()
                                != usize::from(fragments.iter().map(|f| f.0).max().unwrap_or(0)) + 1
                        {
                            continue;
                        }
                        fragments.sort_by_key(|f| f.0);
                        let body: Vec<u8> = fragments.into_iter().flat_map(|f| f.1).collect();
                        let (status, blocks) = rpc::response_blocks(&body, little)?;
                        return Ok((status, blocks.to_vec()));
                    }
                    rpc::FAULT | rpc::REJECT => {
                        let code = packet
                            .body
                            .get(..4)
                            .map_or(0, |b| u32::from_le_bytes(b.try_into().expect("4")));
                        return Err(format!(
                            "{from} refused the call (RPC status 0x{code:08x})."
                        ));
                    }
                    // Working, or the device asks whether we are still there: keep waiting.
                    _ => {}
                }
            }
        }
        Err(format!("{to} did not answer."))
    }

    /// Answers calls from devices with `answer` until it returns `Some`, or until `until`.
    fn serve<T>(
        &mut self,
        until: Instant,
        mut answer: impl FnMut(&Packet, bool) -> Option<(Vec<u8>, T)>,
    ) -> Result<Option<T>, String> {
        let mut queued = std::mem::take(&mut self.pending).into_iter();
        loop {
            let (packet, little, from) = match queued.next() {
                Some(queued) => queued,
                None => match self.receive(until)? {
                    Some(received) => received,
                    None => return Ok(None),
                },
            };
            if packet.ptype != rpc::REQUEST || packet.interface != Uuid::CONTROLLER_INTERFACE {
                continue;
            }
            if let Some((body, value)) = answer(&packet, little) {
                self.send(&packet.response(body), from)?;
                return Ok(Some(value));
            }
        }
    }
}

/// An established AR.
pub struct Ar {
    pub plan: Plan,
    pub device: SocketAddr,
    pub connected: Connected,
}

/// One step of the start-up, for the log.
pub type Log<'a> = &'a mut dyn FnMut(String);

fn checked(status: [u8; 4], what: &str) -> Result<(), String> {
    if status == [0; 4] {
        Ok(())
    } else {
        Err(format!("{what}: {}", rpc::status_text(status)))
    }
}

impl Ar {
    /// Connect, write the parameters, PrmEnd and wait for ApplicationReady. `on_connect` is
    /// called right after Connect, where the cyclic frames must start.
    pub fn establish(
        rpc: &mut Rpc,
        plan: &Plan,
        device: SocketAddr,
        log: Log,
        on_connect: &mut dyn FnMut(&Connected) -> Result<(), String>,
    ) -> Result<Ar, String> {
        let ar = Uuid::new();
        let session = 1;
        let object = plan.object();
        let (status, blocks) = rpc.call(
            device,
            object,
            rpc::CONNECT,
            &plan.connect_blocks(ar, session)?,
        )?;
        checked(status, "Connect")?;
        let connected = cm::connected(&blocks)?;
        on_connect(&connected)?;
        log(format!(
            "Connected: AR {ar}, input frame 0x{:04x}, output frame 0x{:04x}, cycle {} ms.",
            connected.input_frame_id,
            connected.output_frame_id,
            f64::from(plan.cycle_us()) / 1000.0
        ));
        for line in connected.differences.iter().flat_map(|d| d.text()) {
            log(format!("Not as expected: {line}"));
        }
        for (sequence, (api, slot, subslot, index, data)) in plan.records().into_iter().enumerate()
        {
            let mut blocks = cm::record_header(
                cm::WRITE_REQ_HEADER,
                sequence as u16,
                ar,
                api,
                slot,
                subslot,
                index,
                data.len() as u32,
                None,
            );
            blocks.extend_from_slice(data);
            let (status, answer) = rpc.call(device, object, rpc::WRITE, &blocks)?;
            let what = format!("Write record {index} to slot {slot} subslot 0x{subslot:04x}");
            checked(status, &what)?;
            checked(cm::written(&answer)?, &what)?;
        }
        log(format!(
            "{} parameter records written.",
            plan.records().len()
        ));
        let (status, answer) = rpc.call(
            device,
            object,
            rpc::CONTROL,
            &cm::control(cm::CONTROL_PRM_END_REQ, ar, session, cm::PRM_END),
        )?;
        checked(status, "PrmEnd")?;
        let (_, _, _, command) = cm::control_fields(&answer)?;
        if command != cm::DONE {
            return Err(format!(
                "PrmEnd: the device answered command 0x{command:04x}."
            ));
        }
        log("PrmEnd done; waiting for ApplicationReady.".into());
        let ready = rpc.serve(Instant::now() + APPLICATION_READY_WAIT, |packet, little| {
            if packet.opnum != rpc::CONTROL {
                return None;
            }
            let blocks = rpc::request_blocks(&packet.body, little).ok()?;
            let (kind, from_ar, key, command) = cm::control_fields(blocks).ok()?;
            (kind == cm::CONTROL_APP_READY_REQ && from_ar == ar && command == cm::APPLICATION_READY)
                .then(|| {
                    let answer = cm::control(0x8112, ar, key, cm::DONE);
                    (rpc::response_body([0; 4], &answer), ())
                })
        })?;
        if ready.is_none() {
            return Err("The device did not send ApplicationReady.".into());
        }
        log("ApplicationReady: the AR is up.".into());
        Ok(Ar {
            plan: plan.clone(),
            device,
            connected,
        })
    }

    /// Reads a record of a submodule in this AR.
    pub fn read(
        &self,
        rpc: &mut Rpc,
        api: u32,
        slot: u16,
        subslot: u16,
        index: u16,
    ) -> Result<Vec<u8>, String> {
        let blocks = cm::record_header(
            cm::READ_REQ_HEADER,
            0,
            self.connected.ar,
            api,
            slot,
            subslot,
            index,
            4096,
            None,
        );
        let (status, answer) = rpc.call(self.device, self.plan.object(), rpc::READ, &blocks)?;
        checked(status, &format!("Read record 0x{index:04x}"))?;
        Ok(cm::read_data(&answer)?.to_vec())
    }

    /// The diagnosis of the whole AR (channel coding); empty when the device has none.
    pub fn diagnosis(&self, rpc: &mut Rpc) -> Result<Vec<crate::alarm::Diagnosis>, String> {
        let data = self.read(rpc, 0, 0, 1, crate::alarm::INDEX_AR_DIAGNOSIS)?;
        crate::alarm::diagnosis(&data)
    }

    /// Ends the AR.
    pub fn release(&self, rpc: &mut Rpc) -> Result<(), String> {
        let blocks = cm::control(
            cm::RELEASE_REQ,
            self.connected.ar,
            self.connected.session,
            cm::RELEASE,
        );
        let (status, _) = rpc.call(self.device, self.plan.object(), rpc::RELEASE, &blocks)?;
        checked(status, "Release")
    }
}

/// Reads a record without an AR (I&M0, RealIdentificationData).
pub fn read_implicit(
    rpc: &mut Rpc,
    device: SocketAddr,
    object: Uuid,
    slot: u16,
    subslot: u16,
    index: u16,
) -> Result<Vec<u8>, String> {
    let blocks = cm::record_header(
        cm::READ_REQ_HEADER,
        0,
        Uuid::NIL,
        0,
        slot,
        subslot,
        index,
        4096,
        Some(Uuid::NIL),
    );
    let (status, answer) = rpc.call(device, object, rpc::READ_IMPLICIT, &blocks)?;
    checked(status, &format!("Read record 0x{index:04x}"))?;
    Ok(cm::read_data(&answer)?.to_vec())
}
