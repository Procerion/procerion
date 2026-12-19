//! Signed runtime updates (runtime v0.74.0, plugin API v1.41).
//!
//! An update folder (Studio's runtime package, `bin/runtime/<target>/`) carries
//! [`SIGNATURE_FILE`]: a manifest of the release – version, platform and every file's
//! SHA-256 – signed with Ed25519 when the package is built (`procerion-runtime sign-update`).
//! The runtime takes an update only when that signature comes from a key it trusts and every
//! file of the update is in the manifest with its checksum; an update may carry fewer files than
//! the manifest (Studio leaves out what an older runtime would refuse), never other ones.
//!
//! Trusted keys: the ones built into the runtime ([`BUILT_IN`], `update-keys.pub` in the
//! source) and `*.pub` files in `update-keys/` beside `runtime.json` on the device, which only
//! someone with a shell on it can add. `"updates": {"unsigned": true}` in `runtime.json` takes
//! unsigned updates, for development only. An update older than the running runtime is refused
//! too, so an old signed release with a known fault cannot be put back from Studio.
//!
//! The same keys sign release folders: `SHA256SUMS` and `SHA256SUMS.sig`
//! (`procerion-runtime sign-sums`, checked with `verify-sums`).
//!
//! A secret key is a PKCS#8 Ed25519 key in a PEM-like file. It never goes into the repository
//! (the public export stops on one) and is read only by the signing commands.
use base64::Engine;
use ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// The signed manifest in an update folder and in the update itself.
pub const SIGNATURE_FILE: &str = "update-signature.json";
/// Trusted keys on the device, beside `runtime.json`.
pub const KEYS_DIR: &str = "update-keys";
pub const SUMS_FILE: &str = "SHA256SUMS";
pub const SUMS_SIGNATURE: &str = "SHA256SUMS.sig";
/// The keys every runtime trusts, one public key line each.
pub const BUILT_IN: &str = include_str!("../update-keys.pub");
const KEY_WORD: &str = "procerion-update-key";
const SIGNATURE_WORD: &str = "procerion-signature";
const SECRET_BEGIN: &str = "-----BEGIN PROCERION UPDATE PRIVATE KEY-----";
const SECRET_END: &str = "-----END PROCERION UPDATE PRIVATE KEY-----";
const KIND: &str = "procerion-runtime-update";
const FORMAT: u32 = 1;

fn base64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// `runtime.json`'s `updates`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateConfig {
    /// Take updates without a trusted signature (development only).
    #[serde(default)]
    pub unsigned: bool,
}

/// A public key: `procerion-update-key <base64 of 32 bytes> <comment>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicKey {
    /// The first 8 bytes of the key's SHA-256 in hex.
    pub id: String,
    pub bytes: Vec<u8>,
    pub comment: String,
}

impl PublicKey {
    pub fn new(bytes: Vec<u8>, comment: &str) -> Self {
        Self {
            id: key_id(&bytes),
            bytes,
            comment: comment.trim().to_owned(),
        }
    }

    /// One line, or `None` for an empty line or a `#` comment.
    pub fn parse(line: &str) -> Result<Option<Self>, String> {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            return Ok(None);
        }
        let mut words = line.splitn(3, char::is_whitespace);
        if words.next() != Some(KEY_WORD) {
            return Err(format!("not a Procerion update key: {line:.40}"));
        }
        let bytes = words
            .next()
            .and_then(|text| base64().decode(text).ok())
            .filter(|bytes| bytes.len() == 32)
            .ok_or("an update key has 32 bytes in base64")?;
        Ok(Some(Self::new(bytes, words.next().unwrap_or_default())))
    }

    pub fn line(&self) -> String {
        format!(
            "{KEY_WORD} {} {}",
            base64().encode(&self.bytes),
            self.comment
        )
        .trim_end()
        .to_owned()
    }

    fn verifies(&self, message: &[u8], signature: &[u8]) -> bool {
        UnparsedPublicKey::new(&ED25519, &self.bytes)
            .verify(message, signature)
            .is_ok()
    }
}

pub fn key_id(bytes: &[u8]) -> String {
    sha256_hex(bytes)[..16].to_owned()
}

/// All the keys in a text of key lines.
pub fn parse_keys(text: &str) -> Result<Vec<PublicKey>, String> {
    text.lines()
        .filter_map(|line| PublicKey::parse(line).transpose())
        .collect()
}

/// A new secret key: the file text to keep, and its public key.
pub fn new_secret(comment: &str) -> Result<(String, PublicKey), String> {
    let random = ring::rand::SystemRandom::new();
    let document =
        Ed25519KeyPair::generate_pkcs8(&random).map_err(|_| "no random numbers for a key")?;
    let text = format!(
        "{SECRET_BEGIN}\n{}\n{SECRET_END}\n",
        base64().encode(document.as_ref())
    );
    let (_, public) = read_secret(&text, comment)?;
    Ok((text, public))
}

/// The key pair in a secret key file's text.
pub fn read_secret(text: &str, comment: &str) -> Result<(Ed25519KeyPair, PublicKey), String> {
    let body: String = text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != SECRET_BEGIN)
        .skip(1)
        .take_while(|line| *line != SECRET_END)
        .collect();
    let der = base64()
        .decode(body)
        .map_err(|_| "not a Procerion update secret key")?;
    let pair = Ed25519KeyPair::from_pkcs8(&der).map_err(|_| "not a Procerion update secret key")?;
    let public = PublicKey::new(pair.public_key().as_ref().to_vec(), comment);
    Ok((pair, public))
}

/// What the signature covers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format: u32,
    pub kind: String,
    pub version: String,
    pub target: String,
    pub files: Vec<ManifestFile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestFile {
    pub name: String,
    pub sha256: String,
}

/// [`SIGNATURE_FILE`]: the manifest's bytes as signed, and the signature.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signed {
    pub format: u32,
    /// The signing key's id.
    pub key: String,
    /// The manifest's JSON in base64, so it is checked byte for byte.
    pub manifest: String,
    pub signature: String,
}

impl Signed {
    /// The key and manifest when the signature is from one of `keys`.
    pub fn check(&self, keys: &[PublicKey]) -> Result<(PublicKey, Manifest), String> {
        if self.format != FORMAT {
            return Err(format!("signature format {} is not supported", self.format));
        }
        let key = keys.iter().find(|key| key.id == self.key).ok_or_else(|| {
            format!(
                "it is signed with the key {}, which this runtime does not trust",
                self.key
            )
        })?;
        let manifest = base64()
            .decode(&self.manifest)
            .map_err(|_| "the signed manifest is not base64")?;
        let signature = base64()
            .decode(&self.signature)
            .map_err(|_| "the signature is not base64")?;
        if !key.verifies(&manifest, &signature) {
            return Err(format!("the signature does not match the key {}", key.id));
        }
        let manifest: Manifest = serde_json::from_slice(&manifest)
            .map_err(|e| format!("invalid signed manifest: {e}"))?;
        if manifest.format != FORMAT || manifest.kind != KIND {
            return Err("the signed manifest is not for a runtime update".into());
        }
        Ok((key.clone(), manifest))
    }
}

/// `key = "value"` lines of `runtime.toml`.
fn toml_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (k, v) = line.split_once('=')?;
        (k.trim() == key).then(|| v.trim().trim_matches('"').to_owned())
    })
}

/// The files of an update folder, as named in an update: the files beside `runtime.toml` an
/// update may hold, and `drivers/<name>/<file>`.
pub fn folder_files(dir: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let mut found = Vec::new();
    let list = |dir: &Path| -> Result<Vec<(String, PathBuf)>, String> {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .flatten()
            .map(|entry| {
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    entry.path(),
                )
            })
            .collect();
        entries.sort();
        Ok(entries)
    };
    for (name, path) in list(dir)? {
        if path.is_file() && crate::update::allowed(&name) && name != SIGNATURE_FILE {
            found.push((name, path));
        } else if path.is_dir() && name == "drivers" {
            for (driver, folder) in list(&path)? {
                if folder.is_dir() {
                    for (file, path) in list(&folder)? {
                        let name = format!("drivers/{driver}/{file}");
                        if path.is_file() && crate::update::allowed(&name) {
                            found.push((name, path));
                        }
                    }
                }
            }
        }
    }
    Ok(found)
}

/// Signs an update folder with the secret key's text: writes [`SIGNATURE_FILE`] beside
/// `runtime.toml` and returns the manifest and the key.
pub fn sign_folder(dir: &Path, secret: &str) -> Result<(Manifest, PublicKey), String> {
    let (pair, key) = read_secret(secret, "")?;
    let runtime_toml = std::fs::read_to_string(dir.join("runtime.toml"))
        .map_err(|e| format!("runtime.toml: {e}"))?;
    let (Some(version), Some(target)) = (
        toml_value(&runtime_toml, "version"),
        toml_value(&runtime_toml, "target"),
    ) else {
        return Err("runtime.toml has no version or target".into());
    };
    let mut files = Vec::new();
    for (name, path) in folder_files(dir)? {
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        files.push(ManifestFile {
            name,
            sha256: sha256_hex(&bytes),
        });
    }
    if !files
        .iter()
        .any(|f| f.name.trim_end_matches(".exe") == "procerion-runtime")
    {
        return Err(format!("{} has no runtime", dir.display()));
    }
    let manifest = Manifest {
        format: FORMAT,
        kind: KIND.into(),
        version,
        target,
        files,
    };
    let bytes = serde_json::to_vec(&manifest).map_err(|e| e.to_string())?;
    let signed = Signed {
        format: FORMAT,
        key: key.id.clone(),
        manifest: base64().encode(&bytes),
        signature: base64().encode(pair.sign(&bytes).as_ref()),
    };
    let text = serde_json::to_string_pretty(&signed).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(SIGNATURE_FILE), text + "\n")
        .map_err(|e| format!("{SIGNATURE_FILE}: {e}"))?;
    Ok((manifest, key))
}

/// Who signed an update folder, if anyone: the key id from [`SIGNATURE_FILE`], unchecked.
pub fn folder_signer(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join(SIGNATURE_FILE)).ok()?;
    serde_json::from_str::<Signed>(&text)
        .ok()
        .map(|signed| signed.key)
}

/// The keys the runtime trusts and whether it takes unsigned updates.
#[derive(Clone, Debug, Default)]
pub struct Trust {
    pub keys: Vec<PublicKey>,
    pub unsigned: bool,
}

impl Trust {
    /// The built-in keys, the keys in `base/update-keys/*.pub` and `runtime.json`'s setting.
    /// A key file that cannot be read is logged and left out.
    pub fn load(base: &Path, config: &UpdateConfig) -> Self {
        let mut keys = parse_keys(BUILT_IN).unwrap_or_else(|error| {
            eprintln!("updates: the built-in keys are unreadable: {error}");
            Vec::new()
        });
        let dir = base.join(KEYS_DIR);
        if let Ok(entries) = std::fs::read_dir(&dir) {
            let mut paths: Vec<_> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "pub"))
                .collect();
            paths.sort();
            for path in paths {
                match std::fs::read_to_string(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|text| parse_keys(&text))
                {
                    Ok(found) => keys.extend(found),
                    Err(error) => eprintln!("updates: {} is left out: {error}", path.display()),
                }
            }
        }
        keys.dedup_by(|a, b| a.id == b.id);
        if config.unsigned {
            eprintln!("updates: unsigned updates are taken (\"updates\": {{\"unsigned\": true}} in runtime.json)");
        } else if keys.is_empty() {
            eprintln!(
                "updates: no trusted update key; updates from Studio are refused (add a key in {})",
                dir.display()
            );
        }
        Self {
            keys,
            unsigned: config.unsigned,
        }
    }

    pub fn key_ids(&self) -> Vec<String> {
        self.keys.iter().map(|key| key.id.clone()).collect()
    }

    /// Checks an unpacked update: `Some(key id)` when signed by a trusted key, `None` when
    /// unsigned updates are taken. The signature file itself is taken out of the header.
    pub fn verify(
        &self,
        header: &mut crate::update::Header,
        staged: &Path,
    ) -> Result<Option<String>, String> {
        let signature = header.files.iter().position(|f| f.name == SIGNATURE_FILE);
        let signed = match signature {
            Some(index) => {
                header.files.remove(index);
                let text = std::fs::read_to_string(staged.join(SIGNATURE_FILE))
                    .map_err(|e| format!("{SIGNATURE_FILE}: {e}"))?;
                let _ = std::fs::remove_file(staged.join(SIGNATURE_FILE));
                Some(
                    serde_json::from_str::<Signed>(&text)
                        .map_err(|e| format!("invalid {SIGNATURE_FILE}: {e}"))?,
                )
            }
            None => None,
        };
        if self.unsigned {
            return Ok(None);
        }
        let signed =
            signed.ok_or("the update is not signed, and this runtime takes only signed updates")?;
        let (key, manifest) = signed.check(&self.keys)?;
        if manifest.version != header.version || manifest.target != header.target {
            return Err(format!(
                "the signature is for v{} on {}, the update is v{} on {}",
                manifest.version, manifest.target, header.version, header.target
            ));
        }
        for entry in &header.files {
            let listed = manifest.files.iter().find(|f| f.name == entry.name);
            if !listed.is_some_and(|f| f.sha256.eq_ignore_ascii_case(&entry.sha256)) {
                return Err(format!(
                    "{} is not in the signed release as it is",
                    entry.name
                ));
            }
        }
        Ok(Some(key.id))
    }
}

/// Writes `SHA256SUMS` (every file in `dir`, as `sha256sum` does) and `SHA256SUMS.sig`.
pub fn sign_sums(dir: &Path, secret: &str) -> Result<(usize, PublicKey), String> {
    let (pair, key) = read_secret(secret, "")?;
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name != SUMS_FILE && name != SUMS_SIGNATURE)
        .collect();
    entries.sort();
    let mut sums = String::new();
    for name in &entries {
        let bytes = std::fs::read(dir.join(name)).map_err(|e| format!("{name}: {e}"))?;
        sums.push_str(&format!("{}  {name}\n", sha256_hex(&bytes)));
    }
    std::fs::write(dir.join(SUMS_FILE), &sums).map_err(|e| format!("{SUMS_FILE}: {e}"))?;
    let signature = format!(
        "{SIGNATURE_WORD} {FORMAT} {} {}\n",
        key.id,
        base64().encode(pair.sign(sums.as_bytes()).as_ref())
    );
    std::fs::write(dir.join(SUMS_SIGNATURE), signature)
        .map_err(|e| format!("{SUMS_SIGNATURE}: {e}"))?;
    Ok((entries.len(), key))
}

/// Checks `SHA256SUMS.sig` against `keys` and every file in `SHA256SUMS`; gives the key id and
/// the number of files.
pub fn verify_sums(dir: &Path, keys: &[PublicKey]) -> Result<(String, usize), String> {
    let sums = std::fs::read(dir.join(SUMS_FILE)).map_err(|e| format!("{SUMS_FILE}: {e}"))?;
    let signature = std::fs::read_to_string(dir.join(SUMS_SIGNATURE))
        .map_err(|e| format!("{SUMS_SIGNATURE}: {e}"))?;
    let words: Vec<&str> = signature.split_whitespace().collect();
    let [SIGNATURE_WORD, "1", id, signature] = words.as_slice() else {
        return Err(format!("{SUMS_SIGNATURE} is not a Procerion signature"));
    };
    let key = keys
        .iter()
        .find(|key| key.id == *id)
        .ok_or_else(|| format!("signed with the unknown key {id}"))?;
    let signature = base64()
        .decode(signature)
        .map_err(|_| "the signature is not base64")?;
    if !key.verifies(&sums, &signature) {
        return Err(format!("{SUMS_FILE} does not match its signature"));
    }
    let text = String::from_utf8(sums).map_err(|_| format!("{SUMS_FILE} is not text"))?;
    let mut count = 0;
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let (sum, name) = line
            .split_once("  ")
            .ok_or_else(|| format!("{SUMS_FILE}: {line:.60}"))?;
        if name.contains(['/', '\\']) || name == ".." {
            return Err(format!("{SUMS_FILE} names a path: {name}"));
        }
        let bytes = std::fs::read(dir.join(name)).map_err(|e| format!("{name}: {e}"))?;
        if !sha256_hex(&bytes).eq_ignore_ascii_case(sum) {
            return Err(format!("{name} does not match {SUMS_FILE}"));
        }
        count += 1;
    }
    Ok((key.id.clone(), count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::{unpack, write};

    fn folder(dir: &Path) {
        std::fs::write(
            dir.join("runtime.toml"),
            format!(
                "version = \"9.9.9\"\ntarget = \"{}\"\n",
                crate::bundle::current_target()
            ),
        )
        .unwrap();
        std::fs::write(dir.join(crate::update::runtime_name()), b"new runtime").unwrap();
        std::fs::write(dir.join("procerion-opcua"), b"opcua").unwrap();
        std::fs::create_dir_all(dir.join("drivers/ethercat")).unwrap();
        std::fs::write(dir.join("drivers/ethercat/driver.toml"), b"name").unwrap();
        std::fs::write(dir.join("notes.txt"), b"not in an update").unwrap();
    }

    /// The update of `names` from the folder, with its signature when there is one.
    fn update(dir: &Path, names: &[&str]) -> Vec<u8> {
        let mut files: Vec<(String, Vec<u8>, bool)> = names
            .iter()
            .map(|name| {
                (
                    name.to_string(),
                    std::fs::read(dir.join(name)).unwrap(),
                    false,
                )
            })
            .collect();
        if dir.join(SIGNATURE_FILE).is_file() {
            files.push((
                SIGNATURE_FILE.into(),
                std::fs::read(dir.join(SIGNATURE_FILE)).unwrap(),
                false,
            ));
        }
        write("9.9.9", &crate::bundle::current_target(), &files).unwrap()
    }

    fn check(trust: &Trust, package: &[u8]) -> Result<Option<String>, String> {
        let staged = tempfile::tempdir().unwrap();
        let place = staged.path().join("u");
        let mut header = unpack(package, &place, &crate::bundle::current_target())?;
        let result = trust.verify(&mut header, &place);
        if result.is_ok() {
            assert!(
                header.files.iter().all(|f| f.name != SIGNATURE_FILE),
                "the signature is not installed"
            );
        }
        result
    }

    #[test]
    fn a_key_is_made_read_back_and_written_as_one_line() {
        let (secret, public) = new_secret("release 2026").unwrap();
        assert!(secret.starts_with(SECRET_BEGIN));
        let (_, again) = read_secret(&secret, "release 2026").unwrap();
        assert_eq!(again, public);
        assert_eq!(
            PublicKey::parse(&public.line()).unwrap(),
            Some(public.clone())
        );
        assert_eq!(public.id.len(), 16);
        assert_eq!(parse_keys("# none\n\n").unwrap(), vec![]);
        assert!(PublicKey::parse("ssh-ed25519 AAAA").is_err());
        assert!(read_secret("nothing", "").is_err());
        // The keys built into the runtime are readable.
        parse_keys(BUILT_IN).unwrap();
    }

    #[test]
    fn only_files_of_the_signed_release_from_a_trusted_key_are_taken() {
        let dir = tempfile::tempdir().unwrap();
        folder(dir.path());
        let runtime = crate::update::runtime_name();
        let (secret, key) = new_secret("test").unwrap();
        let trust = Trust {
            keys: vec![key.clone()],
            unsigned: false,
        };
        // Unsigned: refused, unless the runtime takes unsigned updates.
        let unsigned = update(dir.path(), &[&runtime]);
        assert!(check(&trust, &unsigned).unwrap_err().contains("not signed"));
        assert_eq!(
            check(
                &Trust {
                    keys: vec![],
                    unsigned: true
                },
                &unsigned
            )
            .unwrap(),
            None
        );
        // Signed: the manifest lists the folder's update files, not notes.txt.
        let (manifest, signer) = sign_folder(dir.path(), &secret).unwrap();
        assert_eq!(signer.id, key.id);
        let names: Vec<&str> = manifest.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "drivers/ethercat/driver.toml",
                "procerion-opcua",
                runtime.as_str()
            ]
        );
        assert_eq!(folder_signer(dir.path()), Some(key.id.clone()));
        // All of it, or a part (what an older runtime would refuse left out).
        let all = update(
            dir.path(),
            &[&runtime, "procerion-opcua", "drivers/ethercat/driver.toml"],
        );
        assert_eq!(check(&trust, &all).unwrap(), Some(key.id.clone()));
        assert_eq!(
            check(&trust, &update(dir.path(), &[&runtime])).unwrap(),
            Some(key.id.clone())
        );
        // Another key is not trusted.
        let (_, stranger) = new_secret("other").unwrap();
        assert!(check(
            &Trust {
                keys: vec![stranger],
                unsigned: false
            },
            &all
        )
        .unwrap_err()
        .contains("does not trust"));
        // A changed file after signing is not in the signed release.
        std::fs::write(dir.path().join("procerion-opcua"), b"changed").unwrap();
        let changed = update(dir.path(), &[&runtime, "procerion-opcua"]);
        assert!(check(&trust, &changed)
            .unwrap_err()
            .contains("procerion-opcua"));
        // A signature over a manifest someone edited does not match.
        let mut signed: Signed = serde_json::from_str(
            &std::fs::read_to_string(dir.path().join(SIGNATURE_FILE)).unwrap(),
        )
        .unwrap();
        let mut forged: Manifest =
            serde_json::from_slice(&base64().decode(&signed.manifest).unwrap()).unwrap();
        forged.files[1].sha256 = sha256_hex(b"changed");
        signed.manifest = base64().encode(serde_json::to_vec(&forged).unwrap());
        std::fs::write(
            dir.path().join(SIGNATURE_FILE),
            serde_json::to_string(&signed).unwrap(),
        )
        .unwrap();
        let forged = update(dir.path(), &[&runtime, "procerion-opcua"]);
        assert!(check(&trust, &forged)
            .unwrap_err()
            .contains("does not match"));
    }

    #[test]
    fn the_device_keys_are_trusted_beside_the_built_in_ones() {
        let base = tempfile::tempdir().unwrap();
        let (_, key) = new_secret("device").unwrap();
        std::fs::create_dir_all(base.path().join(KEYS_DIR)).unwrap();
        std::fs::write(
            base.path().join(KEYS_DIR).join("oem.pub"),
            format!("# OEM\n{}\n", key.line()),
        )
        .unwrap();
        std::fs::write(base.path().join(KEYS_DIR).join("broken.pub"), "nonsense").unwrap();
        let trust = Trust::load(base.path(), &UpdateConfig::default());
        assert!(trust.key_ids().contains(&key.id));
        assert!(!trust.unsigned);
        assert_eq!(trust.keys.len(), parse_keys(BUILT_IN).unwrap().len() + 1);
    }

    #[test]
    fn a_release_folder_gets_signed_checksums() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("procerion-v1.exe"), b"studio").unwrap();
        std::fs::write(dir.path().join("procerion-runtime-v1.exe"), b"runtime").unwrap();
        let (secret, key) = new_secret("release").unwrap();
        assert_eq!(sign_sums(dir.path(), &secret).unwrap().0, 2);
        assert!(std::fs::read_to_string(dir.path().join(SUMS_FILE))
            .unwrap()
            .contains("  procerion-v1.exe\n"));
        assert_eq!(
            verify_sums(dir.path(), std::slice::from_ref(&key)).unwrap(),
            (key.id.clone(), 2)
        );
        std::fs::write(dir.path().join("procerion-v1.exe"), b"changed").unwrap();
        assert!(verify_sums(dir.path(), std::slice::from_ref(&key))
            .unwrap_err()
            .contains("procerion-v1.exe"));
        let (_, other) = new_secret("other").unwrap();
        assert!(verify_sums(dir.path(), &[other])
            .unwrap_err()
            .contains("unknown key"));
    }
}
