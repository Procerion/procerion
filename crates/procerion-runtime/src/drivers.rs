//! Bus drivers beside the runtime (runtime v0.12.0): processes of their own for the protocols
//! the runtime does not drive itself (EtherCAT, later EtherNet/IP and BACnet), installed in
//! `drivers/<name>/` with a `driver.toml` (the `procerion-driver` contract). The runtime
//! announces their protocols in `capabilities.fieldbus` and hands `bus.scan` to them.
//!
//! A driver gets a clean environment: the runtime's own secrets (its password, JWT keys) are
//! never passed on; only `PATH`, what Windows needs to start a process, and the driver's own
//! `PROCERION_<NAME>_*` settings.
use plc_runtime_client::bus::{ScanRequest, ScanResult};
use procerion_driver::{parse_line, Event, Installed, Request};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

/// How long a driver may take to say hello.
const HELLO: Duration = Duration::from_secs(5);
/// How long a scan may take.
const SCAN: Duration = Duration::from_secs(20);

/// The drivers this runtime found at start, for the program packages it loads.
static INSTALLED: RwLock<Vec<Installed>> = RwLock::new(Vec::new());
/// The protocols whose bus a driver is running now (a scan would disturb it).
static RUNNING: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// The largest part of the image one driven bus may have, each way.
const AREA: u32 = 1486;

/// Whether an installed driver runs `protocol`.
pub fn installed_for(protocol: &str) -> bool {
    let installed = INSTALLED.read().unwrap_or_else(|e| e.into_inner());
    procerion_driver::for_protocol(&installed, protocol).is_some()
}

/// The drivers found by the last [`discover`].
pub fn installed() -> Vec<Installed> {
    INSTALLED.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The drivers for `runtime.status` (plugin API v1.29): each with its version and whether it
/// runs a bus of the program now.
pub fn statuses(installed: &[Installed]) -> Vec<plc_runtime_client::DriverStatus> {
    let running = RUNNING.lock().unwrap_or_else(|e| e.into_inner()).clone();
    installed
        .iter()
        .map(|driver| plc_runtime_client::DriverStatus {
            name: driver.manifest.name.clone(),
            version: driver.manifest.version.clone(),
            protocols: driver.manifest.protocols.clone(),
            description: driver.manifest.description.clone(),
            running: driver.manifest.protocols.iter().any(|p| running.contains(p)),
        })
        .collect()
}

fn installed_driver(protocol: &str) -> Option<Installed> {
    let installed = INSTALLED.read().unwrap_or_else(|e| e.into_inner());
    procerion_driver::for_protocol(&installed, protocol).cloned()
}

/// The drivers installed in `root`; problems are logged, never fatal. The runtime uses them
/// from now on.
pub fn discover(root: &std::path::Path) -> Vec<Installed> {
    let found = list(root);
    *INSTALLED.write().unwrap_or_else(|e| e.into_inner()) = found.clone();
    found
}

/// The drivers in `root`, logged.
fn list(root: &std::path::Path) -> Vec<Installed> {
    let (found, problems) = procerion_driver::discover(root);
    for problem in problems {
        eprintln!("drivers: {problem}");
    }
    for driver in &found {
        eprintln!(
            "drivers: {} {} for {}",
            driver.manifest.name,
            driver.manifest.version,
            driver.manifest.protocols.join(", ")
        );
    }
    found
}

/// A running driver process.
struct Running {
    child: Child,
    stdin: ChildStdin,
    events: Receiver<Result<Event, String>>,
    name: String,
}

impl Running {
    fn start(driver: &Installed) -> Result<Self, String> {
        let name = driver.manifest.name.clone();
        // Absolute, because the driver starts in its own folder: on Unix a relative program
        // path would be looked up from there (./drivers/x/./drivers/x/program).
        let program = std::path::absolute(&driver.program).unwrap_or_else(|_| driver.program.clone());
        let mut command = Command::new(&program);
        command.env_clear();
        let own = format!("PROCERION_{}_", name.to_ascii_uppercase().replace('-', "_"));
        for (key, value) in std::env::vars_os() {
            let key_text = key.to_string_lossy();
            if key_text.eq_ignore_ascii_case("PATH")
                || key_text.eq_ignore_ascii_case("SYSTEMROOT")
                || key_text.starts_with(&own)
            {
                command.env(&key, value);
            }
        }
        if let Some(dir) = program.parent() {
            command.current_dir(dir);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("{name}: could not start {}: {e}", program.display()))?;
        let stdin = child.stdin.take().ok_or("no stdin")?;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let (sender, events) = mpsc::channel();
        std::thread::Builder::new()
            .name(format!("driver-{name}"))
            .spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let event = match line {
                        Ok(line) if line.trim().is_empty() => continue,
                        Ok(line) => parse_line::<Event>(&line),
                        Err(error) => Err(error.to_string()),
                    };
                    if sender.send(event).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        let mut running = Self { child, stdin, events, name };
        match running.next(HELLO)? {
            Event::Hello { contract, .. } if contract == procerion_driver::CONTRACT => Ok(running),
            Event::Hello { contract, .. } => Err(format!("{}: driver contract {contract} is not supported", running.name)),
            other => Err(format!("{}: expected hello, got {other:?}", running.name)),
        }
    }

    fn next(&mut self, timeout: Duration) -> Result<Event, String> {
        match self.events.recv_timeout(timeout) {
            Ok(Ok(event)) => Ok(event),
            Ok(Err(error)) => Err(format!("{}: {error}", self.name)),
            Err(mpsc::RecvTimeoutError::Timeout) => Err(format!("{}: no answer", self.name)),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(format!("{}: the driver stopped", self.name)),
        }
    }

    fn send(&mut self, request: &Request) -> Result<(), String> {
        writeln!(self.stdin, "{}", request.line())
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("{}: {e}", self.name))
    }
}

/// A bus a driver runs, as one of the scan loop's I/O sources: the driver process, and the
/// shared process image it writes inputs to and reads outputs from.
pub struct DriverIo {
    _running: Running,
    image: Arc<procerion_driver::image::SharedImage>,
    path: std::path::PathBuf,
    protocol: String,
    /// The bus's first device, as the status names the bus.
    device: String,
    status: Arc<Mutex<Option<String>>>,
    /// The bus's alarms not yet taken by the scan loop, for the scope.
    events: Arc<Mutex<std::collections::VecDeque<String>>>,
}

/// Alarms kept for the scan loop at most; older ones are dropped.
const MAX_EVENTS: usize = 64;

/// Where images go: shared memory on Linux, the temporary directory elsewhere.
fn image_dir() -> std::path::PathBuf {
    let shm = std::path::Path::new("/dev/shm");
    let base = if shm.is_dir() { shm.to_path_buf() } else { std::env::temp_dir() };
    base.join("procerion-drivers")
}

impl DriverIo {
    /// Starts the driver for `protocol` with `bus` (from `fieldbus.json`).
    pub fn open(protocol: &str, bus: &serde_json::Value) -> Result<Self, String> {
        let driver = installed_driver(protocol)
            .ok_or_else(|| format!("no driver for {protocol} is installed"))?;
        let dir = image_dir();
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let path = dir.join(format!("{protocol}-{}.img", std::process::id()));
        let image = Arc::new(procerion_driver::image::SharedImage::create(&path, AREA, AREA)?);
        let mut running = Running::start(&driver)?;
        running.send(&Request::Start {
            bus: bus.clone(),
            image: procerion_driver::ImageAt { path: path.clone(), inputs: AREA, outputs: AREA },
        })?;
        // The driver's status lines, for the runtime's status and log.
        let status = Arc::new(Mutex::new(None));
        let lines = std::mem::replace(&mut running.events, mpsc::channel().1);
        let events = Arc::new(Mutex::new(std::collections::VecDeque::new()));
        let (log, shared, alarms) = (format!("driver {}", driver.manifest.name), status.clone(), events.clone());
        std::thread::Builder::new()
            .name(format!("{protocol}-status"))
            .spawn(move || {
                while let Ok(event) = lines.recv() {
                    match event {
                        Ok(Event::Status { state, message }) => {
                            eprintln!("{log}: {state}{}", message.as_deref().map(|m| format!(": {m}")).unwrap_or_default());
                            *shared.lock().unwrap_or_else(|e| e.into_inner()) = message.or(Some(state));
                        }
                        Ok(Event::Error { message }) => {
                            eprintln!("{log}: {message}");
                            *shared.lock().unwrap_or_else(|e| e.into_inner()) = Some(message);
                        }
                        Ok(Event::Alarm { device, text, raised }) => {
                            eprintln!("{log}: alarm {device}: {text}");
                            let mut list = alarms.lock().unwrap_or_else(|e| e.into_inner());
                            if list.len() >= MAX_EVENTS {
                                list.pop_front();
                            }
                            list.push_back(format!("{}{device}: {text}", if raised { "" } else { "gone: " }));
                        }
                        Ok(_) => {}
                        Err(error) => eprintln!("{log}: {error}"),
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        RUNNING.lock().unwrap_or_else(|e| e.into_inner()).push(protocol.to_owned());
        let device = bus["devices"][0]["name"].as_str().unwrap_or(protocol).to_owned();
        Ok(Self { _running: running, image, path, protocol: protocol.to_owned(), device, status, events })
    }
}

impl Drop for DriverIo {
    fn drop(&mut self) {
        let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = running.iter().position(|p| *p == self.protocol) {
            running.remove(at);
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

impl crate::io::IoAdapter for DriverIo {
    fn read_inputs(&mut self, inputs: &mut [u8]) {
        // While the driver writes, the last inputs stay.
        self.image.read_inputs(inputs);
    }
    fn write_outputs(&mut self, outputs: &[u8]) {
        self.image.write_outputs(outputs);
    }
    fn name(&self) -> &str {
        &self.protocol
    }
    fn take_events(&mut self) -> Vec<String> {
        let mut list = self.events.lock().unwrap_or_else(|e| e.into_inner());
        if list.is_empty() {
            return Vec::new();
        }
        list.drain(..).collect()
    }
    fn module_source(&self) -> Option<crate::io::ModuleSource> {
        let (image, status, protocol, name) =
            (self.image.clone(), self.status.clone(), self.protocol.clone(), self.device.clone());
        Some(Arc::new(move || {
            let state = image.state();
            Some(plc_runtime_client::IoBus {
                kind: protocol.clone(),
                modules: Vec::new(),
                address: None,
                sizes: None,
                name: Some(name.clone()),
                state: Some(match state {
                    procerion_driver::image::State::Online => "online",
                    procerion_driver::image::State::Lost => "lost",
                    _ => "error",
                }
                .into()),
                message: status.lock().unwrap_or_else(|e| e.into_inner()).clone(),
            })
        }))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.send(&Request::Stop);
        // A driver that does not stop within a moment is ended.
        for _ in 0..20 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// `bus.scan` through the driver for the request's protocol. Refused while the program's bus
/// on that protocol runs: two masters on one line disturb each other.
pub fn scan(driver: &Installed, request: &ScanRequest) -> Result<ScanResult, String> {
    if RUNNING.lock().unwrap_or_else(|e| e.into_inner()).contains(&request.protocol) {
        return Err(format!(
            "the {} bus is running with the program; stop the program to scan",
            request.protocol
        ));
    }
    let mut running = Running::start(driver)?;
    running.send(&Request::Scan { request: request.clone() })?;
    loop {
        match running.next(SCAN)? {
            Event::Scanned { result } => {
                result.check(request)?;
                return Ok(result);
            }
            Event::Error { message } => return Err(format!("{}: {message}", driver.manifest.name)),
            // Status lines while it works are fine.
            Event::Status { .. } | Event::Hello { .. } | Event::Configured { .. } | Event::Alarm { .. } => continue,
        }
    }
}

/// `bus.configure` through the driver for the request's protocol; refused, like a scan, while
/// the program's bus on that protocol runs.
pub fn configure(driver: &Installed, request: &plc_runtime_client::bus::ConfigureRequest) -> Result<plc_runtime_client::bus::ConfigureResult, String> {
    if RUNNING.lock().unwrap_or_else(|e| e.into_inner()).contains(&request.protocol) {
        return Err(format!(
            "the {} bus is running with the program; stop the program to set devices up",
            request.protocol
        ));
    }
    let mut running = Running::start(driver)?;
    running.send(&Request::Configure { request: request.clone() })?;
    loop {
        match running.next(SCAN)? {
            Event::Configured { result } => return Ok(result),
            Event::Error { message } => return Err(format!("{}: {message}", driver.manifest.name)),
            _ => continue,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The EtherCAT driver the workspace built, if it is there (`cargo build -p procerion-ethercat`).
    fn built_ethercat() -> Option<std::path::PathBuf> {
        let target = std::env::var_os("CARGO_TARGET_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"));
        let program = target
            .join("debug")
            .join(format!("procerion-ethercat{}", std::env::consts::EXE_SUFFIX));
        program.is_file().then_some(program)
    }

    #[test]
    fn the_runtime_announces_and_scans_through_an_installed_driver() {
        let Some(program) = built_ethercat() else {
            eprintln!("skipped: build procerion-ethercat first");
            return;
        };
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("ethercat");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(
            dir.join("driver.toml"),
            include_str!("../../../drivers/ethercat/driver.toml"),
        )
        .unwrap();
        std::fs::copy(&program, dir.join(program.file_name().unwrap())).unwrap();
        let drivers = list(root.path());
        let capabilities = crate::control::capabilities(true, &drivers);
        assert_eq!(capabilities.fieldbus, ["modbus", "modbus-rtu", "bacnet", "ethernetip", "ethercat"]);

        let request = ScanRequest {
            protocol: "ethercat".into(),
            address: None,
            unit: None,
            interface: Some("simulated".into()),
            communication: serde_json::Value::Null,
        };
        let driver = procerion_driver::for_protocol(&drivers, "ethercat").unwrap();
        let result = scan(driver, &request).unwrap();
        assert_eq!(result.devices.len(), 2);
        assert_eq!(result.devices[0].identity["product_code"], 0x0460_2c22);
        // A driver error comes back as an error, with the driver's name.
        let wrong = ScanRequest { interface: Some("no-such-interface0".into()), ..request };
        assert!(scan(driver, &wrong).unwrap_err().starts_with("ethercat: "));
    }

    /// The PROFINET driver (`cargo build -p procerion-profinet`) announces `configure`; the
    /// runtime scans the simulated network through it and names the factory-new coupler.
    #[test]
    fn the_runtime_names_a_profinet_device_through_its_driver() {
        let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug");
        let program = target.join(format!("procerion-profinet{}", std::env::consts::EXE_SUFFIX));
        if !program.is_file() {
            eprintln!("skipped: build procerion-profinet first");
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("profinet");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("driver.toml"), include_str!("../../../drivers/profinet/driver.toml")).unwrap();
        std::fs::copy(&program, dir.join(program.file_name().unwrap())).unwrap();
        let drivers = list(root.path());
        let capabilities = crate::control::capabilities(true, &drivers);
        assert_eq!(capabilities.fieldbus, ["modbus", "modbus-rtu", "bacnet", "ethernetip", "profinet"]);
        assert_eq!(capabilities.configure, ["profinet"]);
        let driver = procerion_driver::for_protocol(&drivers, "profinet").unwrap();
        let request = ScanRequest {
            protocol: "profinet".into(),
            address: None,
            unit: None,
            interface: Some("simulated".into()),
            communication: serde_json::Value::Null,
        };
        let found = scan(driver, &request).unwrap();
        let coupler = found.devices.iter().find(|d| d.identity["name_of_station"] == "").unwrap();
        let mac = coupler.identity["mac"].as_str().unwrap().to_owned();
        let named = configure(driver, &plc_runtime_client::bus::ConfigureRequest {
            protocol: "profinet".into(),
            interface: Some("simulated".into()),
            device: mac.clone(),
            action: plc_runtime_client::bus::ConfigureAction::Name { name: "ahu-1".into(), permanent: true },
        })
        .unwrap();
        assert!(named.message.contains("is named ahu-1"), "{}", named.message);
        assert_eq!(named.device.unwrap().identity["name_of_station"], "ahu-1");
        let wrong = configure(driver, &plc_runtime_client::bus::ConfigureRequest {
            protocol: "profinet".into(),
            interface: Some("simulated".into()),
            device: mac,
            action: plc_runtime_client::bus::ConfigureAction::Name { name: "AHU 1".into(), permanent: true },
        });
        assert!(wrong.unwrap_err().starts_with("profinet: "), "the driver's refusal comes back");
    }

    #[test]
    fn without_drivers_the_runtime_announces_modbus_tcp_and_rtu_only() {
        assert_eq!(crate::control::capabilities(true, &[]).fieldbus, ["modbus", "modbus-rtu", "bacnet", "ethernetip"]);
        let root = tempfile::tempdir().unwrap();
        assert!(list(root.path()).is_empty());
        assert!(list(&root.path().join("missing")).is_empty());
    }

    /// The whole chain without hardware: a program package's EtherCAT bus becomes an I/O source
    /// that starts the driver, which runs the simulated line; outputs written through the
    /// scan loop's adapter come back as inputs (the simulated BK1120 echoes them).
    #[test]
    fn a_packages_ethercat_bus_runs_through_the_driver() {
        use crate::io::IoAdapter;
        let Some(program) = built_ethercat() else {
            eprintln!("skipped: build procerion-ethercat first");
            return;
        };
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("ethercat");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("driver.toml"), include_str!("../../../drivers/ethercat/driver.toml")).unwrap();
        std::fs::copy(&program, dir.join(program.file_name().unwrap())).unwrap();
        discover(root.path());
        let setup = crate::fieldbus::parse(
            &serde_json::json!({"format": 1, "buses": [{"protocol": "ethercat", "interface": "simulated", "cycle_ms": 2, "devices": [
                {"name": "BK1", "vendor": "beckhoff", "article": "BK1120", "input_offset": 2000, "output_offset": 2000,
                 "identity": {"vendor_id": 2, "product_code": "0x04602c22"}},
                {"name": "EK1", "vendor": "beckhoff", "article": "EK1100"}]}]})
            .to_string(),
        )
        .unwrap();
        let sources = crate::fieldbus::sources(&setup).unwrap();
        assert_eq!((sources[0].kind.as_str(), sources[0].input_offset), ("ethercat", 2000));
        let mut remotes = crate::remote_io::Remote::open(&sources).unwrap();
        let mut io = crate::remote_io::CompositeIo::new(Box::new(crate::io::SimulatedIo::new(4096).0));
        io.set_remotes(std::mem::take(&mut remotes));
        let mut outputs = vec![0u8; 2100];
        outputs[2000..2004].copy_from_slice(&[5, 6, 7, 8]);
        let mut inputs = vec![0u8; 2100];
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            io.write_outputs(&outputs);
            io.read_inputs(&mut inputs);
            if inputs[2000..2006] == [0, 0, 5, 6, 7, 8] {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(inputs[2000..2006], [0, 0, 5, 6, 7, 8]);
        // The status shows the bus online, and a scan is refused while it runs.
        let bus = io.remote_module_sources()[0]().unwrap();
        assert_eq!((bus.kind.as_str(), bus.state.as_deref(), bus.name.as_deref()), ("ethercat", Some("online"), Some("BK1")));
        let driver = procerion_driver::for_protocol(&list(root.path()), "ethercat").cloned().unwrap();
        let request = ScanRequest {
            protocol: "ethercat".into(),
            address: None,
            unit: None,
            interface: Some("simulated".into()),
            communication: serde_json::Value::Null,
        };
        assert!(scan(&driver, &request).unwrap_err().contains("stop the program"));
        // Closing the source stops the driver and allows scans again.
        io.set_remotes(Vec::new());
        assert!(scan(&driver, &request).is_ok());
    }
}
