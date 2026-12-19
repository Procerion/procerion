//! A status page on the controller (runtime v0.23.0, `"status_page"` in the runtime
//! configuration): what the runtime does, for a look from a browser in the field without
//! Studio.
//!
//! - `GET /` – a page that refreshes itself every 5 s: version, state, program, tasks, I/O,
//!   helper processes and the last lines of the runtime's log.
//! - `GET /status.json` – the same as the control port's `runtime.status`, and the scan figures.
//!
//! With the control port's certificate (runtime v0.72.0) the page is served over HTTPS with the
//! same certificate, and follows a renewal; `"plaintext": true` keeps it on plain HTTP. A plain
//! `http://` request on the HTTPS port gets a redirect to the same page over HTTPS (v0.85.0).
//!
//! It only reads; nothing can be started, stopped or written from it. It is off unless
//! configured, and `allow` can name the browsers that may see it. The log is read from the file
//! the runtime's standard error goes to (Linux: `/proc/self/fd/2`), so the page adds nothing to
//! the controller's flash.
use crate::control::Controller;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_CONNECTIONS: usize = 4;

/// `status_page` in the runtime configuration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusPageConfig {
    /// Address and port, for example `0.0.0.0:8080`.
    pub listen: String,
    /// The browsers that may see the page; empty (default): any.
    #[serde(default)]
    pub allow: Vec<IpAddr>,
    /// Lines of the log on the page (default 40, at most 500; 0 shows none).
    #[serde(default = "default_lines")]
    pub log_lines: usize,
    /// Plain HTTP even when the runtime has a certificate (runtime v0.72.0; default: HTTPS
    /// whenever the control port has TLS).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plaintext: bool,
}

fn default_lines() -> usize {
    40
}

impl StatusPageConfig {
    pub fn check(&self) -> Result<(), String> {
        if self.log_lines > 500 {
            return Err("status_page.log_lines must be 0–500".into());
        }
        Ok(())
    }
}

/// The running page; dropping it stops it (runtime v0.24.0: a deploy may change it).
pub struct Page {
    pub address: SocketAddr,
    /// Served over HTTPS.
    pub tls: bool,
    pub config: StatusPageConfig,
    stop: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Page {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Starts the page; it serves until the handle is dropped. It holds the controller weakly.
pub fn start(
    config: StatusPageConfig,
    controller: std::sync::Weak<Controller>,
    started: Instant,
    certificates: Option<Arc<crate::certificate::Store>>,
) -> Result<Page, String> {
    let certificates = certificates.filter(|store| !config.plaintext && store.server_config().is_some());
    let tls = certificates.is_some();
    let listener = TcpListener::bind(&config.listen).map_err(|e| format!("status_page {}: {e}", config.listen))?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let open = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let settings = config.clone();
    let stopped = stop.clone();
    let thread = std::thread::Builder::new()
        .name("procerion-status-page".into())
        .spawn(move || {
            while !stopped.load(Ordering::SeqCst) {
                let stream = match listener.accept() {
                    Ok((stream, _)) => stream,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(50));
                        continue;
                    }
                    Err(_) => continue,
                };
                let _ = stream.set_nonblocking(false);
                let Some(controller) = controller.upgrade() else { return };
                let allowed = config.allow.is_empty() || stream.peer_addr().is_ok_and(|p| config.allow.contains(&p.ip()));
                if !allowed || open.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
                    continue;
                }
                open.fetch_add(1, Ordering::SeqCst);
                let (controller, open, config) = (controller.clone(), open.clone(), config.clone());
                // The setup now, so a renewed certificate reaches the next browser.
                let tls = certificates.as_ref().and_then(|store| store.server_config());
                let _ = std::thread::Builder::new().name("procerion-status-client".into()).spawn(move || {
                    let _ = match tls {
                        // A browser that asks with plain http:// is sent on to https://, instead
                        // of getting the TLS alert that shows as garbage.
                        Some(tls) => match speaks_tls(&stream) {
                            Ok(true) => secure(stream, tls).and_then(|mut s| serve(&mut s, &controller, &config, started)),
                            Ok(false) => redirect(stream),
                            Err(error) => Err(error),
                        },
                        None => {
                            let mut stream = stream;
                            stream
                                .set_read_timeout(Some(Duration::from_secs(5)))
                                .and_then(|()| stream.set_write_timeout(Some(Duration::from_secs(5))))
                                .and_then(|()| serve(&mut stream, &controller, &config, started))
                        }
                    };
                    open.fetch_sub(1, Ordering::SeqCst);
                });
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Page { address, tls, config: settings, stop, thread: Some(thread) })
}

/// Whether the browser starts with a TLS handshake (record type 22), looked at without taking
/// the byte, within five seconds.
fn speaks_tls(tcp: &TcpStream) -> std::io::Result<bool> {
    tcp.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut first = [0u8; 1];
    match tcp.peek(&mut first)? {
        0 => Err(std::io::ErrorKind::UnexpectedEof.into()),
        _ => Ok(first[0] == 0x16),
    }
}

/// Answers a plain HTTP request on the HTTPS port with a redirect to the same page over HTTPS.
/// The address comes from the request's `Host` (when it is a plain host name or address with an
/// optional port), otherwise from the address the browser reached.
fn redirect(mut tcp: TcpStream) -> std::io::Result<()> {
    tcp.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut request = Vec::new();
    let mut buffer = [0u8; 1024];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") && request.len() < 8192 {
        let n = tcp.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        request.extend_from_slice(&buffer[..n]);
    }
    let local = tcp.local_addr()?;
    let location = redirect_location(&String::from_utf8_lossy(&request), local);
    let body = format!("The status page is served over HTTPS: {location}\n");
    write!(
        tcp,
        "HTTP/1.1 301 Moved Permanently\r\nLocation: {location}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    tcp.flush()
}

/// `https://<host>/<path>` for a plain request: `Host` when it holds only the characters of a
/// host name, an address or a port, the path when it is a plain absolute path, else `/`.
fn redirect_location(request: &str, local: SocketAddr) -> String {
    let path = request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .filter(|p| p.starts_with('/') && !p.starts_with("//") && p.len() <= 256 && p.bytes().all(|b| b.is_ascii_graphic()))
        .unwrap_or("/");
    let host = request
        .lines()
        .skip(1)
        .find_map(|line| line.split_once(':').filter(|(name, _)| name.trim().eq_ignore_ascii_case("host")).map(|(_, v)| v.trim()))
        .filter(|h| {
            !h.is_empty() && h.len() <= 255 && h.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.:[]".contains(&b))
        })
        .map(str::to_string)
        .unwrap_or_else(|| local.to_string());
    format!("https://{host}{path}")
}

/// The TLS handshake on a browser's connection, within five seconds.
fn secure(
    tcp: TcpStream,
    config: Arc<rustls::ServerConfig>,
) -> std::io::Result<rustls::StreamOwned<rustls::ServerConnection, TcpStream>> {
    tcp.set_read_timeout(Some(Duration::from_secs(5)))?;
    tcp.set_write_timeout(Some(Duration::from_secs(5)))?;
    let connection = rustls::ServerConnection::new(config).map_err(std::io::Error::other)?;
    let mut stream = rustls::StreamOwned::new(connection, tcp);
    while stream.conn.is_handshaking() {
        stream.conn.complete_io(&mut stream.sock)?;
    }
    Ok(stream)
}

fn serve(stream: &mut (impl Read + Write), controller: &Controller, config: &StatusPageConfig, started: Instant) -> std::io::Result<()> {
    let mut request = Vec::new();
    let mut buffer = [0u8; 1024];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") && request.len() < 8192 {
        let n = stream.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        request.extend_from_slice(&buffer[..n]);
    }
    let line = String::from_utf8_lossy(&request);
    let mut parts = line.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let (status, kind, body) = match (method, path) {
        ("GET", "/") | ("GET", "/index.html") => ("200 OK", "text/html; charset=utf-8", page(controller, config, started)),
        ("GET", "/status.json") => ("200 OK", "application/json", status_json(controller, started).to_string()),
        ("GET", _) => ("404 Not Found", "text/plain; charset=utf-8", "Not found\n".into()),
        _ => ("405 Method Not Allowed", "text/plain; charset=utf-8", "Only GET\n".into()),
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body.as_bytes())?;
    stream.flush()
}

/// The status as JSON.
pub fn status_json(controller: &Controller, started: Instant) -> serde_json::Value {
    let scan = controller.scan_status();
    serde_json::json!({
        "status": controller.snapshot(),
        "program": controller.identity(),
        "fault": controller.fault(),
        "uptime_s": started.elapsed().as_secs(),
        "scan": scan.map(|s| serde_json::json!({
            "scans": s.scans, "cycle_ns": s.cycle_ns, "io": s.io, "io_errors": s.io_errors,
            "bus_errors": s.bus_errors, "overruns": s.overruns, "realtime": s.realtime,
            "max_ns": s.max_ns, "max_jitter_ns": s.max_jitter_ns,
        })),
    })
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn ms(ns: u64) -> String {
    format!("{:.3}", ns as f64 / 1e6)
}

fn duration(seconds: u64) -> String {
    let (d, h, m, s) = (seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    if d > 0 {
        format!("{d} d {h} h {m} min")
    } else if h > 0 {
        format!("{h} h {m} min")
    } else {
        format!("{m} min {s} s")
    }
}

/// The last `lines` lines of the file standard error goes to, if it is a file.
fn log_tail(lines: usize) -> Option<String> {
    if lines == 0 {
        return None;
    }
    #[cfg(target_os = "linux")]
    {
        let path = std::fs::read_link("/proc/self/fd/2").ok()?;
        let mut file = std::fs::File::open(&path).ok()?;
        let length = file.metadata().ok()?.len();
        let from = length.saturating_sub(64 * 1024);
        use std::io::Seek;
        file.seek(std::io::SeekFrom::Start(from)).ok()?;
        let mut text = String::new();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).ok()?;
        text.push_str(&String::from_utf8_lossy(&bytes));
        let all: Vec<&str> = text.lines().collect();
        let start = all.len().saturating_sub(lines);
        Some(all[start..].join("\n"))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// The page.
pub fn page(controller: &Controller, config: &StatusPageConfig, started: Instant) -> String {
    let snapshot = controller.snapshot();
    let scan = controller.scan_status();
    let state = format!("{:?}", snapshot.state);
    let (state_class, state_text) = match state.as_str() {
        "Running" => ("ok", "running"),
        "Stopped" => ("muted", "stopped"),
        "Empty" => ("muted", "no program"),
        "Error" => ("bad", "error"),
        _ => ("muted", "changing"),
    };
    let mut html = String::from(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <meta http-equiv=\"refresh\" content=\"5\"><title>Procerion runtime</title><style>\
         :root{--bg:#f6f7f9;--card:#fff;--text:#1c242d;--muted:#5b6774;--line:#d6dce2;--ok:#1c7030;--bad:#b11928}\
         @media (prefers-color-scheme:dark){:root{--bg:#0e1319;--card:#171d24;--text:#e1e9f2;--muted:#a1b0bf;--line:#3d4e60;--ok:#7fd58f;--bad:#ff8a8a}}\
         body{margin:0;background:var(--bg);color:var(--text);font:15px/1.45 system-ui,sans-serif}main{max-width:960px;margin:0 auto;padding:16px}\
         h1{font-size:20px;margin:0 0 4px}h2{font-size:15px;margin:0 0 8px}.card{background:var(--card);border:1px solid var(--line);border-radius:8px;padding:14px;margin:12px 0}\
         .muted{color:var(--muted)}.ok{color:var(--ok)}.bad{color:var(--bad)}table{border-collapse:collapse;width:100%}td,th{text-align:left;padding:4px 8px;border-bottom:1px solid var(--line)}\
         th{color:var(--muted);font-weight:500}pre{white-space:pre-wrap;word-break:break-all;font:12px/1.4 ui-monospace,monospace;margin:0;max-height:420px;overflow:auto}\
         .grid{display:grid;grid-template-columns:max-content 1fr;gap:4px 16px}</style></head><body><main>",
    );
    html.push_str(&format!(
        "<h1>Procerion runtime</h1><div class=\"muted\">{} · {} · up {}</div>",
        escape(&snapshot.version),
        escape(snapshot.target.as_deref().unwrap_or("")),
        duration(started.elapsed().as_secs())
    ));
    html.push_str("<section class=\"card\"><h2>Program</h2><div class=\"grid\">");
    html.push_str(&format!("<span class=\"muted\">State</span><span class=\"{state_class}\">● {state_text}</span>"));
    let identity = controller.identity();
    html.push_str(&format!(
        "<span class=\"muted\">Program</span><span>{}</span>",
        if identity.is_empty() { "—".into() } else { escape(&identity) }
    ));
    if let Some(fault) = controller.fault() {
        html.push_str(&format!("<span class=\"muted\">Fault</span><span class=\"bad\">{}</span>", escape(&fault)));
    }
    if let Some(scan) = &scan {
        html.push_str(&format!(
            "<span class=\"muted\">Cycle</span><span>{} ms · {} scans · {}</span>",
            ms(scan.cycle_ns),
            scan.scans,
            escape(&scan.realtime)
        ));
        let errors = if scan.io_errors + scan.bus_errors > 0 { "bad" } else { "ok" };
        html.push_str(&format!(
            "<span class=\"muted\">I/O</span><span>{} · <span class=\"{errors}\">{} I/O errors, {} bus errors</span></span>",
            escape(&scan.io),
            scan.io_errors,
            scan.bus_errors
        ));
    }
    html.push_str("</div></section>");
    if !snapshot.tasks.is_empty() {
        html.push_str("<section class=\"card\"><h2>Tasks</h2><table><tr><th>Task</th><th>Priority</th><th>Interval</th><th>Runs</th><th>Last ms</th><th>Longest ms</th><th>Overruns</th></tr>");
        for task in &snapshot.tasks {
            let interval = if task.period_ns == 0 { "—".to_string() } else { format!("{} ms", ms(task.period_ns)) };
            let overruns = if task.overruns > 0 { "bad" } else { "" };
            html.push_str(&format!(
                "<tr><td>{}{}</td><td>{}</td><td>{interval}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"{overruns}\">{}</td></tr>",
                escape(&task.name),
                if task.bus { " · I/O" } else { "" },
                task.priority,
                task.runs,
                ms(task.last_ns),
                ms(task.max_ns),
                task.overruns
            ));
        }
        html.push_str("</table></section>");
    }
    if !snapshot.services.is_empty() {
        html.push_str("<section class=\"card\"><h2>Helper processes</h2><table><tr><th>Name</th><th>State</th><th>Restarts</th><th>Message</th></tr>");
        for service in &snapshot.services {
            let state = format!("{:?}", service.state);
            let class = if state == "Running" { "ok" } else { "bad" };
            html.push_str(&format!(
                "<tr><td>{}</td><td class=\"{class}\">{}</td><td>{}</td><td>{}</td></tr>",
                escape(&service.name),
                escape(&state.to_ascii_lowercase()),
                service.restarts,
                escape(&service.message)
            ));
        }
        html.push_str("</table></section>");
    }
    if !snapshot.drivers.is_empty() {
        drivers_table(&mut html, &snapshot.drivers);
    }
    let buses: Vec<_> = snapshot.io.iter().chain(&snapshot.remote_io).collect();
    if !buses.is_empty() {
        bus_table(&mut html, &buses);
    }
    if let Some(log) = log_tail(config.log_lines) {
        html.push_str(&format!(
            "<section class=\"card\"><h2>Log</h2><pre>{}</pre></section>",
            escape(&log)
        ));
    }
    html.push_str("<div class=\"muted\">Read only · refreshes every 5 s · <a href=\"/status.json\">status.json</a></div></main></body></html>");
    html
}

/// The bus drivers beside the runtime: name with its protocols, version, and whether it runs
/// a bus of the program now.
fn drivers_table(html: &mut String, drivers: &[plc_runtime_client::DriverStatus]) {
    html.push_str("<section class=\"card\"><h2>Bus drivers</h2><table><tr><th>Driver</th><th>Version</th><th>Protocols</th><th>State</th></tr>");
    for driver in drivers {
        let state = if driver.running { "<span class=\"ok\">running</span>" } else { "<span class=\"muted\">installed</span>" };
        let name = if driver.description.is_empty() {
            escape(&driver.name)
        } else {
            format!("{} <span class=\"muted\">{}</span>", escape(&driver.name), escape(&driver.description))
        };
        html.push_str(&format!(
            "<tr><td>{name}</td><td>{}</td><td>{}</td><td>{state}</td></tr>",
            escape(&driver.version),
            escape(&driver.protocols.join(", "))
        ));
    }
    html.push_str("</table></section>");
}

/// The I/O buses: name and kind, address, state with its message, and the module count.
fn bus_table(html: &mut String, buses: &[&plc_runtime_client::IoBus]) {
    html.push_str("<section class=\"card\"><h2>I/O buses</h2><table><tr><th>Bus</th><th>Address</th><th>State</th><th>Modules</th></tr>");
    for bus in buses {
        // A bus run by a driver (EtherCAT, …) finds its devices itself and reports no
        // module list: no count rather than 0.
        let modules = if bus.modules.is_empty() { "—".to_string() } else { bus.modules.len().to_string() };
        let kind = match &bus.name {
            Some(name) if name != &bus.kind => format!("{} <span class=\"muted\">{}</span>", escape(name), escape(&bus.kind)),
            _ => escape(&bus.kind),
        };
        let state = match bus.state.as_deref() {
            Some(state) => {
                let class = if state == "online" { "ok" } else { "bad" };
                let message = bus.message.as_deref().filter(|m| !m.is_empty()).map(|m| format!(" · {}", escape(m))).unwrap_or_default();
                format!("<span class=\"{class}\">{}</span>{message}", escape(state))
            }
            None => "—".to_string(),
        };
        html.push_str(&format!(
            "<tr><td>{kind}</td><td>{}</td><td>{state}</td><td>{modules}</td></tr>",
            escape(bus.address.as_deref().unwrap_or(""))
        ));
    }
    html.push_str("</table></section>");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::SimulatedIo;
    use crate::program::fake::FakeProgram;
    use crate::program::Task;
    use crate::scan::Scanner;

    fn controller() -> Arc<Controller> {
        let program = FakeProgram::new(
            vec![Task { name: "Main<x>".into(), interval_ns: 10_000_000 }],
            vec![("Main.Count", "DINT", None)],
            Box::new(|_, _| {}),
        );
        let (io, _) = SimulatedIo::new(16);
        let scanner = Scanner::new(Box::new(program), Box::new(io), None, None).unwrap();
        Arc::new(Controller::new(scanner, None, true))
    }

    fn get(address: SocketAddr, path: &str) -> String {
        let mut stream = TcpStream::connect(address).unwrap();
        write!(stream, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }

    #[test]
    fn the_bus_drivers_are_listed_with_their_versions() {
        let mut html = String::new();
        drivers_table(
            &mut html,
            &[
                plc_runtime_client::DriverStatus {
                    name: "profinet".into(),
                    version: "0.8.0".into(),
                    protocols: vec!["profinet".into()],
                    description: "PROFINET <IO> controller".into(),
                    running: true,
                },
                plc_runtime_client::DriverStatus { name: "ethercat".into(), version: "0.4.0".into(), ..Default::default() },
            ],
        );
        assert!(html.contains("<td>profinet <span class=\"muted\">PROFINET &lt;IO&gt; controller</span></td><td>0.8.0</td><td>profinet</td><td><span class=\"ok\">running</span>"));
        assert!(html.contains("<td>ethercat</td><td>0.4.0</td><td></td><td><span class=\"muted\">installed</span>"));
    }

    #[test]
    fn a_driver_bus_shows_its_state_and_no_module_count() {
        let bus = |value: serde_json::Value| serde_json::from_value::<plc_runtime_client::IoBus>(value).unwrap();
        let module = |position: u16, label: &str| serde_json::json!({"position": position, "label": label, "input_offset_bits": 0, "output_offset_bits": 0, "input_bits": 0, "output_bits": 0});
        let kbus = bus(serde_json::json!({"kind": "kbus", "modules": [module(1, "750-459"), module(2, "750-530")]}));
        let ethercat = bus(serde_json::json!({"kind": "ethercat", "modules": [], "name": "BECKHOFF_BK1120_2", "state": "online"}));
        let coupler = bus(serde_json::json!({"kind": "modbus", "modules": [], "address": "192.168.10.225:502", "state": "lost", "message": "no answer <in time>"}));
        let mut html = String::new();
        bus_table(&mut html, &[&kbus, &ethercat, &coupler]);
        assert!(html.contains("<tr><td>kbus</td><td></td><td>—</td><td>2</td></tr>"), "{html}");
        assert!(html.contains("<td>BECKHOFF_BK1120_2 <span class=\"muted\">ethercat</span></td><td></td><td><span class=\"ok\">online</span></td><td>—</td>"), "{html}");
        assert!(html.contains("<span class=\"bad\">lost</span> · no answer &lt;in time&gt;</td><td>—</td>"), "{html}");
    }

    #[test]
    fn the_page_and_the_json_show_the_running_program() {
        let controller = controller();
        std::thread::sleep(Duration::from_millis(50));
        let config = StatusPageConfig { listen: "127.0.0.1:0".into(), allow: Vec::new(), log_lines: 10, plaintext: false };
        let page_server = start(config, Arc::downgrade(&controller), Instant::now(), None).unwrap();
        let address = page_server.address;
        let page = get(address, "/");
        assert!(page.starts_with("HTTP/1.1 200 OK"), "{page}");
        assert!(page.contains("● running"), "{page}");
        assert!(page.contains("Main&lt;x&gt;"), "names are escaped");
        assert!(page.contains("http-equiv=\"refresh\""));
        let json = get(address, "/status.json");
        let body = json.split("\r\n\r\n").nth(1).unwrap();
        let value: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(value["status"]["state"], "RUNNING");
        assert!(value["scan"]["scans"].as_u64().unwrap() > 0);
        assert!(get(address, "/nothing").starts_with("HTTP/1.1 404"));
        let mut stream = TcpStream::connect(address).unwrap();
        write!(stream, "POST / HTTP/1.1\r\n\r\n").unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 405"), "only reading");
        controller.stop().unwrap();
    }

    /// With the control port's certificate the page is HTTPS with the same certificate, and a
    /// renewal reaches the next browser; `plaintext` keeps it on HTTP.
    #[test]
    fn with_the_control_certificate_the_page_is_https() {
        let dir = tempfile::tempdir().unwrap();
        crate::certificate::issue(dir.path(), &["localhost".into()]).unwrap();
        let store = Arc::new(
            crate::certificate::Store::open(
                dir.path(),
                Some((std::path::Path::new("server.pem"), std::path::Path::new("server.key"))),
            )
            .unwrap(),
        );
        let controller = controller();
        let config = StatusPageConfig { listen: "127.0.0.1:0".into(), allow: Vec::new(), log_lines: 0, plaintext: false };
        let page = start(config.clone(), Arc::downgrade(&controller), Instant::now(), Some(store.clone())).unwrap();
        assert!(page.tls);
        let ca = std::fs::read(dir.path().join("ca.pem")).unwrap();
        let fetch = |ca: &[u8]| {
            let mut roots = rustls::RootCertStore::empty();
            for der in rustls_pemfile_certs(ca) {
                roots.add(der).unwrap();
            }
            let client = rustls::ClientConfig::builder().with_root_certificates(roots).with_no_client_auth();
            let name = rustls::pki_types::ServerName::try_from("localhost").unwrap();
            let connection = rustls::ClientConnection::new(Arc::new(client), name).unwrap();
            let mut stream = rustls::StreamOwned::new(connection, TcpStream::connect(page.address).unwrap());
            write!(stream, "GET /status.json HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
            let mut answer = String::new();
            let _ = stream.read_to_string(&mut answer);
            answer
        };
        assert!(fetch(&ca).starts_with("HTTP/1.1 200"), "over TLS with the runtime's CA");
        // Plain HTTP gets no page, but is sent on to the same page over HTTPS.
        let mut plain = TcpStream::connect(page.address).unwrap();
        plain.set_read_timeout(Some(Duration::from_secs(6))).unwrap();
        let _ = write!(plain, "GET /status.json HTTP/1.1\r\nHost: localhost:{}\r\n\r\n", page.address.port());
        let mut answer = String::new();
        let _ = plain.read_to_string(&mut answer);
        assert!(answer.starts_with("HTTP/1.1 301"), "{answer}");
        assert!(answer.contains(&format!("\r\nLocation: https://localhost:{}/status.json\r\n", page.address.port())), "{answer}");
        assert!(fetch(&ca).starts_with("HTTP/1.1 200"), "the redirect leaves the page working");
        // A renewal from the same CA is served to the next browser.
        let before = std::fs::read(dir.path().join("server.pem")).unwrap();
        store
            .renew(&plc_runtime_client::certificate::RenewRequest { hosts: vec!["localhost".into()], days: Some(30) }, "test")
            .unwrap();
        assert_ne!(before, std::fs::read(dir.path().join("server.pem")).unwrap());
        assert!(fetch(&ca).starts_with("HTTP/1.1 200"));
        drop(page);
        let plain_page = start(StatusPageConfig { plaintext: true, ..config }, Arc::downgrade(&controller), Instant::now(), Some(store)).unwrap();
        assert!(!plain_page.tls);
        assert!(get(plain_page.address, "/status.json").starts_with("HTTP/1.1 200"));
    }

    fn rustls_pemfile_certs(pem: &[u8]) -> Vec<rustls::pki_types::CertificateDer<'static>> {
        use rustls::pki_types::pem::PemObject;
        rustls::pki_types::CertificateDer::pem_slice_iter(pem).map(|c| c.unwrap()).collect()
    }

    #[test]
    fn a_browser_not_allowed_gets_nothing() {
        let config = StatusPageConfig { listen: "127.0.0.1:0".into(), allow: vec!["192.0.2.1".parse().unwrap()], log_lines: 0, plaintext: false };
        let controller = controller();
        let page = start(config, Arc::downgrade(&controller), Instant::now(), None).unwrap();
        let mut stream = TcpStream::connect(page.address).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let _ = write!(stream, "GET / HTTP/1.1\r\n\r\n");
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer);
        assert!(answer.is_empty());
        assert_eq!(duration(90_061), "1 d 1 h 1 min");
    }

    #[test]
    fn a_plain_request_is_sent_to_the_same_page_over_https() {
        let local: SocketAddr = "192.0.2.7:8080".parse().unwrap();
        let ask = |request: &str| redirect_location(request, local);
        assert_eq!(ask("GET / HTTP/1.1\r\nHost: plc:8080\r\n\r\n"), "https://plc:8080/");
        assert_eq!(ask("GET /status.json HTTP/1.1\r\nhost: [::1]:8080\r\n\r\n"), "https://[::1]:8080/status.json");
        // Without a usable Host, the address the browser reached.
        assert_eq!(ask("GET / HTTP/1.1\r\n\r\n"), "https://192.0.2.7:8080/");
        assert_eq!(ask("GET / HTTP/1.1\r\nHost: evil.example/x?\r\n\r\n"), "https://192.0.2.7:8080/");
        // Nothing but a plain absolute path is carried over.
        assert_eq!(ask("GET //evil.example HTTP/1.1\r\nHost: plc\r\n\r\n"), "https://plc/");
        assert_eq!(ask("GET http://x/ HTTP/1.1\r\nHost: plc\r\n\r\n"), "https://plc/");
        assert_eq!(ask(""), "https://192.0.2.7:8080/");
    }
}
