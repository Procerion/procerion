//! The contract between the Procerion runtime and a bus driver (docs/FELTBUSS-OG-ENHETSPAKKER.md).
//!
//! A bus driver is a process of its own, installed with a device package: an EtherCAT master,
//! an EtherNet/IP scanner, a BACnet client … It keeps protocols, their privileges (raw sockets)
//! and their licences out of the runtime, and a driver that fails cannot stop the PLC program.
//!
//! - **Manifest** ([`Manifest`]): `<drivers>/<name>/driver.toml` names the executable and the
//!   protocols it drives. The runtime announces those in `capabilities.fieldbus`.
//! - **Messages** ([`Request`], [`Event`]): one JSON object per line, the runtime's requests on
//!   the driver's stdin, the driver's answers and events on its stdout. Its stderr is its log.
//! - **Process image** ([`image::SharedImage`]): a memory-mapped file with the bus's inputs and
//!   outputs, each guarded by a sequence number. The driver writes inputs and reads outputs at
//!   its bus cycle; the runtime reads inputs and writes outputs at its scan.
pub mod image;

use plc_runtime_client::bus::{ConfigureRequest, ConfigureResult, ScanRequest, ScanResult};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The manifest's file name in a driver's directory.
pub const MANIFEST: &str = "driver.toml";
/// This contract's version; a driver states the one it was built for.
pub const CONTRACT: u32 = 1;
/// The longest line either side sends.
pub const MAX_LINE: usize = 1 << 20;

/// `driver.toml`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// The directory's name, for example `ethercat`.
    pub name: String,
    pub version: String,
    /// The contract it speaks ([`CONTRACT`]).
    pub contract: u32,
    /// The executable in the driver's directory, without `.exe`.
    pub executable: String,
    /// The protocols it drives, as the device catalog names them (`ethercat`).
    pub protocols: Vec<String>,
    /// Shown in status and logs.
    #[serde(default)]
    pub description: String,
    /// What the driver does beside scan and start: `configure` (`bus.configure`, setting a
    /// device up on the bus, as PROFINET's DCP names devices).
    #[serde(default)]
    pub actions: Vec<String>,
}

impl Manifest {
    /// Whether the driver answers [`Request::Configure`].
    pub fn configures(&self) -> bool {
        self.actions.iter().any(|a| a == "configure")
    }
}

/// An installed driver: its manifest and where its executable is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub manifest: Manifest,
    pub program: PathBuf,
}

fn valid_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 40
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl Manifest {
    pub fn parse(text: &str, directory: &str) -> Result<Self, String> {
        let manifest: Manifest = toml_lite(text).map_err(|e| format!("{directory}/{MANIFEST}: {e}"))?;
        if manifest.name != directory {
            return Err(format!("{directory}/{MANIFEST}: name must be {directory}"));
        }
        if manifest.contract != CONTRACT {
            return Err(format!(
                "{directory}: driver contract {} is not {CONTRACT}",
                manifest.contract
            ));
        }
        if !valid_id(&manifest.executable.replace('_', "-"))
            || manifest.protocols.is_empty()
            || manifest.protocols.len() > 8
            || !manifest.protocols.iter().all(|p| valid_id(p))
        {
            return Err(format!("{directory}/{MANIFEST}: executable or protocols are not valid"));
        }
        Ok(manifest)
    }
}

/// The drivers installed in `root` (one directory each), sorted by name. A directory without a
/// valid manifest or executable is reported and skipped; it never stops the runtime.
pub fn discover(root: &Path) -> (Vec<Installed>, Vec<String>) {
    let mut found = Vec::new();
    let mut problems = Vec::new();
    let Ok(entries) = std::fs::read_dir(root) else {
        return (found, problems);
    };
    let mut dirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    for dir in dirs {
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let manifest = match std::fs::read_to_string(dir.join(MANIFEST)) {
            Ok(text) => match Manifest::parse(&text, &name) {
                Ok(manifest) => manifest,
                Err(error) => {
                    problems.push(error);
                    continue;
                }
            },
            Err(_) => continue,
        };
        let program = dir.join(format!("{}{}", manifest.executable, std::env::consts::EXE_SUFFIX));
        if !program.is_file() {
            problems.push(format!("{name}: {} is missing", program.display()));
            continue;
        }
        found.push(Installed { manifest, program });
    }
    (found, problems)
}

/// The driver for `protocol`, the first by name when several claim it.
pub fn for_protocol<'a>(drivers: &'a [Installed], protocol: &str) -> Option<&'a Installed> {
    drivers
        .iter()
        .find(|d| d.manifest.protocols.iter().any(|p| p == protocol))
}

/// Where a bus's process image lies: the file, and the bytes of each area.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageAt {
    pub path: PathBuf,
    pub inputs: u32,
    pub outputs: u32,
}

/// What the runtime asks of a driver.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    /// What hangs on the bus (plugin API v1.14 `bus.scan`); answered by [`Event::Scanned`].
    Scan { request: ScanRequest },
    /// Run a bus from `fieldbus.json` (its bus object, with the devices and their
    /// descriptions' communication sections) with its process image in `image`. Answered by
    /// [`Event::Status`] now and whenever the state changes.
    Start { bus: serde_json::Value, image: ImageAt },
    /// Stop the bus: outputs off, then exit.
    Stop,
    /// Set a device up on the bus (plugin API v1.28 `bus.configure`); answered by
    /// [`Event::Configured`]. Only for a driver whose manifest lists `configure`.
    Configure { request: ConfigureRequest },
}

/// What a driver tells the runtime.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    /// The driver is up: its name, version and contract. Sent first.
    Hello { name: String, version: String, contract: u32 },
    Scanned { result: ScanResult },
    Configured { result: ConfigureResult },
    /// `online`, `lost` (no answer; inputs keep their last values) or `error`, as in the plugin
    /// API's `IoBus.state`.
    Status {
        state: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    /// A request failed.
    Error { message: String },
    /// An alarm from a device on a running bus (PROFINET diagnosis, process and plug alarms),
    /// in plain text: `raised` when something comes, not when it goes. The runtime puts it in
    /// its log and as a mark in the scope (runtime v0.48.0); an older runtime only logs that it
    /// did not understand the line.
    Alarm { device: String, text: String, raised: bool },
}

impl Event {
    pub fn line(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{\"op\":\"error\",\"message\":\"encode\"}".into())
    }
}

impl Request {
    pub fn line(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// Parses one line from the other side.
pub fn parse_line<T: for<'de> Deserialize<'de>>(line: &str) -> Result<T, String> {
    if line.len() > MAX_LINE {
        return Err("line too long".into());
    }
    serde_json::from_str(line.trim()).map_err(|e| e.to_string())
}

/// The manifest's small TOML subset: `key = "text"`, `key = 1` and `key = ["a", "b"]` on one
/// line each, `#` comments. Enough for `driver.toml`, without a TOML parser in the runtime.
fn toml_lite(text: &str) -> Result<Manifest, String> {
    let mut object = serde_json::Map::new();
    for (number, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| format!("line {}: expected key = value", number + 1))?;
        let key = key.trim();
        let value = value.trim();
        let parsed: serde_json::Value = if value.starts_with('"') || value.starts_with('[') {
            serde_json::from_str(value).map_err(|e| format!("line {}: {e}", number + 1))?
        } else {
            value
                .parse::<u64>()
                .map(Into::into)
                .map_err(|_| format!("line {}: {value} is not a value", number + 1))?
        };
        object.insert(key.to_owned(), parsed);
    }
    serde_json::from_value(serde_json::Value::Object(object)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ETHERCAT: &str = "# The EtherCAT master\nname = \"ethercat\"\nversion = \"0.1.0\"\ncontract = 1\nexecutable = \"procerion-ethercat\"\nprotocols = [\"ethercat\"]\n";

    #[test]
    fn a_driver_is_found_by_its_manifest_and_executable() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("ethercat");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join(MANIFEST), ETHERCAT).unwrap();
        // Without its executable it is reported, not used.
        let (found, problems) = discover(root.path());
        assert!(found.is_empty() && problems[0].contains("missing"), "{problems:?}");
        std::fs::write(dir.join(format!("procerion-ethercat{}", std::env::consts::EXE_SUFFIX)), b"").unwrap();
        // A broken neighbour does not hide it.
        let other = root.path().join("broken");
        std::fs::create_dir(&other).unwrap();
        std::fs::write(other.join(MANIFEST), "name = \"other\"\n").unwrap();
        let (found, problems) = discover(root.path());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].manifest.protocols, ["ethercat"]);
        assert!(problems[0].starts_with("broken"));
        assert!(for_protocol(&found, "ethercat").is_some());
        assert!(for_protocol(&found, "bacnet").is_none());
        // A manifest for another contract, or with a bad protocol, is refused.
        assert!(Manifest::parse(&ETHERCAT.replace("contract = 1", "contract = 2"), "ethercat").is_err());
        assert!(Manifest::parse(&ETHERCAT.replace("[\"ethercat\"]", "[\"Ether CAT\"]"), "ethercat").is_err());
        assert!(Manifest::parse(ETHERCAT, "other").is_err());
        assert!(!Manifest::parse(ETHERCAT, "ethercat").unwrap().configures());
        let profinet = ETHERCAT.replace("ethercat", "profinet") + "actions = [\"configure\"]\n";
        assert!(Manifest::parse(&profinet, "profinet").unwrap().configures());
    }

    #[test]
    fn messages_are_one_json_object_per_line() {
        let scan = Request::Scan {
            request: ScanRequest {
                protocol: "ethercat".into(),
                address: None,
                unit: None,
                interface: Some("eth1".into()),
                communication: serde_json::Value::Null,
            },
        };
        let line = scan.line();
        assert!(!line.contains('\n'));
        assert!(line.starts_with("{\"op\":\"scan\""));
        assert_eq!(parse_line::<Request>(&line).unwrap(), scan);
        let status = Event::Status { state: "lost".into(), message: Some("no answer".into()) };
        assert_eq!(parse_line::<Event>(&status.line()).unwrap(), status);
        assert!(parse_line::<Event>("{\"op\":\"nonsense\"}").is_err());
    }
}
