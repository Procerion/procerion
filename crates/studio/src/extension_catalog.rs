//! The catalog of extensions that can be downloaded (Studio 0.999.364): `extensions.json` in a
//! release with `SHA256SUMS` and its signature. Studio trusts it when the signature is by one of
//! the keys the runtime's updates are signed with, and a package when it has the size and the
//! SHA-256 the catalog tells. The last catalog is kept in the state folder and checked again
//! when it is read, so the page works without a network.
use crate::i18n::{format, tr};
use plc_catalog::local_package::Candidate;
use plc_catalog::store::{sha256, Index, Offer, INDEX_FILE};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Where the newest release of the extensions lies.
const ADDRESS: &str = "https://github.com/Procerion/procerion-extensions/releases/latest/download";
/// Another address, for tests and for a company's own mirror. The signature must still match.
const ADDRESS_VARIABLE: &str = "PROCERION_EXTENSION_CATALOG";
const SUMS: &str = "SHA256SUMS";
const SIGNATURE: &str = "SHA256SUMS.sig";
const MAX_INDEX: u64 = 4 * 1024 * 1024;
const MAX_SMALL: u64 = 256 * 1024;
const PUBLIC_KEYS: &str = include_str!("../../procerion-runtime/update-keys.pub");

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// There is no catalog at the address.
    Missing,
    Other(String),
}

impl From<String> for Failure {
    fn from(text: String) -> Self {
        Self::Other(text)
    }
}

pub fn address() -> String {
    std::env::var(ADDRESS_VARIABLE)
        .ok()
        .filter(|a| !a.trim().is_empty())
        .unwrap_or_else(|| ADDRESS.into())
        .trim_end_matches('/')
        .to_owned()
}

/// The public keys Studio comes with.
fn keys() -> Vec<Vec<u8>> {
    PUBLIC_KEYS
        .lines()
        .filter_map(|line| line.trim().strip_prefix("procerion-update-key "))
        .filter_map(|rest| plc_studio::visu_image::decode_base64(rest.split_whitespace().next()?))
        .filter(|key| key.len() == 32)
        .collect()
}

/// The catalog in `index`, when `sums` is signed by one of `keys` and has the catalog's hash.
fn verify(sums: &[u8], signature: &[u8], index: &[u8], keys: &[Vec<u8>]) -> Result<Index, String> {
    let wrong = || tr("The extension catalog is not signed as it should be, so it is not used.").to_owned();
    let signature = std::str::from_utf8(signature).map_err(|_| wrong())?;
    let words: Vec<&str> = signature.split_whitespace().collect();
    let ["procerion-signature", "1", id, signature] = words.as_slice() else {
        return Err(wrong());
    };
    let key = keys.iter().find(|key| sha256(key)[..16] == **id).ok_or_else(|| {
        format("The extension catalog is signed with the key {}, which this Studio does not know. Update Studio.", &[&id.chars().take(16).collect::<String>()])
    })?;
    let signature = plc_studio::visu_image::decode_base64(signature).ok_or_else(wrong)?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(sums, &signature)
        .map_err(|_| wrong())?;
    let listed = std::str::from_utf8(sums).map_err(|_| wrong())?.lines().any(|line| {
        line.split_once("  ")
            .is_some_and(|(sum, name)| name == INDEX_FILE && sum.eq_ignore_ascii_case(&sha256(index)))
    });
    if !listed {
        return Err(wrong());
    }
    Index::parse(index)
}

fn client(address: &str) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent("Procerion-Studio")
        .connect_timeout(Duration::from_secs(10))
        // Between two pieces of an answer, not for the whole of a large package.
        .timeout(None)
        .https_only(address.starts_with("https://"))
        .build()
        .map_err(|e| e.to_string())
}

fn read(
    client: &reqwest::blocking::Client,
    url: &str,
    most: u64,
    timeout: Duration,
    progress: Option<&AtomicU64>,
) -> Result<Vec<u8>, Failure> {
    let refused = |error: &dyn std::fmt::Display| Failure::Other(format("Could not fetch {}: {}", &[url, &error.to_string()]));
    let answer = client.get(url).timeout(timeout).send().map_err(|e| refused(&e.without_url()))?;
    if answer.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(Failure::Missing);
    }
    let mut answer = answer.error_for_status().map_err(|e| refused(&e.without_url()))?;
    let mut bytes = Vec::new();
    let mut piece = [0; 64 * 1024];
    loop {
        let read = answer.read(&mut piece).map_err(|e| refused(&e))?;
        if read == 0 {
            return Ok(bytes);
        }
        bytes.extend_from_slice(&piece[..read]);
        if bytes.len() as u64 > most {
            return Err(refused(&tr("it is larger than it should be")));
        }
        if let Some(progress) = progress {
            progress.store(bytes.len() as u64, Ordering::Relaxed);
        }
    }
}

/// Fetches and checks the catalog, and keeps it in `cache`.
pub fn fetch(address: &str, cache: Option<&Path>) -> Result<Index, Failure> {
    fetch_with(address, cache, &keys())
}

fn fetch_with(address: &str, cache: Option<&Path>, keys: &[Vec<u8>]) -> Result<Index, Failure> {
    let client = client(address)?;
    let get = |name: &str, most| read(&client, &format!("{address}/{name}"), most, Duration::from_secs(30), None);
    let index = get(INDEX_FILE, MAX_INDEX)?;
    let sums = get(SUMS, MAX_SMALL)?;
    let signature = get(SIGNATURE, MAX_SMALL)?;
    let catalog = verify(&sums, &signature, &index, keys)?;
    if let Some(folder) = cache {
        // Only for the next start without a network, so a full disk is no reason to stop.
        let _ = std::fs::create_dir_all(folder).and_then(|()| {
            std::fs::write(folder.join(INDEX_FILE), &index)?;
            std::fs::write(folder.join(SUMS), &sums)?;
            std::fs::write(folder.join(SIGNATURE), &signature)
        });
    }
    Ok(catalog)
}

/// The catalog of the last time, if it is whole.
pub fn cached(folder: &Path) -> Option<Index> {
    cached_with(folder, &keys())
}

fn cached_with(folder: &Path, keys: &[Vec<u8>]) -> Option<Index> {
    let file = |name: &str| std::fs::read(folder.join(name)).ok();
    verify(&file(SUMS)?, &file(SIGNATURE)?, &file(INDEX_FILE)?, keys).ok()
}

pub fn cache_folder() -> PathBuf {
    plc_studio::state::path("extension-catalog")
}

/// Downloads a package of the catalog and looks at it; `progress` counts the bytes.
pub fn download(offer: &Offer, progress: &Arc<AtomicU64>) -> Result<Candidate, String> {
    let client = client(&offer.url)?;
    let bytes = read(&client, &offer.url, offer.size, Duration::from_secs(1800), Some(progress)).map_err(|e| match e {
        Failure::Missing => format("Could not fetch {}: {}", &[&offer.url, tr("it is not there")]),
        Failure::Other(text) => text,
    })?;
    candidate(offer, &bytes)
}

fn candidate(offer: &Offer, bytes: &[u8]) -> Result<Candidate, String> {
    if bytes.len() as u64 != offer.size || !sha256(bytes).eq_ignore_ascii_case(&offer.sha256) {
        return Err(tr("The downloaded package is not the one in the catalog, so it was not installed.").into());
    }
    let candidate = Candidate::from_zip(bytes, Path::new(&offer.url))?;
    if candidate.package.id != offer.id || candidate.package.version != offer.version {
        return Err(tr("The downloaded package is not the one in the catalog, so it was not installed.").into());
    }
    Ok(candidate)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use ring::signature::KeyPair;
    use std::io::Write;

    /// A key pair of the test's own.
    fn pair() -> ring::signature::Ed25519KeyPair {
        ring::signature::Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap()
    }

    fn signed(sums: &[u8]) -> (Vec<u8>, Vec<Vec<u8>>) {
        let pair = pair();
        let key = pair.public_key().as_ref().to_vec();
        let signature = plc_studio::visu_image::encode_base64(pair.sign(sums).as_ref());
        (format!("procerion-signature 1 {} {signature}\n", &sha256(&key)[..16]).into_bytes(), vec![key])
    }

    fn package() -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file("org.example.pump/package.toml", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"schema_version = 1\nid = \"org.example.pump\"\nname = \"Pump\"\nversion = \"1.2.0\"\nkind = \"runtime\"\nstatus = \"planned\"\n").unwrap();
        zip.finish().unwrap().into_inner()
    }

    pub fn offer(id: &str, version: &str) -> Offer {
        let bytes = package();
        Offer {
            id: id.into(),
            name: "Pump".into(),
            version: version.into(),
            category: "plc".into(),
            url: "https://example.org/pump.zip".into(),
            size: bytes.len() as u64,
            sha256: sha256(&bytes),
            ..Default::default()
        }
    }

    fn catalog() -> (Vec<u8>, Vec<u8>) {
        let index = serde_json::to_vec(&Index { format: 1, packages: vec![offer("org.example.pump", "1.2.0")] }).unwrap();
        let sums = format!("{}  other.zip\n{}  {INDEX_FILE}\n", sha256(b"x"), sha256(&index)).into_bytes();
        (index, sums)
    }

    #[test]
    fn studio_comes_with_the_key_of_the_releases() {
        assert!(!keys().is_empty());
    }

    #[test]
    fn a_catalog_is_used_only_with_the_right_signature_and_hash() {
        let (index, sums) = catalog();
        let (signature, own) = signed(&sums);
        assert_eq!(verify(&sums, &signature, &index, &own).unwrap().packages.len(), 1);
        // Not by a key of Studio's.
        assert!(verify(&sums, &signature, &index, &keys()).is_err());
        // The catalog, the sums or the signature changed on the way.
        let mut changed = index.clone();
        changed.push(b' ');
        assert!(verify(&sums, &signature, &changed, &own).is_err());
        let mut others = sums.clone();
        others.extend_from_slice(format!("{}  {INDEX_FILE}\n", sha256(&changed)).as_bytes());
        assert!(verify(&others, &signature, &changed, &own).is_err());
        assert!(verify(&sums, b"procerion-signature 1", &index, &own).is_err());
        // Signed, but of a release without a catalog.
        let without = format!("{}  other.zip\n", sha256(b"x")).into_bytes();
        let (signature, own) = signed(&without);
        assert!(verify(&without, &signature, &index, &own).is_err());
    }

    #[test]
    fn a_package_must_be_the_one_the_catalog_names() {
        let bytes = package();
        assert_eq!(candidate(&offer("org.example.pump", "1.2.0"), &bytes).unwrap().package.version, "1.2.0");
        assert!(candidate(&offer("org.example.other", "1.2.0"), &bytes).is_err());
        assert!(candidate(&offer("org.example.pump", "1.3.0"), &bytes).is_err());
        let mut changed = bytes.clone();
        *changed.last_mut().unwrap() ^= 1;
        assert!(candidate(&offer("org.example.pump", "1.2.0"), &changed).is_err());
    }

    /// A small web server for as many requests as there are answers.
    fn server(files: Vec<(&'static str, Vec<u8>)>, requests: usize) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for _ in 0..requests {
                let (mut stream, _) = listener.accept().unwrap();
                let mut head = Vec::new();
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
                    head.push(byte[0]);
                }
                let head = String::from_utf8(head).unwrap();
                // Nothing about the user or the project goes out.
                assert!(head.to_lowercase().contains("user-agent: procerion-studio\r\n"), "{head}");
                let path = head.split(' ').nth(1).unwrap().trim_start_matches('/').to_owned();
                let (status, body) = match files.iter().find(|(name, _)| *name == path) {
                    Some((_, body)) => ("200 OK", body.clone()),
                    None => ("404 Not Found", Vec::new()),
                };
                write!(stream, "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len()).unwrap();
                stream.write_all(&body).unwrap();
            }
        });
        address
    }

    #[test]
    fn the_catalog_is_fetched_and_kept_for_later() {
        let (index, sums) = catalog();
        let (signature, own) = signed(&sums);
        let folder = std::env::temp_dir().join(format!("procerion-catalog-{}", std::process::id()));
        let address = server(vec![(INDEX_FILE, index), (SUMS, sums), (SIGNATURE, signature)], 3);
        let fetched = fetch_with(&address, Some(&folder), &own).unwrap();
        assert_eq!(cached_with(&folder, &own), Some(fetched));
        // One changed on the disk is not used.
        std::fs::write(folder.join(INDEX_FILE), b"{\"format\":1,\"packages\":[]}").unwrap();
        assert_eq!(cached_with(&folder, &own), None);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(fetch_with(&server(Vec::new(), 1), None, &own), Err(Failure::Missing));
    }

    /// The published catalog, as the extension page uses it: fetched, checked with the built-in
    /// keys, and each package downloaded and installed in an empty folder.
    #[test]
    #[ignore = "downloads the published packages from GitHub"]
    fn the_published_extensions_install() {
        let index = fetch(&address(), None).unwrap();
        assert!(!index.packages.is_empty());
        let root = std::env::temp_dir().join(format!("procerion-extensions-{}", std::process::id()));
        for offer in &index.packages {
            let candidate = download(offer, &Arc::default()).unwrap_or_else(|e| panic!("{}: {e}", offer.id));
            let folder = candidate.install_over(&root).unwrap();
            println!("{} {} -> {}", offer.id, offer.version, folder.display());
        }
        let found = plc_catalog::RuntimeCatalog::discover_all(std::slice::from_ref(&root));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(found.packages.len(), index.packages.len());
    }
}
