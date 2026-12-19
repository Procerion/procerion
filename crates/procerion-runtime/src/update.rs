//! Updating the runtime from Studio (runtime v0.14.0, plugin API v1.16): a new runtime, its
//! bus drivers and its KNX gateway come over the control port as one package, the same way a
//! program does (`procerion.update.begin`, `.chunk`, `.finish`). The runtime checks platform,
//! version and every file's SHA-256, puts the files beside its own, keeps the old ones as
//! `.old`, stops the program with its outputs off and starts itself again with the same
//! arguments and environment. The deployed program is loaded and started as at any start.
//!
//! Package: the magic `PRCUPD1\n`, a little-endian u32 with the header length, the JSON
//! [`Header`], then the files' bytes in the header's order. File names are paths beside the
//! runtime: `procerion-runtime`, `procerion-knx-gateway`, `procerion-hmi-gateway`,
//! `procerion-runtime-adapter` (runtime v0.17.0), `procerion-opcua` (v0.73.0),
//! `drivers/<name>/<file>`, and the signed manifest (v0.74.0, see [`crate::update_trust`]),
//! which is checked and not installed.
use base64::Engine;
use plc_runtime_client::{ErrorKind, RpcError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const MAGIC: &[u8; 8] = b"PRCUPD1\n";
pub const FORMAT: u32 = 1;
pub const BEGIN_METHOD: &str = "procerion.update.begin";
pub const CHUNK_METHOD: &str = "procerion.update.chunk";
pub const FINISH_METHOD: &str = "procerion.update.finish";
/// Largest update package.
pub const MAX_BYTES: u64 = 128 * 1024 * 1024;
const MAX_HEADER: usize = 64 * 1024;
const MAX_CHUNK_BYTES: usize = 512 * 1024;
const STALE: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    pub format: u32,
    /// The new runtime's version, for example `0.14.0`.
    pub version: String,
    /// Its platform (`linux-arm` …), see [`crate::bundle::current_target`].
    pub target: String,
    pub files: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub sha256: String,
    /// Made executable (owner only) when installed.
    #[serde(default)]
    pub executable: bool,
}

fn plain(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= 64
        && part != "."
        && part != ".."
        && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// The runtime's own executable name on this platform.
pub fn runtime_name() -> String {
    format!("procerion-runtime{}", std::env::consts::EXE_SUFFIX)
}

/// The paths an update may write: the runtime, the KNX gateway, and files of bus drivers.
pub fn allowed(name: &str) -> bool {
    if name == crate::update_trust::SIGNATURE_FILE {
        return true;
    }
    let parts: Vec<&str> = name.split('/').collect();
    match parts.as_slice() {
        [file] => {
            let file = file.trim_end_matches(".exe");
            matches!(
                file,
                "procerion-runtime" | "procerion-knx-gateway" | "procerion-hmi-gateway" | "procerion-runtime-adapter" | "procerion-opcua"
            )
        }
        ["drivers", driver, file] => plain(driver) && plain(file) && !file.ends_with(".old"),
        _ => false,
    }
}

impl Header {
    pub fn check(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err(format!("update format {} is not supported", self.format));
        }
        if self.version.is_empty() || self.version.len() > 32 || !self.version.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) {
            return Err("the update has no valid version".into());
        }
        if self.files.is_empty() || self.files.len() > 64 {
            return Err("an update holds 1 to 64 files".into());
        }
        let mut names = std::collections::BTreeSet::new();
        for entry in &self.files {
            if !allowed(&entry.name) || !names.insert(entry.name.clone()) {
                return Err(format!("{} may not be in an update", entry.name));
            }
            if entry.sha256.len() != 64 || !entry.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!("{}: invalid SHA-256", entry.name));
            }
        }
        if !self.files.iter().any(|e| e.name.trim_end_matches(".exe") == "procerion-runtime") {
            return Err("the update has no runtime".into());
        }
        if self.files.iter().map(|f| f.size).sum::<u64>() > MAX_BYTES {
            return Err("the update is too large".into());
        }
        Ok(())
    }
}

/// An update package from files: (name in the package, contents, executable).
pub fn write(version: &str, target: &str, files: &[(String, Vec<u8>, bool)]) -> Result<Vec<u8>, String> {
    let header = Header {
        format: FORMAT,
        version: version.into(),
        target: target.into(),
        files: files
            .iter()
            .map(|(name, bytes, executable)| Entry {
                name: name.clone(),
                size: bytes.len() as u64,
                sha256: format!("{:x}", Sha256::digest(bytes)),
                executable: *executable,
            })
            .collect(),
    };
    header.check()?;
    let json = serde_json::to_vec(&header).map_err(|e| e.to_string())?;
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&json);
    for (_, bytes, _) in files {
        out.extend_from_slice(bytes);
    }
    Ok(out)
}

/// Checks a package and puts its files under `dir` (which must not exist). Returns its header.
pub fn unpack(bytes: &[u8], dir: &Path, target: &str) -> Result<Header, String> {
    if bytes.len() < 12 || &bytes[..8] != MAGIC {
        return Err("not a runtime update".into());
    }
    let length = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    if length > MAX_HEADER || bytes.len() < 12 + length {
        return Err("the update is cut short".into());
    }
    let header: Header = serde_json::from_slice(&bytes[12..12 + length]).map_err(|e| format!("invalid update header: {e}"))?;
    header.check()?;
    if header.target != target {
        return Err(format!("the update is for {}, this runtime is {target}", header.target));
    }
    if dir.exists() {
        return Err(format!("{} exists already", dir.display()));
    }
    let result = (|| {
        let mut at = 12 + length;
        for entry in &header.files {
            let end = at + entry.size as usize;
            let data = bytes.get(at..end).ok_or("the update is cut short")?;
            if format!("{:x}", Sha256::digest(data)) != entry.sha256.to_ascii_lowercase() {
                return Err(format!("{} does not match its checksum", entry.name));
            }
            let path = dir.join(&entry.name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(&path, data).map_err(|e| format!("{}: {e}", path.display()))?;
            at = end;
        }
        if at != bytes.len() {
            return Err("the update has trailing data".into());
        }
        Ok(header)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(dir);
    }
    result
}

/// Moves the unpacked files of `header` from `staged` into `home`, the old ones to `.old`.
/// On failure the files already moved are put back.
/// Whether every file of the update is installed in `home` as it is.
pub fn installed_already(header: &Header, home: &Path) -> bool {
    header.files.iter().all(|entry| {
        std::fs::read(home.join(&entry.name)).is_ok_and(|bytes| format!("{:x}", Sha256::digest(&bytes)) == entry.sha256)
    })
}

pub fn install(header: &Header, staged: &Path, home: &Path) -> Result<(), String> {
    let mut done: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    let result = (|| {
        for entry in &header.files {
            let target = home.join(&entry.name);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let old = target.with_file_name(format!(
                "{}.old",
                target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
            ));
            let kept = if target.exists() {
                let _ = std::fs::remove_file(&old);
                std::fs::rename(&target, &old).map_err(|e| format!("{}: {e}", target.display()))?;
                Some(old)
            } else {
                None
            };
            done.push((target.clone(), kept));
            std::fs::rename(staged.join(&entry.name), &target).map_err(|e| format!("{}: {e}", target.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = if entry.executable { 0o700 } else { 0o644 };
                std::fs::set_permissions(&target, std::fs::Permissions::from_mode(mode)).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    })();
    if result.is_err() {
        for (target, kept) in done.into_iter().rev() {
            let _ = std::fs::remove_file(&target);
            if let Some(old) = kept {
                let _ = std::fs::rename(old, &target);
            }
        }
    }
    let _ = std::fs::remove_dir_all(staged);
    result
}

fn invalid(message: impl Into<String>) -> RpcError {
    RpcError::new(ErrorKind::InvalidRequest, message)
}

fn failed(message: impl Into<String>) -> RpcError {
    RpcError::new(ErrorKind::Failed, message)
}

struct Upload {
    session: u64,
    id: String,
    version: String,
    size: u64,
    sha256: String,
    bytes: Vec<u8>,
    touched: Instant,
}

/// Receives updates; one at a time.
pub struct Updater {
    /// Where the runtime's executable is: the files go here.
    home: PathBuf,
    /// The keys an update must be signed with.
    trust: crate::update_trust::Trust,
    upload: Mutex<Option<Upload>>,
}

impl Updater {
    pub fn new(home: PathBuf, trust: crate::update_trust::Trust) -> Self {
        Self { home, trust, upload: Mutex::new(None) }
    }

    /// Beside the running executable.
    pub fn beside_executable(trust: crate::update_trust::Trust) -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        Some(Self::new(exe.parent()?.to_path_buf(), trust))
    }

    pub fn trust(&self) -> &crate::update_trust::Trust {
        &self.trust
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Upload>> {
        self.upload.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn begin(&self, session: u64, params: Value) -> Result<Value, RpcError> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Begin {
            version: String,
            target: String,
            size: u64,
            sha256: String,
        }
        let begin: Begin = serde_json::from_value(params).map_err(|e| invalid(format!("Invalid update: {e}")))?;
        let target = crate::bundle::current_target();
        if begin.target != target {
            return Err(RpcError::new(ErrorKind::Unsupported, format!("The update is for {}, the runtime is {target}", begin.target)));
        }
        if begin.size == 0 || begin.size > MAX_BYTES {
            return Err(invalid("The update has an invalid size"));
        }
        if begin.sha256.len() != 64 || !begin.sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
            return Err(invalid("SHA-256 must be 64 lowercase hexadecimal characters"));
        }
        let mut upload = self.lock();
        if upload.as_ref().is_some_and(|u| u.session != session && u.touched.elapsed() < STALE) {
            return Err(RpcError::new(ErrorKind::Busy, "Another update is running"));
        }
        let id = format!("update-{session}");
        *upload = Some(Upload {
            session,
            id: id.clone(),
            version: begin.version,
            size: begin.size,
            sha256: begin.sha256,
            bytes: Vec::with_capacity(begin.size as usize),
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
        let chunk: Chunk = serde_json::from_value(params).map_err(|e| invalid(format!("Invalid update: {e}")))?;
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
            .ok_or_else(|| invalid("Unknown update"))?;
        if chunk.offset != upload.bytes.len() as u64 || upload.bytes.len() as u64 + bytes.len() as u64 > upload.size {
            return Err(invalid("The chunk does not fit in the update"));
        }
        upload.bytes.write_all(&bytes).map_err(|e| failed(e.to_string()))?;
        upload.touched = Instant::now();
        Ok(json!({"received": upload.bytes.len()}))
    }

    /// Checks and unpacks the update. Returns what to install; the caller answers first and
    /// then calls [`apply`].
    pub fn finish(&self, session: u64, params: Value) -> Result<(Header, PathBuf), RpcError> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Finish {
            upload: String,
        }
        let finish: Finish = serde_json::from_value(params).map_err(|e| invalid(format!("Invalid update: {e}")))?;
        let upload = {
            let mut guard = self.lock();
            match guard.as_ref() {
                Some(u) if u.id == finish.upload && u.session == session => guard.take(),
                _ => None,
            }
        }
        .ok_or_else(|| invalid("Unknown update"))?;
        if upload.bytes.len() as u64 != upload.size {
            return Err(invalid("The update is incomplete"));
        }
        if format!("{:x}", Sha256::digest(&upload.bytes)) != upload.sha256 {
            return Err(RpcError::new(ErrorKind::ArtifactMismatch, "The update arrived with the wrong SHA-256"));
        }
        let staged = self.home.join(".procerion-update");
        let _ = std::fs::remove_dir_all(&staged);
        let mut header = unpack(&upload.bytes, &staged, &crate::bundle::current_target())
            .map_err(|e| failed(format!("The update was rejected: {e}")))?;
        if header.version != upload.version {
            let _ = std::fs::remove_dir_all(&staged);
            return Err(RpcError::new(ErrorKind::ArtifactMismatch, "The update is for a different version than the upload"));
        }
        // An older signed release could bring back a fault: going back is for someone with a
        // shell on the device.
        if version_parts(&header.version) < version_parts(env!("CARGO_PKG_VERSION")) {
            let _ = std::fs::remove_dir_all(&staged);
            return Err(invalid(format!(
                "The update v{} is older than the runtime v{}",
                header.version,
                env!("CARGO_PKG_VERSION")
            )));
        }
        match self.trust.verify(&mut header, &staged) {
            Ok(Some(key)) => eprintln!("update: v{} is signed with the trusted key {key}", header.version),
            Ok(None) => eprintln!("update: v{} is taken unsigned (updates.unsigned)", header.version),
            Err(error) => {
                let _ = std::fs::remove_dir_all(&staged);
                eprintln!("update: v{} refused: {error}", header.version);
                return Err(RpcError::new(ErrorKind::Forbidden, format!("The update was refused: {error}")));
            }
        }
        // The same version is taken when a file differs (a new bus driver beside the same
        // runtime, v0.51.0), not when everything is installed already.
        if header.version == env!("CARGO_PKG_VERSION") && installed_already(&header, &self.home) {
            let _ = std::fs::remove_dir_all(&staged);
            return Err(invalid(format!("The runtime v{} has these files already", header.version)));
        }
        Ok((header, staged))
    }

    pub fn home(&self) -> &Path {
        &self.home
    }
}

/// The numbers of a version such as `0.74.0` or `0.74.0-dev`.
fn version_parts(version: &str) -> Vec<u64> {
    version
        .trim_start_matches('v')
        .split(['-', '+'])
        .next()
        .unwrap_or_default()
        .split('.')
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

/// Stops the program (outputs off) and its helpers, installs the update and starts the new
/// runtime in this process's place. Returns only if installing failed; the old files are then
/// back and the program can be started again. Once installed, the program and its I/O are let
/// go of first (the new runtime must open the K-bus itself); if the new runtime cannot be
/// started, the old one is started again in its place.
pub fn apply(header: &Header, staged: &Path, home: &Path, controller: &crate::control::Controller) -> String {
    let executable = home.join(runtime_name());
    if let Err(error) = controller.stop() {
        eprintln!("update: the program could not be stopped: {}", error.message);
    }
    if let Some(setup) = controller.bus_setup() {
        setup.services.stop();
    }
    if let Err(error) = install(header, staged, home) {
        return format!("installing v{} failed, the old runtime runs on: {error}", header.version);
    }
    eprintln!("update: v{} installed; starting it", header.version);
    if let Err(error) = controller.release() {
        eprintln!("update: the program could not be let go of: {}", error.message);
    }
    let error = replace_process(&executable);
    eprintln!("update: starting v{} failed: {error}; starting the old runtime again", header.version);
    restore(header, home);
    let error = replace_process(&executable);
    eprintln!("update: starting the old runtime failed too: {error}");
    std::process::exit(1)
}

/// Starts `executable` with this process's arguments and environment (its login comes from
/// there) in this process's place. Returns only if that failed.
fn replace_process(executable: &Path) -> std::io::Error {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // The same process id. Files the libraries opened without close-on-exec (the WAGO DAL's
        // lock and /dev/kbus0) would stay open in the new runtime and keep the K-bus taken.
        close_on_exec();
        std::process::Command::new(executable).args(&args).exec()
    }
    #[cfg(not(unix))]
    {
        match std::process::Command::new(executable).args(&args).spawn() {
            Ok(_) => std::process::exit(0),
            Err(error) => error,
        }
    }
}

/// The open file descriptors above stderr, from `/proc/self/fd` (Linux).
#[cfg(unix)]
fn inherited_descriptors() -> Vec<i32> {
    let Ok(entries) = std::fs::read_dir("/proc/self/fd") else {
        return Vec::new();
    };
    // Collected first: the directory's own descriptor is closed when `entries` is dropped.
    let numbers: Vec<i32> = entries
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .filter(|&fd| fd > 2)
        .collect();
    numbers
}

/// Marks every descriptor above stderr close-on-exec.
#[cfg(unix)]
fn close_on_exec() {
    for fd in inherited_descriptors() {
        // SAFETY: only the descriptor's flags change; a closed one gives EBADF.
        unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFD);
            if flags >= 0 {
                libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
            }
        }
    }
}

/// Closes descriptors above stderr that the runtime was started with. A runtime before v0.20.1
/// replaced itself after an update with the WAGO DAL's lock and the K-bus device still open,
/// and the new one could then not open the K-bus. Call first, before anything is opened.
pub fn close_inherited_files() {
    #[cfg(unix)]
    for fd in inherited_descriptors() {
        // SAFETY: nothing in this process uses these yet; a closed one gives EBADF.
        unsafe {
            libc::close(fd);
        }
    }
}

/// Puts the `.old` files back after a new runtime could not be started.
fn restore(header: &Header, home: &Path) {
    for entry in &header.files {
        let target = home.join(&entry.name);
        let old = target.with_file_name(format!(
            "{}.old",
            target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        ));
        if old.exists() {
            let _ = std::fs::remove_file(&target);
            let _ = std::fs::rename(&old, &target);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> Vec<(String, Vec<u8>, bool)> {
        vec![
            (runtime_name(), b"new runtime".to_vec(), true),
            ("drivers/ethercat/driver.toml".into(), b"name = \"ethercat\"".to_vec(), false),
            ("drivers/ethercat/procerion-ethercat".into(), b"new driver".to_vec(), true),
        ]
    }

    #[test]
    fn an_update_is_checked_unpacked_and_installed_keeping_the_old_files() {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(home.path().join(runtime_name()), b"old runtime").unwrap();
        let target = crate::bundle::current_target();
        let package = write("9.9.9", &target, &files()).unwrap();
        let staged = home.path().join(".procerion-update");
        let header = unpack(&package, &staged, &target).unwrap();
        assert_eq!(header.version, "9.9.9");
        install(&header, &staged, home.path()).unwrap();
        assert_eq!(std::fs::read(home.path().join(runtime_name())).unwrap(), b"new runtime");
        assert_eq!(std::fs::read(home.path().join(format!("{}.old", runtime_name()))).unwrap(), b"old runtime");
        assert_eq!(std::fs::read(home.path().join("drivers/ethercat/procerion-ethercat")).unwrap(), b"new driver");
        assert!(!staged.exists());
        // Back to the old files, as after a failed start.
        restore(&header, home.path());
        assert_eq!(std::fs::read(home.path().join(runtime_name())).unwrap(), b"old runtime");
    }

    #[test]
    fn an_update_for_another_platform_or_with_foreign_paths_is_refused() {
        let home = tempfile::tempdir().unwrap();
        let package = write("9.9.9", "plan9-mips", &files()).unwrap();
        assert!(unpack(&package, &home.path().join("x"), &crate::bundle::current_target()).unwrap_err().contains("plan9-mips"));
        for name in ["../etc/passwd", "/etc/passwd", "programs/x", "drivers/../x", "drivers/a/b/c", "tls/server.key", "runtime.json"] {
            assert!(!allowed(name), "{name}");
            let mut bad = files();
            bad.push((name.into(), b"x".to_vec(), false));
            assert!(write("9.9.9", "linux-arm", &bad).is_err(), "{name}");
        }
        // A package with a file whose bytes were changed is refused, and leaves nothing.
        let target = crate::bundle::current_target();
        let mut package = write("9.9.9", &target, &files()).unwrap();
        let last = package.len() - 1;
        package[last] ^= 1;
        let staged = home.path().join("staged");
        assert!(unpack(&package, &staged, &target).unwrap_err().contains("checksum"));
        assert!(!staged.exists());
        assert!(write("9.9.9", &target, &files()[1..]).unwrap_err().contains("no runtime"));
    }

    #[test]
    fn an_upload_is_received_in_pieces_and_checked() {
        let home = tempfile::tempdir().unwrap();
        let updater = Updater::new(home.path().to_path_buf(), unsigned());
        let target = crate::bundle::current_target();
        let package = write("9.9.9", &target, &files()).unwrap();
        let sha = format!("{:x}", Sha256::digest(&package));
        let reply = updater.begin(1, json!({"version": "9.9.9", "target": target, "size": package.len(), "sha256": sha})).unwrap();
        let upload = reply["upload"].as_str().unwrap().to_owned();
        assert!(updater.begin(2, json!({"version": "9.9.9", "target": target, "size": 1, "sha256": sha})).is_err(), "another session waits");
        let (first, second) = package.split_at(10);
        for (offset, piece) in [(0, first), (10, second)] {
            let data = base64::engine::general_purpose::STANDARD.encode(piece);
            updater.chunk(1, json!({"upload": upload, "offset": offset, "data": data})).unwrap();
        }
        let (header, staged) = updater.finish(1, json!({"upload": upload})).unwrap();
        assert_eq!(header.files.len(), 3);
        assert!(staged.join("drivers/ethercat/driver.toml").is_file());
    }

    fn unsigned() -> crate::update_trust::Trust {
        crate::update_trust::Trust { keys: Vec::new(), unsigned: true }
    }

    #[test]
    fn an_older_or_unsigned_update_is_refused_and_a_signed_one_taken() {
        let home = tempfile::tempdir().unwrap();
        let (secret, key) = crate::update_trust::new_secret("test").unwrap();
        let updater = Updater::new(home.path().to_path_buf(), crate::update_trust::Trust { keys: vec![key.clone()], unsigned: false });
        let target = crate::bundle::current_target();
        let error = send(&updater, 1, "0.0.1", &write("0.0.1", &target, &files()).unwrap()).unwrap_err();
        assert!(error.message.contains("older"), "{}", error.message);
        let error = send(&updater, 1, "9.9.9", &write("9.9.9", &target, &files()).unwrap()).unwrap_err();
        assert_eq!(error.kind, Some(ErrorKind::Forbidden));
        assert!(error.message.contains("not signed"), "{}", error.message);
        // Signed as the package build does it, over the folder.
        let folder = home.path().join("release");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("runtime.toml"), format!("version = \"9.9.9\"\ntarget = \"{target}\"\n")).unwrap();
        let mut signed = files();
        for (name, bytes, _) in &signed {
            let path = folder.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        crate::update_trust::sign_folder(&folder, &secret).unwrap();
        let signature = std::fs::read(folder.join(crate::update_trust::SIGNATURE_FILE)).unwrap();
        signed.push((crate::update_trust::SIGNATURE_FILE.into(), signature, false));
        let (header, staged) = send(&updater, 1, "9.9.9", &write("9.9.9", &target, &signed).unwrap()).unwrap();
        assert_eq!(header.files.len(), 3, "the signature is not installed");
        assert!(!staged.join(crate::update_trust::SIGNATURE_FILE).exists());
    }

    /// Sends a whole package to the updater in one piece.
    fn send(updater: &Updater, session: u64, version: &str, package: &[u8]) -> Result<(Header, PathBuf), RpcError> {
        let target = crate::bundle::current_target();
        let sha = format!("{:x}", Sha256::digest(package));
        let reply = updater.begin(session, json!({"version": version, "target": target, "size": package.len(), "sha256": sha}))?;
        let upload = reply["upload"].as_str().unwrap().to_owned();
        let data = base64::engine::general_purpose::STANDARD.encode(package);
        updater.chunk(session, json!({"upload": upload, "offset": 0, "data": data}))?;
        updater.finish(session, json!({"upload": upload}))
    }

    #[test]
    fn the_same_version_is_taken_when_a_driver_is_new_and_refused_when_nothing_is() {
        let home = tempfile::tempdir().unwrap();
        let updater = Updater::new(home.path().to_path_buf(), unsigned());
        let target = crate::bundle::current_target();
        let version = env!("CARGO_PKG_VERSION");
        // Everything installed as it is: nothing to do.
        for (name, bytes, _) in files() {
            let path = home.path().join(&name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        let same = write(version, &target, &files()).unwrap();
        let error = send(&updater, 1, version, &same).unwrap_err();
        assert!(error.message.contains("already"), "{}", error.message);
        // A new driver beside the same runtime is installed.
        let mut newer = files();
        newer[2].1 = b"newer driver".to_vec();
        let package = write(version, &target, &newer).unwrap();
        let (header, staged) = send(&updater, 1, version, &package).unwrap();
        install(&header, &staged, home.path()).unwrap();
        assert_eq!(std::fs::read(home.path().join("drivers/ethercat/procerion-ethercat")).unwrap(), b"newer driver");
    }
}
