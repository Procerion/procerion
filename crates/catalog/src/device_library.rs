//! Persistent passive device metadata. Vendor code, libraries and installers are never run.
use crate::{CodesysMetadataImporter, DeviceIdentity, DeviceImporter};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
const FILE_LIMIT: u64 = 2 * 1024 * 1024;
const TOTAL_LIMIT: u64 = 64 * 1024 * 1024;
#[derive(Clone)]
pub struct Document {
    pub entry: String,
    pub bytes: Vec<u8>,
    pub devices: Vec<DeviceIdentity>,
}
#[derive(Clone)]
pub struct Preview {
    pub origin: String,
    pub documents: Vec<Document>,
    pub warnings: Vec<String>,
    pub rejected: usize,
}
impl Preview {
    pub fn count(&self) -> usize {
        self.documents
            .iter()
            .map(|document| document.devices.len())
            .sum()
    }
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn text(bytes: &[u8]) -> Result<String, String> {
    let header = String::from_utf8_lossy(&bytes[..bytes.len().min(160)]).to_ascii_lowercase();
    if header.contains("iso-8859-1") {
        Ok(bytes.iter().map(|byte| char::from(*byte)).collect())
    } else {
        String::from_utf8(bytes.to_vec())
            .map(|text| text.trim_start_matches('\u{feff}').into())
            .map_err(|_| "Unsupported XML encoding (expected UTF-8 or ISO-8859-1)".into())
    }
}
fn document(entry: String, bytes: Vec<u8>) -> Result<Document, String> {
    let report = CodesysMetadataImporter.inspect(&text(&bytes)?)?;
    Ok(Document {
        entry,
        bytes,
        devices: report.devices,
    })
}
pub fn inspect(path: &Path) -> Result<Preview, String> {
    let origin = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("Invalid package filename")?
        .to_owned();
    let file = fs::File::open(path).map_err(|error| error.to_string())?;
    if !file
        .metadata()
        .map_err(|error| error.to_string())?
        .is_file()
    {
        return Err("Choose a regular file".into());
    }
    let mut preview = Preview {
        origin,
        documents: Vec::new(),
        warnings: Vec::new(),
        rejected: 0,
    };
    let extension = path
        .extension()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    if extension.eq_ignore_ascii_case("xml") {
        let mut bytes = Vec::new();
        file.take(FILE_LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        if bytes.len() as u64 > FILE_LIMIT {
            return Err("XML exceeds 2 MiB".into());
        }
        preview
            .documents
            .push(document(preview.origin.clone(), bytes)?);
        return Ok(preview);
    }
    if file.metadata().map_err(|error| error.to_string())?.len() > 512 * 1024 * 1024 {
        return Err("Archive exceeds 512 MiB".into());
    }
    let mut archive = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
    if archive.len() > 20_000 {
        return Err("Archive has too many entries".into());
    }
    let mut total = 0;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|error| error.to_string())?;
        let name = entry
            .name()
            .map_err(|error| error.to_string())?
            .into_owned();
        if !name.to_ascii_lowercase().ends_with(".devdesc.xml") {
            continue;
        }
        if entry.enclosed_name().is_none() || name.len() > 512 || entry.is_symlink() {
            return Err("Unsafe device description path".into());
        }
        if entry.size() > FILE_LIMIT {
            return Err("Device XML exceeds 2 MiB".into());
        }
        total += entry.size();
        if total > TOTAL_LIMIT {
            return Err("Device XML total exceeds 64 MiB".into());
        }
        let mut bytes = Vec::new();
        entry
            .by_ref()
            .take(FILE_LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        if bytes.len() as u64 > FILE_LIMIT {
            return Err("Device XML exceeds read limit".into());
        }
        match document(name.clone(), bytes) {
            Ok(document) => preview.documents.push(document),
            Err(error) => {
                preview.rejected += 1;
                if preview.warnings.len() < 30 {
                    preview.warnings.push(format!("{name}: {error}"));
                }
            }
        }
    }
    if preview.documents.is_empty() {
        return Err("No supported device descriptions found".into());
    }
    Ok(preview)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub device: DeviceIdentity,
    pub source_hash: String,
    pub origins: Vec<String>,
}
impl Entry {
    pub fn matches(&self, query: &str) -> bool {
        let haystack = format!(
            "{} {} {} {} {} {}",
            self.device.name,
            self.device.vendor,
            self.device.id,
            self.device.device_type,
            self.device.version,
            self.origins.join(" ")
        )
        .to_lowercase();
        query
            .split_whitespace()
            .all(|word| haystack.contains(&word.to_lowercase()))
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    schema: u32,
    entries: Vec<Entry>,
}
pub struct Repository {
    pub root: PathBuf,
    pub entries: Vec<Entry>,
}
impl Repository {
    pub fn open(root: PathBuf) -> Result<Self, String> {
        let path = root.join("index.json");
        let entries = if path.exists() {
            let file = fs::File::open(path).map_err(|error| error.to_string())?;
            let mut bytes = Vec::new();
            file.take(32 * 1024 * 1024 + 1)
                .read_to_end(&mut bytes)
                .map_err(|error| error.to_string())?;
            if bytes.len() > 32 * 1024 * 1024 {
                return Err("Repository index is too large".into());
            }
            let index: Index = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
            if index.schema != 1 {
                return Err("Unsupported repository schema".into());
            }
            if index.entries.iter().any(|entry| {
                entry.source_hash.len() != 64
                    || !entry
                        .source_hash
                        .bytes()
                        .all(|byte| byte.is_ascii_hexdigit())
            }) {
                return Err("Invalid source hash".into());
            }
            index.entries
        } else {
            Vec::new()
        };
        Ok(Self { root, entries })
    }
    pub fn install(&mut self, preview: Preview) -> Result<usize, String> {
        fs::create_dir_all(&self.root).map_err(|error| error.to_string())?;
        let lock_path = self.root.join("install.lock");
        let lock = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
            .map_err(|error| format!("Repository is busy or locked: {error}"))?;
        struct Lock(PathBuf);
        impl Drop for Lock {
            fn drop(&mut self) {
                let _ = fs::remove_file(&self.0);
            }
        }
        drop(lock);
        let _lock = Lock(lock_path);
        // Reload under the exclusive import lock.
        let mut entries = Self::open(self.root.clone())?.entries;
        let before = entries.len();
        let source_dir = self.root.join("sources");
        fs::create_dir_all(&source_dir).map_err(|error| error.to_string())?;
        let mut keys: BTreeMap<_, usize> = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                (
                    (
                        entry.device.device_type.clone(),
                        entry.device.id.clone(),
                        entry.device.version.clone(),
                        entry.source_hash.clone(),
                    ),
                    index,
                )
            })
            .collect();
        for document in preview.documents {
            let digest = hash(&document.bytes);
            let path = source_dir.join(format!("{digest}.xml"));
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut file) => {
                    file.write_all(&document.bytes)
                        .and_then(|_| file.sync_all())
                        .map_err(|error| error.to_string())?;
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    if hash(&fs::read(&path).map_err(|error| error.to_string())?) != digest {
                        return Err("Existing source hash mismatch".into());
                    }
                }
                Err(error) => return Err(error.to_string()),
            }
            let origin = format!("{} / {}", preview.origin, document.entry);
            for device in document.devices {
                let key = (
                    device.device_type.clone(),
                    device.id.clone(),
                    device.version.clone(),
                    digest.clone(),
                );
                if let Some(index) = keys.get(&key) {
                    if !entries[*index].origins.contains(&origin) {
                        entries[*index].origins.push(origin.clone());
                    }
                } else {
                    keys.insert(key, entries.len());
                    entries.push(Entry {
                        device,
                        source_hash: digest.clone(),
                        origins: vec![origin.clone()],
                    });
                }
            }
        }
        let count = entries.len() - before;
        let bytes = serde_json::to_vec_pretty(&Index {
            schema: 1,
            entries: entries.clone(),
        })
        .map_err(|error| error.to_string())?;
        if bytes.len() > 32 * 1024 * 1024 {
            return Err("Repository index would exceed 32 MiB".into());
        }
        let temp = self.root.join(format!(
            "index-{}-{}.tmp",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|error| error.to_string())?;
        file.write_all(&bytes)
            .and_then(|_| file.sync_all())
            .map_err(|error| error.to_string())?;
        drop(file);
        fs::rename(&temp, self.root.join("index.json")).map_err(|error| error.to_string())?;
        self.entries = entries;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn folder() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "procerion-device-library-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }
    fn package(path: &Path, files: &[(&str, &[u8])]) {
        let mut archive = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, bytes) in files {
            archive
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            archive.write_all(bytes).unwrap();
        }
        archive.finish().unwrap();
    }
    const XML: &[u8] = include_bytes!("../../../examples/devices/demo.devdesc.xml");
    #[test]
    fn archive_import_is_passive_persistent_searchable_and_deduplicated() {
        let dir = folder();
        let path = dir.join("vendor.package");
        package(
            &path,
            &[
                ("devices/demo.devdesc.xml", XML),
                ("setup.exe", b"must never be extracted"),
                ("vendor.library", b"ignored"),
            ],
        );
        let preview = inspect(&path).unwrap();
        assert_eq!(preview.count(), 1);
        assert_eq!(preview.documents.len(), 1);
        let root = dir.join("repository");
        let mut repository = Repository::open(root.clone()).unwrap();
        assert_eq!(repository.install(preview.clone()).unwrap(), 1);
        assert_eq!(repository.install(preview).unwrap(), 0);
        let repository = Repository::open(root.clone()).unwrap();
        assert_eq!(repository.entries.len(), 1);
        assert!(repository.entries[0].matches("DEMO fixture"));
        assert!(!repository.entries[0].matches("missing"));
        assert_eq!(
            fs::read(
                root.join("sources")
                    .join(format!("{}.xml", repository.entries[0].source_hash))
            )
            .unwrap(),
            XML
        );
        assert!(!root.join("setup.exe").exists());
        assert!(!root.join("install.lock").exists());
    }
    #[test]
    fn unsafe_archive_path_and_corrupt_index_are_rejected_without_overwrite() {
        let dir = folder();
        let path = dir.join("unsafe.package");
        package(&path, &[("../outside.devdesc.xml", XML)]);
        assert!(inspect(&path).is_err());
        fs::write(dir.join("index.json"), b"broken").unwrap();
        assert!(Repository::open(dir.clone()).is_err());
        assert_eq!(fs::read(dir.join("index.json")).unwrap(), b"broken");
    }
    #[test]
    fn latin1_and_variants_keep_originals_and_conflicting_sources_separate() {
        let mut latin = XML.to_vec();
        let text = String::from_utf8(latin.clone())
            .unwrap()
            .replace("utf-8", "ISO-8859-1")
            .replace("Demo &amp; controller", "Møtor");
        latin = text.chars().map(|character| character as u8).collect();
        let dir = folder();
        let path = dir.join("latin.package");
        package(&path, &[("latin.devdesc.xml", &latin)]);
        let mut repository = Repository::open(dir.join("repository")).unwrap();
        repository.install(inspect(&path).unwrap()).unwrap();
        assert_eq!(repository.entries[0].device.name, "Møtor");
        package(&path, &[("latin.devdesc.xml", XML)]);
        repository.install(inspect(&path).unwrap()).unwrap();
        assert_eq!(repository.entries.len(), 2);
        assert_ne!(
            repository.entries[0].source_hash,
            repository.entries[1].source_hash
        );
    }
    #[test]
    fn malformed_xml_is_reported_but_valid_metadata_can_be_previewed() {
        let dir = folder();
        let path = dir.join("mixed.package");
        package(
            &path,
            &[("good.devdesc.xml", XML), ("bad.devdesc.xml", b"not xml")],
        );
        let preview = inspect(&path).unwrap();
        assert_eq!(preview.count(), 1);
        assert_eq!(preview.rejected, 1);
        assert_eq!(preview.warnings.len(), 1);
    }
}

/// Conservative extraction of flat BOOL bitfields and raw WORD K-bus process parameters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessChannel {
    pub name: String,
    pub input: bool,
    pub datatype: String,
}
pub fn process_channels(bytes: &[u8]) -> Result<Vec<ProcessChannel>, String> {
    use quick_xml::{events::Event, Reader};
    if bytes.len() as u64 > FILE_LIMIT {
        return Err("Description exceeds size limit".into());
    }
    let xml = text(bytes)?;
    CodesysMetadataImporter.inspect(&xml)?;
    let mut reader = Reader::from_str(&xml);
    let mut types: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let mut field = None;
    let mut parameter = None;
    let mut kbus = false;
    let mut parameters = Vec::new();
    loop {
        match reader.read_event().map_err(|error| error.to_string())? {
            Event::Start(ref node) | Event::Empty(ref node) => {
                let mut attrs = BTreeMap::new();
                for attr in node.attributes() {
                    let attr = attr.map_err(|error| error.to_string())?;
                    attrs.insert(
                        String::from_utf8_lossy(attr.key.as_ref()).into_owned(),
                        attr.decoded_and_normalized_value(
                            quick_xml::XmlVersion::Implicit1_0,
                            reader.decoder(),
                        )
                        .map_err(|error| error.to_string())?
                        .into_owned(),
                    );
                }
                match node.local_name().as_ref() {
                    b"BitfieldType" => {
                        field = attrs.get("name").cloned();
                        if let Some(name) = &field {
                            types.insert(name.clone(), Vec::new());
                        }
                    }
                    b"Component" => {
                        if let Some(name) = &field {
                            if attrs.get("type").map(String::as_str) != Some("std:BOOL") {
                                return Err(
                                    "Only flat BOOL bitfield channels are supported yet".into()
                                );
                            }
                            types.get_mut(name).unwrap().push((
                                attrs
                                    .get("identifier")
                                    .cloned()
                                    .ok_or("Missing component identifier")?,
                                String::new(),
                            ));
                        }
                    }
                    b"Description" if field.is_some() => {
                        let value = reader
                            .read_text(node.name())
                            .map_err(|error| error.to_string())?;
                        if let Some(component) = field
                            .as_ref()
                            .and_then(|name| types.get_mut(name))
                            .and_then(|items| items.last_mut())
                        {
                            component.1 = quick_xml::escape::unescape(
                                &value.decode().map_err(|error| error.to_string())?,
                            )
                            .map_err(|error| error.to_string())?
                            .into_owned();
                        }
                    }
                    b"Connector" => {
                        kbus = attrs.get("interface").map(String::as_str) == Some("Wago.Kbus")
                    }
                    b"Parameter" if kbus => parameter = attrs.get("type").cloned(),
                    b"Attributes" if kbus => {
                        if let (Some(typ), Some(direction)) = (&parameter, attrs.get("channel")) {
                            if matches!(direction.as_str(), "input" | "output") {
                                parameters.push((typ.clone(), direction == "input"));
                            }
                        }
                    }
                    _ => {}
                }
            }
            Event::End(node) => match node.local_name().as_ref() {
                b"BitfieldType" => field = None,
                b"Parameter" => parameter = None,
                b"Connector" => kbus = false,
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    let mut result = Vec::new();
    let mut inputs = 0;
    let mut outputs = 0;
    for (typ, input) in parameters {
        let components = if typ == "std:WORD" {
            vec![(String::new(), String::new())]
        } else {
            let name = typ
                .strip_prefix("local:")
                .ok_or("Unsupported process parameter type")?;
            types
                .get(name)
                .ok_or("Unsupported process layout; automatic channels unavailable")?
                .clone()
        };
        for (_, description) in components {
            let count = if input {
                inputs += 1;
                inputs
            } else {
                outputs += 1;
                outputs
            };
            let word = typ == "std:WORD";
            let prefix = match (input, word) {
                (true, true) => "IW",
                (false, true) => "QW",
                (true, false) => "DI",
                (false, false) => "DO",
            };
            let mut name = format!("{prefix}{count}");
            if !description.is_empty()
                && !matches!(description.as_str(), "Digital input" | "Digital output")
            {
                name = format!("{name} · {description}");
            }
            if name.len() > 128 {
                return Err("Channel description too long".into());
            }
            result.push(ProcessChannel {
                name,
                input,
                datatype: if word { "WORD" } else { "BOOL" }.into(),
            });
        }
    }
    if result.is_empty() || result.len() > 128 {
        return Err("No supported BOOL bitfields or raw WORD channels in description".into());
    }
    Ok(result)
}

#[cfg(test)]
mod channel_tests {
    use super::*;
    #[test]
    fn preserves_diagnostic_labels_and_raw_words_without_scaling() {
        let xml = br#"<DeviceDescription><Types><BitfieldType name="Diag" basetype="std:BYTE"><Component identifier="a" type="std:BOOL"><Description>Diagnostic bit</Description></Component></BitfieldType></Types><Device><DeviceIdentification><Type>32776</Type><Id>1</Id><Version>1</Version></DeviceIdentification><DeviceInfo><Name>Test</Name><Vendor>WAGO</Vendor></DeviceInfo><Connector interface="Wago.Kbus"><HostParameterSet><Parameter type="local:Diag"><Attributes channel="input"/></Parameter><Parameter type="std:WORD"><Attributes channel="input"/></Parameter><Parameter type="std:WORD"><Attributes channel="output"/></Parameter></HostParameterSet></Connector></Device></DeviceDescription>"#;
        let channels = process_channels(xml).unwrap();
        assert_eq!(channels[0].name, "DI1 · Diagnostic bit");
        assert_eq!(channels[0].datatype, "BOOL");
        assert_eq!(channels[1].datatype, "WORD");
        assert_eq!(channels[2].name, "QW1");
        assert!(!channels[2].input);
        assert!(process_channels(
            String::from_utf8_lossy(xml)
                .replace("std:WORD", "std:DWORD")
                .as_bytes()
        )
        .is_err());
    }
    #[test]
    fn extracts_process_direction_and_rejects_unknown_layout() {
        let xml = br#"<DeviceDescription><Types><BitfieldType name="Inputs" basetype="std:BYTE"><Component identifier="a" type="std:BOOL"/><Component identifier="b" type="std:BOOL"/></BitfieldType></Types><Device><DeviceIdentification><Type>32776</Type><Id>1</Id><Version>1</Version></DeviceIdentification><DeviceInfo><Name>Test</Name><Vendor>WAGO</Vendor></DeviceInfo><Connector interface="Wago.Kbus"><HostParameterSet><Parameter type="local:Inputs"><Attributes channel="input"/></Parameter></HostParameterSet></Connector></Device></DeviceDescription>"#;
        let channels = process_channels(xml).unwrap();
        assert_eq!(channels.len(), 2);
        assert!(channels.iter().all(|channel| channel.input));
        assert!(process_channels(
            String::from_utf8_lossy(xml)
                .replace("local:Inputs", "local:Unknown")
                .as_bytes()
        )
        .is_err());
    }
}

pub fn source_matches(bytes: &[u8], expected: &str) -> bool {
    hash(bytes) == expected
}
