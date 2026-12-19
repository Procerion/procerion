//! `runtime.update` (plugin API v1.16): a newer runtime from Studio's runtime package to the
//! connected runtime. The package's folder for the runtime's platform holds `runtime.toml`
//! (`version`, `target`) and the files as they are installed beside the runtime: the runtime,
//! the KNX gateway and `drivers/<name>/…`. They go as one update package over the control port,
//! the way a program does.
use base64::Engine;
use plc_runtime_client::RpcError;
use serde_json::{json, Value};
use std::path::Path;

/// The folder's version and platform from `runtime.toml` (`key = "value"` lines).
pub(crate) fn manifest(dir: &Path) -> Result<(String, String), RpcError> {
    let text = std::fs::read_to_string(dir.join("runtime.toml"))
        .map_err(|e| RpcError::from(format!("{}: {e}", dir.join("runtime.toml").display())))?;
    let value = |key: &str| -> Option<String> {
        text.lines().find_map(|line| {
            let (k, v) = line.split_once('=')?;
            (k.trim() == key).then(|| v.trim().trim_matches('"').to_owned())
        })
    };
    match (value("version"), value("target")) {
        (Some(version), Some(target)) => Ok((version, target)),
        _ => Err(procerion_i18n::tr("runtime.toml has no version or target").into()),
    }
}

/// Whether a runtime of `version` installs the HMI gateway and the adapter from an update
/// (v0.17.0 and newer); an older one refuses a package with them.
pub(crate) fn takes_hmi(version: &str) -> bool {
    at_least(version, &[0, 17, 0])
}

/// Whether a runtime of `version` installs the OPC UA server from an update (v0.73.0 and newer).
pub(crate) fn takes_opcua(version: &str) -> bool {
    at_least(version, &[0, 73, 0])
}

/// Whether a runtime of `version` checks signed updates and takes the signature file
/// (v0.74.0 and newer).
pub(crate) fn takes_signature(version: &str) -> bool {
    at_least(version, &[0, 74, 0])
}

fn at_least(version: &str, wanted: &[u64]) -> bool {
    // The runtime reports itself as "procerion-runtime 0.17.0": the version is the first word
    // that starts with a digit (a leading v is allowed), up to any -dev or +build part.
    let Some(word) = version
        .split_whitespace()
        .map(|word| word.trim_start_matches('v'))
        .find(|word| word.starts_with(|c: char| c.is_ascii_digit()))
    else {
        return false;
    };
    let numbers: Vec<u64> = word
        .split(['-', '+'])
        .next()
        .unwrap_or_default()
        .split('.')
        .take(3)
        .map(|part| part.parse().unwrap_or(0))
        .collect();
    numbers.as_slice() >= wanted
}

/// The update package for the folder: every file the runtime may install, in a fixed order.
/// `remote` is the connected runtime's version: what it would refuse stays out (the HMI
/// gateway and the adapter before v0.17.0, the OPC UA server before v0.73.0).
pub(crate) fn package(dir: &Path, remote: &str) -> Result<(String, String, Vec<u8>), RpcError> {
    let (hmi, opcua, signature) = (takes_hmi(remote), takes_opcua(remote), takes_signature(remote));
    let (version, target) = manifest(dir)?;
    let mut files = Vec::new();
    let mut add = |name: String, path: &Path| -> Result<(), RpcError> {
        let bytes = std::fs::read(path).map_err(|e| RpcError::from(format!("{}: {e}", path.display())))?;
        let file = name.rsplit('/').next().unwrap_or_default();
        let executable = file.starts_with("procerion-") && !file.contains(".toml") && !file.contains(".json");
        files.push((name, bytes, executable));
        Ok(())
    };
    // The HMI gateway and the adapter it starts (runtime v0.17.0) go along when the folder has them.
    for name in [
        "procerion-runtime",
        "procerion-runtime.exe",
        "procerion-knx-gateway",
        "procerion-knx-gateway.exe",
        "procerion-hmi-gateway",
        "procerion-hmi-gateway.exe",
        "procerion-runtime-adapter",
        "procerion-runtime-adapter.exe",
        "procerion-opcua",
        "procerion-opcua.exe",
    ] {
        let path = dir.join(name);
        let hmi_file = name.starts_with("procerion-hmi-gateway") || name.starts_with("procerion-runtime-adapter");
        let opcua_file = name.starts_with("procerion-opcua");
        if path.is_file() && (hmi || !hmi_file) && (opcua || !opcua_file) {
            add(name.to_owned(), &path)?;
        }
    }
    // The signed manifest of the whole folder (runtime v0.74.0); the runtime checks the files it
    // gets against it, also when some were left out above.
    let signed = dir.join(procerion_runtime::update_trust::SIGNATURE_FILE);
    if signature && signed.is_file() {
        add(procerion_runtime::update_trust::SIGNATURE_FILE.to_owned(), &signed)?;
    }
    let drivers = dir.join("drivers");
    if let Ok(entries) = std::fs::read_dir(&drivers) {
        let mut names: Vec<_> = entries.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name()).collect();
        names.sort();
        for driver in names {
            let driver = driver.to_string_lossy().into_owned();
            let mut found: Vec<_> = std::fs::read_dir(drivers.join(&driver))
                .map_err(|e| RpcError::from(e.to_string()))?
                .flatten()
                .filter(|e| e.path().is_file())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            found.sort();
            for file in found {
                add(format!("drivers/{driver}/{file}"), &drivers.join(&driver).join(&file))?;
            }
        }
    }
    let bytes = procerion_runtime::update::write(&version, &target, &files).map_err(RpcError::from)?;
    Ok((version, target, bytes))
}

/// Uploads the update over the link; the runtime answers and then restarts.
pub(crate) fn send(
    link: &mut crate::Link,
    dir: &Path,
    arrived: &mut Vec<Value>,
) -> std::io::Result<Result<Value, RpcError>> {
    use sha2::{Digest, Sha256};
    let (version, target, bytes) = match package(dir, &link.remote.version) {
        Ok(package) => package,
        Err(error) => return Ok(Err(error)),
    };
    let begin = json!({
        "version": version,
        "target": target,
        "size": bytes.len(),
        "sha256": format!("{:x}", Sha256::digest(&bytes)),
    });
    let reply = match link.call(procerion_runtime::update::BEGIN_METHOD, begin, arrived)? {
        Ok(reply) => reply,
        Err(error) => return Ok(Err(error)),
    };
    let (Some(upload), Some(chunk)) = (
        reply.get("upload").and_then(Value::as_str).map(str::to_owned),
        reply.get("max_chunk_bytes").and_then(Value::as_u64),
    ) else {
        return Ok(Err(procerion_i18n::tr("The runtime did not answer with an update").into()));
    };
    let chunk = (chunk as usize).clamp(1024, 512 * 1024);
    let mut sent = 0;
    while sent < bytes.len() {
        let end = (sent + chunk).min(bytes.len());
        let data = base64::engine::general_purpose::STANDARD.encode(&bytes[sent..end]);
        let piece = json!({"upload": upload, "offset": sent, "data": data});
        if let Err(error) = link.call(procerion_runtime::update::CHUNK_METHOD, piece, arrived)? {
            return Ok(Err(error));
        }
        sent = end;
    }
    link.call(procerion_runtime::update::FINISH_METHOD, json!({"upload": upload}), arrived)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runtime_folder_becomes_an_update_package() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("runtime.toml"), "version = \"0.14.0\"\ntarget = \"linux-arm\"\n").unwrap();
        std::fs::write(dir.path().join("procerion-runtime"), b"runtime").unwrap();
        std::fs::create_dir_all(dir.path().join("drivers/ethercat")).unwrap();
        std::fs::write(dir.path().join("drivers/ethercat/driver.toml"), b"name").unwrap();
        std::fs::write(dir.path().join("drivers/ethercat/procerion-ethercat"), b"driver").unwrap();
        std::fs::write(dir.path().join("procerion-hmi-gateway"), b"gateway").unwrap();
        std::fs::write(dir.path().join("procerion-opcua"), b"opcua").unwrap();
        // A runtime before v0.17.0 would refuse the HMI gateway: it stays out.
        assert!(!takes_hmi("0.16.1") && takes_hmi("0.17.0") && takes_hmi("v0.18.2"));
        // As the runtime reports itself in procerion.hello.
        assert!(takes_hmi("procerion-runtime 0.17.0") && !takes_hmi("procerion-runtime 0.16.1"));
        let (version, target, bytes) = package(dir.path(), "procerion-runtime 0.16.1").unwrap();
        assert_eq!((version.as_str(), target.as_str()), ("0.14.0", "linux-arm"));
        let staged = dir.path().join("staged");
        let header = procerion_runtime::update::unpack(&bytes, &staged, "linux-arm").unwrap();
        let names: Vec<(&str, bool)> = header.files.iter().map(|f| (f.name.as_str(), f.executable)).collect();
        assert_eq!(
            names,
            [("procerion-runtime", true), ("drivers/ethercat/driver.toml", false), ("drivers/ethercat/procerion-ethercat", true)]
        );
        let (_, _, bytes) = package(dir.path(), "procerion-runtime 0.72.0").unwrap();
        let header = procerion_runtime::update::unpack(&bytes, &dir.path().join("staged-hmi"), "linux-arm").unwrap();
        assert!(header.files.iter().any(|f| f.name == "procerion-hmi-gateway" && f.executable));
        // A runtime before v0.73.0 would refuse the OPC UA server.
        assert!(!header.files.iter().any(|f| f.name == "procerion-opcua"));
        let (_, _, bytes) = package(dir.path(), "procerion-runtime 0.73.0").unwrap();
        let header = procerion_runtime::update::unpack(&bytes, &dir.path().join("staged-opcua"), "linux-arm").unwrap();
        assert!(header.files.iter().any(|f| f.name == "procerion-opcua" && f.executable));
        // The signature goes only to a runtime that checks it.
        std::fs::write(dir.path().join(procerion_runtime::update_trust::SIGNATURE_FILE), b"{}").unwrap();
        let signed = |remote: &str| {
            let (_, _, bytes) = package(dir.path(), remote).unwrap();
            let staged = tempfile::tempdir().unwrap();
            let header = procerion_runtime::update::unpack(&bytes, &staged.path().join("u"), "linux-arm").unwrap();
            header.files.iter().any(|f| f.name == procerion_runtime::update_trust::SIGNATURE_FILE && !f.executable)
        };
        assert!(!signed("procerion-runtime 0.73.0") && signed("procerion-runtime 0.74.0"));
        // Without a manifest there is nothing to send.
        assert!(package(&dir.path().join("drivers"), "0.73.0").is_err());
    }
}
