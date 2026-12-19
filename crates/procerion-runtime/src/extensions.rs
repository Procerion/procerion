//! Services from extensions (runtime v0.79.0, plugin API v1.44, see
//! [`plc_runtime_client::extensions`]): the extensions installed beside the runtime
//! ([`Store`]), and how the runtime starts the services a program uses ([`Host`]).
//!
//! An extension lies in `extensions/<id>/` beside the runtime, with the package's header as
//! `extension.json`. Installing replaces the folder (the old one is kept as `<id>.old` until
//! the next install). The program package's `services.json` names the services; at a deploy the
//! runtime checks that each is installed in a version that is new enough and that its variables
//! are in the program, before the running program is touched. Each service then runs as its own
//! process (see [`crate::services`]), logs in on the control port with a secret of this run of
//! the runtime and reaches only the variables `services.json` gives it.
use crate::services::Launch;
use plc_runtime_client::extensions::{
    self as contract, ExtensionList, InstallBegin, InstallDone, Installed, PackageHeader,
    ServiceSetup, ServiceUse,
};
use plc_runtime_client::opcua::{OpcuaSymbol, OpcuaSymbols};
use plc_runtime_client::{ErrorKind, RpcError};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::CertificateDer;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The package header kept in an extension's folder.
pub const HEADER_FILE: &str = "extension.json";
const MAX_CHUNK_BYTES: usize = 512 * 1024;
const STALE: Duration = Duration::from_secs(60);

fn invalid(message: impl Into<String>) -> RpcError {
    RpcError::new(ErrorKind::InvalidRequest, message)
}

fn failed(message: impl Into<String>) -> RpcError {
    RpcError::new(ErrorKind::Failed, message)
}

/// The services a program directory uses, if it has `services.json`.
pub fn settings(dir: &Path) -> Result<Option<ServiceSetup>, String> {
    let path = dir.join(contract::SETUP_FILE);
    if !path.is_file() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let setup: ServiceSetup =
        serde_json::from_str(&text).map_err(|e| format!("the services are invalid: {e}"))?;
    setup.check()?;
    Ok(Some(setup).filter(|setup| !setup.services.is_empty()))
}

struct Upload {
    session: u64,
    id: String,
    begin: InstallBegin,
    bytes: Vec<u8>,
    touched: Instant,
}

/// The extensions installed beside the runtime.
pub struct Store {
    dir: PathBuf,
    upload: Mutex<Option<Upload>>,
    /// Installs and removals one at a time.
    changing: Mutex<()>,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            upload: Mutex::new(None),
            changing: Mutex::new(()),
        }
    }

    /// `extensions/` beside the running executable, or `PROCERION_EXTENSIONS`.
    pub fn beside_executable() -> Option<Self> {
        if let Some(dir) = std::env::var_os("PROCERION_EXTENSIONS") {
            return Some(Self::new(PathBuf::from(dir)));
        }
        let exe = std::env::current_exe().ok()?;
        Some(Self::new(exe.parent()?.join("extensions")))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The installed extension `id` and its folder.
    pub fn find(&self, id: &str) -> Option<(PackageHeader, PathBuf)> {
        if !contract::valid_id(id) {
            return None;
        }
        let dir = self.dir.join(id);
        let text = std::fs::read_to_string(dir.join(HEADER_FILE)).ok()?;
        let header: PackageHeader = serde_json::from_str(&text).ok()?;
        (header.id == id && header.check().is_ok()).then_some((header, dir))
    }

    /// Every installed extension, by id.
    pub fn list(&self) -> Vec<PackageHeader> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut found: Vec<PackageHeader> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
            .filter_map(|name| self.find(&name).map(|(header, _)| header))
            .collect();
        found.sort_by(|a, b| a.id.cmp(&b.id));
        found
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Upload>> {
        self.upload.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn begin(&self, session: u64, params: Value) -> Result<Value, RpcError> {
        let begin: InstallBegin = serde_json::from_value(params)
            .map_err(|e| invalid(format!("Invalid extension: {e}")))?;
        if !contract::valid_id(&begin.id) || !contract::valid_version(&begin.version) {
            return Err(invalid("The extension has no valid id or version"));
        }
        let target = crate::bundle::current_target();
        if begin.target != target {
            return Err(RpcError::new(
                ErrorKind::Unsupported,
                format!(
                    "The extension is built for {}, the runtime is {target}",
                    begin.target
                ),
            ));
        }
        if begin.size == 0 || begin.size > contract::MAX_BYTES {
            return Err(invalid("The extension has an invalid size"));
        }
        if begin.sha256.len() != 64
            || !begin
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(invalid(
                "SHA-256 must be 64 lowercase hexadecimal characters",
            ));
        }
        let mut upload = self.lock();
        if upload
            .as_ref()
            .is_some_and(|u| u.session != session && u.touched.elapsed() < STALE)
        {
            return Err(RpcError::new(
                ErrorKind::Busy,
                "Another extension is being installed",
            ));
        }
        let id = format!("extension-{session}");
        *upload = Some(Upload {
            session,
            id: id.clone(),
            bytes: Vec::with_capacity(begin.size as usize),
            begin,
            touched: Instant::now(),
        });
        Ok(json!({"upload": id, "max_chunk_bytes": MAX_CHUNK_BYTES}))
    }

    pub fn chunk(&self, session: u64, params: Value) -> Result<Value, RpcError> {
        use base64::Engine;
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Chunk {
            upload: String,
            offset: u64,
            data: String,
        }
        let chunk: Chunk = serde_json::from_value(params)
            .map_err(|e| invalid(format!("Invalid extension: {e}")))?;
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
            .ok_or_else(|| invalid("Unknown extension upload"))?;
        if chunk.offset != upload.bytes.len() as u64
            || upload.bytes.len() as u64 + bytes.len() as u64 > upload.begin.size
        {
            return Err(invalid("The chunk does not fit in the extension"));
        }
        upload.bytes.extend_from_slice(&bytes);
        upload.touched = Instant::now();
        Ok(json!({"received": upload.bytes.len()}))
    }

    /// Checks, unpacks and installs the uploaded extension.
    pub fn finish(&self, session: u64, params: Value) -> Result<InstallDone, RpcError> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Finish {
            upload: String,
        }
        let finish: Finish = serde_json::from_value(params)
            .map_err(|e| invalid(format!("Invalid extension: {e}")))?;
        let upload = {
            let mut guard = self.lock();
            match guard.as_ref() {
                Some(u) if u.id == finish.upload && u.session == session => guard.take(),
                _ => None,
            }
        }
        .ok_or_else(|| invalid("Unknown extension upload"))?;
        if upload.bytes.len() as u64 != upload.begin.size {
            return Err(invalid("The extension is incomplete"));
        }
        if format!("{:x}", Sha256::digest(&upload.bytes)) != upload.begin.sha256 {
            return Err(RpcError::new(
                ErrorKind::ArtifactMismatch,
                "The extension arrived with the wrong SHA-256",
            ));
        }
        self.install(&upload.bytes, &upload.begin)
    }

    /// Installs a package: `begin` says what it must be.
    pub fn install(&self, bytes: &[u8], begin: &InstallBegin) -> Result<InstallDone, RpcError> {
        let _changing = self.changing.lock().unwrap_or_else(|e| e.into_inner());
        std::fs::create_dir_all(&self.dir)
            .map_err(|e| failed(format!("{}: {e}", self.dir.display())))?;
        let staged = self.dir.join(format!(".installing-{}", begin.id));
        let _ = std::fs::remove_dir_all(&staged);
        let header = contract::unpack(bytes, &staged, &crate::bundle::current_target())
            .map_err(|e| failed(format!("The extension was rejected: {e}")))?;
        if header.id != begin.id || header.version != begin.version {
            let _ = std::fs::remove_dir_all(&staged);
            return Err(RpcError::new(
                ErrorKind::ArtifactMismatch,
                "The extension is not the one the upload named",
            ));
        }
        let text = serde_json::to_string_pretty(&header).map_err(|e| failed(e.to_string()))?;
        std::fs::write(staged.join(HEADER_FILE), text).map_err(|e| failed(e.to_string()))?;
        let target = self.dir.join(&header.id);
        let old = self.dir.join(format!("{}.old", header.id));
        let replaced = self
            .find(&header.id)
            .map(|(installed, _)| installed.version);
        if target.exists() {
            let _ = std::fs::remove_dir_all(&old);
            std::fs::rename(&target, &old)
                .map_err(|e| failed(format!("{}: {e}", target.display())))?;
        }
        if let Err(error) = std::fs::rename(&staged, &target) {
            if old.exists() {
                let _ = std::fs::rename(&old, &target);
            }
            let _ = std::fs::remove_dir_all(&staged);
            return Err(failed(format!("{}: {error}", target.display())));
        }
        Ok(InstallDone {
            id: header.id,
            version: header.version,
            replaced,
        })
    }

    /// Removes an installed extension (the caller checks that no program uses it).
    pub fn remove(&self, id: &str) -> Result<(), RpcError> {
        let _changing = self.changing.lock().unwrap_or_else(|e| e.into_inner());
        if self.find(id).is_none() {
            return Err(invalid(format!("{id} is not installed")));
        }
        let dir = self.dir.join(id);
        std::fs::remove_dir_all(&dir).map_err(|e| failed(format!("{}: {e}", dir.display())))?;
        let _ = std::fs::remove_dir_all(self.dir.join(format!("{id}.old")));
        Ok(())
    }

    /// [`contract::LIST_METHOD`]: `running` names the services that run.
    pub fn answer_list(&self, running: &[String]) -> ExtensionList {
        ExtensionList {
            extensions: self
                .list()
                .into_iter()
                .map(|header| Installed {
                    running: running.contains(&header.id),
                    id: header.id,
                    version: header.version,
                    title: header.title,
                })
                .collect(),
        }
    }
}

/// What the runtime knows to start services: its control port, the CA at the top of its
/// certificate chain, the plugin the services reach it through, the key their login secrets
/// come from, and where they keep their own data.
pub struct Host {
    control_port: u16,
    ca: Option<PathBuf>,
    /// The control port's certificate: the services reach the port at a name it is for.
    certificate: Option<PathBuf>,
    adapter: Option<PathBuf>,
    key: [u8; 32],
    data: PathBuf,
}

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Host")
            .field("control_port", &self.control_port)
            .field("data", &self.data)
            .finish_non_exhaustive()
    }
}

/// A service ready to start.
#[derive(Debug)]
pub struct Prepared {
    pub id: String,
    pub title: String,
    pub launch: Launch,
}

impl Host {
    /// For the control port `listen` with the certificates of `store`; the services keep their
    /// data in `base/extension-data/<id>`.
    pub fn new(
        listen: &str,
        store: Option<&crate::certificate::Store>,
        base: &Path,
    ) -> Result<Self, String> {
        let control_port = listen
            .rsplit(':')
            .next()
            .and_then(|port| port.parse::<u16>().ok())
            .filter(|port| *port != 0)
            .ok_or_else(|| format!("control.listen {listen:?} has no port"))?;
        let ca = store
            .filter(|store| store.tls_files().is_some())
            .map(|store| store.anchor_file())
            .filter(|ca| ca.is_file());
        let certificate = store
            .and_then(|store| store.tls_files())
            .map(|(certificate, _)| certificate.to_path_buf());
        let mut key = [0u8; 32];
        getrandom::getrandom(&mut key).map_err(|e| format!("no random numbers: {e}"))?;
        Ok(Self {
            control_port,
            ca,
            certificate,
            adapter: crate::services::beside_runtime(
                "PROCERION_RUNTIME_ADAPTER",
                "procerion-runtime-adapter",
            ),
            key,
            data: base.join("extension-data"),
        })
    }

    /// For tests: the given port, CA, adapter and data folder.
    pub fn with(
        control_port: u16,
        ca: Option<PathBuf>,
        adapter: Option<PathBuf>,
        data: PathBuf,
    ) -> Self {
        let mut key = [0u8; 32];
        let _ = getrandom::getrandom(&mut key);
        Self {
            control_port,
            ca,
            certificate: None,
            adapter,
            key,
            data,
        }
    }

    /// The control port's endpoint for a service on this PLC. The port is reached on this
    /// computer, but TLS checks the name: a certificate made for the PLC's address alone
    /// (`procerion-runtime certificate DIR --host 192.0.2.10`) is not for 127.0.0.1. So the
    /// name is one the certificate has: 127.0.0.1 or localhost when it has them, else its first
    /// IP address, else its first name (runtime v0.81.0; before, 127.0.0.1 always, and a service
    /// could not log in when the certificate lacked it).
    pub fn endpoint(&self) -> String {
        let names = self
            .certificate
            .as_deref()
            .and_then(|path| CertificateDer::pem_file_iter(path).ok()?.next()?.ok())
            .map(|der| plc_runtime_client::certificate::hosts(&der))
            .unwrap_or_default();
        format!("tls://{}:{}", local_name(&names), self.control_port)
    }

    /// The login secret of the service of extension `id` in this run of the runtime.
    pub fn secret(&self, id: &str) -> String {
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &self.key);
        let tag = ring::hmac::sign(&key, id.as_bytes());
        tag.as_ref().iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Whether `password` is the secret of the service of extension `id`.
    pub fn verify(&self, id: &str, password: &str) -> bool {
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &self.key);
        let Some(tag) = (0..password.len())
            .step_by(2)
            .map(|i| {
                password
                    .get(i..i + 2)
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
            })
            .collect::<Option<Vec<u8>>>()
        else {
            return false;
        };
        ring::hmac::verify(&key, id.as_bytes(), &tag).is_ok()
    }

    /// Checks the services of the program in `dir` before a deploy changes anything: each is
    /// installed in a version that is new enough, and its variables are in the program.
    pub fn check(&self, dir: &Path, store: &Store) -> Result<(), String> {
        let Some(setup) = settings(dir)? else {
            return Ok(());
        };
        self.check_programs()?;
        let table = crate::toolchain::symbol_table(&dir.join(crate::bundle::DEBUG_MAP))?;
        for service in &setup.services {
            let (header, _) = store.find(&service.id).ok_or_else(|| {
                format!(
                    "the program uses the extension {}, which is not installed on the PLC",
                    service.id
                )
            })?;
            if !service.version.is_empty() && !contract::at_least(&header.version, &service.version)
            {
                return Err(format!(
                    "the program needs {} {} or newer; the PLC has {}",
                    header.title, service.version, header.version
                ));
            }
            for path in service.reads.iter().chain(&service.writes) {
                if !table
                    .symbols
                    .iter()
                    .any(|s| s.path.eq_ignore_ascii_case(path))
                {
                    return Err(format!(
                        "{}: the program has no variable {path}",
                        header.title
                    ));
                }
            }
        }
        Ok(())
    }

    fn check_programs(&self) -> Result<(), String> {
        match &self.adapter {
            Some(path) if path.is_file() => {}
            Some(path) => {
                return Err(format!(
                    "the program uses services, but {} is missing (put procerion-runtime-adapter next to the runtime)",
                    path.display()
                ))
            }
            None => return Err("the place of procerion-runtime-adapter is unknown".into()),
        }
        if self.ca.is_none() {
            return Err("the services need the control port's TLS certificate".into());
        }
        Ok(())
    }

    /// Writes each service's configuration and variables into the program directory and says
    /// how to start it. `secrets` gives the PLC's secrets by name; a missing one is left out
    /// (the service says it lacks it).
    pub fn prepare(
        &self,
        dir: &Path,
        store: &Store,
        symbols: Option<&crate::symbols::Symbols>,
        secrets: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Vec<Prepared>, String> {
        let Some(setup) = settings(dir)? else {
            return Ok(Vec::new());
        };
        self.check(dir, store)?;
        let table = crate::toolchain::symbol_table(&dir.join(crate::bundle::DEBUG_MAP))?;
        let mut prepared = Vec::new();
        for service in &setup.services {
            let (header, folder) = store
                .find(&service.id)
                .ok_or_else(|| format!("{} is not installed", service.id))?;
            let config = dir.join(contract::config_file(&service.id));
            let text = serde_json::to_string_pretty(&service.config).map_err(|e| e.to_string())?;
            std::fs::write(&config, text).map_err(|e| format!("{}: {e}", config.display()))?;
            let offered = offered(service, &table.symbols, symbols);
            let file = OpcuaSymbols {
                program: table.program.clone(),
                runtime: table.runtime.clone(),
                symbols: offered,
            };
            let list = dir.join(contract::symbols_file(&service.id));
            std::fs::write(
                &list,
                serde_json::to_string(&file).map_err(|e| e.to_string())?,
            )
            .map_err(|e| format!("{}: {e}", list.display()))?;
            let data = self.data.join(&service.id);
            std::fs::create_dir_all(&data).map_err(|e| format!("{}: {e}", data.display()))?;
            let mut env = vec![(
                "PROCERION_RUNTIME_PASSWORD".to_owned(),
                self.secret(&service.id),
            )];
            for name in &service.secrets {
                if let Some(value) = secrets(name) {
                    env.push((contract::secret_variable(name), value));
                }
            }
            let args: Vec<std::ffi::OsString> = vec![
                "--config".into(),
                config.into(),
                "--symbols".into(),
                list.into(),
                "--data".into(),
                data.into(),
                "--endpoint".into(),
                self.endpoint().into(),
                "--username".into(),
                contract::service_user(&service.id).into(),
                "--adapter".into(),
                self.adapter.clone().unwrap_or_default().into(),
                "--ca".into(),
                self.ca.clone().unwrap_or_default().into(),
            ];
            prepared.push(Prepared {
                id: service.id.clone(),
                title: header.title.clone(),
                launch: Launch {
                    program: folder.join(&header.program),
                    args,
                    env,
                },
            });
        }
        Ok(prepared)
    }
}

/// The name a service on this PLC reaches the control port at, among a certificate's names.
fn local_name(names: &[String]) -> String {
    let ip = |name: &&String| name.parse::<std::net::IpAddr>().is_ok();
    let chosen = ["127.0.0.1", "localhost", "::1"]
        .iter()
        .find_map(|local| names.iter().find(|n| n.eq_ignore_ascii_case(local)))
        .or_else(|| names.iter().find(ip))
        .or_else(|| names.first());
    match chosen {
        Some(name) if name.contains(':') => format!("[{name}]"),
        Some(name) => name.clone(),
        None => "127.0.0.1".into(),
    }
}

/// The variables of `service` with their types, writable where the service writes and the
/// symbol configuration lets services write.
fn offered(
    service: &ServiceUse,
    table: &[plc_runtime_client::Symbol],
    symbols: Option<&crate::symbols::Symbols>,
) -> Vec<OpcuaSymbol> {
    table
        .iter()
        .filter(|symbol| service.may_read(&symbol.path))
        .filter_map(|symbol| {
            let configured = match symbols {
                None => Some(true),
                Some(symbols) => symbols
                    .access(&symbol.path)
                    .map(|access| access == crate::symbols::Access::ReadWrite),
            }?;
            Some(OpcuaSymbol {
                symbol: symbol.clone(),
                writable: configured && service.may_write(&symbol.path),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn begin(bytes: &[u8], id: &str, version: &str) -> InstallBegin {
        InstallBegin {
            id: id.into(),
            version: version.into(),
            target: crate::bundle::current_target(),
            size: bytes.len() as u64,
            sha256: format!("{:x}", Sha256::digest(bytes)),
        }
    }

    fn package(version: &str) -> Vec<u8> {
        contract::write_package(
            "org.example.echo",
            version,
            &crate::bundle::current_target(),
            "Echo",
            "echo",
            &[("echo".to_owned(), version.as_bytes().to_vec(), true)],
        )
        .unwrap()
    }

    #[test]
    fn an_extension_is_installed_in_pieces_replaced_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("extensions"));
        let bytes = package("0.1.0");
        let params = serde_json::to_value(begin(&bytes, "org.example.echo", "0.1.0")).unwrap();
        let upload = store.begin(1, params).unwrap()["upload"]
            .as_str()
            .unwrap()
            .to_owned();
        use base64::Engine;
        let (first, rest) = bytes.split_at(10);
        for (offset, part) in [(0, first), (10, rest)] {
            store
                .chunk(1, json!({"upload": upload, "offset": offset, "data": base64::engine::general_purpose::STANDARD.encode(part)}))
                .unwrap();
        }
        // Another connection cannot finish it.
        assert!(store.finish(2, json!({"upload": upload})).is_err());
        let done = store.finish(1, json!({"upload": upload})).unwrap();
        assert_eq!((done.version.as_str(), done.replaced), ("0.1.0", None));
        let newer = package("0.2.0");
        let done = store
            .install(&newer, &begin(&newer, "org.example.echo", "0.2.0"))
            .unwrap();
        assert_eq!(done.replaced.as_deref(), Some("0.1.0"));
        let list = store.answer_list(&["org.example.echo".to_owned()]);
        assert_eq!(list.extensions.len(), 1);
        assert!(list.extensions[0].running && list.extensions[0].version == "0.2.0");
        // The package must be the one the upload named.
        assert!(store
            .install(&newer, &begin(&newer, "org.example.echo", "0.3.0"))
            .is_err());
        store.remove("org.example.echo").unwrap();
        assert!(store.list().is_empty());
        assert!(store.remove("org.example.echo").is_err());
    }

    #[test]
    fn a_service_reaches_the_control_port_at_a_name_of_its_certificate() {
        let names = |list: &[&str]| list.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(local_name(&names(&["192.0.2.10"])), "192.0.2.10");
        assert_eq!(
            local_name(&names(&["plc.example", "192.0.2.10"])),
            "192.0.2.10"
        );
        assert_eq!(
            local_name(&names(&["192.0.2.10", "localhost"])),
            "localhost"
        );
        assert_eq!(local_name(&names(&["plc.example"])), "plc.example");
        assert_eq!(local_name(&names(&["2001:db8::1"])), "[2001:db8::1]");
        assert_eq!(local_name(&[]), "127.0.0.1");
        // With the runtime's own certificate for the PLC's address.
        let base = std::env::temp_dir().join(format!("procerion-ext-host-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        crate::certificate::issue(&base.join("tls"), &["192.0.2.10".into()]).unwrap();
        let store = crate::certificate::Store::open(
            &base,
            Some((Path::new("tls/server.pem"), Path::new("tls/server.key"))),
        )
        .unwrap();
        let host = Host::new("0.0.0.0:7400", Some(&store), &base).unwrap();
        assert_eq!(host.endpoint(), "tls://192.0.2.10:7400");
        assert_eq!(
            Host::with(4000, None, None, base.clone()).endpoint(),
            "tls://127.0.0.1:4000"
        );
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_service_login_secret_is_its_own_and_of_this_run() {
        let host = Host::with(4000, None, None, std::env::temp_dir());
        let secret = host.secret("org.example.echo");
        assert!(host.verify("org.example.echo", &secret));
        assert!(!host.verify("org.example.other", &secret));
        assert!(!host.verify("org.example.echo", "00"));
        assert!(!host.verify("org.example.echo", "not hex"));
        let other_run = Host::with(4000, None, None, std::env::temp_dir());
        assert!(!other_run.verify("org.example.echo", &secret));
    }

    #[test]
    fn a_service_is_offered_only_what_it_names_and_the_symbol_configuration_allows() {
        let symbol = |path: &str| plc_runtime_client::Symbol {
            path: path.into(),
            kind: "REAL".into(),
            address: Value::Null,
        };
        let table = vec![
            symbol("Main.Temp"),
            symbol("Main.Setpoint"),
            symbol("Main.Secret"),
        ];
        let service = ServiceUse {
            id: "org.example.echo".into(),
            reads: vec!["main.temp".into()],
            writes: vec!["Main.Setpoint".into()],
            ..ServiceUse::default()
        };
        let offered = offered(&service, &table, None);
        let shown: Vec<_> = offered
            .iter()
            .map(|o| (o.symbol.path.as_str(), o.writable))
            .collect();
        assert_eq!(shown, [("Main.Temp", false), ("Main.Setpoint", true)]);
        let config = crate::symbols::SymbolConfig {
            format: 1,
            symbols: vec![crate::symbols::Symbol {
                path: "Main.Setpoint".into(),
                access: crate::symbols::Access::Read,
            }],
        };
        let symbols = crate::symbols::Symbols::new(&config);
        let offered = offered_with(&service, &table, &symbols);
        assert_eq!(offered, [("Main.Setpoint".to_owned(), false)]);
    }

    fn offered_with(
        service: &ServiceUse,
        table: &[plc_runtime_client::Symbol],
        symbols: &crate::symbols::Symbols,
    ) -> Vec<(String, bool)> {
        offered(service, table, Some(symbols))
            .into_iter()
            .map(|o| (o.symbol.path, o.writable))
            .collect()
    }
}
