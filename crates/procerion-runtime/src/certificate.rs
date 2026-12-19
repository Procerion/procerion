//! TLS certificates for the control port and the runtime's certificate store (runtime v0.71.0,
//! plugin API v1.39 `runtime.certificates.*`).
//!
//! The control port's certificate and key are the files `control.tls` names. Beside the
//! certificate lie `ca.pem`, the CA that signed it, and `ca.key`, that CA's key (only the
//! owner may read it). With the CA key the runtime renews its certificate alone and the CA
//! Studio trusts stays the same; an older set without `ca.key` gets a new CA on its first
//! renewal, and Studio is told to trust the new one. A certificate from another CA (a
//! customer's) goes through a signing request whose key never leaves the device.
//!
//! The lists of certificates the runtime trusts, has refused or takes as issuers lie under
//! `<base>/pki` as the OPC UA server keeps them (`trusted`, `rejected`, `issuers`, one DER
//! file per certificate named `<CN> [<SHA-1>].der`, runtime v0.73.0; v0.71.0 and v0.72.0 kept
//! them in `certs` folders named by SHA-256 and are moved on start), so a client the OPC UA
//! server refused shows in Studio and is trusted from there.
//! Keys and their contents never go in messages or the log.
use plc_runtime_client::certificate::{
    self as client, CertificateList, CertificateTarget, ControlCertificate, InstallRequest,
    PendingRequest, PresentedCertificate, RenewRequest, Renewed, SigningRequest, StoredCertificate,
    EXPIRY_WARNING_DAYS, MAX_DAYS, MAX_LISTED,
};
use rcgen::{
    date_time_ymd, BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa,
    KeyPair, KeyUsagePurpose,
};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

/// Years a CA the runtime makes is valid.
const AUTHORITY_YEARS: i64 = 20;
/// The CA's certificate and key, beside the server certificate.
pub const AUTHORITY: &str = "ca.pem";
pub const AUTHORITY_KEY: &str = "ca.key";
/// The store's folder under the runtime's base.
pub const PKI: &str = "pki";
/// The lists, under [`PKI`].
const TRUSTED: &str = "trusted";
const REJECTED: &str = "rejected";
const ISSUERS: &str = "issuers";
/// Where runtime v0.71.0 and v0.72.0 kept each list, under the list's folder.
const OLD_LIST: &str = "certs";
/// The pending signing request: its key under `private`, the rest beside it.
const REQUEST_KEY: &str = "private/request.key";
const REQUEST: &str = "request.json";
/// The top of the control port's chain, under [`PKI`].
const ANCHOR: &str = "control-ca.pem";
/// The largest certificate file the store reads.
const MAX_FILE: u64 = 64 * 1024;

fn failed(e: rcgen::Error) -> String {
    e.to_string()
}

fn now_s() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// rcgen's dates from days since 1970.
macro_rules! date {
    ($days:expr) => {{
        let (year, month, day) = client::civil_from_days($days);
        date_time_ymd(year as i32, month as u8, day as u8)
    }};
}

/// The parameters of the runtime's own CA. The same name and key give a CA that signs as the
/// stored one did, so a renewal does not need to read the stored certificate back.
fn authority_params(common_name: &str, from: i64, to: i64) -> Result<CertificateParams, String> {
    let mut ca = CertificateParams::new(Vec::<String>::new()).map_err(failed)?;
    ca.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    ca.distinguished_name
        .push(DnType::CommonName, common_name.to_owned());
    ca.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    ca.not_before = date!(from);
    ca.not_after = date!(to);
    Ok(ca)
}

/// The parameters of a server certificate for `hosts`: addresses become IP subject names,
/// everything else DNS names.
fn server_params(hosts: &[String], from: i64, to: i64) -> Result<CertificateParams, String> {
    let mut server = CertificateParams::new(hosts.to_vec()).map_err(failed)?;
    server
        .distinguished_name
        .push(DnType::CommonName, hosts[0].clone());
    server.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    server.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    server.not_before = date!(from);
    server.not_after = date!(to);
    Ok(server)
}

/// Writes `ca.pem`, `ca.key`, `server.pem` and `server.key` to `dir` for the names and
/// addresses in `hosts` (what Studio connects to, for example `192.168.1.17` or
/// `pfc200.local`). Run on the device, so the keys never leave it; only `ca.pem` goes to
/// Studio. Refuses to overwrite existing files; renew from Studio afterwards.
pub fn issue(dir: &Path, hosts: &[String]) -> Result<(), String> {
    if hosts.is_empty() {
        return Err("name at least one --host the runtime is reached at".into());
    }
    client::check_hosts(hosts)?;
    let files = [AUTHORITY, AUTHORITY_KEY, "server.pem", "server.key"].map(|name| dir.join(name));
    if let Some(existing) = files.iter().find(|path| path.exists()) {
        return Err(format!(
            "{} exists; remove the old set first",
            existing.display()
        ));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let today = (now_s() / 86_400) as i64;
    let (ca_key, ca_pem) = new_authority(hosts, today)?;
    let ca = authority_params(
        &authority_name(hosts),
        today - 1,
        today + AUTHORITY_YEARS * 365,
    )?
    .self_signed(&ca_key)
    .map_err(failed)?;
    let key = KeyPair::generate().map_err(failed)?;
    let server = server_params(hosts, today - 1, today + i64::from(MAX_DAYS))?
        .signed_by(&key, &ca, &ca_key)
        .map_err(failed)?;
    crate::hmi::write_private(&files[1], &ca_key.serialize_pem())?;
    crate::hmi::write_private(&files[3], &key.serialize_pem())?;
    write_public(&files[2], &server.pem())?;
    write_public(&files[0], &ca_pem)
}

fn authority_name(hosts: &[String]) -> String {
    format!("Procerion runtime CA {}", hosts[0])
}

/// A new CA for `hosts`: its key and its certificate (PEM).
fn new_authority(hosts: &[String], today: i64) -> Result<(KeyPair, String), String> {
    let key = KeyPair::generate().map_err(failed)?;
    let ca = authority_params(
        &authority_name(hosts),
        today - 1,
        today + AUTHORITY_YEARS * 365,
    )?
    .self_signed(&key)
    .map_err(failed)?;
    Ok((key, ca.pem()))
}

/// Writes a file others may read, through a temporary file.
fn write_public(path: &Path, text: &str) -> Result<(), String> {
    let temporary = path.with_extension("new");
    let failed = |e: std::io::Error| format!("{}: {e}", path.display());
    std::fs::write(&temporary, text).map_err(failed)?;
    std::fs::rename(&temporary, path).map_err(failed)
}

/// PEM of a DER certificate.
pub fn pem(der: &[u8]) -> String {
    use base64::Engine;
    let text = base64::engine::general_purpose::STANDARD.encode(der);
    let mut pem = String::from("-----BEGIN CERTIFICATE-----\n");
    for line in text.as_bytes().chunks(64) {
        pem.push_str(std::str::from_utf8(line).unwrap_or_default());
        pem.push('\n');
    }
    pem.push_str("-----END CERTIFICATE-----\n");
    pem
}

/// SHA-256 of DER bytes, `AB:CD:…`.
pub fn fingerprint(der: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let hex: Vec<String> = Sha256::digest(der)
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect();
    hex.join(":")
}

/// A certificate as the API shows it.
pub fn presented(der: &[u8]) -> Result<PresentedCertificate, String> {
    let mut certificate = client::describe(der)?;
    certificate.pem = pem(der);
    certificate.sha256 = fingerprint(der);
    Ok(certificate)
}

fn days_left(certificate: &PresentedCertificate) -> i64 {
    client::days_until(&certificate.not_after, now_s()).unwrap_or(0)
}

/// The fingerprint as hexadecimal without separators, in capitals, for comparing.
/// The file name of a certificate in a list, as the OPC UA server looks it up:
/// `CN=<common name> [<SHA-1, lower-case hex>].der`, the name escaped as RFC 4514 says, or
/// `<SHA-1>.der` without a common name (or with one no file here can be named by).
fn list_name(der: &[u8]) -> String {
    use sha1::Digest;
    let thumbprint: String = sha1::Sha1::digest(der)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let name = client::common_name(der)
        .map(|name| {
            let mut escaped = String::from("CN=");
            let mut chars = name.char_indices().peekable();
            while let Some((i, c)) = chars.next() {
                match c {
                    '#' if i == 0 => escaped.push_str("\\#"),
                    ' ' if i == 0 || chars.peek().is_none() => escaped.push_str("\\ "),
                    '"' | '+' | ',' | ';' | '<' | '>' | '\\' => {
                        escaped.push('\\');
                        escaped.push(c);
                    }
                    '\x00'..='\x1f' | '\x7f' => escaped.push_str(&format!("\\{:02x}", c as u8)),
                    _ => escaped.push(c),
                }
            }
            escaped.trim().replace('/', "")
        })
        .unwrap_or_default();
    // Windows names no file with these; Linux only refuses '/', which is taken out above.
    let refused = |c: char| cfg!(windows) && "\\:*?\"<>|".contains(c);
    if !name.is_empty() && name.len() <= 200 && !name.chars().any(refused) {
        format!("{name} [{thumbprint}].der")
    } else {
        format!("{thumbprint}.der")
    }
}

fn plain(sha256: &str) -> String {
    sha256
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect::<String>()
        .to_ascii_uppercase()
}

/// The certificates of a PEM file, in order.
fn read_pem_file(path: &Path) -> Result<Vec<CertificateDer<'static>>, String> {
    CertificateDer::pem_file_iter(path)
        .and_then(|certs| certs.collect::<Result<Vec<_>, _>>())
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The certificates of PEM text.
fn read_pem(text: &str) -> Result<Vec<CertificateDer<'static>>, String> {
    if text.len() > 64 * 1024 {
        return Err("The certificate text is too long".into());
    }
    let found = CertificateDer::pem_slice_iter(text.as_bytes())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Not readable as PEM certificates: {e}"))?;
    if found.is_empty() {
        return Err("No certificate in the text".into());
    }
    if found.len() > client::MAX_CERTIFICATES {
        return Err(format!("At most {} certificates", client::MAX_CERTIFICATES));
    }
    Ok(found)
}

/// The chain the control port presents: the certificate file's certificates, and `ca.pem`
/// beside it when the file holds the certificate alone and that CA issued it.
fn control_chain(certificate: &Path) -> Result<Vec<CertificateDer<'static>>, String> {
    let mut chain = read_pem_file(certificate)?;
    if chain.is_empty() {
        return Err(format!("{}: no certificate", certificate.display()));
    }
    let ca_path = certificate.with_file_name(AUTHORITY);
    if chain.len() == 1 && ca_path.is_file() {
        if let Some(ca) = read_pem_file(&ca_path)?.into_iter().next() {
            let issued_by = |leaf: &[u8], ca: &[u8]| matches!((client::describe(leaf), client::describe(ca)), (Ok(l), Ok(c)) if l.issuer == c.subject);
            if issued_by(&chain[0], &ca) {
                chain.push(ca);
            }
        }
    }
    Ok(chain)
}

/// The control port's TLS setup from its certificate and key files.
pub fn server_config(certificate: &Path, key: &Path) -> Result<Arc<rustls::ServerConfig>, String> {
    let chain = control_chain(certificate)?;
    // The key's contents are never included in messages.
    let key = PrivateKeyDer::from_pem_file(key)
        .map_err(|_| format!("{}: not a readable PEM private key", key.display()))?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .map_err(|e| format!("TLS certificate and key: {e}"))?;
    Ok(Arc::new(config))
}

/// The store outgoing connections take their extra CAs from (set once by the runtime).
static OUTGOING: std::sync::OnceLock<Arc<Store>> = std::sync::OnceLock::new();

/// Lets outgoing connections trust the store's CAs ([`Store::authorities`]).
pub fn use_for_outgoing(store: Arc<Store>) {
    let _ = OUTGOING.set(store);
}

/// The store's CAs for an outgoing connection; none when the runtime set no store.
pub fn outgoing_authorities() -> Vec<CertificateDer<'static>> {
    OUTGOING
        .get()
        .map(|store| store.authorities())
        .unwrap_or_default()
}

/// The store. One per runtime; the control port takes its TLS setup from here, so a renewal
/// reaches new connections at once.
pub struct Store {
    pki: PathBuf,
    /// The control port's certificate and key files, when it runs with TLS.
    files: Option<(PathBuf, PathBuf)>,
    current: RwLock<Option<Arc<rustls::ServerConfig>>>,
    /// One change at a time.
    changing: Mutex<()>,
}

impl Store {
    /// Opens the store under `base`; `files` are the control port's TLS files (relative to
    /// `base`). Fails when they cannot be read.
    pub fn open(base: &Path, files: Option<(&Path, &Path)>) -> Result<Self, String> {
        let files = files.map(|(certificate, key)| (base.join(certificate), base.join(key)));
        let current = match &files {
            Some((certificate, key)) => {
                if let Ok(chain) = control_chain(certificate) {
                    if let Some(ca) = chain.get(1) {
                        eprintln!("control: TLS CA SHA-256 {}", fingerprint(ca));
                    }
                }
                Some(server_config(certificate, key)?)
            }
            None => None,
        };
        let store = Self {
            pki: base.join(PKI),
            files,
            current: RwLock::new(current),
            changing: Mutex::new(()),
        };
        store.move_old_lists();
        store.write_anchor();
        Ok(store)
    }

    /// The control port's certificate and key files, when it runs with TLS: the HMI gateway
    /// and the status page serve with the same (runtime v0.72.0).
    pub fn tls_files(&self) -> Option<(&Path, &Path)> {
        self.files.as_ref().map(|(c, k)| (c.as_path(), k.as_path()))
    }

    /// The file with the CA at the top of the chain the control port presents, for the HMI
    /// gateway to check the control port with: `ca.pem` may be the runtime's own CA while the
    /// certificate comes from a customer's. Written at start and after every change.
    pub fn anchor_file(&self) -> PathBuf {
        self.pki.join(ANCHOR)
    }

    /// Moves the lists of runtime v0.71.0 and v0.72.0 (`<list>/certs/<sha256>.der`) to where
    /// the OPC UA server looks, named as it names them.
    fn move_old_lists(&self) {
        for folder in [TRUSTED, REJECTED, ISSUERS] {
            let old = self.pki.join(folder).join(OLD_LIST);
            let Ok(entries) = std::fs::read_dir(&old) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let der = match std::fs::read(&path) {
                    Ok(der)
                        if path
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("der")) =>
                    {
                        der
                    }
                    _ => continue,
                };
                let target = self.pki.join(folder).join(list_name(&der));
                if std::fs::rename(&path, &target).is_err() {
                    eprintln!(
                        "certificates: could not move {} to {}",
                        path.display(),
                        target.display()
                    );
                }
            }
            let _ = std::fs::remove_dir(&old);
        }
    }

    fn write_anchor(&self) {
        let Some((certificate, _)) = &self.files else {
            return;
        };
        let Some(top) = control_chain(certificate)
            .ok()
            .and_then(|chain| chain.last().cloned())
        else {
            return;
        };
        let written = std::fs::create_dir_all(&self.pki)
            .map_err(|e| e.to_string())
            .and_then(|()| write_public(&self.anchor_file(), &pem(&top)));
        if let Err(error) = written {
            eprintln!("certificates: {}: {error}", self.anchor_file().display());
        }
    }

    /// The CA certificates the store trusts or takes as issuers: outgoing connections (data
    /// sources, MQTT) trust them besides the public roots (runtime v0.72.0).
    pub fn authorities(&self) -> Vec<CertificateDer<'static>> {
        [TRUSTED, ISSUERS]
            .into_iter()
            .flat_map(|folder| self.list_files(folder))
            .filter(|(_, der)| client::describe(der).is_ok_and(|c| c.ca))
            .map(|(_, der)| CertificateDer::from(der))
            .collect()
    }

    /// The control port's TLS setup now.
    pub fn server_config(&self) -> Option<Arc<rustls::ServerConfig>> {
        self.current.read().map(|c| c.clone()).unwrap_or(None)
    }

    fn files(&self) -> Result<&(PathBuf, PathBuf), String> {
        self.files.as_ref().ok_or_else(|| {
            "The control port runs without TLS; there is no certificate to change".to_owned()
        })
    }

    /// The CA's files beside the control certificate.
    fn authority_files(&self) -> Result<(PathBuf, PathBuf), String> {
        let (certificate, _) = self.files()?;
        Ok((
            certificate.with_file_name(AUTHORITY),
            certificate.with_file_name(AUTHORITY_KEY),
        ))
    }

    /// The runtime's own CA, when its key is kept and belongs to `ca.pem`: the key and the
    /// CA's certificate.
    fn authority(&self) -> Option<(KeyPair, PresentedCertificate, Vec<u8>)> {
        let (ca_path, key_path) = self.authority_files().ok()?;
        let key = KeyPair::from_pem(&std::fs::read_to_string(key_path).ok()?).ok()?;
        let ca = read_pem_file(&ca_path).ok()?.into_iter().next()?;
        if client::public_key(&ca)? != key.public_key_der() {
            return None;
        }
        let shown = presented(&ca).ok()?;
        Some((key, shown, ca.to_vec()))
    }

    fn control(&self) -> Result<ControlCertificate, String> {
        let (certificate, _) = self.files()?;
        let chain = control_chain(certificate)?;
        let shown = chain
            .iter()
            .map(|der| presented(der))
            .collect::<Result<Vec<_>, _>>()?;
        let own_authority = chain.len() == 2
            && self
                .authority()
                .is_some_and(|(_, ca, _)| ca.sha256 == shown[1].sha256);
        Ok(ControlCertificate {
            hosts: client::hosts(&chain[0]),
            days_left: days_left(&shown[0]),
            chain: shown,
            own_authority,
        })
    }

    /// Everything the store holds.
    pub fn list(&self) -> CertificateList {
        CertificateList {
            control: self.files.as_ref().and_then(|_| self.control().ok()),
            request: self.pending(),
            trusted: self.listed(TRUSTED),
            rejected: self.listed(REJECTED),
            issuers: self.listed(ISSUERS),
        }
    }

    fn pending(&self) -> Option<PendingRequest> {
        let text = std::fs::read_to_string(self.pki.join(REQUEST)).ok()?;
        let request: PendingRequest = serde_json::from_str(&text).ok()?;
        self.pki.join(REQUEST_KEY).is_file().then_some(request)
    }

    /// The certificates in one list folder, by subject.
    fn listed(&self, folder: &str) -> Vec<StoredCertificate> {
        let mut found: Vec<StoredCertificate> = self
            .list_files(folder)
            .into_iter()
            .filter_map(|(_, der)| presented(&der).ok())
            .map(|certificate| StoredCertificate {
                days_left: days_left(&certificate),
                certificate,
            })
            .collect();
        found.sort_by(|a, b| a.certificate.subject.cmp(&b.certificate.subject));
        found
    }

    /// The files of a list folder with their DER bytes (`.der` as it is, `.pem` decoded).
    fn list_files(&self, folder: &str) -> Vec<(PathBuf, Vec<u8>)> {
        let Ok(entries) = std::fs::read_dir(self.pki.join(folder)) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for entry in entries.flatten().take(4 * MAX_LISTED) {
            let path = entry.path();
            if entry
                .metadata()
                .map(|m| !m.is_file() || m.len() > MAX_FILE)
                .unwrap_or(true)
            {
                continue;
            }
            let extension = path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase);
            let der = match extension.as_deref() {
                Some("der") | Some("cer") | Some("crt") => std::fs::read(&path).ok(),
                Some("pem") => read_pem_file(&path)
                    .ok()
                    .and_then(|c| c.into_iter().next())
                    .map(|c| c.to_vec()),
                _ => None,
            };
            if let Some(der) = der {
                found.push((path, der));
            }
            if found.len() >= MAX_LISTED {
                break;
            }
        }
        found
    }

    fn find(&self, folder: &str, sha256: &str) -> Option<(PathBuf, Vec<u8>)> {
        let wanted = plain(sha256);
        self.list_files(folder)
            .into_iter()
            .find(|(_, der)| plain(&fingerprint(der)) == wanted)
    }

    /// Writes a certificate into a list folder, named by its fingerprint.
    fn put(&self, folder: &str, der: &[u8]) -> Result<(), String> {
        let dir = self.pki.join(folder);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        if self.list_files(folder).len() >= MAX_LISTED {
            return Err(format!("The list holds {MAX_LISTED} certificates already"));
        }
        let path = dir.join(list_name(der));
        std::fs::write(&path, der).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Takes the new files into use: the TLS setup is read from them, and the old files come
    /// back when it cannot be.
    fn take_into_use(&self, written: Vec<(PathBuf, String, bool)>) -> Result<(), String> {
        let (certificate, key) = self.files()?.clone();
        let mut previous = Vec::new();
        for (path, _, _) in &written {
            previous.push((path.clone(), std::fs::read_to_string(path).ok()));
        }
        let mut result = Ok(());
        for (path, text, private) in &written {
            result = if *private {
                crate::hmi::write_private(path, text)
            } else {
                write_public(path, text)
            };
            if result.is_err() {
                break;
            }
        }
        let config = result.and_then(|()| server_config(&certificate, &key));
        match config {
            Ok(config) => {
                if let Ok(mut current) = self.current.write() {
                    *current = Some(config);
                }
                self.write_anchor();
                Ok(())
            }
            Err(error) => {
                for (path, text) in previous {
                    let restored = match text {
                        Some(text) if path == key || path.ends_with(AUTHORITY_KEY) => {
                            crate::hmi::write_private(&path, &text)
                        }
                        Some(text) => write_public(&path, &text),
                        None => std::fs::remove_file(&path).map_err(|e| e.to_string()),
                    };
                    if let Err(e) = restored {
                        eprintln!("certificates: could not put {} back: {e}", path.display());
                    }
                }
                Err(error)
            }
        }
    }

    /// The CA the port presents now, by fingerprint.
    fn presented_authority(&self) -> Option<String> {
        let (certificate, _) = self.files.as_ref()?;
        let chain = control_chain(certificate).ok()?;
        chain.last().map(|der| fingerprint(der))
    }

    /// A new certificate and key for the control port from the runtime's own CA, which is
    /// made first when its key is not kept.
    pub fn renew(&self, request: &RenewRequest, by: &str) -> Result<Renewed, String> {
        request.check()?;
        let days = request.days.unwrap_or(MAX_DAYS);
        let _changing = self
            .changing
            .lock()
            .map_err(|_| "The store is broken".to_owned())?;
        let (_, key_path) = self.files()?.clone();
        let (ca_path, ca_key_path) = self.authority_files()?;
        let before = self.presented_authority();
        let today = (now_s() / 86_400) as i64;
        let mut written = Vec::new();
        let (ca_key, ca_shown) = match self.authority() {
            Some((key, shown, _)) if days_left(&shown) > 1 => (key, shown),
            _ => {
                let (key, ca_pem) = new_authority(&request.hosts, today)?;
                let der = read_pem(&ca_pem)?.remove(0);
                written.push((ca_key_path, key.serialize_pem(), true));
                written.push((ca_path, ca_pem, false));
                (key, presented(&der)?)
            }
        };
        let ca_end = today + days_left(&ca_shown);
        let ca = authority_params(&ca_shown.subject, today - 1, ca_end)?
            .self_signed(&ca_key)
            .map_err(failed)?;
        let key = KeyPair::generate().map_err(failed)?;
        let end = (today + i64::from(days)).min(ca_end);
        let server = server_params(&request.hosts, today - 1, end)?
            .signed_by(&key, &ca, &ca_key)
            .map_err(failed)?;
        let (certificate, _) = self.files()?.clone();
        written.push((key_path, key.serialize_pem(), true));
        written.push((certificate, server.pem(), false));
        self.take_into_use(written)?;
        let control = self.control()?;
        let new_authority = before.as_deref() != Some(ca_shown.sha256.as_str());
        eprintln!(
            "certificates: control port certificate for {} renewed by {by:?}, valid until {}{}",
            request.hosts.join(", "),
            control.chain[0].not_after,
            if new_authority {
                format!("; new CA SHA-256 {}", ca_shown.sha256)
            } else {
                String::new()
            }
        );
        Ok(Renewed {
            authority: ca_shown.pem,
            new_authority,
            control,
        })
    }

    /// A signing request for `hosts` with a new key kept on the device. Replaces an earlier
    /// pending one.
    pub fn request(&self, request: &SigningRequest, by: &str) -> Result<PendingRequest, String> {
        client::check_hosts(&request.hosts)?;
        self.files()?;
        let _changing = self
            .changing
            .lock()
            .map_err(|_| "The store is broken".to_owned())?;
        let key = KeyPair::generate().map_err(failed)?;
        let csr = server_params(&request.hosts, 0, 1)?
            .serialize_request(&key)
            .map_err(failed)?
            .pem()
            .map_err(failed)?;
        let pending = PendingRequest {
            hosts: request.hosts.clone(),
            csr,
            created_ms: now_s() * 1000,
        };
        let private = self.pki.join("private");
        std::fs::create_dir_all(&private).map_err(|e| format!("{}: {e}", private.display()))?;
        crate::hmi::write_private(&self.pki.join(REQUEST_KEY), &key.serialize_pem())?;
        let text = serde_json::to_string_pretty(&pending).map_err(|e| e.to_string())?;
        write_public(&self.pki.join(REQUEST), &text)?;
        eprintln!(
            "certificates: signing request for {} made by {by:?}",
            request.hosts.join(", ")
        );
        Ok(pending)
    }

    /// Installs the certificate another CA issued for the pending request, with the CAs above
    /// it, as the control port's.
    pub fn install(&self, request: &InstallRequest, by: &str) -> Result<Renewed, String> {
        let chain = read_pem(&request.pem)?;
        let _changing = self
            .changing
            .lock()
            .map_err(|_| "The store is broken".to_owned())?;
        let key_text = std::fs::read_to_string(self.pki.join(REQUEST_KEY))
            .map_err(|_| "There is no pending signing request on the runtime".to_owned())?;
        let key = KeyPair::from_pem(&key_text)
            .map_err(|_| "The pending request's key cannot be read".to_owned())?;
        if client::public_key(&chain[0]).as_deref() != Some(key.public_key_der().as_slice()) {
            return Err("The certificate is not for the pending request's key".into());
        }
        let shown = chain
            .iter()
            .map(|der| presented(der))
            .collect::<Result<Vec<_>, _>>()?;
        if shown[0].ca {
            return Err("The first certificate is a CA; put the issued certificate first".into());
        }
        if days_left(&shown[0]) < 0 {
            return Err(format!("The certificate ended {}", shown[0].not_after));
        }
        let before = self.presented_authority();
        let (certificate, key_path) = self.files()?.clone();
        let text: String = chain.iter().map(|der| pem(der)).collect();
        self.take_into_use(vec![(key_path, key_text, true), (certificate, text, false)])?;
        let _ = std::fs::remove_file(self.pki.join(REQUEST_KEY));
        let _ = std::fs::remove_file(self.pki.join(REQUEST));
        let control = self.control()?;
        let top = control
            .chain
            .last()
            .cloned()
            .unwrap_or_else(|| shown[0].clone());
        eprintln!(
            "certificates: control port certificate from {:?} installed by {by:?}, valid until {}",
            shown[0].issuer, shown[0].not_after
        );
        Ok(Renewed {
            new_authority: before.as_deref() != Some(top.sha256.as_str()),
            authority: top.pem,
            control,
        })
    }

    /// Trusts a refused certificate (by fingerprint) or a new one (PEM), as an issuer when
    /// asked to.
    pub fn trust(&self, target: &CertificateTarget, by: &str) -> Result<(), String> {
        let _changing = self
            .changing
            .lock()
            .map_err(|_| "The store is broken".to_owned())?;
        let folder = if target.issuer { ISSUERS } else { TRUSTED };
        let (der, from) = match (&target.sha256, &target.pem) {
            (Some(sha256), None) => {
                let (path, der) = self
                    .find(REJECTED, sha256)
                    .ok_or_else(|| "No refused certificate has that fingerprint".to_owned())?;
                (der, Some(path))
            }
            (None, Some(text)) => {
                let chain = read_pem(text)?;
                if chain.len() != 1 {
                    return Err("Give one certificate".into());
                }
                (chain[0].to_vec(), None)
            }
            _ => {
                return Err(
                    "Give the fingerprint of a refused certificate or a certificate as PEM".into(),
                )
            }
        };
        let shown = presented(&der)?;
        if target.issuer && !shown.ca {
            return Err("Only a CA certificate can be an issuer".into());
        }
        if self.find(folder, &shown.sha256).is_none() {
            self.put(folder, &der)?;
        }
        if let Some(path) = from {
            let _ = std::fs::remove_file(path);
        }
        eprintln!(
            "certificates: {:?} ({}) trusted{} by {by:?}",
            shown.subject,
            shown.sha256,
            if target.issuer { " as an issuer" } else { "" }
        );
        Ok(())
    }

    /// Moves a trusted certificate (or issuer) to the refused ones.
    pub fn reject(&self, target: &CertificateTarget, by: &str) -> Result<(), String> {
        let sha256 = target
            .sha256
            .as_deref()
            .ok_or_else(|| "Give the certificate's fingerprint".to_owned())?;
        let _changing = self
            .changing
            .lock()
            .map_err(|_| "The store is broken".to_owned())?;
        let (path, der) = self
            .find(TRUSTED, sha256)
            .or_else(|| self.find(ISSUERS, sha256))
            .ok_or_else(|| "No trusted certificate has that fingerprint".to_owned())?;
        if self.find(REJECTED, sha256).is_none() {
            self.put(REJECTED, &der)?;
        }
        std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        eprintln!("certificates: {} refused by {by:?}", fingerprint(&der));
        Ok(())
    }

    /// Removes a certificate from every list.
    pub fn delete(&self, target: &CertificateTarget, by: &str) -> Result<(), String> {
        let sha256 = target
            .sha256
            .as_deref()
            .ok_or_else(|| "Give the certificate's fingerprint".to_owned())?;
        let _changing = self
            .changing
            .lock()
            .map_err(|_| "The store is broken".to_owned())?;
        let mut removed = false;
        for folder in [TRUSTED, REJECTED, ISSUERS] {
            while let Some((path, _)) = self.find(folder, sha256) {
                std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                removed = true;
            }
        }
        if !removed {
            return Err("No certificate in the lists has that fingerprint".into());
        }
        eprintln!("certificates: {} removed by {by:?}", plain(sha256));
        Ok(())
    }

    /// A warning when the control port's certificate or its CA ends within
    /// [`EXPIRY_WARNING_DAYS`].
    pub fn expiry_warning(&self) -> Option<String> {
        let control = self.control().ok()?;
        control.chain.iter().find_map(|certificate| {
            let left = days_left(certificate);
            (left <= EXPIRY_WARNING_DAYS).then(|| {
                if left < 0 {
                    format!(
                        "the certificate {:?} ended {}",
                        certificate.subject, certificate.not_after
                    )
                } else {
                    format!(
                        "the certificate {:?} ends {} ({left} days)",
                        certificate.subject, certificate.not_after
                    )
                }
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(dir: &Path) -> Store {
        Store::open(
            dir,
            Some((Path::new("tls/server.pem"), Path::new("tls/server.key"))),
        )
        .unwrap()
    }

    /// What the customer's CA would issue for the pending request (rcgen reads no CSR
    /// without x509-parser, so the test takes the key the request was made with).
    fn signed_for_request(
        base: &Path,
        ca: &rcgen::Certificate,
        ca_key: &KeyPair,
    ) -> rcgen::Certificate {
        let key =
            KeyPair::from_pem(&std::fs::read_to_string(base.join(PKI).join(REQUEST_KEY)).unwrap())
                .unwrap();
        server_params(&["plc.plant.example".into()], 20_000, 30_000)
            .unwrap()
            .signed_by(&key, ca, ca_key)
            .unwrap()
    }

    #[test]
    fn a_renewal_keeps_the_ca_and_reaches_the_tls_setup() {
        let dir = tempfile::tempdir().unwrap();
        issue(&dir.path().join("tls"), &["192.168.10.90".into()]).unwrap();
        assert!(issue(&dir.path().join("tls"), &["192.168.10.90".into()]).is_err());
        let store = store(dir.path());
        let list = store.list();
        let control = list.control.unwrap();
        assert_eq!(control.hosts, ["192.168.10.90"]);
        assert!(control.own_authority);
        assert_eq!(control.chain.len(), 2);
        assert!(control.days_left > 3000);
        let before = store.server_config().unwrap();

        let renewed = store
            .renew(
                &RenewRequest {
                    hosts: vec!["192.168.10.91".into(), "plc.local".into()],
                    days: Some(400),
                },
                "lab",
            )
            .unwrap();
        assert!(!renewed.new_authority);
        assert!(renewed.control.hosts.contains(&"plc.local".to_owned()));
        assert!(renewed.control.hosts.contains(&"192.168.10.91".to_owned()));
        assert!((399..=401).contains(&renewed.control.days_left));
        assert_eq!(renewed.control.chain[1].sha256, control.chain[1].sha256);
        assert_ne!(renewed.control.chain[0].sha256, control.chain[0].sha256);
        assert!(!Arc::ptr_eq(&before, &store.server_config().unwrap()));
        assert!(store
            .renew(
                &RenewRequest {
                    hosts: vec!["a b".into()],
                    days: None
                },
                "lab"
            )
            .is_err());
        assert!(store
            .renew(
                &RenewRequest {
                    hosts: vec!["x".into()],
                    days: Some(0)
                },
                "lab"
            )
            .is_err());
    }

    #[test]
    fn an_older_set_without_the_ca_key_gets_a_new_ca() {
        let dir = tempfile::tempdir().unwrap();
        issue(&dir.path().join("tls"), &["127.0.0.1".into()]).unwrap();
        std::fs::remove_file(dir.path().join("tls").join(AUTHORITY_KEY)).unwrap();
        let store = store(dir.path());
        let old = store.list().control.unwrap();
        assert!(!old.own_authority);
        let renewed = store
            .renew(
                &RenewRequest {
                    hosts: vec!["127.0.0.1".into()],
                    days: None,
                },
                "lab",
            )
            .unwrap();
        assert!(renewed.new_authority);
        assert!(renewed.control.own_authority);
        assert_ne!(renewed.control.chain[1].sha256, old.chain[1].sha256);
        assert_eq!(renewed.authority, renewed.control.chain[1].pem);
    }

    #[test]
    fn a_certificate_from_another_ca_is_installed_for_the_pending_request() {
        let dir = tempfile::tempdir().unwrap();
        issue(&dir.path().join("tls"), &["127.0.0.1".into()]).unwrap();
        let store = store(dir.path());
        let pending = store
            .request(
                &SigningRequest {
                    hosts: vec!["plc.plant.example".into()],
                },
                "lab",
            )
            .unwrap();
        assert!(pending.csr.contains("BEGIN CERTIFICATE REQUEST"));
        assert_eq!(store.list().request, Some(pending.clone()));

        // The customer's CA signs the request.
        let ca_key = KeyPair::generate().unwrap();
        let ca = authority_params("Plant CA", 20_000, 30_000)
            .unwrap()
            .self_signed(&ca_key)
            .unwrap();
        let issued = signed_for_request(dir.path(), &ca, &ca_key);
        // Another key's certificate is refused.
        let other = KeyPair::generate().unwrap();
        let wrong = server_params(&["x".into()], 20_000, 30_000)
            .unwrap()
            .signed_by(&other, &ca, &ca_key)
            .unwrap();
        assert!(store
            .install(&InstallRequest { pem: wrong.pem() }, "lab")
            .is_err());

        let installed = store
            .install(
                &InstallRequest {
                    pem: issued.pem() + &ca.pem(),
                },
                "lab",
            )
            .unwrap();
        assert!(installed.new_authority);
        assert_eq!(installed.control.chain.len(), 2);
        assert_eq!(installed.control.chain[1].subject, "Plant CA");
        assert!(!installed.control.own_authority);
        assert_eq!(installed.control.hosts, ["plc.plant.example"]);
        assert!(store.list().request.is_none());
        // Only the issued certificate: the runtime's own ca.pem is not sent along with it.
        let pending = store
            .request(
                &SigningRequest {
                    hosts: vec!["plc.plant.example".into()],
                },
                "lab",
            )
            .unwrap();
        assert_eq!(pending.hosts, ["plc.plant.example"]);
        let alone = store
            .install(
                &InstallRequest {
                    pem: signed_for_request(dir.path(), &ca, &ca_key).pem(),
                },
                "lab",
            )
            .unwrap();
        assert_eq!(alone.control.chain.len(), 1);
        // A renewal goes back to the runtime's own CA, which it still holds.
        let back = store
            .renew(
                &RenewRequest {
                    hosts: vec!["127.0.0.1".into()],
                    days: None,
                },
                "lab",
            )
            .unwrap();
        assert!(back.new_authority && back.control.own_authority);
    }

    #[test]
    fn certificates_are_trusted_refused_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), None).unwrap();
        assert!(store.list().control.is_none());
        assert!(store
            .renew(
                &RenewRequest {
                    hosts: vec!["x".into()],
                    days: None
                },
                "lab"
            )
            .is_err());
        let key = KeyPair::generate().unwrap();
        let client = server_params(&["opc-client".into()], 20_000, 30_000)
            .unwrap()
            .self_signed(&key)
            .unwrap();
        // A client the OPC UA server refused lands in rejected.
        std::fs::create_dir_all(dir.path().join(PKI).join(REJECTED)).unwrap();
        std::fs::write(
            dir.path().join(PKI).join(REJECTED).join("client [ab].der"),
            client.der(),
        )
        .unwrap();
        let sha256 = fingerprint(client.der());
        assert_eq!(store.list().rejected[0].certificate.sha256, sha256);
        store
            .trust(
                &CertificateTarget {
                    sha256: Some(sha256.to_lowercase()),
                    ..Default::default()
                },
                "lab",
            )
            .unwrap();
        let list = store.list();
        assert!(list.rejected.is_empty());
        assert_eq!(list.trusted[0].certificate.subject, "opc-client");
        // Named as the OPC UA server looks it up.
        let opcua = opcua_crypto::X509::from_der(client.der()).unwrap();
        let name = opcua_crypto::CertificateStore::cert_file_name(&opcua);
        assert!(
            dir.path().join(PKI).join(TRUSTED).join(&name).is_file(),
            "{name}"
        );
        assert!(store
            .trust(
                &CertificateTarget {
                    pem: Some(client.pem()),
                    issuer: true,
                    ..Default::default()
                },
                "lab"
            )
            .is_err());
        store
            .reject(
                &CertificateTarget {
                    sha256: Some(sha256.clone()),
                    ..Default::default()
                },
                "lab",
            )
            .unwrap();
        assert_eq!(store.list().rejected.len(), 1);
        store
            .trust(
                &CertificateTarget {
                    pem: Some(client.pem()),
                    ..Default::default()
                },
                "lab",
            )
            .unwrap();
        store
            .delete(
                &CertificateTarget {
                    sha256: Some(sha256.clone()),
                    ..Default::default()
                },
                "lab",
            )
            .unwrap();
        let list = store.list();
        assert!(list.trusted.is_empty() && list.rejected.is_empty());
        assert!(store
            .delete(
                &CertificateTarget {
                    sha256: Some(sha256),
                    ..Default::default()
                },
                "lab"
            )
            .is_err());
    }

    /// The lists of runtime v0.71.0 and v0.72.0 move to where the OPC UA server looks.
    #[test]
    fn the_lists_of_an_older_runtime_are_moved_where_opc_ua_looks() {
        let dir = tempfile::tempdir().unwrap();
        let key = KeyPair::generate().unwrap();
        let client = server_params(&["old-client".into()], 20_000, 30_000)
            .unwrap()
            .self_signed(&key)
            .unwrap();
        let old = dir.path().join(PKI).join(TRUSTED).join(OLD_LIST);
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(
            old.join(format!(
                "{}.der",
                plain(&fingerprint(client.der())).to_lowercase()
            )),
            client.der(),
        )
        .unwrap();
        let store = Store::open(dir.path(), None).unwrap();
        assert!(!old.exists());
        let name = opcua_crypto::CertificateStore::cert_file_name(
            &opcua_crypto::X509::from_der(client.der()).unwrap(),
        );
        assert!(dir.path().join(PKI).join(TRUSTED).join(name).is_file());
        assert_eq!(store.list().trusted[0].certificate.subject, "old-client");
    }

    /// Outgoing connections trust the CAs the store trusts or takes as issuers, not a trusted
    /// end certificate.
    #[test]
    fn outgoing_connections_trust_the_stores_authorities() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), None).unwrap();
        let (_, ca) = new_authority(&["customer".into()], 20_000).unwrap();
        let key = KeyPair::generate().unwrap();
        let leaf = server_params(&["opc-client".into()], 20_000, 30_000)
            .unwrap()
            .self_signed(&key)
            .unwrap();
        for (pem, issuer) in [(ca.clone(), true), (leaf.pem(), false)] {
            store
                .trust(
                    &CertificateTarget {
                        pem: Some(pem),
                        issuer,
                        ..Default::default()
                    },
                    "lab",
                )
                .unwrap();
        }
        let authorities = store.authorities();
        assert_eq!(authorities.len(), 1);
        assert_eq!(
            pem(authorities[0].as_ref()).replace('\r', ""),
            ca.replace('\r', "")
        );
    }
}
