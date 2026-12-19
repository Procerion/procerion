//! The runtime's configuration file. Programs come from deploy (step 3c); `program` is for
//! tests and development without Studio.
use crate::bus_link::{BusConfig, BusLink};
use crate::io::SimulatedIo;
use crate::native::NativeProgram;
use crate::program::{EmptyProgram, Program};
use crate::scan::Scanner;
use crate::store::ProgramStore;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeConfig {
    /// A program to run when none has been deployed. Without both, the runtime starts empty
    /// and waits for a deploy.
    #[serde(default)]
    pub program: Option<ProgramConfig>,
    /// Where deployed programs are kept. Default: `programs` next to the configuration.
    #[serde(default)]
    pub programs_dir: Option<PathBuf>,
    /// Where bus drivers are installed, one directory each with a `driver.toml` (runtime
    /// v0.12.0). Default: `drivers` next to the configuration.
    #[serde(default)]
    pub drivers_dir: Option<PathBuf>,
    /// Base cycle. Default: the shortest task interval.
    #[serde(default)]
    pub cycle_ms: Option<u64>,
    #[serde(default)]
    pub io: IoConfig,
    /// Couplers beside the own I/O, each in its part of the image (runtime v0.6.0). A deployed
    /// program that brings its own (io.json) uses those instead.
    #[serde(default)]
    pub remote_io: Vec<crate::remote_io::RemoteSource>,
    #[serde(default)]
    pub bus: Option<BusConfig>,
    /// Where the regions of a deployed program's own bus setup go (runtime v0.4.0). Default:
    /// `/dev/shm/procerion-bus/main` on Linux, `bus` next to the configuration elsewhere.
    #[serde(default)]
    pub bus_root: Option<PathBuf>,
    /// SCHED_FIFO priority for the scan thread on Linux (1–99).
    #[serde(default)]
    pub realtime_priority: Option<i32>,
    /// Watchdog limit: longest a scan may run, and longest the loop may overrun its cycle
    /// without a pause. Default: ten cycles, at least 100 ms. See [`crate::scan::Guard`].
    #[serde(default)]
    pub watchdog_ms: Option<u64>,
    /// The control port for Studio. Without it the runtime runs without a network side.
    #[serde(default)]
    pub control: Option<crate::control::ControlConfig>,
    /// Start the scan loop when the runtime starts with a program (default). Otherwise it
    /// waits for `runtime.start` on the control port.
    #[serde(default = "yes")]
    pub autostart: bool,
    /// Follow the controller's RUN/STOP switch (runtime v0.16.0): `auto` (default, WAGO's
    /// switch where its config tool is), `wago` or `none`. See [`crate::run_switch`].
    #[serde(default)]
    pub run_switch: crate::run_switch::RunSwitchConfig,
    /// RETAIN/PERSISTENT values (runtime v0.21.0): on, where and how often they are written.
    /// See [`crate::retain`].
    #[serde(default)]
    pub retain: crate::retain::RetainConfig,
    /// Seconds between two status lines in the log (runtime v0.21.0); 0 writes none. Default
    /// 300. Each line wears the flash the log is on.
    #[serde(default = "default_status_log")]
    pub status_log_s: u64,
    /// A Modbus TCP server with the process image (runtime v0.22.0); off without it. See
    /// [`crate::modbus_server`].
    #[serde(default)]
    pub modbus_server: Option<crate::modbus_server::ModbusServerConfig>,
    /// A read-only status page for a browser (runtime v0.23.0); off without it. See
    /// [`crate::status_page`].
    #[serde(default)]
    pub status_page: Option<crate::status_page::StatusPageConfig>,
    /// Updates from Studio (runtime v0.74.0): signed by a trusted key unless `unsigned`. See
    /// [`crate::update_trust`].
    #[serde(default)]
    pub updates: crate::update_trust::UpdateConfig,
}

fn default_status_log() -> u64 {
    300
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgramConfig {
    /// The compiled program (`program.dll` / `libprogram.so`).
    pub library: PathBuf,
    /// Its variable table (`debug-map.json`).
    pub debug_map: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum IoConfig {
    /// Inputs and outputs in memory.
    #[default]
    Simulated,
    /// The K-bus of a WAGO PFC controller, through its DAL. The PLC runtime must be set to
    /// "None" on the controller. See [`crate::kbus`].
    Kbus,
    /// A WAGO 750-362 Modbus TCP coupler (runtime v0.5.0). See [`crate::modbus_io`].
    Modbus(crate::modbus_io::ModbusConfig),
}

impl RuntimeConfig {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        // Windows PowerShell 5.1 writes UTF-8 with a byte order mark.
        let config: Self = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if let Some(priority) = config.realtime_priority {
            if !(1..=99).contains(&priority) {
                return Err("realtime_priority must be 1–99".into());
            }
        }
        if config
            .cycle_ms
            .is_some_and(|ms| !(1..=60_000).contains(&ms))
        {
            return Err("cycle_ms must be 1–60000".into());
        }
        if config
            .watchdog_ms
            .is_some_and(|ms| !(1..=600_000).contains(&ms))
        {
            return Err("watchdog_ms must be 1–600000".into());
        }
        config.retain.check()?;
        if let Some(server) = &config.modbus_server {
            server.check()?;
        }
        if let Some(page) = &config.status_page {
            page.check()?;
        }
        Ok(config)
    }

    /// The directory bus drivers are installed in.
    pub fn drivers_root(&self, base: &Path) -> PathBuf {
        base.join(self.drivers_dir.as_deref().unwrap_or(Path::new("drivers")))
    }

    /// The directory deployed programs are kept in, for this runtime's platform.
    pub fn store(&self, base: &Path) -> Result<ProgramStore, String> {
        let dir = base.join(
            self.programs_dir
                .as_deref()
                .unwrap_or(Path::new("programs")),
        );
        ProgramStore::open(&dir, &crate::bundle::current_target())
    }

    /// Loads the program and opens I/O and the bus. The deployed program comes first, then
    /// `program`; with neither the scanner is empty. Relative paths are relative to `base`.
    pub fn scanner(
        &self,
        base: &Path,
    ) -> Result<(Scanner, Option<crate::io::SimulatedHandle>), String> {
        self.start(base).map(|start| (start.scanner, start.io))
    }

    pub fn bus_root(&self, base: &Path) -> PathBuf {
        self.bus_root
            .as_ref()
            .map(|root| base.join(root))
            .unwrap_or_else(|| crate::package_bus::default_root(base))
    }

    /// Like [`Self::scanner`]. A deployed program that brought its own bus setup gets it
    /// (regions made under [`Self::bus_root`]) instead of the configuration's `bus`; the result
    /// says so and names the KNX gateway configuration to start.
    ///
    /// The bus drivers in [`Self::drivers_root`] are found first, so a deployed program whose
    /// fieldbus needs one (EtherCAT) loads at start as it does at deploy (runtime v0.16.1).
    pub fn start(&self, base: &Path) -> Result<Startup, String> {
        crate::drivers::discover(&self.drivers_root(base));
        self.start_with(base, true)
    }

    /// Like [`Self::start`] without the deployed program, for when it cannot be loaded: the
    /// runtime then starts empty and takes a new one from Studio.
    pub fn start_empty(&self, base: &Path) -> Result<Startup, String> {
        self.start_with(base, false)
    }

    fn start_with(&self, base: &Path, use_deployed: bool) -> Result<Startup, String> {
        let deployed = if use_deployed {
            self.store(base)?.current()?
        } else {
            None
        };
        let package_bus = match &deployed {
            Some(installed) => crate::package_bus::PackageBus::load(&installed.dir)
                .map_err(|e| format!("deployed program: {e}"))?
                .map(|bus| bus.prepare(&self.bus_root(base)))
                .transpose()
                .map_err(|e| format!("deployed program: {e}"))?,
            None => None,
        };
        let program: Box<dyn Program> = match (&deployed, &self.program) {
            (Some(installed), _) => Box::new(
                NativeProgram::load(&installed.library, &installed.debug_map)
                    .map_err(|e| format!("deployed program: {e}"))?,
            ),
            (None, Some(program)) => Box::new(NativeProgram::load(
                &base.join(&program.library),
                &base.join(&program.debug_map),
            )?),
            (None, None) => Box::new(EmptyProgram),
        };
        let empty = program.identity().is_empty();
        let (bus, bus_config) = match (&package_bus, &self.bus) {
            (Some(prepared), _) => (
                Some(BusLink::open(
                    &prepared.config,
                    program.as_ref(),
                    Path::new(""),
                )?),
                Some((prepared.config.clone(), PathBuf::new())),
            ),
            (None, Some(bus)) if !empty => (
                Some(BusLink::open(bus, program.as_ref(), base)?),
                Some((bus.clone(), base.to_path_buf())),
            ),
            _ => (None, None),
        };
        let (io, handle) = match &self.io {
            IoConfig::Simulated => {
                let (io, handle) = SimulatedIo::new(crate::image::AREA_BYTES);
                (Box::new(io) as Box<dyn crate::io::IoAdapter>, Some(handle))
            }
            IoConfig::Kbus => (Box::new(crate::kbus::KbusIo::open()?) as _, None),
            IoConfig::Modbus(config) => (
                Box::new(crate::modbus_io::ModbusIo::open(config)?) as _,
                None,
            ),
        };
        let mut scanner = Scanner::new(program, io, bus, self.cycle_ms.map(|ms| ms * 1_000_000))?;
        crate::remote_io::validate(&self.remote_io).map_err(|e| format!("remote_io: {e}"))?;
        let remotes = match &deployed {
            Some(installed) => crate::remote_io::load(&installed.dir)
                .map_err(|e| format!("deployed program: {e}"))?,
            None => None,
        }
        .unwrap_or_else(|| self.remote_io.clone());
        // With the deployed package's Modbus RTU lines (runtime v0.24.0).
        let remotes = match &deployed {
            Some(installed) => crate::plc_services::add_rtu(&installed.dir, remotes).map_err(|e| format!("deployed program: {e}"))?,
            None => remotes,
        };
        if !remotes.is_empty() {
            scanner.set_remotes(crate::remote_io::Remote::open(&remotes)?);
        }
        if let Some((config, base)) = bus_config {
            scanner = scanner.with_bus_config(config, base);
        }
        if let (true, Some(bus)) = (empty, &self.bus) {
            scanner = scanner.with_pending_bus(bus.clone(), base.to_path_buf());
        }
        Ok(Startup {
            scanner,
            io: handle,
            package_bus: package_bus.is_some(),
            knx_config: package_bus.and_then(|p| p.knx_config),
        })
    }
}

/// What [`RuntimeConfig::start`] sets up.
pub struct Startup {
    pub scanner: Scanner,
    pub io: Option<crate::io::SimulatedHandle>,
    /// The program runs with the bus setup from its package.
    pub package_bus: bool,
    /// The KNX gateway configuration to start, from the package.
    pub knx_config: Option<PathBuf>,
}

fn yes() -> bool {
    true
}
