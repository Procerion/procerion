//! Receiving a program over the control port: `procerion.deploy.begin`, then
//! `procerion.deploy.chunk` with base64 pieces in order, then `procerion.deploy.finish`, which
//! checks the package, loads the program and swaps it in (docs/PROCERION-RUNTIME.md, «Deploy»).
//! One upload at a time; an upload nobody has touched for a minute may be replaced.
use crate::bundle::MAX_BYTES;
use crate::control::Controller;
use crate::native::NativeProgram;
use crate::store::ProgramStore;
use base64::Engine;
use plc_runtime_client::{validate_program, ErrorKind, RpcError};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const BEGIN_METHOD: &str = "procerion.deploy.begin";
pub const CHUNK_METHOD: &str = "procerion.deploy.chunk";
pub const FINISH_METHOD: &str = "procerion.deploy.finish";
/// Largest piece of the package per chunk, before base64.
pub const MAX_CHUNK_BYTES: usize = 512 * 1024;
const STALE: Duration = Duration::from_secs(60);

struct Upload {
    id: String,
    session: u64,
    path: PathBuf,
    file: std::fs::File,
    size: u64,
    received: u64,
    sha256: String,
    hasher: Sha256,
    program: String,
    touched: Instant,
}

pub struct Deployer {
    store: ProgramStore,
    upload: Mutex<Option<Upload>>,
    next: AtomicU64,
}

fn invalid(message: impl Into<String>) -> RpcError {
    RpcError::new(ErrorKind::InvalidRequest, message)
}

fn failed(message: impl Into<String>) -> RpcError {
    RpcError::new(ErrorKind::Failed, message)
}

fn parse<T: for<'de> Deserialize<'de>>(params: Value) -> Result<T, RpcError> {
    serde_json::from_value(params).map_err(|e| invalid(format!("Invalid upload: {e}")))
}

impl Deployer {
    /// The directory of the program that is loaded after a restart, if any.
    pub fn current_installed(&self) -> Option<crate::store::Installed> {
        self.store.current().ok().flatten()
    }

    pub fn current_dir(&self) -> Option<std::path::PathBuf> {
        self.store.current().ok().flatten().map(|installed| installed.dir)
    }

    /// The installed program loaded again from a fresh copy of its library (`runtime.retain.reset`):
    /// a library loaded again under its own name would keep its variables. Earlier copies are
    /// removed when nothing holds them.
    pub fn reload(&self) -> Result<NativeProgram, RpcError> {
        let installed = self
            .store
            .current()
            .map_err(failed)?
            .ok_or_else(|| invalid("No program is installed"))?;
        let name = installed
            .library
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| failed("The installed program has no library"))?;
        if let Ok(entries) = std::fs::read_dir(&installed.dir) {
            for entry in entries.flatten() {
                if entry.file_name().to_string_lossy().starts_with("reset-") {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let copy = installed.dir.join(format!("reset-{stamp}-{name}"));
        std::fs::copy(&installed.library, &copy)
            .map_err(|e| failed(format!("The program could not be copied: {e}")))?;
        NativeProgram::load(&copy, &installed.debug_map).map_err(|error| {
            let _ = std::fs::remove_file(&copy);
            failed(format!("The program could not be loaded again: {error}"))
        })
    }

    pub fn new(store: ProgramStore) -> Self {
        Self {
            store,
            upload: Mutex::new(None),
            next: AtomicU64::new(1),
        }
    }

    pub fn target(&self) -> &str {
        self.store.target()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Upload>> {
        self.upload.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn begin(&self, session: u64, params: Value) -> Result<Value, RpcError> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Begin {
            program: String,
            target: String,
            size: u64,
            sha256: String,
        }
        let begin: Begin = parse(params)?;
        validate_program(&begin.program).map_err(invalid)?;
        if begin.sha256.len() != 64
            || !begin
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(invalid("SHA-256 must be 64 lowercase hexadecimal characters"));
        }
        if begin.size == 0 || begin.size > MAX_BYTES {
            return Err(invalid(format!(
                "The program package must be between 1 byte and {} MiB",
                MAX_BYTES / 1024 / 1024
            )));
        }
        if begin.target != self.store.target() {
            return Err(RpcError::new(
                ErrorKind::Unsupported,
                format!(
                    "The program is built for {}, the runtime is {}",
                    begin.target,
                    self.store.target()
                ),
            ));
        }
        let mut upload = self.lock();
        if let Some(current) = upload.as_ref() {
            if current.session != session && current.touched.elapsed() < STALE {
                return Err(RpcError::new(
                    ErrorKind::Busy,
                    "Another upload to the runtime is running",
                ));
            }
        }
        if let Some(old) = upload.take() {
            drop(old.file);
            let _ = std::fs::remove_file(&old.path);
        }
        let id = format!("u{}", self.next.fetch_add(1, Ordering::Relaxed));
        let path = self.store.incoming(&id);
        let file = std::fs::File::create(&path)
            .map_err(|e| failed(format!("Could not store the program package: {e}")))?;
        *upload = Some(Upload {
            id: id.clone(),
            session,
            path,
            file,
            size: begin.size,
            received: 0,
            sha256: begin.sha256,
            hasher: Sha256::new(),
            program: begin.program,
            touched: Instant::now(),
        });
        Ok(json!({"upload": id, "max_chunk_bytes": MAX_CHUNK_BYTES}))
    }

    pub fn chunk(&self, session: u64, params: Value) -> Result<Value, RpcError> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Chunk {
            upload: String,
            offset: u64,
            data: String,
        }
        let chunk: Chunk = parse(params)?;
        if chunk.data.len() > MAX_CHUNK_BYTES.div_ceil(3) * 4 {
            return Err(invalid("The chunk is too large"));
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(chunk.data.as_bytes())
            .map_err(|_| invalid("The chunk is not valid base64"))?;
        let mut guard = self.lock();
        let upload = guard
            .as_mut()
            .filter(|u| u.id == chunk.upload && u.session == session)
            .ok_or_else(|| invalid("Unknown upload"))?;
        if chunk.offset != upload.received {
            return Err(invalid(format!(
                "The chunk starts at {}, the runtime expects {}",
                chunk.offset, upload.received
            )));
        }
        if upload.received + bytes.len() as u64 > upload.size {
            return Err(invalid("More data than the stated size"));
        }
        upload
            .file
            .write_all(&bytes)
            .map_err(|e| failed(format!("Could not store the program package: {e}")))?;
        upload.hasher.update(&bytes);
        upload.received += bytes.len() as u64;
        upload.touched = Instant::now();
        Ok(json!({"received": upload.received}))
    }

    /// Checks the package, loads the program and swaps it in. The old program runs on if any
    /// step fails.
    pub fn finish(
        &self,
        session: u64,
        params: Value,
        controller: &Controller,
    ) -> Result<Value, RpcError> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Finish {
            upload: String,
            /// Online change (runtime v0.87.0): `all` carries every value over, by path and type.
            #[serde(default)]
            keep: crate::retain::Carry,
        }
        let finish: Finish = parse(params)?;
        let upload = {
            let mut guard = self.lock();
            match guard.as_ref() {
                Some(u) if u.id == finish.upload && u.session == session => guard.take(),
                _ => None,
            }
        }
        .ok_or_else(|| invalid("Unknown upload"))?;
        let path = upload.path.clone();
        let result = self.install(upload, controller, finish.keep);
        let _ = std::fs::remove_file(&path);
        result?;
        Ok(serde_json::to_value(controller.snapshot()).unwrap_or(Value::Null))
    }

    fn install(
        &self,
        mut upload: Upload,
        controller: &Controller,
        keep: crate::retain::Carry,
    ) -> Result<(), RpcError> {
        if upload.received != upload.size {
            return Err(invalid(format!(
                "The upload is incomplete: {} of {} bytes",
                upload.received, upload.size
            )));
        }
        upload
            .file
            .flush()
            .map_err(|e| failed(format!("Could not store the program package: {e}")))?;
        drop(upload.file);
        if format!("{:x}", upload.hasher.finalize()) != upload.sha256 {
            return Err(RpcError::new(
                ErrorKind::ArtifactMismatch,
                "The program package arrived with the wrong SHA-256",
            ));
        }
        let (header, installed) = self
            .store
            .install(&upload.path)
            .map_err(|e| failed(format!("The program package was rejected: {e}")))?;
        let remove = || {
            let _ = std::fs::remove_dir_all(&installed.dir);
        };
        if header.program != upload.program {
            remove();
            return Err(RpcError::new(
                ErrorKind::ArtifactMismatch,
                "The program package is for a different program than the upload",
            ));
        }
        let program = match NativeProgram::load(&installed.library, &installed.debug_map) {
            Ok(program) => program,
            Err(error) => {
                remove();
                return Err(failed(format!(
                    "The program could not be loaded, the old one keeps running: {error}"
                )));
            }
        };
        // The HMI gateway (runtime v0.17.0) is checked before the running program is touched.
        if let Err(error) = controller.check_hmi(&installed.dir) {
            remove();
            return Err(failed(format!(
                "The HMI setup cannot be used, the old program keeps running: {error}"
            )));
        }
        // And the OPC UA server (runtime v0.73.0).
        if let Err(error) = controller.check_opcua(&installed.dir) {
            remove();
            return Err(failed(format!(
                "The OPC UA setup cannot be used, the old program keeps running: {error}"
            )));
        }
        // And the services of extensions (runtime v0.79.0).
        if let Err(error) = controller.check_extensions(&installed.dir) {
            remove();
            return Err(failed(format!(
                "The program's services cannot be used, the old program keeps running: {error}"
            )));
        }
        // The PLC services (runtime v0.24.0) are checked before the running program is touched.
        if let Err(error) = crate::plc_services::load(&installed.dir) {
            remove();
            return Err(failed(format!("The PLC services cannot be used, the old program keeps running: {error}")));
        }
        // So is the black box (runtime v0.27.0).
        if let Err(error) = crate::blackbox::load(&installed.dir) {
            remove();
            return Err(failed(format!("The black box cannot be used, the old program keeps running: {error}")));
        }
        // And the symbol configuration (runtime v0.42.0).
        if let Err(error) = crate::symbols::load(&installed.dir) {
            remove();
            return Err(failed(format!("The symbol configuration cannot be used, the old program keeps running: {error}")));
        }
        // And the alarms whose history is kept (runtime v0.43.0).
        if let Err(error) = crate::alarm_history::load(&installed.dir) {
            remove();
            return Err(failed(format!("The alarm history cannot be used, the old program keeps running: {error}")));
        }
        // And the recipes the program loads and saves (runtime v0.60.0).
        if let Err(error) = crate::recipes::load(&installed.dir) {
            remove();
            return Err(failed(format!("The recipes cannot be used, the old program keeps running: {error}")));
        }
        // And the data sources it fetches (runtime v0.65.0).
        let data_sources = match crate::datasources::load(&installed.dir) {
            Ok(setup) => setup,
            Err(error) => {
                remove();
                return Err(failed(format!("The data sources cannot be used, the old program keeps running: {error}")));
            }
        };
        // What MQTT publishes must be in the symbol configuration, when there is one (runtime
        // v0.77.0).
        if let (Some(setup), Ok(Some(config))) = (&data_sources, crate::symbols::load(&installed.dir)) {
            if let Some(problem) = crate::symbols::publish_problem(setup, &crate::symbols::Symbols::new(&config)) {
                remove();
                return Err(failed(format!("{problem}; the old program keeps running.")));
            }
        }
        // The program's own bus setup: regions are made and the gateway checked before the
        // running program is touched.
        let bus = match crate::package_bus::PackageBus::load(&installed.dir) {
            Ok(bus) => bus,
            Err(error) => {
                remove();
                return Err(failed(format!(
                    "The bus setup in the package is invalid: {error}"
                )));
            }
        };
        // The couplers: from the package, or from the runtime configuration when it brings
        // none. Opened before the running program is touched; swapped only when they change.
        let wanted = match crate::remote_io::load(&installed.dir) {
            Ok(Some(sources)) => sources,
            Ok(None) => controller.configured_remotes().to_vec(),
            Err(error) => {
                remove();
                return Err(failed(format!(
                    "The coupler setup in the package is invalid: {error}"
                )));
            }
        };
        // With the package's Modbus RTU lines (runtime v0.24.0).
        let wanted = match crate::plc_services::add_rtu(&installed.dir, wanted) {
            Ok(wanted) => wanted,
            Err(error) => {
                remove();
                return Err(failed(format!("The Modbus RTU lines in the package are invalid: {error}")));
            }
        };
        let remotes = if wanted == controller.remote_sources() {
            None
        } else {
            match crate::remote_io::Remote::open(&wanted) {
                Ok(remotes) => Some(remotes),
                Err(error) => {
                    remove();
                    return Err(failed(format!(
                        "The couplers could not be opened, the old program keeps running: {error}"
                    )));
                }
            }
        };
        let had_package_bus = controller.package_bus();
        if bus.is_none() && !had_package_bus {
            if let Err(error) = controller.replace_with_io(Box::new(program), None, remotes, keep) {
                remove();
                return Err(error);
            }
        } else {
            let Some(setup) = controller.bus_setup().cloned() else {
                remove();
                return Err(RpcError::new(
                    ErrorKind::Unsupported,
                    "The runtime was started without a signal bus and does not take programs with a bus setup",
                ));
            };
            let prepared = match &bus {
                Some(bus) => {
                    let checked = if bus.knx.is_some() {
                        setup.services.check_knx()
                    } else {
                        Ok(())
                    };
                    match checked.and_then(|()| bus.prepare(&setup.root)) {
                        Ok(prepared) => Some(prepared),
                        Err(error) => {
                            remove();
                            return Err(failed(format!(
                                "The bus setup could not be applied, the old program keeps running: {error}"
                            )));
                        }
                    }
                }
                None => None,
            };
            // The gateway writes the old input group; it stops before the bus changes hands.
            let old_knx = setup.services.knx_config();
            let _ = setup.services.set_knx(None);
            let config = prepared
                .as_ref()
                .map(|p| (p.config.clone(), std::path::PathBuf::new()));
            if let Err(error) = controller.replace_with_io(Box::new(program), Some(config), remotes, keep)
            {
                if let Err(again) = setup.services.set_knx(old_knx.as_deref()) {
                    eprintln!("deploy: the old KNX gateway did not start again: {again}");
                }
                remove();
                return Err(error);
            }
            controller.set_package_bus(prepared.is_some());
            let knx = prepared.as_ref().and_then(|p| p.knx_config.clone());
            if let Some(prepared) = &prepared {
                crate::package_bus::clean(&setup.root, &prepared.config.dir);
            }
            if let Err(error) = setup.services.set_knx(knx.as_deref()) {
                let _ = self.store.make_current(&installed);
                return Err(failed(format!(
                    "The program runs, but the KNX gateway did not start: {error}"
                )));
            }
        }
        eprintln!("deploy: program {} is running", header.program);
        // The gateway's limits come before the gateway (re)starts.
        controller.apply_symbols(Some(&installed.dir));
        if let Err(error) = controller.apply_hmi(Some(&installed.dir)) {
            let _ = self.store.make_current(&installed);
            return Err(failed(format!(
                "The program runs, but the HMI gateway did not start: {error}"
            )));
        }
        if let Err(error) = controller.apply_opcua(Some(&installed.dir)) {
            let _ = self.store.make_current(&installed);
            return Err(failed(format!(
                "The program runs, but the OPC UA server did not start: {error}"
            )));
        }
        if let Err(error) = controller.apply_extensions(Some(&installed.dir)) {
            let _ = self.store.make_current(&installed);
            return Err(failed(format!(
                "The program runs, but its services did not start: {error}"
            )));
        }
        if let Err(error) = controller.apply_plc_services(Some(&installed.dir)) {
            let _ = self.store.make_current(&installed);
            return Err(failed(format!("The program runs, but a PLC service did not start: {error}")));
        }
        if let Err(error) = controller.apply_black_box(Some(&installed.dir)) {
            let _ = self.store.make_current(&installed);
            return Err(failed(format!("The program runs, but its black box did not start: {error}")));
        }
        if let Err(error) = controller.apply_alarms(Some(&installed.dir)) {
            let _ = self.store.make_current(&installed);
            return Err(failed(format!("The program runs, but its alarm history did not start: {error}")));
        }
        if let Err(error) = controller.apply_recipes(Some(&installed.dir)) {
            let _ = self.store.make_current(&installed);
            return Err(failed(format!("The program runs, but its recipes cannot be used: {error}")));
        }
        if let Err(error) = controller.apply_data_sources(Some(&installed.dir)) {
            let _ = self.store.make_current(&installed);
            return Err(failed(format!("The program runs, but its data sources cannot be used: {error}")));
        }
        if let Err(error) = self.store.make_current(&installed) {
            return Err(failed(format!(
                "The program runs, but will not be loaded after a restart: {error}"
            )));
        }
        self.store.clean(&[]);
        Ok(())
    }
}
