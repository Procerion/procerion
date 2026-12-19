//! Services from extensions on the PLC (runtime v0.79.0, plugin API v1.44).
//!
//! An extension package (Home Assistant, HomeKit …) may bring a program that runs on the PLC
//! beside the runtime, as the HMI gateway and the OPC UA server do. The runtime keeps such
//! programs in its `extensions/<id>/` folder; Studio installs them over the control port
//! ([`BEGIN_METHOD`], [`CHUNK_METHOD`], [`FINISH_METHOD`]) as one package ([`write_package`]).
//!
//! A program package says which services its program uses in [`SETUP_FILE`] (`services.json`):
//! each with the extension's id, the lowest version it needs, its own configuration (any JSON,
//! the runtime does not read it), the names of the PLC's secrets it gets, and the variables it
//! reads and writes. The runtime starts the service with
//!
//! `--config FILE --symbols FILE --data DIR --endpoint tls://HOST:PORT --username NAME
//!  --adapter FILE --ca FILE`
//!
//! and `PROCERION_RUNTIME_PASSWORD` (a secret of this run) plus `PROCERION_SECRET_<NAME>` for
//! each secret in its environment. The service logs in on the control port as
//! [`service_user`] and may only read, subscribe and write: read and subscribe the variables of
//! [`ServiceUse::reads`] and [`ServiceUse::writes`], write (never force) those of
//! [`ServiceUse::writes`], and a symbol configuration limits it further. `--symbols` lists those
//! variables with their types ([`crate::opcua::OpcuaSymbols`], writable or not), `--data` is a
//! folder of its own that stays between deploys.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::Path;

/// The services a program package uses.
pub const SETUP_FILE: &str = "services.json";
pub const FORMAT: u32 = 1;
/// The start of an extension package.
pub const MAGIC: &[u8; 8] = b"PRCEXT1\n";
/// The extensions installed on the PLC (viewer).
pub const LIST_METHOD: &str = "runtime.extensions.list";
/// Installing an extension, in pieces as a deploy (engineer).
pub const BEGIN_METHOD: &str = "runtime.extensions.begin";
pub const CHUNK_METHOD: &str = "runtime.extensions.chunk";
pub const FINISH_METHOD: &str = "runtime.extensions.finish";
/// Between an IDE and its runtime plugin: install the extension package in `file` (the plugin
/// sends it with the three methods above and answers with [`InstallDone`]).
pub const INSTALL_METHOD: &str = "runtime.extensions.install";
/// Removing one that no running program uses (admin).
pub const REMOVE_METHOD: &str = "runtime.extensions.remove";
/// Largest extension package.
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_HEADER: usize = 64 * 1024;
const MAX_FILES: usize = 64;
/// Most services one program uses.
pub const MAX_SERVICES: usize = 16;
/// Largest configuration of one service (JSON).
pub const MAX_CONFIG_BYTES: usize = 1024 * 1024;
/// Most variables one service reads and writes together.
pub const MAX_PATHS: usize = 4096;
/// Most secrets one service gets.
pub const MAX_SECRETS: usize = 16;

fn format_one() -> u32 {
    FORMAT
}

/// An extension's id: reverse DNS such as `org.procerion.homeassistant`: 3–64 characters a–z,
/// 0–9, `.` and `-`, with at least one `.`, no empty part and no part starting or ending with
/// `-`.
pub fn valid_id(id: &str) -> bool {
    (3..=64).contains(&id.len())
        && id.contains('.')
        && id.split('.').all(|part| {
            !part.is_empty()
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

/// A version such as `0.1.0` or `1.2.0-beta`.
pub fn valid_version(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= 32
        && version.starts_with(|c: char| c.is_ascii_digit())
        && version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
}

/// The numbers of a version, for comparing: `0.10.2-dev` → `[0, 10, 2]`.
pub fn version_parts(version: &str) -> Vec<u64> {
    version
        .trim_start_matches('v')
        .split(['-', '+'])
        .next()
        .unwrap_or_default()
        .split('.')
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

/// Whether `have` is at least `need`.
pub fn at_least(have: &str, need: &str) -> bool {
    version_parts(have) >= version_parts(need)
}

/// The control port login of the service of extension `id`; no person can have such a name.
pub fn service_user(id: &str) -> String {
    format!("extension:{id}")
}

/// The extension id of a service login, if `user` is one.
pub fn service_of(user: &str) -> Option<&str> {
    user.strip_prefix("extension:").filter(|id| valid_id(id))
}

/// The service's configuration file beside the program.
pub fn config_file(id: &str) -> String {
    format!("service-{id}.json")
}

/// The service's variables beside the program.
pub fn symbols_file(id: &str) -> String {
    format!("service-{id}-symbols.json")
}

/// The environment variable a secret is given in: `mqtt-pass` → `PROCERION_SECRET_MQTT_PASS`.
pub fn secret_variable(name: &str) -> String {
    let upper: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    format!("PROCERION_SECRET_{upper}")
}

/// `services.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceSetup {
    #[serde(default = "format_one")]
    pub format: u32,
    pub services: Vec<ServiceUse>,
}

/// One service a program uses.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceUse {
    /// The extension's id, for example `org.procerion.homeassistant`.
    pub id: String,
    /// The lowest version of the extension the configuration needs.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    /// The service's own configuration, given to it as it is.
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub config: serde_json::Value,
    /// The names of the PLC's secrets the service gets (`runtime.secrets.set`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secrets: Vec<String>,
    /// The variables it reads (and subscribes to).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reads: Vec<String>,
    /// The variables it reads and writes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub writes: Vec<String>,
}

fn valid_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 1024
        && !path.chars().any(|c| c.is_control() || c.is_whitespace())
}

impl ServiceUse {
    pub fn check(&self) -> Result<(), String> {
        if !valid_id(&self.id) {
            return Err(format!("{:?} is not an extension id", self.id));
        }
        let id = &self.id;
        if !self.version.is_empty() && !valid_version(&self.version) {
            return Err(format!("{id}: invalid version {:?}", self.version));
        }
        let size = serde_json::to_vec(&self.config).map_or(usize::MAX, |bytes| bytes.len());
        if size > MAX_CONFIG_BYTES {
            return Err(format!(
                "{id}: the configuration is larger than {} KiB",
                MAX_CONFIG_BYTES / 1024
            ));
        }
        if self.secrets.len() > MAX_SECRETS {
            return Err(format!("{id}: at most {MAX_SECRETS} secrets"));
        }
        for secret in &self.secrets {
            if !crate::datasources::valid_name(secret) {
                return Err(format!("{id}: invalid secret name {secret:?}"));
            }
        }
        if self.reads.len() + self.writes.len() > MAX_PATHS {
            return Err(format!("{id}: at most {MAX_PATHS} variables"));
        }
        for path in self.reads.iter().chain(&self.writes) {
            if !valid_path(path) {
                return Err(format!("{id}: invalid variable {path:?}"));
            }
        }
        Ok(())
    }

    /// Whether the service may read `path` (paths compare without regard to case).
    pub fn may_read(&self, path: &str) -> bool {
        self.reads
            .iter()
            .chain(&self.writes)
            .any(|p| p.eq_ignore_ascii_case(path))
    }

    /// Whether the service may write `path`.
    pub fn may_write(&self, path: &str) -> bool {
        self.writes.iter().any(|p| p.eq_ignore_ascii_case(path))
    }
}

impl ServiceSetup {
    pub fn check(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err(format!(
                "the services have format {}, this runtime reads {FORMAT}",
                self.format
            ));
        }
        if self.services.len() > MAX_SERVICES {
            return Err(format!("a program uses at most {MAX_SERVICES} services"));
        }
        let mut ids = BTreeSet::new();
        for service in &self.services {
            service.check()?;
            if !ids.insert(service.id.as_str()) {
                return Err(format!("{} is used twice", service.id));
            }
        }
        Ok(())
    }

    pub fn service(&self, id: &str) -> Option<&ServiceUse> {
        self.services.iter().find(|s| s.id == id)
    }
}

/// One file of an extension package.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileEntry {
    /// A name, or `folder/name`.
    pub name: String,
    pub size: u64,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub executable: bool,
}

/// The header of an extension package.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageHeader {
    #[serde(default = "format_one")]
    pub format: u32,
    pub id: String,
    pub version: String,
    /// The platform, as the runtime names it (`linux-arm`, `windows-x86_64` …).
    pub target: String,
    /// The name shown, for example `Home Assistant`.
    pub title: String,
    /// The file the runtime starts.
    pub program: String,
    pub files: Vec<FileEntry>,
}

fn plain(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= 64
        && part != "."
        && part != ".."
        && !part.ends_with(".old")
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// Whether `name` may name a file of a package: a plain name or `folder/name`.
pub fn valid_file(name: &str) -> bool {
    let parts: Vec<&str> = name.split('/').collect();
    (1..=2).contains(&parts.len()) && parts.iter().all(|p| plain(p))
}

impl PackageHeader {
    pub fn check(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err(format!("extension format {} is not supported", self.format));
        }
        if !valid_id(&self.id) {
            return Err(format!("{:?} is not an extension id", self.id));
        }
        if !valid_version(&self.version) {
            return Err(format!("{}: invalid version {:?}", self.id, self.version));
        }
        if self.title.trim().is_empty()
            || self.title.chars().count() > 64
            || self.title.chars().any(char::is_control)
        {
            return Err(format!("{}: the title has 1 to 64 characters", self.id));
        }
        if self.target.is_empty()
            || !self
                .target
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        {
            return Err(format!("{}: invalid platform", self.id));
        }
        if self.files.is_empty() || self.files.len() > MAX_FILES {
            return Err(format!("an extension holds 1 to {MAX_FILES} files"));
        }
        let mut names = BTreeSet::new();
        for entry in &self.files {
            if !valid_file(&entry.name) || !names.insert(entry.name.as_str()) {
                return Err(format!("{} may not be in an extension", entry.name));
            }
            if entry.sha256.len() != 64 || !entry.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!("{}: invalid SHA-256", entry.name));
            }
        }
        if !self
            .files
            .iter()
            .any(|f| f.name == self.program && f.executable)
        {
            return Err(format!(
                "{}: the program {} is not an executable file of the package",
                self.id, self.program
            ));
        }
        if self.files.iter().map(|f| f.size).sum::<u64>() > MAX_BYTES {
            return Err("the extension is too large".into());
        }
        Ok(())
    }
}

/// An extension package from files: (name, contents, executable).
pub fn write_package(
    id: &str,
    version: &str,
    target: &str,
    title: &str,
    program: &str,
    files: &[(String, Vec<u8>, bool)],
) -> Result<Vec<u8>, String> {
    let header = PackageHeader {
        format: FORMAT,
        id: id.into(),
        version: version.into(),
        target: target.into(),
        title: title.into(),
        program: program.into(),
        files: files
            .iter()
            .map(|(name, bytes, executable)| FileEntry {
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

/// The header of a package, and where its files start.
pub fn read_header(bytes: &[u8]) -> Result<(PackageHeader, usize), String> {
    if bytes.len() < 12 || &bytes[..8] != MAGIC {
        return Err("not an extension package".into());
    }
    let length = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    if length > MAX_HEADER || bytes.len() < 12 + length {
        return Err("the extension package is cut short".into());
    }
    let header: PackageHeader = serde_json::from_slice(&bytes[12..12 + length])
        .map_err(|e| format!("invalid extension header: {e}"))?;
    header.check()?;
    Ok((header, 12 + length))
}

/// Checks a package and puts its files under `dir` (which must not exist).
pub fn unpack(bytes: &[u8], dir: &Path, target: &str) -> Result<PackageHeader, String> {
    let (header, mut at) = read_header(bytes)?;
    if header.target != target {
        return Err(format!(
            "{} is built for {}, this runtime is {target}",
            header.title, header.target
        ));
    }
    if dir.exists() {
        return Err(format!("{} exists already", dir.display()));
    }
    let result = (|| {
        for entry in &header.files {
            let end = at
                .checked_add(entry.size as usize)
                .ok_or("the extension package is cut short")?;
            let data = bytes
                .get(at..end)
                .ok_or("the extension package is cut short")?;
            if format!("{:x}", Sha256::digest(data)) != entry.sha256.to_ascii_lowercase() {
                return Err(format!("{} does not match its checksum", entry.name));
            }
            let path = dir.join(&entry.name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(&path, data).map_err(|e| format!("{}: {e}", path.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = if entry.executable { 0o700 } else { 0o600 };
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode))
                    .map_err(|e| e.to_string())?;
            }
            at = end;
        }
        if at != bytes.len() {
            return Err("the extension package has trailing data".into());
        }
        Ok(header)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(dir);
    }
    result
}

/// An extension installed on the PLC.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Installed {
    pub id: String,
    pub version: String,
    pub title: String,
    /// The program uses it and its service runs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub running: bool,
}

/// [`LIST_METHOD`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtensionList {
    pub extensions: Vec<Installed>,
}

/// [`BEGIN_METHOD`]: the package's id, version, platform, size and SHA-256.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstallBegin {
    pub id: String,
    pub version: String,
    pub target: String,
    pub size: u64,
    pub sha256: String,
}

/// [`FINISH_METHOD`]'s answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstallDone {
    pub id: String,
    pub version: String,
    /// The version it replaced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced: Option<String>,
}

/// [`REMOVE_METHOD`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Remove {
    pub id: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_versions_are_checked() {
        for good in [
            "org.procerion.homeassistant",
            "com.example.my-service",
            "a.b",
        ] {
            assert!(valid_id(good), "{good}");
        }
        for bad in [
            "homeassistant",
            "Org.x",
            "a..b",
            "a.-b",
            ".ab",
            "a.b/c",
            "a.b c",
        ] {
            assert!(!valid_id(bad), "{bad}");
        }
        assert!(at_least("0.10.0", "0.9.3"));
        assert!(!at_least("0.2.0", "0.10.0"));
        assert!(at_least("1.0.0-dev", "1.0.0"));
        assert_eq!(
            service_of(&service_user("org.procerion.homeassistant")),
            Some("org.procerion.homeassistant")
        );
        assert_eq!(service_of("admin"), None);
        assert_eq!(
            secret_variable("mqtt-pass.1"),
            "PROCERION_SECRET_MQTT_PASS_1"
        );
    }

    #[test]
    fn a_package_is_written_read_and_unpacked() {
        let files = vec![
            ("procerion-x".to_owned(), b"program".to_vec(), true),
            ("help/readme.txt".to_owned(), b"text".to_vec(), false),
        ];
        let bytes = write_package(
            "org.example.x",
            "0.1.0",
            "linux-arm",
            "X",
            "procerion-x",
            &files,
        )
        .unwrap();
        let (header, _) = read_header(&bytes).unwrap();
        assert_eq!(header.files.len(), 2);
        let dir = std::env::temp_dir().join(format!("procerion-ext-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(unpack(&bytes, &dir, "windows-x86_64")
            .unwrap_err()
            .contains("linux-arm"));
        unpack(&bytes, &dir, "linux-arm").unwrap();
        assert_eq!(std::fs::read(dir.join("help/readme.txt")).unwrap(), b"text");
        std::fs::remove_dir_all(&dir).unwrap();
        // A damaged byte is caught.
        let mut damaged = bytes.clone();
        *damaged.last_mut().unwrap() ^= 1;
        assert!(unpack(&damaged, &dir, "linux-arm")
            .unwrap_err()
            .contains("checksum"));
        assert!(!dir.exists());
        // Paths outside the folder and programs that are not executable are refused.
        for (name, program, executable) in [
            ("../x", "../x", true),
            ("a/b/c", "a/b/c", true),
            ("x", "x", false),
        ] {
            let files = vec![(name.to_owned(), b"p".to_vec(), executable)];
            assert!(
                write_package("org.example.x", "0.1.0", "linux-arm", "X", program, &files).is_err(),
                "{name}"
            );
        }
    }

    #[test]
    fn a_setup_names_each_service_once_and_says_what_it_reaches() {
        let mut setup: ServiceSetup = serde_json::from_value(serde_json::json!({
            "services": [{
                "id": "org.procerion.homeassistant",
                "version": "0.1.0",
                "config": {"broker": "mqtt://ha.local"},
                "secrets": ["mqtt-pass"],
                "reads": ["Main.Temp"],
                "writes": ["Main.Setpoint"]
            }]
        }))
        .unwrap();
        setup.check().unwrap();
        let service = &setup.services[0];
        assert!(service.may_read("MAIN.TEMP") && service.may_read("Main.Setpoint"));
        assert!(service.may_write("main.setpoint") && !service.may_write("Main.Temp"));
        setup.services.push(setup.services[0].clone());
        assert!(setup.check().unwrap_err().contains("twice"));
        setup.services.pop();
        setup.services[0].secrets.push("bad name".into());
        assert!(setup.check().is_err());
    }
}
