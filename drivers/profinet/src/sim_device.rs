//! A simulated PROFINET IO device on UDP for tests and for trying `connect` anywhere: it
//! answers Connect (with a module difference when the controller expects other modules than
//! it has), Write, PrmEnd (and then calls the controller's ApplicationReady), Release and the
//! implicit reads of I&M0 and RealIdentificationData. Given a link it also runs the cyclic
//! data: from Connect on it sends its input frames, which give back the outputs it last got
//! (all output bytes in slot order, into the input bytes in slot order), and drops the AR when
//! the controller's output frames stay away for the watchdog time.
use crate::alarm::{self, Pdu, Transport};
use crate::cm::{self, ModuleDiff, Reader, SubmoduleDiff};
use crate::link::Link;
use crate::rpc::{self, Packet, Uuid};
use crate::rt::{self, GOOD};
use std::collections::VecDeque;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The frame ID the device gives its input CR.
pub const INPUT_FRAME_ID: u16 = 0xc010;
/// The simulated device's watchdog is never shorter than this: test machines' timers are coarse.
const SLACK: Duration = Duration::from_millis(100);

/// The device's end of the alarm CR.
pub const ALARM_REFERENCE: u16 = 0x10;

/// The device's MAC address without a link.
pub const MAC: [u8; 6] = [0x02, 0x30, 0xde, 0, 3, 0x75];

/// What the device has: (slot, module ident, [(subslot, submodule ident)]).
pub type Modules = Vec<(u16, u32, Vec<(u16, u32)>)>;

/// What happened, for tests to look at.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub ar: Option<Uuid>,
    /// (slot, subslot, index, data) of every record written.
    pub writes: Vec<(u16, u16, u16, Vec<u8>)>,
    pub prm_end: bool,
    pub ready: bool,
    pub released: bool,
    /// The AR ended because the controller's output frames stayed away.
    pub dropped: bool,
    /// Output frames received, and the output bytes of the last one.
    pub frames: u64,
    pub outputs: Vec<u8>,
    /// Alarm notification blocks to send (a test puts them here), the controller's alarm
    /// acknowledgement blocks, and how many of the device's alarms the controller acknowledged.
    pub alarms: VecDeque<Vec<u8>>,
    pub alarm_acks: Vec<Vec<u8>>,
    pub acknowledged: u32,
    /// The record data of the AR's diagnosis (index 0xE00A).
    pub diagnosis: Vec<u8>,
}

/// The cyclic data of the AR, from its Connect request.
#[derive(Clone, Debug)]
struct Cyclic {
    ar: Uuid,
    controller: [u8; 6],
    input_id: u16,
    output_id: u16,
    input_length: usize,
    output_length: usize,
    /// (offset, length) of the data objects, and the consumer status offsets.
    inputs: Vec<(usize, usize)>,
    input_iocs: Vec<usize>,
    outputs: Vec<(usize, usize)>,
    period: Duration,
    step: u16,
    watchdog: Duration,
    /// The controller's end of the alarm CR.
    alarm_remote: u16,
}

impl Cyclic {
    fn from_connect(ar: Uuid, controller: [u8; 6], list: &[cm::RawBlock]) -> Option<Cyclic> {
        let crs = cm::iocr_requests(list).ok()?;
        let lengths = cm::expected_lengths(list).ok()?;
        let length_of = |slot: u16, subslot: u16, output: bool| {
            lengths
                .iter()
                .find(|l| l.0 == (slot, subslot))
                .map_or(0, |l| usize::from(if output { l.1 .1 } else { l.1 .0 }))
        };
        let input = crs.iter().find(|c| c.kind == cm::INPUT_CR)?;
        let output = crs.iter().find(|c| c.kind == cm::OUTPUT_CR)?;
        let objects = |c: &cm::IocrRequest, out: bool| {
            let mut list: Vec<(usize, usize)> = c
                .data
                .iter()
                .map(|d| (usize::from(d.3), length_of(d.1, d.2, out)))
                .collect();
            list.sort_unstable();
            list
        };
        let cycle_us = u64::from(input.send_clock) * u64::from(input.reduction_ratio) * 3125 / 100;
        let period = Duration::from_micros(cycle_us.max(250));
        Some(Cyclic {
            ar,
            controller,
            input_id: INPUT_FRAME_ID,
            output_id: output.frame_id,
            input_length: usize::from(input.length),
            output_length: usize::from(output.length),
            inputs: objects(input, false),
            input_iocs: input.iocs.iter().map(|i| usize::from(i.3)).collect(),
            outputs: objects(output, true),
            period,
            step: input.send_clock.wrapping_mul(input.reduction_ratio),
            alarm_remote: list
                .iter()
                .find(|b| b.0 == cm::ALARM_CR_BLOCK_REQ)
                .and_then(|b| b.2.get(12..14))
                .map_or(1, |r| u16::from_be_bytes([r[0], r[1]])),
            watchdog: (period * u32::from(output.watchdog.max(3))).max(SLACK),
        })
    }
}

pub struct Device {
    pub address: SocketAddr,
    #[allow(dead_code)]
    pub mac: [u8; 6],
    #[cfg_attr(not(test), allow(dead_code))]
    pub state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Drop for Device {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// Starts a device on a free port of 127.0.0.1, without cyclic data.
#[cfg_attr(not(test), allow(dead_code))]
pub fn start(vendor_id: u16, device_id: u16, modules: Modules) -> Result<Device, String> {
    start_on(vendor_id, device_id, modules, None)
}

/// Starts a device on a free port of 127.0.0.1, with its cyclic data on `link` when given.
pub fn start_on(
    vendor_id: u16,
    device_id: u16,
    modules: Modules,
    link: Option<Box<dyn Link>>,
) -> Result<Device, String> {
    let socket = UdpSocket::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    socket
        .set_read_timeout(Some(Duration::from_millis(50)))
        .map_err(|e| e.to_string())?;
    let address = socket.local_addr().map_err(|e| e.to_string())?;
    let state = Arc::new(Mutex::new(State::default()));
    let stop = Arc::new(AtomicBool::new(false));
    let cyclic = Arc::new(Mutex::new(None));
    let mac = link.as_ref().map_or(MAC, |l| l.source());
    let mut threads = Vec::new();
    if let Some(link) = link {
        let (state, stop, cyclic) = (state.clone(), stop.clone(), cyclic.clone());
        threads.push(std::thread::spawn(move || {
            exchange(link, &state, &stop, &cyclic)
        }));
    }
    {
        let (state, stop) = (state.clone(), stop.clone());
        let device = Identity {
            vendor_id,
            device_id,
            mac,
            modules,
        };
        threads.push(std::thread::spawn(move || {
            run(socket, device, state, stop, cyclic)
        }));
    }
    Ok(Device {
        address,
        mac,
        state,
        stop,
        threads,
    })
}

struct Identity {
    vendor_id: u16,
    device_id: u16,
    mac: [u8; 6],
    modules: Modules,
}

/// The device's cyclic data while an AR has it.
fn exchange(
    mut link: Box<dyn Link>,
    state: &Mutex<State>,
    stop: &AtomicBool,
    cyclic: &Mutex<Option<Cyclic>>,
) {
    let source = link.source();
    let mut ar = None;
    let mut next = Instant::now();
    let mut last: Option<Instant> = None;
    let mut counter = 0u16;
    let mut outputs: Vec<u8> = Vec::new();
    let mut transport = Transport::new(ALARM_REFERENCE, 1);
    let mut pending: Option<(Pdu, Instant)> = None;
    while !stop.load(Ordering::Relaxed) {
        let Some(c) = cyclic.lock().expect("cyclic").clone() else {
            let _ = link.receive(Instant::now() + Duration::from_millis(10));
            ar = None;
            continue;
        };
        if ar != Some(c.ar) {
            (ar, next, last, outputs) = (Some(c.ar), Instant::now(), None, Vec::new());
            transport = Transport::new(ALARM_REFERENCE, c.alarm_remote);
            pending = None;
        }
        // One alarm at a time, sent again until the controller acknowledges it.
        match &mut pending {
            Some((pdu, sent)) if sent.elapsed() > Duration::from_millis(100) => {
                *sent = Instant::now();
                let _ = link.send(&pdu.frame(c.controller, source));
            }
            Some(_) => {}
            None => {
                let next_alarm = state.lock().expect("state").alarms.pop_front();
                if let Some(data) = next_alarm {
                    let high =
                        data.get(..2) == Some(&alarm::ALARM_NOTIFICATION_HIGH.to_be_bytes()[..]);
                    let pdu = transport.data(if high { alarm::HIGH } else { alarm::LOW }, data);
                    let _ = link.send(&pdu.frame(c.controller, source));
                    pending = Some((pdu, Instant::now()));
                }
            }
        }
        let now = Instant::now();
        if now >= next {
            let mut data = vec![0u8; c.input_length];
            let mut from = 0;
            for (offset, length) in &c.inputs {
                for i in 0..*length {
                    data[offset + i] = outputs.get(from + i).copied().unwrap_or(0);
                }
                data[offset + length] = GOOD;
                from += length;
            }
            for at in &c.input_iocs {
                data[*at] = GOOD;
            }
            counter = counter.wrapping_add(c.step);
            let _ = link.send(&rt::encode(
                c.controller,
                source,
                c.input_id,
                &data,
                counter,
                rt::RUNNING,
            ));
            next += c.period;
            if next < now {
                next = now + c.period;
            }
        }
        while let Ok(Some(frame)) = link.receive(next) {
            if let Some(pdu) = Pdu::decode(&frame) {
                if frame.get(6..12) != Some(&c.controller[..]) || pdu.destination != ALARM_REFERENCE
                {
                    continue;
                }
                match pdu.kind {
                    alarm::ACK => {
                        if pending
                            .as_ref()
                            .is_some_and(|(p, _)| p.frame_id == pdu.frame_id && p.send == pdu.ack)
                        {
                            pending = None;
                            state.lock().expect("state").acknowledged += 1;
                        }
                    }
                    alarm::DATA => {
                        let (ack, new) = transport.acknowledge(&pdu);
                        let _ = link.send(&ack.frame(c.controller, source));
                        if new {
                            state.lock().expect("state").alarm_acks.push(pdu.data);
                        }
                    }
                    _ => {}
                }
                continue;
            }
            if frame.get(6..12) != Some(&c.controller[..])
                || rt::frame_id(&frame) != Some(c.output_id)
            {
                continue;
            }
            if let Some(received) = rt::decode(&frame, c.output_length) {
                outputs = c
                    .outputs
                    .iter()
                    .flat_map(|(offset, length)| received.data[*offset..offset + length].to_vec())
                    .collect();
                last = Some(Instant::now());
                let mut s = state.lock().expect("state");
                s.frames += 1;
                s.outputs = outputs.clone();
            }
        }
        if last.is_some_and(|l| l.elapsed() > c.watchdog) {
            let mut current = cyclic.lock().expect("cyclic");
            if current.as_ref().is_some_and(|now| now.ar == c.ar) {
                *current = None;
                state.lock().expect("state").dropped = true;
            }
        }
    }
}

fn differences(expected: &[cm::RealModule], have: &Modules) -> Vec<ModuleDiff> {
    let mut list = Vec::new();
    for (api, slot, ident, subs) in expected {
        let real = have.iter().find(|(s, _, _)| s == slot);
        let (state, real_ident) = match real {
            None => (0, 0),
            Some((_, i, _)) if i == ident => (2, *i),
            Some((_, i, _)) => (1, *i),
        };
        let mut submodules = Vec::new();
        for (subslot, sub_ident) in subs {
            let found = real.and_then(|(_, _, r)| r.iter().find(|(s, _)| s == subslot));
            let info = match found {
                None => 3,
                Some((_, i)) if i == sub_ident => 0,
                Some(_) => 2,
            };
            if info != 0 {
                submodules.push(SubmoduleDiff {
                    subslot: *subslot,
                    ident: found.map_or(0, |f| f.1),
                    state: 0x8000 | (info << 11),
                });
            }
        }
        if state != 2 || !submodules.is_empty() {
            list.push(ModuleDiff {
                api: *api,
                slot: *slot,
                ident: real_ident,
                state,
                submodules,
            });
        }
    }
    list
}

/// The expected modules of a Connect request.
fn expected(blocks: &[cm::RawBlock]) -> Result<Vec<cm::RealModule>, String> {
    let mut list = Vec::new();
    for (_, _, b) in blocks
        .iter()
        .filter(|b| b.0 == cm::EXPECTED_SUBMODULE_BLOCK_REQ)
    {
        let mut r = Reader::new(b);
        for _ in 0..r.u16()? {
            let api = r.u32()?;
            let slot = r.u16()?;
            let ident = r.u32()?;
            r.u16()?;
            let mut subs = Vec::new();
            for _ in 0..r.u16()? {
                let subslot = r.u16()?;
                let sub_ident = r.u32()?;
                let kind = r.u16()?;
                let descriptions = if kind == 3 { 2 } else { 1 };
                r.take(6 * descriptions)?;
                subs.push((subslot, sub_ident));
            }
            list.push((api, slot, ident, subs));
        }
    }
    Ok(list)
}

fn run(
    socket: UdpSocket,
    device: Identity,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    cyclic: Arc<Mutex<Option<Cyclic>>>,
) {
    let Identity {
        vendor_id,
        device_id,
        mac,
        modules,
    } = device;
    let mut buffer = [0u8; 2048];
    let mut session = 0u16;
    let mut fragments: Vec<Vec<u8>> = Vec::new();
    let activity = Uuid::new();
    while !stop.load(Ordering::Relaxed) {
        let Ok((n, from)) = socket.recv_from(&mut buffer) else {
            continue;
        };
        let Ok(mut packet) = Packet::decode(&buffer[..n]) else {
            continue;
        };
        let little = rpc::little_endian(&buffer[..n]);
        if packet.ptype != rpc::REQUEST || packet.interface != Uuid::DEVICE_INTERFACE {
            continue;
        }
        if packet.flags1 & rpc::FRAGMENT != 0 {
            fragments.push(std::mem::take(&mut packet.body));
            if packet.flags1 & rpc::LAST_FRAGMENT == 0 {
                continue;
            }
            packet.body = fragments.drain(..).flatten().collect();
        }
        let Ok(request) = rpc::request_blocks(&packet.body, little) else {
            continue;
        };
        // A write carries the record data after its 64-byte header, which is not a block.
        let list = cm::blocks(
            request
                .get(..64)
                .filter(|_| packet.opnum == rpc::WRITE)
                .unwrap_or(request),
        )
        .unwrap_or_default();
        let mut status = [0u8; 4];
        let mut answer = Vec::new();
        let mut call_back = None;
        match packet.opnum {
            rpc::CONNECT => {
                let mut s = state.lock().expect("state");
                let Some((_, _, ar_block)) = list.iter().find(|b| b.0 == cm::AR_BLOCK_REQ) else {
                    continue;
                };
                let ar = Uuid(ar_block[2..18].try_into().expect("16 bytes"));
                session = u16::from_be_bytes([ar_block[18], ar_block[19]]);
                *s = State {
                    ar: Some(ar),
                    ..State::default()
                };
                let mut b = vec![0, 1];
                b.extend_from_slice(&ar.0);
                b.extend_from_slice(&session.to_be_bytes());
                b.extend_from_slice(&mac);
                b.extend_from_slice(&cm::LT.to_be_bytes());
                answer.extend(cm::block(cm::AR_BLOCK_RES, 0, &b));
                let controller: [u8; 6] = ar_block[20..26].try_into().expect("6 bytes");
                let setup = Cyclic::from_connect(ar, controller, &list);
                let output_id = setup.as_ref().map_or(0xc011, |c| c.output_id);
                *cyclic.lock().expect("cyclic") = setup;
                let mut iocr = vec![0, 1, 0, 1];
                iocr.extend_from_slice(&INPUT_FRAME_ID.to_be_bytes());
                answer.extend(cm::block(cm::IOCR_BLOCK_RES, 0, &iocr));
                let mut iocr = vec![0, 2, 0, 2];
                iocr.extend_from_slice(&output_id.to_be_bytes());
                answer.extend(cm::block(cm::IOCR_BLOCK_RES, 0, &iocr));
                let mut alarm_cr = vec![0, 1];
                alarm_cr.extend_from_slice(&ALARM_REFERENCE.to_be_bytes());
                alarm_cr.extend_from_slice(&200u16.to_be_bytes());
                answer.extend(cm::block(cm::ALARM_CR_BLOCK_RES, 0, &alarm_cr));
                match expected(&list) {
                    Ok(expected) => {
                        let diff = differences(&expected, &modules);
                        if !diff.is_empty() {
                            answer.extend(cm::module_diff_block(&diff));
                        }
                    }
                    Err(_) => {
                        status = [0xdb, 0x81, 0x04, 0x00];
                        answer.clear();
                    }
                }
            }
            rpc::WRITE => {
                let Some((_, _, b)) = list.iter().find(|b| b.0 == cm::WRITE_REQ_HEADER).copied()
                else {
                    continue;
                };
                let slot = u16::from_be_bytes([b[22], b[23]]);
                let subslot = u16::from_be_bytes([b[24], b[25]]);
                let index = u16::from_be_bytes([b[28], b[29]]);
                let length = u32::from_be_bytes([b[30], b[31], b[32], b[33]]) as usize;
                let data = request.get(64..64 + length).unwrap_or(&[]).to_vec();
                let mut write_status = [0u8; 4];
                if !modules
                    .iter()
                    .any(|(s, _, subs)| *s == slot && subs.iter().any(|(ss, _)| *ss == subslot))
                {
                    write_status = [0xdf, 0x80, 0xb2, 0x00];
                } else {
                    state
                        .lock()
                        .expect("state")
                        .writes
                        .push((slot, subslot, index, data));
                }
                let mut header = cm::record_header(
                    0x8008,
                    0,
                    Uuid(b[2..18].try_into().expect("16")),
                    0,
                    slot,
                    subslot,
                    index,
                    length as u32,
                    None,
                );
                header[6 + 38..6 + 42].copy_from_slice(&write_status);
                answer = header;
            }
            rpc::READ_IMPLICIT | rpc::READ => {
                let Some((_, _, b)) = list.iter().find(|b| b.0 == cm::READ_REQ_HEADER).copied()
                else {
                    continue;
                };
                let index = u16::from_be_bytes([b[28], b[29]]);
                let data = match index {
                    alarm::INDEX_AR_DIAGNOSIS if packet.opnum == rpc::READ => {
                        state.lock().expect("state").diagnosis.clone()
                    }
                    cm::INDEX_I_AND_M_0 => {
                        let mut d = vendor_id.to_be_bytes().to_vec();
                        d.extend_from_slice(format!("{:<20}", "SIM-DEVICE").as_bytes());
                        d.extend_from_slice(format!("{:<16}", "0001").as_bytes());
                        d.extend_from_slice(&[
                            0, 1, b'V', 1, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0x1e,
                        ]);
                        cm::block(cm::I_AND_M_0, 0, &d)
                    }
                    cm::INDEX_REAL_IDENTIFICATION => {
                        let mut d = vec![0, 1, 0, 0, 0, 0];
                        d.extend_from_slice(&(modules.len() as u16).to_be_bytes());
                        for (slot, ident, subs) in &modules {
                            d.extend_from_slice(&slot.to_be_bytes());
                            d.extend_from_slice(&ident.to_be_bytes());
                            d.extend_from_slice(&(subs.len() as u16).to_be_bytes());
                            for (subslot, sub) in subs {
                                d.extend_from_slice(&subslot.to_be_bytes());
                                d.extend_from_slice(&sub.to_be_bytes());
                            }
                        }
                        cm::block(cm::REAL_IDENTIFICATION, 1, &d)
                    }
                    _ => {
                        status = [0xde, 0x80, 0xb0, 0x00];
                        Vec::new()
                    }
                };
                if status == [0; 4] {
                    let mut header = cm::record_header(
                        0x8009,
                        0,
                        Uuid::NIL,
                        0,
                        0,
                        1,
                        index,
                        data.len() as u32,
                        None,
                    );
                    header.extend(data);
                    answer = header;
                }
            }
            rpc::CONTROL => {
                let Ok((_, ar, _, command)) = cm::control_fields(request) else {
                    continue;
                };
                if command == cm::PRM_END && state.lock().expect("state").ar == Some(ar) {
                    state.lock().expect("state").prm_end = true;
                    answer = cm::control(0x8110, ar, session, cm::DONE);
                    call_back = Some(ar);
                } else {
                    status = [0xdd, 0x81, 0x0a, 0x00];
                }
            }
            rpc::RELEASE => {
                let Ok((_, ar, _, _)) = cm::control_fields(request) else {
                    continue;
                };
                state.lock().expect("state").released = true;
                *cyclic.lock().expect("cyclic") = None;
                answer = cm::control(0x8114, ar, session, cm::DONE);
            }
            _ => continue,
        }
        let _ = socket.send_to(
            &packet
                .response(rpc::response_body(status, &answer))
                .encode(),
            from,
        );
        // After PrmEnd the device calls the controller's ApplicationReady and waits for the answer.
        if let Some(ar) = call_back {
            let body = rpc::request_body(&cm::control(
                cm::CONTROL_APP_READY_REQ,
                ar,
                session,
                cm::APPLICATION_READY,
            ));
            let call = Packet::request(
                Uuid::object(1, device_id, vendor_id),
                Uuid::CONTROLLER_INTERFACE,
                activity,
                1,
                rpc::CONTROL,
                body,
            );
            for _ in 0..20 {
                let _ = socket.send_to(&call.encode(), from);
                if let Ok((n, _)) = socket.recv_from(&mut buffer) {
                    if let Ok(reply) = Packet::decode(&buffer[..n]) {
                        if reply.ptype == rpc::RESPONSE && reply.activity == activity {
                            let (status, blocks) =
                                rpc::response_blocks(&reply.body, rpc::little_endian(&buffer[..n]))
                                    .unwrap_or(([1; 4], &[]));
                            if status == [0; 4]
                                && cm::control_fields(blocks).is_ok_and(|f| f.3 == cm::DONE)
                            {
                                state.lock().expect("state").ready = true;
                            }
                            break;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ar::{read_implicit, Ar, Rpc};
    use crate::cm::tests::plan;

    fn modules_of(plan: &cm::Plan) -> Modules {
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

    fn controller() -> Rpc {
        Rpc::new(UdpSocket::bind("127.0.0.1:0").unwrap())
    }

    #[test]
    fn an_ar_is_connected_parameterised_made_ready_and_released() {
        let plan = plan();
        let device = start(plan.vendor_id, plan.device_id, modules_of(&plan)).unwrap();
        let mut rpc = controller();
        let mut log = Vec::new();
        let ar = Ar::establish(
            &mut rpc,
            &plan,
            device.address,
            &mut |l| log.push(l),
            &mut |_| Ok(()),
        )
        .unwrap();
        assert!(ar.connected.differences.is_empty(), "{log:?}");
        assert_eq!(
            (ar.connected.input_frame_id, ar.connected.output_frame_id),
            (0xc010, 0xc002)
        );
        // The device marks itself ready when the controller's answer to ApplicationReady comes.
        for _ in 0..100 {
            if device.state.lock().unwrap().ready {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        {
            let s = device.state.lock().unwrap();
            assert_eq!(s.ar, Some(ar.connected.ar));
            // Transfer sequence 1 first, then the DAP's record without one.
            assert_eq!(
                s.writes,
                vec![
                    (3, 1, 128, vec![0x10]),
                    (0, 1, 4096, vec![0x00, 0x20, 0x00, 0x40, 1, 2, 3, 4])
                ]
            );
            assert!(s.prm_end && s.ready && !s.released);
        }
        assert!(
            log.iter().any(|l| l.contains("ApplicationReady")),
            "{log:?}"
        );
        ar.release(&mut rpc).unwrap();
        assert!(device.state.lock().unwrap().released);
    }

    #[test]
    fn a_wrong_module_is_reported_and_a_write_to_a_missing_slot_fails() {
        let plan = plan();
        let mut have = modules_of(&plan);
        have[1].1 = 0x999; // another module in slot 1
        have.remove(3); // nothing in slot 3
        let device = start(plan.vendor_id, plan.device_id, have).unwrap();
        let mut rpc = controller();
        let mut log = Vec::new();
        let error = Ar::establish(
            &mut rpc,
            &plan,
            device.address,
            &mut |l| log.push(l),
            &mut |_| Ok(()),
        )
        .err()
        .unwrap();
        assert!(
            log.iter()
                .any(|l| l.contains("slot 1: wrong module (the device has 0x00000999)")),
            "{log:?}"
        );
        assert!(
            log.iter().any(|l| l.contains("slot 3: no module")),
            "{log:?}"
        );
        assert!(
            error.contains("slot 3") && error.contains("invalid slot"),
            "{error}"
        );
    }

    #[test]
    fn identification_and_real_modules_are_read_without_an_ar() {
        let plan = plan();
        let device = start(plan.vendor_id, plan.device_id, modules_of(&plan)).unwrap();
        let mut rpc = controller();
        let object = plan.object();
        let id = cm::identification(
            &read_implicit(&mut rpc, device.address, object, 0, 1, cm::INDEX_I_AND_M_0).unwrap(),
        )
        .unwrap();
        assert_eq!((id.vendor_id, id.order.as_str()), (0xfff0, "SIM-DEVICE"));
        let real = cm::real_identification(
            &read_implicit(
                &mut rpc,
                device.address,
                object,
                0,
                1,
                cm::INDEX_REAL_IDENTIFICATION,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(real.len(), 4);
        assert_eq!(real[3].2, 0x201);
        assert!(
            read_implicit(&mut rpc, device.address, object, 0, 1, 0x1234)
                .unwrap_err()
                .contains("invalid index")
        );
    }

    fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
        let until = Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(Instant::now() < until, "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn the_cyclic_data_goes_both_ways_and_a_quiet_side_ends_the_ar() {
        use crate::cyclic::{Cyclic, Peer};
        let hub = crate::link::Hub::default();
        let mut plan = plan();
        // Long enough for the timers of any test machine.
        plan.watchdog = 50;
        let device = start_on(
            plan.vendor_id,
            plan.device_id,
            modules_of(&plan),
            Some(Box::new(hub.join([2, 0x30, 0xde, 0, 0, 9]))),
        )
        .unwrap();
        let cyclic = Cyclic::start(Box::new(hub.join(plan.controller_mac))).unwrap();
        let mut rpc = controller();
        let connect = |rpc: &mut Rpc| {
            Ar::establish(rpc, &plan, device.address, &mut |_| {}, &mut |c| {
                cyclic.add(Peer::new("io", &plan, c)?);
                Ok(())
            })
            .unwrap()
        };
        connect(&mut rpc);
        // The output frames go from Connect on, before the AR is ready.
        wait_for("output frames", || device.state.lock().unwrap().frames > 0);
        cyclic.with("io", |p| {
            p.make_ready();
            p.set_outputs(&[1, 2, 3]);
        });
        wait_for("the outputs come back as inputs", || {
            cyclic.with("io", |p| p.inputs()) == Some(vec![1, 2, 3, 0, 0])
        });
        assert_eq!(device.state.lock().unwrap().outputs, vec![1, 2, 3]);
        assert_eq!(cyclic.with("io", |p| p.problem()).unwrap(), "");
        // The controller goes quiet: the device drops the AR.
        cyclic.remove("io");
        wait_for("the device drops the AR", || {
            device.state.lock().unwrap().dropped
        });
        // A new AR, and now the device goes quiet: the controller calls it lost.
        connect(&mut rpc);
        cyclic.with("io", |p| p.make_ready());
        wait_for("inputs again", || {
            cyclic.with("io", |p| p.received > 0) == Some(true)
        });
        drop(device);
        wait_for("lost", || cyclic.with("io", |p| p.lost) == Some(true));
        let problem = cyclic.with("io", |p| p.problem()).unwrap();
        assert!(problem.contains("watchdog"), "{problem}");
    }

    #[test]
    fn an_alarm_is_acknowledged_twice_and_the_diagnosis_is_read() {
        use crate::cyclic::{Cyclic, Peer};
        let hub = crate::link::Hub::default();
        let mut plan = plan();
        plan.watchdog = 50;
        let device = start_on(
            plan.vendor_id,
            plan.device_id,
            modules_of(&plan),
            Some(Box::new(hub.join([2, 0x30, 0xde, 0, 0, 9]))),
        )
        .unwrap();
        let cyclic = Cyclic::start(Box::new(hub.join(plan.controller_mac))).unwrap();
        let mut rpc = controller();
        let ar = Ar::establish(&mut rpc, &plan, device.address, &mut |_| {}, &mut |c| {
            assert_eq!(c.alarm_reference, ALARM_REFERENCE);
            cyclic.add(Peer::new("io", &plan, c)?);
            Ok(())
        })
        .unwrap();
        cyclic.with("io", |p| p.make_ready());
        assert_eq!(ar.diagnosis(&mut rpc).unwrap(), vec![], "no diagnosis yet");
        device.state.lock().unwrap().diagnosis = crate::alarm::tests::short_circuit();
        device
            .state
            .lock()
            .unwrap()
            .alarms
            .push_back(crate::alarm::tests::line_break(true));
        // The transport acknowledgement, then the alarm acknowledgement, which the device
        // acknowledges in turn.
        wait_for("the alarm acknowledged", || {
            let s = device.state.lock().unwrap();
            s.acknowledged == 1 && s.alarm_acks.len() == 1
        });
        let ack = device.state.lock().unwrap().alarm_acks[0].clone();
        assert_eq!(&ack[..2], &crate::alarm::ALARM_ACK_LOW.to_be_bytes());
        wait_for("the alarm with the controller", || {
            cyclic.with("io", |p| p.pending.is_none() && p.alarms.len() == 1) == Some(true)
        });
        let alarms = cyclic
            .with("io", |p| std::mem::take(&mut p.alarms))
            .unwrap();
        assert_eq!(
            alarms[0].text(),
            "slot 3 subslot 0x0001: diagnosis: channel 2 (input): line break — appears"
        );
        let diagnosis = ar.diagnosis(&mut rpc).unwrap();
        assert_eq!(diagnosis.len(), 1);
        assert!(
            diagnosis[0].text().contains("short circuit"),
            "{diagnosis:?}"
        );
        assert_eq!(cyclic.with("io", |p| p.problem()).unwrap(), "");
    }

    #[test]
    fn a_large_connect_goes_in_fragments() {
        let mut plan = plan();
        // 120 modules make a request larger than one datagram.
        let template = plan.modules[1].clone();
        for slot in 4..124 {
            let mut m = template.clone();
            m.slot = slot;
            plan.modules.push(m);
        }
        let device = start(plan.vendor_id, plan.device_id, modules_of(&plan)).unwrap();
        assert!(plan.connect_blocks(Uuid::NIL, 1).unwrap().len() > rpc::MAX_BODY);
        let mut rpc = controller();
        let ar = Ar::establish(
            &mut rpc,
            &plan,
            device.address,
            &mut |_| {},
            &mut |_| Ok(()),
        )
        .unwrap();
        assert!(ar.connected.differences.is_empty());
    }
}
