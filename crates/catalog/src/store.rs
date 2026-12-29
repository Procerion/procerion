//! The catalog of extensions Studio shows and installs from (Studio 0.999.364).
//!
//! A package may have a `store.toml` beside its `package.toml` with what a person choosing an
//! extension wants to know: a summary, who publishes it, the licence and the oldest Studio it
//! works with. It is a file of its own because an older Studio refuses unknown fields in
//! `package.toml`.
//!
//! The catalog itself is `extensions.json` ([`Index`]) in a release folder beside `SHA256SUMS`
//! and `SHA256SUMS.sig`. The signature covers the catalog, and the catalog holds the SHA-256 of
//! every package, so a package may lie anywhere. Made with
//! `cargo run -p plc-catalog --example extension_index`.
use crate::RuntimePackage;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BTreeMap;
#[cfg(test)]
use std::path::Path;

/// The description in a package folder.
pub const INFO_FILE: &str = "store.toml";
/// The catalog in a release folder.
pub const INDEX_FILE: &str = "extensions.json";
pub const FORMAT: u32 = 1;
const MAX_PACKAGES: usize = 500;
const MAX_SUMMARY: usize = 200;
const MAX_DESCRIPTION: usize = 2000;
/// The largest package a catalog may name, as downloaded.
pub const MAX_DOWNLOAD: u64 = 200 * 1024 * 1024;

/// What an extension is about; anything else is shown under Other.
pub const CATEGORIES: [&str; 5] = ["scope", "plc", "engineering", "motion", "runtime"];

fn is_empty(text: &str) -> bool {
    text.is_empty()
}

/// `store.toml`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Info {
    pub category: String,
    pub icon: String,
    pub publisher: String,
    pub license: String,
    pub homepage: String,
    /// One sentence for the card.
    pub summary: String,
    /// The oldest Studio the package works with, empty for any.
    pub studio: String,
    pub i18n: BTreeMap<String, InfoText>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InfoText {
    pub summary: String,
}

impl Info {
    /// The package's own description of itself; without a readable `store.toml` what its
    /// manifest tells.
    pub fn of(package: &RuntimePackage) -> Self {
        let text = std::fs::read_to_string(package.directory.join(INFO_FILE)).unwrap_or_default();
        Self::parse(&text).unwrap_or_default().or_from(package)
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| format!("{INFO_FILE}: {e}"))
    }

    pub fn or_from(mut self, package: &RuntimePackage) -> Self {
        use crate::ToolScope;
        if self.category.is_empty() {
            let scope = |wanted| package.tools.iter().any(|t| t.scope == wanted);
            self.category = if package.service.is_some() {
                "plc"
            } else if scope(ToolScope::Analysis) || scope(ToolScope::Instrument) {
                "scope"
            } else if scope(ToolScope::Engineering) || scope(ToolScope::Design) {
                "engineering"
            } else if package.kind == "runtime" {
                "runtime"
            } else {
                "other"
            }
            .into();
        }
        self
    }

    pub fn summary_in(&self, language: &str) -> &str {
        self.i18n
            .get(language)
            .map(|t| t.summary.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.summary)
    }
}

/// What the package says it does, in a language: its service's or its first tool's
/// description, else its first device's.
pub fn description(package: &RuntimePackage, language: &str) -> String {
    if let Some(service) = &package.service {
        return package
            .i18n
            .get(language)
            .and_then(|t| t.description.as_deref())
            .filter(|t| !t.is_empty())
            .unwrap_or(&service.description)
            .to_owned();
    }
    if let Some(tool) = package.tools.first() {
        return tool.description_in(language).to_owned();
    }
    package
        .devices
        .first()
        .map(|d| d.description_in(language).to_owned())
        .unwrap_or_default()
}

/// The catalog.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Index {
    pub format: u32,
    pub packages: Vec<Offer>,
}

/// A package that can be downloaded.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Offer {
    pub id: String,
    pub name: String,
    pub version: String,
    pub category: String,
    #[serde(skip_serializing_if = "is_empty")]
    pub icon: String,
    #[serde(skip_serializing_if = "is_empty")]
    pub publisher: String,
    #[serde(skip_serializing_if = "is_empty")]
    pub license: String,
    #[serde(skip_serializing_if = "is_empty")]
    pub homepage: String,
    pub summary: String,
    pub description: String,
    #[serde(skip_serializing_if = "is_empty")]
    pub studio: String,
    /// `windows`, `linux`, `macos`: where its programs on the PC run. Empty for any.
    pub platforms: Vec<String>,
    pub i18n: BTreeMap<String, OfferText>,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OfferText {
    #[serde(skip_serializing_if = "is_empty")]
    pub name: String,
    #[serde(skip_serializing_if = "is_empty")]
    pub summary: String,
    #[serde(skip_serializing_if = "is_empty")]
    pub description: String,
}

impl Offer {
    /// The entry for a package that is downloaded from `url`.
    pub fn new(package: &RuntimePackage, info: &Info, url: &str, bytes: &[u8]) -> Self {
        let mut platforms: Vec<String> = package
            .executables
            .keys()
            .chain(package.tools.iter().flat_map(|t| t.executables.keys()))
            .cloned()
            .collect();
        if let Some(setup) = package.service.as_ref().and_then(|s| s.setup.as_ref()) {
            platforms.extend(setup.executables.keys().cloned());
        }
        platforms.sort();
        platforms.dedup();
        let i18n = ["nb", "de", "fr"]
            .into_iter()
            .map(|code| {
                let own = |text: &str, base: &str| {
                    if text == base { String::new() } else { text.to_owned() }
                };
                let text = OfferText {
                    name: own(package.name_in(code), &package.name),
                    summary: own(info.summary_in(code), &info.summary),
                    description: own(&description(package, code), &description(package, "en")),
                };
                (code.to_owned(), text)
            })
            .filter(|(_, text)| *text != OfferText::default())
            .collect();
        Self {
            id: package.id.clone(),
            name: package.name.clone(),
            version: package.version.clone(),
            category: info.category.clone(),
            icon: info.icon.clone(),
            publisher: info.publisher.clone(),
            license: info.license.clone(),
            homepage: info.homepage.clone(),
            summary: info.summary.clone(),
            description: description(package, "en"),
            studio: info.studio.clone(),
            platforms,
            i18n,
            url: url.to_owned(),
            size: bytes.len() as u64,
            sha256: sha256(bytes),
        }
    }

    fn text<'a>(&'a self, language: &str, own: fn(&OfferText) -> &str, base: &'a str) -> &'a str {
        self.i18n
            .get(language)
            .map(own)
            .filter(|t| !t.is_empty())
            .unwrap_or(base)
    }

    pub fn name_in(&self, language: &str) -> &str {
        self.text(language, |t| &t.name, &self.name)
    }

    pub fn summary_in(&self, language: &str) -> &str {
        self.text(language, |t| &t.summary, &self.summary)
    }

    pub fn description_in(&self, language: &str) -> &str {
        self.text(language, |t| &t.description, &self.description)
    }

    fn check(&self) -> Result<(), String> {
        let wrong = |what: &str| Err(format!("{INDEX_FILE}: {}: {what}", self.id));
        if !valid_id(&self.id) {
            return Err(format!("{INDEX_FILE}: the package ID {:?} is not valid", self.id));
        }
        if self.name.trim().is_empty() || self.name.chars().count() > 80 {
            return wrong("the name");
        }
        if version(&self.version).is_none() {
            return wrong("the version");
        }
        if !self.studio.is_empty() && version(&self.studio).is_none() {
            return wrong("the Studio version");
        }
        if self.summary.chars().count() > MAX_SUMMARY || self.description.chars().count() > MAX_DESCRIPTION {
            return wrong("the text is too long");
        }
        if !self.url.starts_with("https://") || self.url.contains(char::is_whitespace) {
            return wrong("the address must be https");
        }
        if !self.homepage.is_empty() && !self.homepage.starts_with("https://") {
            return wrong("the homepage must be https");
        }
        if self.size == 0 || self.size > MAX_DOWNLOAD {
            return wrong("the size");
        }
        if self.sha256.len() != 64 || !self.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return wrong("the SHA-256");
        }
        Ok(())
    }
}

impl Index {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let index: Self = serde_json::from_slice(bytes).map_err(|e| format!("{INDEX_FILE}: {e}"))?;
        if index.format != FORMAT {
            return Err(procerion_i18n::format(
                "The extension catalog has format {}, and this Studio reads format {}. Update Studio.",
                &[&index.format.to_string(), &FORMAT.to_string()],
            ));
        }
        index.check()?;
        Ok(index)
    }

    pub fn check(&self) -> Result<(), String> {
        if self.packages.len() > MAX_PACKAGES {
            return Err(format!("{INDEX_FILE}: more than {MAX_PACKAGES} packages"));
        }
        let mut ids = std::collections::BTreeSet::new();
        for offer in &self.packages {
            offer.check()?;
            if !ids.insert(&offer.id) {
                return Err(format!("{INDEX_FILE}: {} is there twice", offer.id));
            }
        }
        Ok(())
    }
}

/// A package ID that can be a folder's name.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && !id.starts_with('.')
        && !id.ends_with('.')
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

pub fn sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

/// `1.2.3` as numbers; `None` for anything else.
pub fn version(text: &str) -> Option<[u64; 3]> {
    let mut parts = [0; 3];
    let mut words = text.split('.');
    for part in &mut parts {
        let word = words.next()?;
        if word.is_empty() || !word.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *part = word.parse().ok()?;
    }
    words.next().is_none().then_some(parts)
}

/// Whether version `a` is newer than `b`; versions that cannot be read are never newer.
pub fn newer(a: &str, b: &str) -> bool {
    match (version(a), version(b)) {
        (Some(a), Some(b)) => a.cmp(&b) == Ordering::Greater,
        _ => false,
    }
}

/// Whether the file is a program or a script, by its first bytes: a zip made on Windows has
/// no modes, and a package's tools must run on Linux and macOS too.
#[cfg(any(unix, test))]
pub(crate) fn is_program(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x7fELF")
        || bytes.starts_with(b"#!")
        || bytes.starts_with(&[0xcf, 0xfa, 0xed, 0xfe])
        || bytes.starts_with(&[0xca, 0xfe, 0xba, 0xbe])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer() -> Offer {
        Offer {
            id: "org.example.pump".into(),
            name: "Pump".into(),
            version: "1.2.0".into(),
            category: "plc".into(),
            url: "https://example.org/pump.zip".into(),
            size: 10,
            sha256: sha256(b"0123456789"),
            ..Default::default()
        }
    }

    #[test]
    fn versions_are_compared_by_number() {
        assert!(newer("0.10.0", "0.9.9"));
        assert!(!newer("0.9.9", "0.9.9"));
        assert!(!newer("latest", "0.9.9"));
        assert!(!newer("1.0.0", "4.x"));
        assert_eq!(version("1.2"), None);
        assert_eq!(version("1.2.3.4"), None);
    }

    #[test]
    fn a_catalog_is_read_back_and_a_wrong_one_refused() {
        let index = Index { format: 1, packages: vec![offer()] };
        let text = serde_json::to_vec(&index).unwrap();
        assert_eq!(Index::parse(&text).unwrap(), index);
        // A later catalog may tell more than this Studio knows.
        let mut value: serde_json::Value = serde_json::from_slice(&text).unwrap();
        value["packages"][0]["rating"] = 5.into();
        assert!(Index::parse(value.to_string().as_bytes()).is_ok());
        type Change = fn(&mut Offer);
        let wrong: [Change; 7] = [
            |o| o.id = "../pump".into(),
            |o| o.id = ".pump".into(),
            |o| o.url = "http://example.org/pump.zip".into(),
            |o| o.homepage = "file:///c:/".into(),
            |o| o.sha256 = "12".into(),
            |o| o.size = MAX_DOWNLOAD + 1,
            |o| o.version = "new".into(),
        ];
        for change in wrong {
            let mut offer = offer();
            change(&mut offer);
            assert!(Index { format: 1, packages: vec![offer.clone()] }.check().is_err(), "{offer:?}");
        }
        assert!(Index { format: 1, packages: vec![offer(), offer()] }.check().is_err());
        assert!(Index::parse(br#"{"format": 2, "packages": []}"#).is_err());
    }

    #[test]
    fn programs_are_known_by_their_first_bytes() {
        assert!(is_program(b"#!/bin/sh\n") && is_program(b"\x7fELF\x02"));
        assert!(!is_program(b"MZ") && !is_program(b""));
    }

    /// Every package of the public repositories tells the catalog what it is, in four languages.
    #[test]
    fn the_shipped_extensions_describe_themselves() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
        for package in crate::RuntimeCatalog::discover(&root).packages {
            let file = package.directory.join(INFO_FILE);
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            let info = Info::parse(&text).unwrap();
            assert!(CATEGORIES.contains(&info.category.as_str()), "{}", package.id);
            assert!(!info.publisher.is_empty() && !info.license.is_empty(), "{}", package.id);
            assert!(!info.icon.is_empty(), "{}", package.id);
            for language in ["nb", "de", "fr"] {
                assert_ne!(info.summary_in(language), info.summary, "{} {language}", package.id);
            }
            let offer = Offer::new(&package, &info, "https://example.org/x.zip", b"x");
            offer.check().unwrap();
            assert!(!offer.description.is_empty(), "{}", package.id);
        }
    }
}
