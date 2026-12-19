//! The cyclic data of the IO controller (docs/PROFINET.md, P5): one thread sends each AR's
//! output frame every cycle and takes in the device's input frames, with the provider and
//! consumer status bytes, the data status and the watchdog (no input frame within the
//! watchdog time → lost). The ARs are added as they are connected; the cyclic frames must go
//! from Connect on, or the device drops the AR while it is being parameterised. The same
//! thread takes in the device's alarms (P6): each is acknowledged at once, kept for the owner,
//! and answered with an alarm acknowledgement, repeated until the device acknowledges it.
use crate::alarm::{self, Notification, Pdu, Transport};
use crate::cm::{Connected, Image, Layout, Plan};
use crate::link::Link;
use crate::rt::{self, BAD, GOOD};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long a device that is ready may take to send its first input frame.
pub const FIRST_FRAME: Duration = Duration::from_secs(3);
/// The controller calls a device lost after its watchdog time, but never sooner than this: a
/// thread of a general-purpose system may be held up for a few milliseconds.
pub const MIN_TIMEOUT: Duration = Duration::from_millis(100);
/// An alarm acknowledgement the device has not acknowledged is sent again after this, three
/// times at most (the alarm CR's RTA timeout and retries).
pub const RTA_TIMEOUT: Duration = Duration::from_millis(100);
const RTA_TRIES: u32 = 4;
/// The thread looks for frames at least this often when no AR is up.
const IDLE: Duration = Duration::from_millis(10);

/// One AR's cyclic data.
#[derive(Clone, Debug)]
pub struct Peer {
    pub name: String,
    pub mac: [u8; 6],
    pub input_id: u16,
    pub output_id: u16,
    pub layout: Layout,
    /// Where the input and output data lie in the process image.
    pub image: (Image, Image),
    pub period: Duration,
    /// The cycle counter's step per frame (×31.25 µs).
    step: u16,
    /// No input frame for this long: lost.
    pub timeout: Duration,
    /// The output frame's data and the last input frame's data.
    output: Vec<u8>,
    input: Vec<u8>,
    /// After ApplicationReady: the controller's provider and consumer status say good.
    pub ready: bool,
    ready_at: Option<Instant>,
    next_send: Instant,
    counter: u16,
    last_received: Option<Instant>,
    pub sent: u64,
    pub received: u64,
    /// The device's last data status.
    pub status: u8,
    pub lost: bool,
    transport: Transport,
    /// Alarm acknowledgements to send, and the one sent and not yet acknowledged: (PDU,
    /// sent at, tries).
    outgoing: VecDeque<Pdu>,
    pub(crate) pending: Option<(Pdu, Instant, u32)>,
    /// Alarms received and not yet taken by the owner.
    pub alarms: Vec<Notification>,
    /// Why the device ended the AR with an error PDU, or an alarm it did not acknowledge.
    pub aborted: Option<String>,
    pub alarm_problem: Option<String>,
}

impl Peer {
    pub fn new(name: &str, plan: &Plan, connected: &Connected) -> Result<Peer, String> {
        let layout = plan.layout()?;
        let image = plan.image()?;
        let period = Duration::from_micros(u64::from(plan.cycle_us().max(250)));
        let mut output = vec![0u8; usize::from(layout.output.length)];
        // Until ApplicationReady the controller's status bytes say bad.
        for p in layout.output.data.iter() {
            output[usize::from(p.offset + p.length)] = BAD;
        }
        Ok(Peer {
            name: name.to_owned(),
            mac: connected.device_mac,
            input_id: connected.input_frame_id,
            output_id: connected.output_frame_id,
            input: vec![0u8; usize::from(layout.input.length)],
            output,
            period,
            step: plan.send_clock.wrapping_mul(plan.reduction_ratio),
            timeout: (period * u32::from(plan.watchdog.max(3))).max(MIN_TIMEOUT),
            layout,
            image,
            ready: false,
            ready_at: None,
            next_send: Instant::now(),
            counter: 0,
            last_received: None,
            sent: 0,
            received: 0,
            status: 0,
            lost: false,
            transport: Transport::new(crate::cm::LOCAL_ALARM_REFERENCE, connected.alarm_reference),
            outgoing: VecDeque::new(),
            pending: None,
            alarms: Vec::new(),
            aborted: None,
            alarm_problem: None,
        })
    }

    /// The input data bytes, all submodules in slot order.
    pub fn input_bytes(&self) -> usize {
        self.image.0.bytes
    }

    pub fn output_bytes(&self) -> usize {
        self.image.1.bytes
    }

    /// The last inputs as they lie in the process image ([`Plan::image`]).
    pub fn inputs(&self) -> Vec<u8> {
        self.image.0.read(&self.input)
    }

    /// Sets the outputs from bytes laid out as in the process image; missing bytes are 0.
    pub fn set_outputs(&mut self, bytes: &[u8]) {
        self.image.1.write(bytes, &mut self.output);
    }

    /// The submodules whose input data the device says is not good: (slot, subslot).
    pub fn bad_inputs(&self) -> Vec<(u16, u16)> {
        if self.received == 0 {
            return Vec::new();
        }
        self.layout
            .input
            .data
            .iter()
            .filter(|p| self.input[usize::from(p.offset + p.length)] != GOOD)
            .map(|p| (p.slot, p.subslot))
            .collect()
    }

    /// After ApplicationReady: good provider and consumer status from now on.
    pub fn make_ready(&mut self) {
        self.ready = true;
        self.ready_at = Some(Instant::now());
        for p in &self.layout.output.data {
            self.output[usize::from(p.offset + p.length)] = GOOD;
        }
        for p in &self.layout.output.iocs {
            self.output[usize::from(p.offset)] = GOOD;
        }
    }

    fn frame(&mut self, source: [u8; 6]) -> Vec<u8> {
        self.counter = self.counter.wrapping_add(self.step);
        let status = if self.ready {
            rt::RUNNING
        } else {
            rt::RUNNING & !rt::DATA_VALID
        };
        rt::encode(
            self.mac,
            source,
            self.output_id,
            &self.output,
            self.counter,
            status,
        )
    }

    /// Whether the watchdog has run out.
    fn timed_out(&self, now: Instant) -> bool {
        match (self.last_received, self.ready_at) {
            (Some(last), _) => now.duration_since(last) > self.timeout,
            (None, Some(ready)) => now.duration_since(ready) > FIRST_FRAME,
            (None, None) => false,
        }
    }

    /// A device's alarm frame: the transport acknowledgement to send back at once, if any.
    fn alarm_frame(&mut self, pdu: Pdu, source: [u8; 6]) -> Option<Vec<u8>> {
        match pdu.kind {
            alarm::DATA => {
                let (ack, new) = self.transport.acknowledge(&pdu);
                if new {
                    match alarm::notification(&pdu.data) {
                        Ok(n) => {
                            let answer = self.transport.data(pdu.frame_id, n.ack());
                            self.outgoing.push_back(answer);
                            self.alarms.push(n);
                        }
                        Err(e) => self.alarm_problem = Some(e),
                    }
                }
                Some(ack.frame(self.mac, source))
            }
            alarm::ACK => {
                if self.pending.as_ref().is_some_and(|(sent, _, _)| {
                    sent.frame_id == pdu.frame_id && sent.send == pdu.ack
                }) {
                    self.pending = None;
                }
                None
            }
            // A NACK: the alarm acknowledgement goes again when its time is up.
            alarm::NACK => None,
            alarm::ERR => {
                let status: [u8; 4] = pdu
                    .data
                    .get(..4)
                    .and_then(|s| s.try_into().ok())
                    .unwrap_or([0; 4]);
                self.aborted = Some(format!(
                    "the device ended the AR ({})",
                    crate::rpc::status_text(status)
                ));
                self.lost = true;
                None
            }
            _ => None,
        }
    }

    /// The alarm acknowledgement to send now: the next one, or the last one again.
    fn alarm_due(&mut self, now: Instant, source: [u8; 6]) -> Option<Vec<u8>> {
        if let Some((pdu, sent, tries)) = &mut self.pending {
            if now.duration_since(*sent) < RTA_TIMEOUT {
                return None;
            }
            if *tries >= RTA_TRIES {
                self.alarm_problem =
                    Some("the device did not acknowledge the alarm acknowledgement".into());
                self.pending = None;
            } else {
                *sent = now;
                *tries += 1;
                return Some(pdu.frame(self.mac, source));
            }
        }
        let pdu = self.outgoing.pop_front()?;
        let frame = pdu.frame(self.mac, source);
        self.pending = Some((pdu, now, 1));
        Some(frame)
    }

    /// What is wrong, for the status; empty while all is well.
    pub fn problem(&self) -> String {
        if let Some(why) = &self.aborted {
            return format!("{}: {why}", self.name);
        }
        if self.lost {
            return match self.received {
                0 => format!("{}: no input frames from the device", self.name),
                _ => format!(
                    "{}: no input frame for {} ms (watchdog)",
                    self.name,
                    self.timeout.as_millis()
                ),
            };
        }
        if self.received == 0 {
            return String::new();
        }
        let mut text = rt::status_text(self.status);
        if let Some(problem) = &self.alarm_problem {
            if !text.is_empty() {
                text.push_str("; ");
            }
            text.push_str(problem);
        }
        let bad = self.bad_inputs();
        if !bad.is_empty() && self.ready {
            let list: Vec<String> = bad
                .iter()
                .map(|(slot, subslot)| format!("{slot}/0x{subslot:04x}"))
                .collect();
            if !text.is_empty() {
                text.push_str("; ");
            }
            text.push_str(&format!("no valid data from {}", list.join(", ")));
        }
        if text.is_empty() {
            text
        } else {
            format!("{}: {text}", self.name)
        }
    }
}

/// The cyclic thread and the ARs it serves.
pub struct Cyclic {
    peers: Arc<Mutex<Vec<Peer>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Cyclic {
    /// Starts the thread on `link`.
    pub fn start(link: Box<dyn Link>) -> Result<Cyclic, String> {
        let peers = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (peers, stop) = (peers.clone(), stop.clone());
            std::thread::Builder::new()
                .name("profinet-cyclic".into())
                .spawn(move || run(link, &peers, &stop))
                .map_err(|e| e.to_string())?
        };
        Ok(Cyclic {
            peers,
            stop,
            thread: Some(thread),
        })
    }

    pub fn peers(&self) -> MutexGuard<'_, Vec<Peer>> {
        self.peers.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Adds an AR (or replaces one of the same name).
    pub fn add(&self, peer: Peer) {
        let mut peers = self.peers();
        peers.retain(|p| p.name != peer.name);
        peers.push(peer);
    }

    pub fn remove(&self, name: &str) {
        self.peers().retain(|p| p.name != name);
    }

    /// Runs `f` on the AR of that name.
    pub fn with<T>(&self, name: &str, f: impl FnOnce(&mut Peer) -> T) -> Option<T> {
        self.peers().iter_mut().find(|p| p.name == name).map(f)
    }
}

impl Drop for Cyclic {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(mut link: Box<dyn Link>, peers: &Mutex<Vec<Peer>>, stop: &AtomicBool) {
    let source = link.source();
    while !stop.load(Ordering::Relaxed) {
        let now = Instant::now();
        let mut frames = Vec::new();
        let deadline = {
            let mut peers = peers.lock().unwrap_or_else(|e| e.into_inner());
            for p in peers.iter_mut().filter(|p| !p.lost) {
                if now >= p.next_send {
                    frames.push(p.frame(source));
                    p.sent += 1;
                    p.next_send += p.period;
                    // Behind by more than a cycle (the thread was held up): start again from now.
                    if p.next_send < now {
                        p.next_send = now + p.period;
                    }
                }
                if let Some(frame) = p.alarm_due(now, source) {
                    frames.push(frame);
                }
                if p.timed_out(now) {
                    p.lost = true;
                }
            }
            peers
                .iter()
                .filter(|p| !p.lost)
                .map(|p| p.next_send)
                .min()
                .unwrap_or(now + IDLE)
                .min(now + IDLE)
        };
        for frame in frames {
            let _ = link.send(&frame);
        }
        while let Ok(Some(frame)) = link.receive(deadline) {
            let Some(id) = rt::frame_id(&frame) else {
                continue;
            };
            let from: Option<[u8; 6]> = frame.get(6..12).and_then(|s| s.try_into().ok());
            let mut peers = peers.lock().unwrap_or_else(|e| e.into_inner());
            if id == alarm::HIGH || id == alarm::LOW {
                let Some(pdu) = Pdu::decode(&frame) else {
                    continue;
                };
                if let Some(p) = peers.iter_mut().find(|p| {
                    Some(p.mac) == from && pdu.destination == p.transport.local && !p.lost
                }) {
                    if let Some(ack) = p.alarm_frame(pdu, source) {
                        let _ = link.send(&ack);
                    }
                }
                continue;
            }
            let Some(p) = peers
                .iter_mut()
                .find(|p| p.input_id == id && Some(p.mac) == from && !p.lost)
            else {
                continue;
            };
            if let Some(received) = rt::decode(&frame, p.input.len()) {
                p.input = received.data;
                p.status = received.status;
                p.received += 1;
                p.last_received = Some(Instant::now());
            }
            if Instant::now() >= deadline {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cm::tests::plan;

    fn connected() -> Connected {
        Connected {
            device_mac: [2, 0x30, 0xde, 0, 0, 1],
            input_frame_id: 0xc010,
            output_frame_id: 0xc002,
            ..Connected::default()
        }
    }

    #[test]
    fn outputs_and_inputs_are_laid_out_one_submodule_after_the_other() {
        let mut p = Peer::new("io", &plan(), &connected()).unwrap();
        assert_eq!((p.input_bytes(), p.output_bytes()), (5, 3));
        p.set_outputs(&[0xa5, 0xff]);
        let o = p.layout.output.data[0];
        assert_eq!(p.output[usize::from(o.offset)], 0xa5);
        assert_eq!(p.output[usize::from(o.offset + 1)], BAD, "not ready yet");
        p.make_ready();
        assert_eq!(p.output[usize::from(o.offset + 1)], GOOD);
        // An input frame as the device would send it.
        for d in p.layout.input.data.clone() {
            for i in 0..d.length {
                p.input[usize::from(d.offset + i)] = d.slot as u8 * 16 + i as u8;
            }
            p.input[usize::from(d.offset + d.length)] = GOOD;
        }
        p.received = 1;
        assert_eq!(p.inputs(), vec![0x10, 0x30, 0x31, 0x32, 0x33]);
        assert!(p.bad_inputs().is_empty());
        let first = p.layout.input.data[0];
        p.input[usize::from(first.offset + first.length)] = BAD;
        assert_eq!(p.bad_inputs(), vec![(first.slot, first.subslot)]);
    }

    #[test]
    fn an_error_pdu_ends_the_ar_with_its_reason() {
        let mut p = Peer::new("io", &plan(), &connected()).unwrap();
        let error = Pdu {
            frame_id: alarm::LOW,
            destination: 1,
            source: 0,
            kind: alarm::ERR,
            send: 0,
            ack: 0,
            data: vec![0xcf, 0x81, 0xfd, 0x05],
        };
        assert!(p.alarm_frame(error, [0; 6]).is_none());
        assert!(p.lost);
        assert!(
            p.problem().starts_with("io: the device ended the AR ("),
            "{}",
            p.problem()
        );
    }

    #[test]
    fn the_watchdog_runs_out_without_input_frames() {
        let mut p = Peer::new("io", &plan(), &connected()).unwrap();
        let now = Instant::now();
        assert!(
            !p.timed_out(now + Duration::from_secs(60)),
            "not before ApplicationReady"
        );
        p.make_ready();
        assert!(p.timed_out(now + FIRST_FRAME + Duration::from_secs(1)));
        p.last_received = Some(now);
        assert!(!p.timed_out(now + p.timeout / 2));
        assert!(p.timed_out(now + p.timeout * 2));
    }
}
