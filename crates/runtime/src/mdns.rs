//! Finding services on the local network by multicast DNS (RFC 6762) and DNS service discovery
//! (RFC 6763), with nothing but the standard library (Studio 0.999.296).
//!
//! [`browse`] asks once for the services' instances (PTR) with the unicast-response bit, again
//! halfway through the wait, and collects what the responders send back: the instance's host
//! and port (SRV), its texts (TXT) and the host's IPv4 addresses (A). A host without an address
//! in the answers is resolved by the system (Windows and macOS resolve `.local` names
//! themselves). Multicast DNS does not cross routers: it finds what is on the same network as
//! the computer that asks.
//!
//! [`Responder`] announces a service of this computer and answers the questions for it (the
//! HomeKit service of the PLC), on port 5353 shared with the computer's other responders.
use std::collections::BTreeMap;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

/// An MQTT broker that announces itself.
pub const MQTT: &str = "_mqtt._tcp.local";
/// An MQTT broker with TLS.
pub const SECURE_MQTT: &str = "_secure-mqtt._tcp.local";
/// Home Assistant (its web interface; the Mosquitto add-on does not announce itself).
pub const HOME_ASSISTANT: &str = "_home-assistant._tcp.local";

/// Where multicast DNS is asked.
pub const GROUP: SocketAddr =
    SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::new(224, 0, 0, 251)), 5353);

const PTR: u16 = 12;
const SRV: u16 = 33;
const TXT: u16 = 16;
const A: u16 = 1;
const IN: u16 = 1;
/// The question asks for an answer sent to the asker's own port.
const UNICAST_RESPONSE: u16 = 0x8000;
const MAX_POINTERS: usize = 32;

/// One instance of a service on the network.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Service {
    /// The service type, as asked (`_mqtt._tcp.local`).
    pub kind: String,
    /// The instance's own name (`Mosquitto broker`, `Home`).
    pub name: String,
    /// The host it runs on (`homeassistant.local`); empty when no SRV came.
    pub host: String,
    pub port: u16,
    pub addresses: Vec<Ipv4Addr>,
    /// The TXT record's `key=value` texts.
    pub texts: BTreeMap<String, String>,
}

/// What a record holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Data {
    Ptr(String),
    Srv { port: u16, target: String },
    Txt(Vec<String>),
    A(Ipv4Addr),
    Other,
}

/// A resource record of a response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub name: String,
    pub data: Data,
}

/// A query for the instances of `services`, each question with the unicast-response bit.
pub fn query(services: &[&str]) -> Vec<u8> {
    let mut out = vec![0, 0, 0, 0];
    out.extend((services.len() as u16).to_be_bytes());
    out.extend([0; 6]);
    for service in services {
        write_name(&mut out, service);
        out.extend(PTR.to_be_bytes());
        out.extend((IN | UNICAST_RESPONSE).to_be_bytes());
    }
    out
}

fn write_name(out: &mut Vec<u8>, name: &str) {
    for label in name
        .trim_end_matches('.')
        .split('.')
        .filter(|l| !l.is_empty())
    {
        let bytes = &label.as_bytes()[..label.len().min(63)];
        out.push(bytes.len() as u8);
        out.extend(bytes);
    }
    out.push(0);
}

fn short(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("mDNS: {what}"))
}

fn u16_at(packet: &[u8], at: usize) -> io::Result<u16> {
    packet
        .get(at..at + 2)
        .map(|b| u16::from_be_bytes([b[0], b[1]]))
        .ok_or_else(|| short("the message ends early"))
}

/// A name at `at`, and where what follows it starts.
fn read_name(packet: &[u8], at: usize) -> io::Result<(String, usize)> {
    let mut labels: Vec<String> = Vec::new();
    let mut position = at;
    let mut after = None;
    let mut jumps = 0;
    loop {
        let length = *packet
            .get(position)
            .ok_or_else(|| short("a name ends early"))?;
        match length & 0xC0 {
            0x00 if length == 0 => {
                position += 1;
                break;
            }
            0x00 => {
                let start = position + 1;
                let label = packet
                    .get(start..start + length as usize)
                    .ok_or_else(|| short("a label ends early"))?;
                labels.push(String::from_utf8_lossy(label).into_owned());
                position = start + length as usize;
            }
            0xC0 => {
                jumps += 1;
                if jumps > MAX_POINTERS {
                    return Err(short("the names point in a circle"));
                }
                let pointer = (u16_at(packet, position)? & 0x3FFF) as usize;
                after.get_or_insert(position + 2);
                position = pointer;
            }
            _ => return Err(short("an unknown label kind")),
        }
    }
    Ok((labels.join("."), after.unwrap_or(position)))
}

/// The records of a response (answers, authority and additional sections); a query gives none.
pub fn parse(packet: &[u8]) -> io::Result<Vec<Record>> {
    let flags = u16_at(packet, 2)?;
    if flags & 0x8000 == 0 {
        return Ok(Vec::new());
    }
    let questions = u16_at(packet, 4)? as usize;
    let records =
        u16_at(packet, 6)? as usize + u16_at(packet, 8)? as usize + u16_at(packet, 10)? as usize;
    let mut at = 12;
    for _ in 0..questions {
        at = read_name(packet, at)?.1 + 4;
    }
    let mut out = Vec::new();
    for _ in 0..records {
        let (name, next) = read_name(packet, at)?;
        let kind = u16_at(packet, next)?;
        let length = u16_at(packet, next + 8)? as usize;
        let start = next + 10;
        let body = packet
            .get(start..start + length)
            .ok_or_else(|| short("a record ends early"))?;
        let data = match kind {
            PTR => Data::Ptr(read_name(packet, start)?.0),
            SRV if length >= 7 => Data::Srv {
                port: u16::from_be_bytes([body[4], body[5]]),
                target: read_name(packet, start + 6)?.0,
            },
            TXT => {
                let mut texts = Vec::new();
                let mut i = 0;
                while i < body.len() {
                    let n = body[i] as usize;
                    let text = body
                        .get(i + 1..i + 1 + n)
                        .ok_or_else(|| short("a text ends early"))?;
                    if !text.is_empty() {
                        texts.push(String::from_utf8_lossy(text).into_owned());
                    }
                    i += 1 + n;
                }
                Data::Txt(texts)
            }
            A if length == 4 => Data::A(Ipv4Addr::new(body[0], body[1], body[2], body[3])),
            _ => Data::Other,
        };
        out.push(Record { name, data });
        at = start + length;
    }
    Ok(out)
}

fn key(name: &str) -> String {
    name.trim_end_matches('.').to_ascii_lowercase()
}

/// Gathers the records of the responses into the services' instances.
#[derive(Debug, Default)]
pub struct Gathered {
    instances: Vec<(String, String)>,
    targets: BTreeMap<String, (String, u16)>,
    texts: BTreeMap<String, Vec<String>>,
    addresses: BTreeMap<String, Vec<Ipv4Addr>>,
}

impl Gathered {
    pub fn add(&mut self, services: &[&str], records: Vec<Record>) {
        for record in records {
            let name = key(&record.name);
            match record.data {
                Data::Ptr(instance) => {
                    if let Some(service) = services.iter().find(|s| key(s) == name) {
                        let pair = (
                            (*service).to_owned(),
                            instance.trim_end_matches('.').to_owned(),
                        );
                        if !self
                            .instances
                            .iter()
                            .any(|(s, i)| *s == pair.0 && key(i) == key(&pair.1))
                        {
                            self.instances.push(pair);
                        }
                    }
                }
                Data::Srv { port, target } => {
                    self.targets
                        .insert(name, (target.trim_end_matches('.').to_owned(), port));
                }
                Data::Txt(texts) => {
                    self.texts.insert(name, texts);
                }
                Data::A(address) => {
                    let list = self.addresses.entry(name).or_default();
                    if !list.contains(&address) {
                        list.push(address);
                    }
                }
                Data::Other => {}
            }
        }
    }

    /// The instances found, in the order they answered.
    pub fn services(&self) -> Vec<Service> {
        self.instances
            .iter()
            .map(|(kind, instance)| {
                let suffix = format!(".{}", key(kind));
                let name = if key(instance).ends_with(&suffix) {
                    instance[..instance.len() - suffix.len()].to_owned()
                } else {
                    instance.clone()
                };
                let (host, port) = self
                    .targets
                    .get(&key(instance))
                    .cloned()
                    .unwrap_or_default();
                let texts = self
                    .texts
                    .get(&key(instance))
                    .into_iter()
                    .flatten()
                    .map(|t| match t.split_once('=') {
                        Some((k, v)) => (k.to_ascii_lowercase(), v.to_owned()),
                        None => (t.to_ascii_lowercase(), String::new()),
                    })
                    .collect();
                Service {
                    kind: kind.clone(),
                    name,
                    addresses: self.addresses.get(&key(&host)).cloned().unwrap_or_default(),
                    host,
                    port,
                    texts,
                }
            })
            .collect()
    }
}

/// Asks the local network for `services` and waits `wait` for the answers.
pub fn browse(services: &[&str], wait: Duration) -> io::Result<Vec<Service>> {
    browse_at(GROUP, services, wait)
}

/// As [`browse`], asking `target` (a responder's own address in tests).
pub fn browse_at(
    target: SocketAddr,
    services: &[&str],
    wait: Duration,
) -> io::Result<Vec<Service>> {
    let local: SocketAddr = if target.ip().is_loopback() {
        (Ipv4Addr::LOCALHOST, 0).into()
    } else {
        (Ipv4Addr::UNSPECIFIED, 0).into()
    };
    let socket = UdpSocket::bind(local)?;
    // RFC 6762: a multicast DNS packet goes out with the IP TTL 255.
    let _ = socket.set_multicast_ttl_v4(255);
    socket.set_read_timeout(Some(Duration::from_millis(100)))?;
    let message = query(services);
    socket.send_to(&message, target)?;
    let started = Instant::now();
    let mut again = Some(started + wait / 2);
    let mut gathered = Gathered::default();
    let mut buffer = [0u8; 9000];
    while started.elapsed() < wait {
        if again.is_some_and(|at| Instant::now() >= at) {
            again = None;
            let _ = socket.send_to(&message, target);
        }
        match socket.recv_from(&mut buffer) {
            Ok((n, _)) => {
                if let Ok(records) = parse(&buffer[..n]) {
                    gathered.add(services, records);
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            // Windows reports an ICMP «port unreachable» of an earlier send here.
            Err(e) if e.kind() == io::ErrorKind::ConnectionReset => {}
            Err(e) => return Err(e),
        }
    }
    let mut found = gathered.services();
    for service in &mut found {
        if service.addresses.is_empty() && !service.host.is_empty() {
            if let Ok(resolved) = (service.host.as_str(), service.port).to_socket_addrs() {
                service.addresses = resolved
                    .filter_map(|a| match a.ip() {
                        std::net::IpAddr::V4(v4) => Some(v4),
                        _ => None,
                    })
                    .collect();
                service.addresses.dedup();
            }
        }
    }
    Ok(found)
}

// Answering for a service of this computer (procerion-homekit, Studio 0.999.298).

/// The service types on the network (RFC 6763 section 9).
pub const SERVICE_TYPES: &str = "_services._dns-sd._udp.local";
/// Apple HomeKit accessories on IP networks.
pub const HOMEKIT: &str = "_hap._tcp.local";
const ANY: u16 = 255;
/// Time to live of what the responder announces, in seconds.
const TTL: u32 = 120;
/// Time to live in an answer to a one-shot (legacy) query (RFC 6762 section 6.7).
const LEGACY_TTL: u32 = 10;
const CACHE_FLUSH: u16 = 0x8000;

/// A service this computer announces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Advertised {
    /// The service type (`_hap._tcp.local`).
    pub kind: String,
    /// The instance's name, one label (`Procerion PLC`).
    pub name: String,
    /// This computer's name for the service (`procerion-1a2b3c.local`).
    pub host: String,
    pub port: u16,
    /// The TXT record's `key=value` texts.
    pub texts: Vec<String>,
}

impl Advertised {
    /// The instance's full name.
    pub fn instance(&self) -> String {
        format!("{}.{}", label(&self.name), self.kind)
    }
}

/// A question of a query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub name: String,
    pub kind: u16,
    /// The asker wants the answer at its own port.
    pub unicast: bool,
}

/// The id and the questions of a query; none for a response.
pub fn questions(packet: &[u8]) -> io::Result<(u16, Vec<Question>)> {
    let flags = u16_at(packet, 2)?;
    if flags & 0x8000 != 0 || flags & 0x7800 != 0 {
        return Ok((0, Vec::new()));
    }
    let id = u16_at(packet, 0)?;
    let count = u16_at(packet, 4)? as usize;
    let mut at = 12;
    let mut out = Vec::new();
    for _ in 0..count.min(64) {
        let (name, next) = read_name(packet, at)?;
        let kind = u16_at(packet, next)?;
        let class = u16_at(packet, next + 2)?;
        out.push(Question {
            name,
            kind,
            unicast: class & UNICAST_RESPONSE != 0,
        });
        at = next + 4;
    }
    Ok((id, out))
}

/// One label: at most 63 bytes, cut at a character, without dots.
fn label(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().map(|c| if c == '.' { ' ' } else { c }) {
        if out.len() + c.len_utf8() > 63 {
            break;
        }
        out.push(c);
    }
    out
}

/// What a record says about the service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which {
    /// The service type among the types on the network.
    Enumeration,
    /// The type's instance.
    Pointer,
    /// The instance's host and port.
    Location,
    Texts,
    /// The host's address.
    Address,
}

fn wanted(service: &Advertised, question: &Question) -> Vec<Which> {
    let name = key(&question.name);
    let any = question.kind == ANY;
    if name == key(SERVICE_TYPES) && (question.kind == PTR || any) {
        vec![Which::Enumeration]
    } else if name == key(&service.kind) && (question.kind == PTR || any) {
        vec![Which::Pointer]
    } else if name == key(&service.instance()) {
        match question.kind {
            SRV => vec![Which::Location],
            TXT => vec![Which::Texts],
            ANY => vec![Which::Location, Which::Texts],
            _ => Vec::new(),
        }
    } else if name == key(&service.host) && (question.kind == A || any) {
        vec![Which::Address]
    } else {
        Vec::new()
    }
}

fn write_instance(out: &mut Vec<u8>, service: &Advertised) {
    let name = label(&service.name);
    out.push(name.len() as u8);
    out.extend(name.as_bytes());
    write_name(out, &service.kind);
}

fn encode(
    out: &mut Vec<u8>,
    service: &Advertised,
    address: Option<Ipv4Addr>,
    which: Which,
    ttl: u32,
    flush: bool,
) {
    let mut body = Vec::new();
    let kind = match which {
        Which::Enumeration => {
            write_name(out, SERVICE_TYPES);
            write_name(&mut body, &service.kind);
            PTR
        }
        Which::Pointer => {
            write_name(out, &service.kind);
            write_instance(&mut body, service);
            PTR
        }
        Which::Location => {
            write_instance(out, service);
            body.extend([0, 0, 0, 0]);
            body.extend(service.port.to_be_bytes());
            write_name(&mut body, &service.host);
            SRV
        }
        Which::Texts => {
            write_instance(out, service);
            for text in &service.texts {
                let bytes = &text.as_bytes()[..text.len().min(255)];
                body.push(bytes.len() as u8);
                body.extend(bytes);
            }
            if body.is_empty() {
                body.push(0);
            }
            TXT
        }
        Which::Address => {
            write_name(out, &service.host);
            body.extend(address.unwrap_or(Ipv4Addr::UNSPECIFIED).octets());
            A
        }
    };
    let unique = !matches!(which, Which::Enumeration | Which::Pointer);
    out.extend(kind.to_be_bytes());
    out.extend((IN | if flush && unique { CACHE_FLUSH } else { 0 }).to_be_bytes());
    out.extend(ttl.to_be_bytes());
    out.extend((body.len() as u16).to_be_bytes());
    out.extend(body);
}

/// A response with `answers` and what they need (the instance's host, port, texts and
/// address), echoing `echoed` (a one-shot query's questions).
fn response(
    service: &Advertised,
    address: Option<Ipv4Addr>,
    id: u16,
    echoed: &[Question],
    answers: &[Which],
    ttl: u32,
    flush: bool,
) -> Vec<u8> {
    let mut additional: Vec<Which> = Vec::new();
    for which in answers {
        let more: &[Which] = match which {
            Which::Pointer => &[Which::Location, Which::Texts, Which::Address],
            Which::Location => &[Which::Address],
            _ => &[],
        };
        for m in more {
            if !answers.contains(m) && !additional.contains(m) {
                additional.push(*m);
            }
        }
    }
    let usable = |w: &Which| *w != Which::Address || address.is_some();
    let answers: Vec<Which> = answers.iter().copied().filter(usable).collect();
    additional.retain(usable);
    let mut out = Vec::new();
    out.extend(id.to_be_bytes());
    out.extend(0x8400u16.to_be_bytes());
    out.extend((echoed.len() as u16).to_be_bytes());
    out.extend((answers.len() as u16).to_be_bytes());
    out.extend([0, 0]);
    out.extend((additional.len() as u16).to_be_bytes());
    for question in echoed {
        write_name(&mut out, &question.name);
        out.extend(question.kind.to_be_bytes());
        out.extend(IN.to_be_bytes());
    }
    for which in answers.iter().chain(&additional) {
        encode(&mut out, service, address, *which, ttl, flush);
    }
    out
}

/// This computer's address towards `peer` (the interface a packet to it leaves by).
fn own_address(peer: Ipv4Addr) -> Option<Ipv4Addr> {
    if peer.is_loopback() {
        return Some(Ipv4Addr::LOCALHOST);
    }
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((peer, 5353)).ok()?;
    match socket.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(v4) if !v4.is_unspecified() => Some(v4),
        _ => None,
    }
}

struct Inner {
    socket: UdpSocket,
    /// Where announcements go: the multicast group, or a test's own address.
    target: SocketAddr,
    service: std::sync::Mutex<Advertised>,
    /// When to announce next (twice, a second apart, after each start and change).
    announce: std::sync::Mutex<Vec<Instant>>,
    stop: std::sync::atomic::AtomicBool,
}

impl Inner {
    fn service(&self) -> Advertised {
        self.service
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn send_announcement(&self, ttl: u32) {
        let service = self.service();
        let peer = match self.target.ip() {
            std::net::IpAddr::V4(v4) => v4,
            _ => return,
        };
        let all = [
            Which::Pointer,
            Which::Location,
            Which::Texts,
            Which::Address,
        ];
        let message = response(&service, own_address(peer), 0, &[], &all, ttl, true);
        let _ = self.socket.send_to(&message, self.target);
    }

    fn answer(&self, packet: &[u8], from: SocketAddr) {
        let Ok((id, asked)) = questions(packet) else {
            return;
        };
        let service = self.service();
        let mut answers: Vec<Which> = Vec::new();
        for question in &asked {
            for which in wanted(&service, question) {
                if !answers.contains(&which) {
                    answers.push(which);
                }
            }
        }
        if answers.is_empty() {
            return;
        }
        let peer = match from.ip() {
            std::net::IpAddr::V4(v4) => v4,
            _ => return,
        };
        let address = own_address(peer);
        if from.port() != 5353 {
            // A one-shot query: the answer to its port, with its id and questions.
            let message = response(&service, address, id, &asked, &answers, LEGACY_TTL, false);
            let _ = self.socket.send_to(&message, from);
        } else if asked.iter().any(|q| q.unicast) {
            let message = response(&service, address, 0, &[], &answers, TTL, true);
            let _ = self.socket.send_to(&message, from);
        } else {
            let message = response(&service, address, 0, &[], &answers, TTL, true);
            let _ = self.socket.send_to(&message, self.target);
        }
    }

    fn run(&self) {
        let _ = self
            .socket
            .set_read_timeout(Some(Duration::from_millis(200)));
        let mut buffer = [0u8; 9000];
        while !self.stop.load(std::sync::atomic::Ordering::SeqCst) {
            let due = {
                let mut list = self.announce.lock().unwrap_or_else(|e| e.into_inner());
                let now = Instant::now();
                let due = list.iter().any(|at| *at <= now);
                list.retain(|at| *at > now);
                due
            };
            if due {
                self.send_announcement(TTL);
            }
            match self.socket.recv_from(&mut buffer) {
                Ok((n, from)) => self.answer(&buffer[..n], from),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::ConnectionReset
                    ) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(200)),
            }
        }
    }
}

/// Announces a service of this computer and answers for it until dropped; then it says
/// goodbye (the records with time to live 0).
pub struct Responder {
    inner: std::sync::Arc<Inner>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Responder {
    /// On the local network: port 5353, shared with the computer's other responders.
    pub fn start(service: Advertised) -> io::Result<Self> {
        use socket2::{Domain, Protocol, Socket, Type};
        let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
        socket.set_reuse_address(true)?;
        #[cfg(unix)]
        let _ = socket.set_reuse_port(true);
        socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, GROUP.port())).into())?;
        socket.join_multicast_v4(&Ipv4Addr::new(224, 0, 0, 251), &Ipv4Addr::UNSPECIFIED)?;
        socket.set_multicast_ttl_v4(255)?;
        socket.set_multicast_loop_v4(true)?;
        Self::start_on(socket.into(), GROUP, service)
    }

    /// On `socket`, announcing to `target` (in tests: a socket of the test's own).
    pub fn start_on(
        socket: UdpSocket,
        target: SocketAddr,
        service: Advertised,
    ) -> io::Result<Self> {
        let now = Instant::now();
        let inner = std::sync::Arc::new(Inner {
            socket,
            target,
            service: std::sync::Mutex::new(service),
            announce: std::sync::Mutex::new(vec![now, now + Duration::from_secs(1)]),
            stop: std::sync::atomic::AtomicBool::new(false),
        });
        let running = inner.clone();
        let thread = std::thread::Builder::new()
            .name("mdns-responder".into())
            .spawn(move || running.run())?;
        Ok(Self {
            inner,
            thread: Some(thread),
        })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.inner.socket.local_addr()
    }

    pub fn service(&self) -> Advertised {
        self.inner.service()
    }

    /// New texts (or port): announced at once and again a second later.
    pub fn update(&self, service: Advertised) {
        *self.inner.service.lock().unwrap_or_else(|e| e.into_inner()) = service;
        let now = Instant::now();
        *self
            .inner
            .announce
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = vec![now, now + Duration::from_secs(1)];
    }
}

impl Drop for Responder {
    fn drop(&mut self) {
        self.inner
            .stop
            .store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        self.inner.send_announcement(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(out: &mut Vec<u8>, name: &[u8], kind: u16, body: &[u8]) {
        out.extend(name);
        out.extend(kind.to_be_bytes());
        out.extend((IN | 0x8000).to_be_bytes());
        out.extend(120u32.to_be_bytes());
        out.extend((body.len() as u16).to_be_bytes());
        out.extend(body);
    }

    /// A response as a responder sends it, with its names compressed by pointers.
    fn response(id: u16) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(id.to_be_bytes());
        out.extend(0x8400u16.to_be_bytes());
        out.extend([0, 0, 0, 1, 0, 0, 0, 3]);
        // The answer: _home-assistant._tcp.local PTR Home._home-assistant._tcp.local
        let service_at = out.len() as u16;
        let mut name = Vec::new();
        write_name(&mut name, HOME_ASSISTANT);
        let mut ptr_body = vec![4];
        ptr_body.extend(b"Home");
        ptr_body.extend((0xC000 | service_at).to_be_bytes());
        record(&mut out, &name, PTR, &ptr_body);
        // SRV and TXT of the instance, named by a pointer to the PTR's body.
        let instance_at = (out.len() - ptr_body.len()) as u16;
        let instance = (0xC000 | instance_at).to_be_bytes();
        let mut srv = vec![0, 0, 0, 0];
        srv.extend(8123u16.to_be_bytes());
        let mut host = Vec::new();
        write_name(&mut host, "homeassistant.local");
        srv.extend(&host);
        record(&mut out, &instance, SRV, &srv);
        record(
            &mut out,
            &instance,
            TXT,
            b"\x12location_name=Home\x0fversion=2026.12",
        );
        record(&mut out, &host, A, &[192, 0, 2, 7]);
        out
    }

    #[test]
    fn a_query_asks_for_each_service_with_the_unicast_bit() {
        let message = query(&[MQTT, HOME_ASSISTANT]);
        assert_eq!(&message[4..6], &[0, 2]);
        assert!(message.windows(5).any(|w| w == b"_mqtt"));
        let tail = &message[message.len() - 4..];
        assert_eq!(tail, &[0, 12, 0x80, 1]);
        assert!(parse(&message).unwrap().is_empty(), "a query is no answer");
    }

    #[test]
    fn a_compressed_response_gives_the_instance_its_host_port_texts_and_address() {
        let records = parse(&response(0)).unwrap();
        assert_eq!(records.len(), 4);
        let mut gathered = Gathered::default();
        gathered.add(&[MQTT, HOME_ASSISTANT], records);
        let found = gathered.services();
        assert_eq!(
            found,
            [Service {
                kind: HOME_ASSISTANT.into(),
                name: "Home".into(),
                host: "homeassistant.local".into(),
                port: 8123,
                addresses: vec![Ipv4Addr::new(192, 0, 2, 7)],
                texts: [
                    ("location_name".into(), "Home".into()),
                    ("version".into(), "2026.12".into())
                ]
                .into_iter()
                .collect(),
            }]
        );
        // Broken messages are errors, never a panic.
        let whole = response(0);
        for end in 0..whole.len() {
            let _ = parse(&whole[..end]);
        }
        let mut circle = whole.clone();
        // The A record's name (21 bytes, then 10 of type, class, TTL, length and 4 of address)
        // pointing at itself.
        let at = circle.len() - 35;
        circle[at] = 0xC0 | (at >> 8) as u8;
        circle[at + 1] = at as u8;
        assert!(parse(&circle).is_err());
    }

    #[test]
    fn browsing_gathers_the_answers_of_a_responder() {
        let responder = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = responder.local_addr().unwrap();
        let answering = std::thread::spawn(move || {
            let mut buffer = [0u8; 1500];
            let (n, from) = responder.recv_from(&mut buffer).unwrap();
            assert_eq!(&buffer[4..6], &[0, 1]);
            let _ = n;
            responder.send_to(&response(0), from).unwrap();
        });
        let found = browse_at(address, &[HOME_ASSISTANT], Duration::from_millis(400)).unwrap();
        answering.join().unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].name.as_str(), found[0].port), ("Home", 8123));
    }

    fn accessory() -> Advertised {
        Advertised {
            kind: HOMEKIT.into(),
            name: "Procerion PLC".into(),
            host: "procerion-0a0b0c.local".into(),
            port: 51826,
            texts: vec!["c#=1".into(), "sf=1".into(), "id=0A:0B:0C:0D:0E:0F".into()],
        }
    }

    fn receive(socket: &UdpSocket) -> Vec<Record> {
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut buffer = [0u8; 9000];
        let (n, _) = socket.recv_from(&mut buffer).unwrap();
        parse(&buffer[..n]).unwrap()
    }

    #[test]
    fn a_responder_answers_for_its_service_and_announces_changes() {
        let listener = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let responder =
            Responder::start_on(socket, listener.local_addr().unwrap(), accessory()).unwrap();
        // It announces itself when it starts: the instance, its host, port, texts and address.
        let announced = receive(&listener);
        assert!(announced
            .iter()
            .any(|r| r.data == Data::Ptr("Procerion PLC._hap._tcp.local".into())));
        assert!(announced
            .iter()
            .any(|r| r.data == Data::A(Ipv4Addr::LOCALHOST)));
        // A one-shot query from another port gets the answer there, with its question.
        let found = browse_at(
            responder.local_addr().unwrap(),
            &[HOMEKIT],
            Duration::from_millis(400),
        )
        .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Procerion PLC");
        assert_eq!(found[0].host, "procerion-0a0b0c.local");
        assert_eq!(found[0].port, 51826);
        assert_eq!(found[0].addresses, [Ipv4Addr::LOCALHOST]);
        assert_eq!(found[0].texts.get("sf").map(String::as_str), Some("1"));
        // A question for something else gets no answer.
        let asker = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        asker
            .send_to(&query(&[MQTT]), responder.local_addr().unwrap())
            .unwrap();
        asker
            .set_read_timeout(Some(Duration::from_millis(300)))
            .unwrap();
        let mut buffer = [0u8; 1500];
        assert!(asker.recv_from(&mut buffer).is_err());
        // New texts are announced.
        while listener
            .set_read_timeout(Some(Duration::from_millis(1500)))
            .is_ok()
            && listener.recv_from(&mut buffer).is_ok()
        {}
        let mut paired = accessory();
        paired.texts[1] = "sf=0".into();
        responder.update(paired);
        let announced = receive(&listener);
        assert!(announced
            .iter()
            .any(|r| matches!(&r.data, Data::Txt(t) if t.contains(&"sf=0".to_owned()))));
        // Dropping it says goodbye.
        while listener
            .set_read_timeout(Some(Duration::from_millis(1500)))
            .is_ok()
            && listener.recv_from(&mut buffer).is_ok()
        {}
        drop(responder);
        assert!(!receive(&listener).is_empty());
    }

    #[test]
    fn a_query_gives_its_id_and_questions_and_a_response_none() {
        let mut message = query(&[HOMEKIT]);
        message[0] = 0x12;
        message[1] = 0x34;
        let (id, asked) = questions(&message).unwrap();
        assert_eq!(id, 0x1234);
        assert_eq!(
            asked,
            [Question {
                name: HOMEKIT.into(),
                kind: PTR,
                unicast: true
            }]
        );
        assert!(questions(&response(0)).unwrap().1.is_empty());
        for end in 0..message.len() {
            let _ = questions(&message[..end]);
        }
        // A name with a dot stays one label.
        let mut dotted = accessory();
        dotted.name = "Hall 2.1".into();
        assert_eq!(dotted.instance(), "Hall 2 1._hap._tcp.local");
    }
}
