//! Helper processes the runtime starts for the deployed program, until the supervisor
//! (docs/PLS-PROSESSER.md) takes this over: the KNX gateway (`procerion-knx-gateway`) when the
//! program package carries a KNX setup, and the HMI gateway (`procerion-hmi-gateway`, runtime
//! v0.17.0) when it carries an HMI setup (see [`crate::hmi`]).
//!
//! Each runs as its own process. If one exits it is started again after a pause that grows
//! with each quick failure (1, 2, 4 … 30 s); a run of a minute resets it. A deploy stops it and
//! starts it with the new configuration. They are stopped when the runtime ends.
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::collections::VecDeque;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_PAUSE: Duration = Duration::from_secs(30);
const STABLE: Duration = Duration::from_secs(60);
const WATCH: Duration = Duration::from_millis(500);

/// Where the gateway program is: `PROCERION_KNX_GATEWAY`, else next to the runtime.
pub fn knx_gateway_program() -> Option<PathBuf> {
    beside_runtime("PROCERION_KNX_GATEWAY", "procerion-knx-gateway")
}

/// A program the runtime starts: `variable` overrides, else `name` next to the runtime.
pub fn beside_runtime(variable: &str, name: &str) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(variable) {
        return Some(PathBuf::from(path));
    }
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
}

/// How a helper process is started. Secrets go in `env`, never in `args` (other users of the
/// device can read a process's arguments), and are never logged.
#[derive(Clone, PartialEq, Eq)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub env: Vec<(String, String)>,
}

impl std::fmt::Debug for Launch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The environment holds secrets: only its names are shown.
        f.debug_struct("Launch")
            .field("program", &self.program)
            .field("args", &self.args)
            .field("env", &self.env.iter().map(|(name, _)| name).collect::<Vec<_>>())
            .finish()
    }
}

/// A helper process's state, for the status and the log.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServiceStatus {
    pub configured: bool,
    pub running: bool,
    pub restarts: u32,
    pub last_exit: Option<String>,
}

/// The last lines a service wrote (runtime v0.84.0), kept across its restarts.
type Log = Arc<Mutex<VecDeque<plc_runtime_client::LogLine>>>;

/// Reads what a service writes, line by line: each line goes on to the runtime's own error
/// output with the service's title (as before, when the service wrote there itself) and into
/// `log`. Ends when the service closes its end.
fn keep_lines(from: impl std::io::Read + Send + 'static, title: String, log: Log) {
    let _ = std::thread::Builder::new()
        .name("procerion-service-log".into())
        .spawn(move || {
            use std::io::{BufRead, Read};
            let mut reader = std::io::BufReader::new(from);
            let mut line = Vec::new();
            loop {
                line.clear();
                // A line without an end is cut into pieces of 64 KiB.
                match (&mut reader).take(64 * 1024).read_until(b'\n', &mut line) {
                    Ok(0) | Err(_) => return,
                    Ok(_) => {}
                }
                let text = String::from_utf8_lossy(&line);
                let text = text.trim_end_matches(['\r', '\n']);
                if text.is_empty() {
                    continue;
                }
                let text: String = text.chars().take(plc_runtime_client::SERVICE_LOG_LINE_CHARS).collect();
                eprintln!("{title}: {text}");
                remember(&log, now_ms(), text);
            }
        });
}

fn remember(log: &Log, time_ms: u64, text: String) {
    let mut lines = log.lock().unwrap_or_else(|e| e.into_inner());
    while lines.len() >= plc_runtime_client::SERVICE_LOG_LINES {
        lines.pop_front();
    }
    lines.push_back(plc_runtime_client::LogLine { time_ms, text });
}

struct Service {
    /// For the log, for example "KNX gateway".
    title: String,
    log: Log,
    launch: Launch,
    /// The configuration file it runs with, if it has one (the KNX gateway's).
    config: Option<PathBuf>,
    child: Option<Child>,
    started: Instant,
    failures: u32,
    next_start: Option<Instant>,
    status: ServiceStatus,
}

impl Service {
    fn new(title: &str, launch: Launch, config: Option<PathBuf>) -> Self {
        Self {
            title: title.to_owned(),
            log: Log::default(),
            launch,
            config,
            child: None,
            started: Instant::now(),
            failures: 0,
            // Started by the services thread (see `Service::start`).
            next_start: Some(Instant::now()),
            status: ServiceStatus {
                configured: true,
                ..Default::default()
            },
        }
    }

    /// Only called on the services thread: on Linux the process gets SIGTERM when the thread
    /// that started it ends, which is when the runtime ends (also when it is killed).
    fn start(&mut self) {
        let mut command = Command::new(&self.launch.program);
        command.args(&self.launch.args);
        command.envs(self.launch.env.iter().map(|(name, value)| (name, value)));
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::process::CommandExt;
            // SAFETY: prctl is async-signal-safe and touches only the child.
            unsafe {
                command.pre_exec(|| {
                    libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                    Ok(())
                });
            }
        }
        match command.spawn() {
            Ok(mut child) => {
                eprintln!("procerion-runtime: {} started (pid {})", self.title, child.id());
                if let Some(out) = child.stdout.take() {
                    keep_lines(out, self.title.clone(), self.log.clone());
                }
                if let Some(err) = child.stderr.take() {
                    keep_lines(err, self.title.clone(), self.log.clone());
                }
                self.child = Some(child);
                self.started = Instant::now();
                self.next_start = None;
                self.status.running = true;
            }
            Err(e) => {
                remember(&self.log, now_ms(), format!("procerion-runtime: could not start: {e}"));
                self.status.last_exit = Some(format!("could not start: {e}"));
                self.schedule();
            }
        }
    }

    fn schedule(&mut self) {
        self.status.running = false;
        let pause = Duration::from_secs(1u64 << self.failures.min(5)).min(MAX_PAUSE);
        self.failures += 1;
        self.next_start = Some(Instant::now() + pause);
    }

    fn watch(&mut self) {
        if let Some(child) = &mut self.child {
            if let Ok(Some(exit)) = child.try_wait() {
                self.child = None;
                if self.started.elapsed() >= STABLE {
                    self.failures = 0;
                }
                let text = format!("exited with {exit}");
                eprintln!("procerion-runtime: {} {text}", self.title);
                remember(&self.log, now_ms(), format!("procerion-runtime: {text}"));
                self.status.last_exit = Some(text);
                self.status.restarts += 1;
                self.schedule();
            }
        } else if self.next_start.is_some_and(|at| Instant::now() >= at) {
            self.start();
        }
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            // SIGTERM first, so a gateway closes its connections; killed if it hangs.
            #[cfg(unix)]
            {
                // SAFETY: plain kill(2) on our own child.
                unsafe {
                    libc::kill(child.id() as libc::pid_t, libc::SIGTERM);
                }
                let deadline = Instant::now() + std::time::Duration::from_secs(2);
                while Instant::now() < deadline && matches!(child.try_wait(), Ok(None)) {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            }
            let _ = child.kill();
            let _ = child.wait();
            eprintln!("procerion-runtime: {} stopped", self.title);
        }
        self.status.running = false;
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Default)]
struct Slots {
    knx: Mutex<Option<Service>>,
    hmi: Mutex<Option<Service>>,
    opcua: Mutex<Option<Service>>,
    /// Services from extensions (runtime v0.79.0), by extension id.
    extensions: Mutex<std::collections::BTreeMap<String, Service>>,
}

/// The helper processes. Cheap to share; a background thread restarts what has exited.
#[derive(Clone)]
pub struct Services {
    slots: Arc<Slots>,
    program: Option<PathBuf>,
}

impl Default for Services {
    fn default() -> Self {
        Self::new(knx_gateway_program())
    }
}

fn lock(slot: &Mutex<Option<Service>>) -> std::sync::MutexGuard<'_, Option<Service>> {
    slot.lock().unwrap_or_else(|e| e.into_inner())
}

impl Services {
    /// `program` is the KNX gateway executable (see [`knx_gateway_program`]).
    pub fn new(program: Option<PathBuf>) -> Self {
        let services = Self {
            slots: Arc::new(Slots::default()),
            program,
        };
        let watched = Arc::downgrade(&services.slots);
        std::thread::Builder::new()
            .name("procerion-services".into())
            .spawn(move || {
                while let Some(slots) = watched.upgrade() {
                    for slot in [&slots.knx, &slots.hmi, &slots.opcua] {
                        if let Some(service) = lock(slot).as_mut() {
                            service.watch();
                        }
                    }
                    for service in slots
                        .extensions
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .values_mut()
                    {
                        service.watch();
                    }
                    drop(slots);
                    std::thread::sleep(WATCH);
                }
            })
            .expect("the services thread starts");
        services
    }

    /// Checks that the KNX gateway can be started, before a deploy changes anything.
    pub fn check_knx(&self) -> Result<(), String> {
        match &self.program {
            Some(program) if program.is_file() => Ok(()),
            Some(program) => Err(format!(
                "the program needs the KNX gateway, but {} is missing (put procerion-knx-gateway next to the runtime)",
                program.display()
            )),
            None => Err("the KNX gateway's place is unknown".into()),
        }
    }

    /// Runs the KNX gateway with `config`, or none. A running gateway is stopped first.
    pub fn set_knx(&self, config: Option<&Path>) -> Result<(), String> {
        let mut knx = lock(&self.slots.knx);
        if let Some(service) = knx.as_mut() {
            service.stop();
        }
        *knx = None;
        let Some(config) = config else {
            return Ok(());
        };
        self.check_knx()?;
        let launch = Launch {
            program: self.program.clone().unwrap(),
            args: vec!["--config".into(), config.as_os_str().to_owned()],
            env: Vec::new(),
        };
        *knx = Some(Service::new("KNX gateway", launch, Some(config.to_path_buf())));
        Ok(())
    }

    /// The configuration the KNX gateway runs with, if any.
    pub fn knx_config(&self) -> Option<PathBuf> {
        lock(&self.slots.knx).as_ref().and_then(|s| s.config.clone())
    }

    pub fn knx_status(&self) -> ServiceStatus {
        lock(&self.slots.knx).as_ref().map(|s| s.status.clone()).unwrap_or_default()
    }

    /// Runs the HMI gateway as `launch` says, or none. A running one is stopped first; the
    /// same launch again leaves it running.
    pub fn set_hmi(&self, launch: Option<Launch>) {
        let mut hmi = lock(&self.slots.hmi);
        if hmi.as_ref().map(|s| &s.launch) == launch.as_ref() {
            return;
        }
        if let Some(service) = hmi.as_mut() {
            service.stop();
        }
        *hmi = launch.map(|launch| Service::new("HMI gateway", launch, None));
    }

    pub fn hmi_status(&self) -> ServiceStatus {
        lock(&self.slots.hmi).as_ref().map(|s| s.status.clone()).unwrap_or_default()
    }

    /// Runs the OPC UA server (runtime v0.73.0) as `launch` says, or none; as [`Self::set_hmi`].
    pub fn set_opcua(&self, launch: Option<Launch>) {
        let mut opcua = lock(&self.slots.opcua);
        if opcua.as_ref().map(|s| &s.launch) == launch.as_ref() {
            return;
        }
        if let Some(service) = opcua.as_mut() {
            service.stop();
        }
        *opcua = launch.map(|launch| Service::new("OPC UA server", launch, None));
    }

    pub fn opcua_status(&self) -> ServiceStatus {
        lock(&self.slots.opcua).as_ref().map(|s| s.status.clone()).unwrap_or_default()
    }

    /// Runs the services of extensions (runtime v0.79.0): `(id, title, launch)` for each. A
    /// service whose launch is the same keeps running; the others are stopped and started.
    pub fn set_extensions(&self, wanted: Vec<(String, String, Launch)>) {
        let mut running = self.slots.extensions.lock().unwrap_or_else(|e| e.into_inner());
        let keep: std::collections::BTreeSet<&String> = wanted
            .iter()
            .filter(|(id, _, launch)| running.get(id).is_some_and(|s| &s.launch == launch))
            .map(|(id, _, _)| id)
            .collect();
        let stale: Vec<String> = running.keys().filter(|id| !keep.contains(id)).cloned().collect();
        for id in stale {
            if let Some(mut service) = running.remove(&id) {
                service.stop();
            }
        }
        for (id, title, launch) in wanted {
            running
                .entry(id)
                .or_insert_with(|| Service::new(&title, launch, None));
        }
    }

    /// The extensions whose service runs.
    pub fn running_extensions(&self) -> Vec<String> {
        self.slots
            .extensions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(_, service)| service.status.running)
            .map(|(id, _)| id.clone())
            .collect()
    }

    fn extension_statuses(&self) -> Vec<(String, ServiceStatus)> {
        self.slots
            .extensions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(id, service)| (plc_runtime_client::extensions::service_user(id), service.status.clone()))
            .collect()
    }

    /// The helper processes for the status (plugin API v1.9): the KNX gateway when a program
    /// with a KNX setup runs, the HMI gateway when one with an HMI setup runs, and the
    /// services of extensions as `extension:<id>`.
    pub fn statuses(&self) -> Vec<plc_runtime_client::ServiceStatus> {
        [("knx-gateway".to_owned(), self.knx_status()), ("hmi-gateway".to_owned(), self.hmi_status()), ("opcua-server".to_owned(), self.opcua_status())]
            .into_iter()
            .chain(self.extension_statuses())
            .filter(|(_, status)| status.configured)
            .map(|(name, status)| plc_runtime_client::ServiceStatus {
                name,
                state: if status.running {
                    plc_runtime_client::ServiceState::Running
                } else {
                    plc_runtime_client::ServiceState::Restarting
                },
                restarts: status.restarts,
                message: status.last_exit.unwrap_or_default(),
            })
            .collect()
    }

    /// The last lines of the service called `name` as in [`Self::statuses`]; none when no
    /// such service is set up.
    pub fn log(&self, name: &str) -> Option<Vec<plc_runtime_client::LogLine>> {
        let copy = |service: &Service| service.log.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect();
        match name {
            "knx-gateway" => lock(&self.slots.knx).as_ref().map(copy),
            "hmi-gateway" => lock(&self.slots.hmi).as_ref().map(copy),
            "opcua-server" => lock(&self.slots.opcua).as_ref().map(copy),
            _ => self
                .slots
                .extensions
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .find(|(id, _)| plc_runtime_client::extensions::service_user(id) == name)
                .map(|(_, service)| copy(service)),
        }
    }

    /// Stops everything (at shutdown).
    pub fn stop(&self) {
        let _ = self.set_knx(None);
        self.set_hmi(None);
        self.set_opcua(None);
        self.set_extensions(Vec::new());
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_gateway_is_reported_before_anything_changes() {
        let services = Services::new(Some(PathBuf::from("/no/such/procerion-knx-gateway")));
        assert!(services.check_knx().unwrap_err().contains("missing"));
        assert!(services.set_knx(Some(Path::new("knx.json"))).is_err());
        assert_eq!(services.knx_status(), ServiceStatus::default());
        assert!(services.set_knx(None).is_ok());
    }

    #[test]
    fn a_launch_never_shows_its_secrets() {
        let launch = Launch {
            program: "gateway".into(),
            args: vec!["--listen".into()],
            env: vec![("PROCERION_RUNTIME_PASSWORD".into(), "secret-value".into())],
        };
        let shown = format!("{launch:?}");
        assert!(shown.contains("PROCERION_RUNTIME_PASSWORD") && !shown.contains("secret-value"));
    }
}

#[cfg(test)]
mod restart {
    use super::*;

    /// The test binary itself plays a gateway that exits at once (it rejects `--config`).
    #[test]
    fn an_exiting_gateway_is_started_again_and_stopped_on_request() {
        let services = Services::new(Some(std::env::current_exe().unwrap()));
        services.set_knx(Some(Path::new("knx.json"))).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while services.knx_status().restarts < 2 {
            assert!(Instant::now() < deadline, "{:?}", services.knx_status());
            std::thread::sleep(Duration::from_millis(50));
        }
        let status = services.knx_status();
        assert!(status.configured);
        assert!(status.last_exit.unwrap().contains("exited"));
        let reported = services.statuses();
        assert_eq!(reported[0].name, "knx-gateway");
        assert!(reported[0].restarts >= 2);
        assert!(reported[0].message.contains("exited"));
        services.stop();
        assert_eq!(services.knx_status(), ServiceStatus::default());
        assert!(services.statuses().is_empty());
    }

    #[test]
    fn the_hmi_gateway_is_its_own_service_and_the_same_launch_keeps_it() {
        let services = Services::new(None);
        let launch = Launch { program: std::env::current_exe().unwrap(), args: vec!["--hmis".into()], env: Vec::new() };
        services.set_hmi(Some(launch.clone()));
        let deadline = Instant::now() + Duration::from_secs(10);
        while services.hmi_status().restarts < 1 {
            assert!(Instant::now() < deadline, "{:?}", services.hmi_status());
            std::thread::sleep(Duration::from_millis(50));
        }
        let restarts = services.hmi_status().restarts;
        services.set_hmi(Some(launch));
        assert!(services.hmi_status().restarts >= restarts, "the same launch is not restarted from scratch");
        assert_eq!(services.statuses()[0].name, "hmi-gateway");
        assert_eq!(services.knx_status(), ServiceStatus::default());
        services.set_hmi(None);
        assert!(services.statuses().is_empty());
    }

    #[test]
    fn each_extension_runs_as_its_own_service_until_it_is_left_out() {
        let services = Services::new(None);
        let launch = |arg: &str| Launch { program: std::env::current_exe().unwrap(), args: vec![arg.into()], env: Vec::new() };
        services.set_extensions(vec![
            ("org.example.a".into(), "A".into(), launch("--a")),
            ("org.example.b".into(), "B".into(), launch("--b")),
        ]);
        let deadline = Instant::now() + Duration::from_secs(10);
        while services.statuses().iter().any(|s| s.restarts < 1) {
            assert!(Instant::now() < deadline, "{:?}", services.statuses());
            std::thread::sleep(Duration::from_millis(50));
        }
        let names: Vec<_> = services.statuses().into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["extension:org.example.a", "extension:org.example.b"]);
        services.set_extensions(vec![("org.example.b".into(), "B".into(), launch("--b"))]);
        let names: Vec<_> = services.statuses().into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["extension:org.example.b"]);
        assert!(services.statuses()[0].restarts >= 1, "the same launch keeps its service");
        services.stop();
        assert!(services.statuses().is_empty());
    }
    /// Runtime v0.84.0: what a service writes on its output and its error output is kept, also
    /// across its restarts, with the runtime's own note of each exit.
    #[test]
    fn what_a_service_writes_is_kept_for_the_log() {
        let services = Services::new(None);
        #[cfg(windows)]
        let launch = Launch {
            program: "cmd".into(),
            args: vec!["/C".into(), "echo connected to CP1& echo refused 1>&2".into()],
            env: Vec::new(),
        };
        #[cfg(not(windows))]
        let launch = Launch {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), "echo connected to CP1; echo refused 1>&2".into()],
            env: Vec::new(),
        };
        services.set_extensions(vec![("org.example.ocpp".into(), "OCPP".into(), launch)]);
        let deadline = Instant::now() + Duration::from_secs(20);
        let has = |text: &str, at_least: usize| {
            services
                .log("extension:org.example.ocpp")
                .unwrap()
                .iter()
                .filter(|line| line.text.trim() == text)
                .count()
                >= at_least
        };
        while !(has("connected to CP1", 2) && has("refused", 2)) {
            assert!(Instant::now() < deadline, "{:?}", services.log("extension:org.example.ocpp"));
            std::thread::sleep(Duration::from_millis(50));
        }
        let lines = services.log("extension:org.example.ocpp").unwrap();
        assert!(lines.iter().any(|line| line.text.starts_with("procerion-runtime: exited with")), "{lines:?}");
        assert!(lines.iter().all(|line| line.time_ms > 0));
        assert_eq!(services.log("extension:org.example.other"), None);
        assert_eq!(services.log("hmi-gateway"), None);
        services.stop();
        assert_eq!(services.log("extension:org.example.ocpp"), None);
    }

    #[test]
    fn the_log_keeps_its_last_lines() {
        let log = Log::default();
        for n in 0..plc_runtime_client::SERVICE_LOG_LINES + 5 {
            remember(&log, n as u64, n.to_string());
        }
        let lines = log.lock().unwrap();
        assert_eq!(lines.len(), plc_runtime_client::SERVICE_LOG_LINES);
        assert_eq!(lines.front().unwrap().text, "5");
    }
}
