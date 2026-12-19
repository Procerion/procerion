use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub adapter: String,
    pub endpoint: String,
    pub username: String,
    /// A CA certificate file that is not embedded yet. Older projects and profiles kept only
    /// this path; it is replaced by `ca_pem` as soon as the file can be read.
    #[serde(default)]
    pub ca_path: String,
    /// The trusted CA certificate itself, so a project carries it to another computer.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ca_pem: String,
    pub loopback_http: bool,
    pub remember_password: bool,
}

/// Largest accepted CA certificate file.
pub const MAX_CA_PEM_BYTES: u64 = 65536;

/// The base64 bodies of the PEM blocks in `text`, or an error when a block is not a
/// certificate. Private keys are refused so they never end up in a shared project.
fn certificates(text: &str) -> Result<Vec<Vec<u8>>, String> {
    let mut found = Vec::new();
    let mut lines = text.lines().map(str::trim);
    while let Some(line) = lines.next() {
        let Some(label) = line
            .strip_prefix("-----BEGIN ")
            .and_then(|rest| rest.strip_suffix("-----"))
        else {
            continue;
        };
        if label != "CERTIFICATE" {
            return Err(if label.contains("PRIVATE KEY") {
                "The file contains a private key. Choose the CA certificate only.".into()
            } else {
                format!("The file contains a «{label}» block, not a certificate.")
            });
        }
        let end = format!("-----END {label}-----");
        let mut body = String::new();
        loop {
            match lines.next() {
                Some(line) if line == end => break,
                Some(line) => body.push_str(line),
                None => return Err("A certificate in the file is not complete.".into()),
            }
        }
        found.push(
            crate::visu_image::decode_base64(&body)
                .filter(|der| !der.is_empty())
                .ok_or("A certificate in the file is not valid base64.")?,
        );
    }
    if found.is_empty() {
        return Err("The file is not a PEM certificate.".into());
    }
    Ok(found)
}

/// Checks that `text` holds one or more PEM certificates and nothing secret.
pub fn validate_ca_pem(text: &str) -> Result<(), String> {
    if text.len() as u64 > MAX_CA_PEM_BYTES {
        return Err("The CA certificate exceeds 64 KiB.".into());
    }
    certificates(text).map(|_| ())
}

/// The SHA-256 fingerprint of the first certificate, as colon-separated hex.
pub fn ca_fingerprint(text: &str) -> Option<String> {
    use sha2::{Digest, Sha256};
    let der = certificates(text).ok()?.into_iter().next()?;
    let digest = Sha256::digest(der);
    Some(
        digest
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<Vec<_>>()
            .join(":"),
    )
}

/// Reads and checks a CA certificate file.
pub fn read_ca_file(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_CA_PEM_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let text = String::from_utf8(bytes)
        .map_err(|_| format!("{} is not a PEM text file.", path.display()))?;
    validate_ca_pem(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(text)
}
#[derive(Default, Serialize, Deserialize)]
struct Store {
    profiles: Vec<Profile>,
}
fn file() -> std::path::PathBuf {
    crate::state::path("connections.toml")
}
pub fn load() -> Result<Vec<Profile>, String> {
    match std::fs::read_to_string(file()) {
        Ok(text) => parse(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn load_from(path: &Path) -> Result<Vec<Profile>, String> {
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    parse(&text)
}

fn parse(text: &str) -> Result<Vec<Profile>, String> {
    toml::from_str::<Store>(text)
        .map(|store| store.profiles)
        .map_err(|error| error.to_string())
}
impl Profile {
    /// Replaces a CA file path with the certificate itself. A relative path is read from
    /// `base`. Returns whether anything changed; on error the path is kept, so nothing is lost.
    pub fn embed_ca(&mut self, base: Option<&Path>) -> Result<bool, String> {
        let path = self.ca_path.trim();
        if path.is_empty() {
            return Ok(false);
        }
        if !self.ca_pem.is_empty() {
            self.ca_path.clear();
            return Ok(true);
        }
        let path = Path::new(path);
        let path = match base {
            Some(base) if path.is_relative() => base.join(path),
            _ => path.to_owned(),
        };
        self.ca_pem = read_ca_file(&path)?;
        self.ca_path.clear();
        Ok(true)
    }
    /// The certificate to trust, if any. An unembedded path is read now.
    pub fn ca(&self) -> Result<Option<String>, String> {
        if !self.ca_pem.is_empty() {
            validate_ca_pem(&self.ca_pem)?;
            return Ok(Some(self.ca_pem.clone()));
        }
        let path = self.ca_path.trim();
        if path.is_empty() {
            return Ok(None);
        }
        read_ca_file(Path::new(path)).map(Some)
    }
    #[cfg(feature = "gui")]
    fn credential(&self) -> Result<keyring::Entry, String> {
        // Bind credentials to the specific profile, endpoint and account.
        keyring::Entry::new(
            "Procerion",
            &format!(
                "{}|{}|{}|{}",
                self.adapter, self.name, self.endpoint, self.username
            ),
        )
        .map_err(|e| e.to_string())
    }
    /// The remembered password from the system keyring (desktop builds only).
    #[cfg(feature = "gui")]
    pub fn password(&self) -> Result<String, String> {
        self.credential()?.get_password().map_err(|e| e.to_string())
    }
    /// A headless build (such as the HMI gateway on a PLC) has no keyring.
    #[cfg(not(feature = "gui"))]
    pub fn password(&self) -> Result<String, String> {
        Err("This build has no system keyring.".into())
    }
    pub fn save(&self, password: &str) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err(procerion_i18n::tr("Gi PLS-profilen et navn.").into());
        }
        let mut profiles = load()?;
        // Fail before changing the secret if existing settings cannot be parsed.
        #[cfg(feature = "gui")]
        if self.remember_password {
            self.credential()?
                .set_password(password)
                .map_err(|e| format!("{} {e}", procerion_i18n::tr("Passordlager:")))?;
        } else {
            match self.credential()?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => (),
                Err(e) => return Err(format!("{} {e}", procerion_i18n::tr("Kunne ikke fjerne lagret passord:"))),
            }
        }
        #[cfg(not(feature = "gui"))]
        if self.remember_password && !password.is_empty() {
            return Err("This build has no system keyring.".into());
        }
        profiles.retain(|p| !(p.adapter == self.adapter && p.name == self.name));
        profiles.push(self.clone());
        crate::state::create().map_err(|e| e.to_string())?;
        let text = toml::to_string(&Store { profiles }).map_err(|e| e.to_string())?;
        std::fs::write(file(), text).map_err(|e| e.to_string())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_contain_no_secret_field() {
        let text = toml::to_string(&Profile {
            name: "PLC1".into(),
            remember_password: true,
            ..Profile::default()
        })
        .unwrap();
        assert!(!text.lines().any(|line| line.starts_with("password =")));
        assert!(toml::from_str::<Profile>(&text).unwrap().remember_password);
    }

    const PEM: &str =
        "subject=CN=Test\n-----BEGIN CERTIFICATE-----\nZm9v\nYmFy\n-----END CERTIFICATE-----\n";

    #[test]
    fn certificates_are_accepted_and_keys_refused() {
        validate_ca_pem(PEM).unwrap();
        assert_eq!(
            ca_fingerprint(PEM).unwrap(),
            "C3:AB:8F:F1:37:20:E8:AD:90:47:DD:39:46:6B:3C:89:74:E5:92:C2:FA:38:3D:4A:39:60:71:4C:AE:F0:C4:F2"
        );
        let key = format!("{PEM}-----BEGIN PRIVATE KEY-----\nZm9v\n-----END PRIVATE KEY-----\n");
        assert!(validate_ca_pem(&key).unwrap_err().contains("private key"));
        assert!(validate_ca_pem("hello").is_err());
        assert!(validate_ca_pem("-----BEGIN CERTIFICATE-----\nZm9v\n").is_err());
        assert!(
            validate_ca_pem("-----BEGIN CERTIFICATE-----\n***\n-----END CERTIFICATE-----").is_err()
        );
    }

    #[test]
    fn a_relative_ca_path_is_embedded_from_the_project_folder_and_old_profiles_still_parse() {
        let folder = std::env::temp_dir().join(format!("procerion-ca-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("plc.pem"), PEM).unwrap();
        let mut profile: Profile = toml::from_str(
            "name = \"PLC\"\nadapter = \"a\"\nendpoint = \"https://plc\"\nusername = \"u\"\n\
             ca_path = \"plc.pem\"\nloopback_http = false\nremember_password = false\n",
        )
        .unwrap();
        assert!(profile.embed_ca(Some(&folder)).unwrap());
        assert_eq!(profile.ca_pem, PEM);
        assert!(profile.ca_path.is_empty());
        assert_eq!(profile.ca().unwrap().as_deref(), Some(PEM));
        let text = toml::to_string(&profile).unwrap();
        assert!(text.contains("ca_pem"));
        assert_eq!(toml::from_str::<Profile>(&text).unwrap().ca_pem, PEM);

        let mut missing = Profile {
            ca_path: "gone.pem".into(),
            ..Profile::default()
        };
        assert!(missing.embed_ca(Some(&folder)).is_err());
        assert_eq!(missing.ca_path, "gone.pem");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
