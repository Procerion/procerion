//! `procerion-knx-gateway --config knx-gateway.json [--create]`
//!
//! Runs the KNX gateway: KNXnet/IP on one side, the signal bus on the other. `--create` creates
//! the bus regions from the layout first (for lab use without a supervisor). On SIGINT or SIGTERM
//! (Unix) it closes the KNX tunnel with DISCONNECT_REQUEST before it ends, so the interface frees
//! the tunnel at once and a restarted gateway can connect again without waiting for a timeout.
use procerion_bus::{create_all, Layout, Published, Reader, Writer};
use procerion_knx::cemi::Frame;
use procerion_knx::client::{RoutingClient, TunnelClient};
use procerion_knx::tunnel::Event;
use procerion_knx_gateway::{Config, Gateway, KnxLink, Telegram};
use std::net::{Ipv4Addr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Set by SIGINT/SIGTERM; the main loop then closes the tunnel and ends.
static STOP: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn on_stop_signal(_: libc::c_int) {
    // Only an atomic store: async-signal-safe.
    STOP.store(true, Ordering::SeqCst);
}

fn install_stop_handler() {
    #[cfg(unix)]
    // SAFETY: the handler only stores to an atomic.
    unsafe {
        let handler = on_stop_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
        libc::signal(libc::SIGTERM, handler);
        libc::signal(libc::SIGINT, handler);
    }
}

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// How often the output group is read.
const OUTPUT_POLL: Duration = Duration::from_millis(20);

enum Link {
    Tunnel(Box<TunnelClient>),
    Routing(RoutingClient),
}

impl Link {
    fn open(link: &KnxLink) -> Result<Self, String> {
        match link {
            KnxLink::Tunnel(host) => {
                let with_port = if host.contains(':') {
                    host.clone()
                } else {
                    format!("{host}:{}", procerion_knx::knxip::PORT)
                };
                let server = with_port
                    .to_socket_addrs()
                    .map_err(|e| format!("{host}: {e}"))?
                    .find_map(|a| match a {
                        std::net::SocketAddr::V4(v4) => Some(v4),
                        _ => None,
                    })
                    .ok_or_else(|| format!("{host}: no IPv4 address"))?;
                Ok(Link::Tunnel(Box::new(TunnelClient::open(server)?)))
            }
            KnxLink::Routing(interface) => {
                let interface: Ipv4Addr = interface
                    .parse()
                    .map_err(|e| format!("routing interface {interface}: {e}"))?;
                Ok(Link::Routing(RoutingClient::open(interface)?))
            }
        }
    }

    fn send(&mut self, frame: Frame) -> Result<(), String> {
        match self {
            Link::Tunnel(client) => client.send(frame),
            Link::Routing(client) => client.send(frame),
        }
    }

    fn run(&mut self, wait: Duration) -> Result<Vec<Event>, String> {
        match self {
            Link::Tunnel(client) => client.run(wait),
            Link::Routing(client) => Ok(client
                .receive(wait)?
                .map(Event::Telegram)
                .into_iter()
                .collect()),
        }
    }

    fn connected(&self) -> bool {
        match self {
            Link::Tunnel(client) => client.is_connected(),
            Link::Routing(_) => true,
        }
    }

    /// Frees the tunnel on the interface (routing has nothing to close).
    fn close(self) {
        if let Link::Tunnel(client) = self {
            client.close();
        }
    }
}

fn log(message: &str) {
    eprintln!("procerion-knx-gateway: {message}");
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut config_path: Option<PathBuf> = None;
    let mut create = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => config_path = Some(args.next().ok_or("--config needs a path")?.into()),
            "--create" => create = true,
            "--version" => {
                println!("procerion-knx-gateway {VERSION}");
                return Ok(());
            }
            _ => {
                return Err(
                    "usage: procerion-knx-gateway --config knx-gateway.json [--create]".into(),
                )
            }
        }
    }
    let config_path = config_path.ok_or("give --config knx-gateway.json")?;
    let config = Config::load(&config_path)?;
    let base = config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let layout_path = base.join(&config.bus.layout);
    let layout_text = std::fs::read_to_string(&layout_path)
        .map_err(|e| format!("{}: {e}", layout_path.display()))?;
    let layout = Layout::parse(layout_text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("{}: {e}", layout_path.display()))?;
    let mut gateway = Gateway::new(&config, &layout)?;
    let dir = base.join(&config.bus.dir);
    if create {
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        create_all(&dir, &layout).map_err(|e| format!("bus regions: {e}"))?;
    }
    let mut writer = match &gateway.input_group {
        Some(group) if gateway.has_inputs() => Some(
            Writer::open(&dir, &layout, group, &gateway.owner)
                .map_err(|e| format!("input group {group}: {e}"))?,
        ),
        _ => None,
    };
    let mut reader = match &gateway.output_group {
        Some(group) if gateway.has_outputs() => Some(
            Reader::open(&dir, &layout, group).map_err(|e| format!("output group {group}: {e}"))?,
        ),
        _ => None,
    };
    let period = writer
        .as_ref()
        .map(|w| Duration::from_millis(w.layout().group.period_ms))
        .unwrap_or(Duration::from_secs(1));

    log(&format!("{VERSION} started"));
    install_stop_handler();
    let mut link = Link::open(&config.knx)?;
    if matches!(link, Link::Routing(_)) {
        for frame in gateway.start_reads() {
            link.send(frame)?;
        }
    }
    let mut last_refresh = Instant::now() - period;
    let mut last_poll = Instant::now() - OUTPUT_POLL;
    let mut was_connected = link.connected();
    loop {
        if STOP.load(Ordering::SeqCst) {
            link.close();
            log("stopped; KNX tunnel closed");
            return Ok(());
        }
        let mut telegram = Telegram::default();
        for event in link.run(Duration::from_millis(10))? {
            match event {
                Event::Connected { channel, address } => {
                    let address = address
                        .map(|a| procerion_knx::IndividualAddress(a).to_string())
                        .unwrap_or_else(|| "?".into());
                    log(&format!(
                        "KNX connected (channel {channel}, address {address})"
                    ));
                    for frame in gateway.start_reads() {
                        link.send(frame)?;
                    }
                    gateway.resend_outputs();
                }
                Event::Disconnected { reason } => log(&format!("KNX disconnected: {reason}")),
                Event::Dropped(n) => log(&format!("{n} KNX telegrams dropped")),
                Event::BusStatus { ok: false } => log(
                    "KNX interface reports a fault on its KNX bus connection (check bus voltage and the line); the tunnel stays open",
                ),
                Event::BusStatus { ok: true } => log("KNX interface reports its KNX bus connection works again"),
                Event::Confirmed {
                    frame,
                    failed: true,
                } => log(&format!("KNX could not send to {}", frame.destination)),
                Event::Telegram(frame) => {
                    let t = gateway.telegram(&frame);
                    telegram.values.extend(t.values);
                    telegram.replies.extend(t.replies);
                    telegram.errors.extend(t.errors);
                }
                Event::Confirmed { .. } => {}
            }
        }
        let now = Instant::now();
        let connected = link.connected();
        if let (Some(reader), true) = (&mut reader, connected) {
            if now.duration_since(last_poll) >= OUTPUT_POLL {
                last_poll = now;
                let sample = reader.read().map_err(|e| format!("output group: {e}"))?;
                let t = gateway.outputs(reader.layout(), &sample, now);
                telegram.replies.extend(t.replies);
                telegram.errors.extend(t.errors);
            }
        }
        for frame in telegram.replies {
            if let Err(e) = link.send(frame) {
                log(&e);
            }
        }
        for error in telegram.errors {
            log(&error);
        }
        if let Some(writer) = &mut writer {
            let quality = if connected {
                Published::Good
            } else {
                Published::Bad
            };
            if !telegram.values.is_empty() {
                writer.publish(quality, |p| {
                    for (signal, value) in &telegram.values {
                        p.set(signal, value.clone())?;
                    }
                    Ok(())
                })?;
                last_refresh = now;
            } else if now.duration_since(last_refresh) >= period || connected != was_connected {
                writer.refresh(quality)?;
                last_refresh = now;
            }
        }
        was_connected = connected;
    }
}

fn main() {
    if let Err(e) = run() {
        log(&e);
        std::process::exit(1);
    }
}
