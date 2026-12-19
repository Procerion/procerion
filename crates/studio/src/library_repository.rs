//! Passive local ST library packages. Installation never executes code or contacts a runtime.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
#[cfg(test)]
#[path = "library_tests.rs"]
mod tests;
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
#[cfg(test)]
pub fn hash_for_test(bytes: &[u8]) -> String {
    hash(bytes)
}
fn digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}
fn identity(id: &str, version: &str) -> Result<(), String> {
    if id.len() > 120
        || !id.contains('.')
        || !id.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
    {
        return Err("Library ID must be a lowercase dotted identifier".into());
    }
    let parts: Vec<_> = version.split('.').collect();
    if parts.len() != 3
        || parts.iter().any(|part| {
            part.is_empty()
                || part.len() > 6
                || !part.bytes().all(|b| b.is_ascii_digit())
                || (part.len() > 1 && part.starts_with('0'))
        })
    {
        return Err("Library version must be major.minor.patch".into());
    }
    Ok(())
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Export {
    pub name: String,
    pub file: String,
    pub sha256: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema_version: u32,
    pub id: String,
    pub version: String,
    pub name: String,
    pub namespace: String,
    pub compiler: String,
    pub license: String,
    pub description: String,
    pub exports: Vec<Export>,
    /// Other libraries its blocks use (Studio 0.999.316): each by id and the lowest version that
    /// suits; Add puts in those the target lacks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<Requirement>,
}
/// A library another one needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Requirement {
    pub id: String,
    /// The lowest version that suits; a newer one with the same major version (the same minor
    /// version before 1.0) suits too.
    pub version: String,
}
impl Requirement {
    /// Whether `version` of the library meets the requirement.
    pub fn met_by(&self, version: &str) -> bool {
        let key = |v: &str| v.split('.').map(|p| p.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
        let (have, want) = (key(version), key(&self.version));
        let series = |v: &[u32]| if v.first() == Some(&0) { v.get(..2).unwrap_or(v).to_vec() } else { v.get(..1).unwrap_or(v).to_vec() };
        have >= want && series(&have) == series(&want)
    }
}
#[derive(Clone, Debug)]
pub struct Package {
    pub manifest: Manifest,
    pub sources: Vec<String>,
    pub sha256: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lock {
    pub id: String,
    pub version: String,
    pub namespace: String,
    pub license: String,
    pub package_sha256: String,
    pub source_sha256: String,
}
impl Lock {
    pub fn validate(&self, source: &str) -> Result<(), String> {
        identity(&self.id, &self.version)?;
        if self.namespace.is_empty()
            || self.license.is_empty()
            || !digest(&self.package_sha256)
            || !digest(&self.source_sha256)
            || hash(source.as_bytes()) != self.source_sha256
        {
            return Err(format!(
                "Library {} {} snapshot integrity mismatch",
                self.id, self.version
            ));
        }
        Ok(())
    }
}
fn read_bounded(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > max {
        return Err("Library file exceeds size limit".into());
    }
    Ok(bytes)
}
fn relative(file: &str) -> Result<(), String> {
    if file.is_empty()
        || file.contains(['\\', ':'])
        || Path::new(file)
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err("Library source must use a relative child path".into());
    }
    Ok(())
}
pub fn read(path: &Path) -> Result<Package, String> {
    let bytes = read_bounded(path, 64 * 1024)?;
    let manifest: Manifest =
        toml::from_str(std::str::from_utf8(&bytes).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    identity(&manifest.id, &manifest.version)?;
    if !["strucpp-0.7.0", "strucpp-0.8.1"].contains(&manifest.compiler.as_str()) {
        return Err("This library requires an unsupported compiler profile".into());
    }
    if manifest.schema_version != 1
        || manifest.exports.is_empty()
        || manifest.exports.len() > 16
        || manifest.name.is_empty()
        || manifest.name.len() > 120
        || manifest.description.len() > 2000
        || manifest.license.is_empty()
        || manifest.license.len() > 120
        || manifest.namespace.len() > 120
        || !manifest
            .namespace
            .split('.')
            .all(|part| crate::add_device::valid_name(part, &[]).is_ok())
    {
        return Err("Unsupported or invalid library manifest".into());
    }
    if manifest.requires.len() > 16 {
        return Err("A library requires at most 16 others".into());
    }
    for (i, required) in manifest.requires.iter().enumerate() {
        identity(&required.id, &required.version)?;
        if required.id == manifest.id || manifest.requires[..i].iter().any(|r| r.id == required.id) {
            return Err("Invalid library requirement".into());
        }
    }
    let root = path
        .parent()
        .ok_or("Missing library directory")?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let mut names = Vec::new();
    let mut files = Vec::new();
    let mut sources = Vec::new();
    for export in &manifest.exports {
        crate::add_device::valid_name(&export.name, &names)?;
        names.push(export.name.clone());
        relative(&export.file)?;
        if files.contains(&export.file) {
            return Err("Duplicate library source file".into());
        }
        files.push(export.file.clone());
        let file = root
            .join(&export.file)
            .canonicalize()
            .map_err(|e| e.to_string())?;
        if !file.starts_with(&root) {
            return Err("Library source escapes package directory".into());
        }
        let bytes = read_bounded(&file, 256 * 1024)?;
        if !digest(&export.sha256) || hash(&bytes) != export.sha256 {
            return Err(format!("Source hash mismatch: {}", export.file));
        }
        let source = String::from_utf8(bytes).map_err(|e| e.to_string())?;
        if !crate::build_diagnostics::preflight(&source).is_empty() {
            return Err("Library source contains incomplete declarations".into());
        }
        let tokens = st_language::lex(&source, st_language::Dialect::Portable);
        let words: Vec<_> = tokens
            .iter()
            .filter(|token| {
                matches!(
                    token.kind,
                    st_language::Kind::Keyword | st_language::Kind::Identifier
                )
            })
            .map(|token| &source[token.bytes.clone()])
            .collect();
        // One FUNCTION_BLOCK or (Studio 0.999.178) one FUNCTION per export.
        let pou = |word: &str| word.eq_ignore_ascii_case("FUNCTION_BLOCK") || word.eq_ignore_ascii_case("FUNCTION");
        if words.len() < 3
            || !pou(words[0])
            || !words[1].eq_ignore_ascii_case(&export.name)
            || words.iter().filter(|word| pou(word)).count() != 1
            || words.iter().any(|word| {
                ["PROGRAM", "CONFIGURATION", "TYPE"]
                    .iter()
                    .any(|x| word.eq_ignore_ascii_case(x))
            })
        {
            return Err("Schema 1 exports must contain one named ST FUNCTION_BLOCK or FUNCTION each".into());
        }
        sources.push(source);
    }
    let encoded = serde_json::to_vec(&(&manifest, &sources)).map_err(|e| e.to_string())?;
    Ok(Package {
        manifest,
        sources,
        sha256: hash(&encoded),
    })
}
impl Package {
    pub fn lock(&self, index: usize) -> Lock {
        Lock {
            id: self.manifest.id.clone(),
            version: self.manifest.version.clone(),
            namespace: self.manifest.namespace.clone(),
            license: self.manifest.license.clone(),
            package_sha256: self.sha256.clone(),
            source_sha256: self.manifest.exports[index].sha256.clone(),
        }
    }
    pub fn install(&self, root: &Path) -> Result<PathBuf, String> {
        let parent = root.join(&self.manifest.id).join(&self.manifest.version);
        fs::create_dir_all(&parent).map_err(|e| e.to_string())?;
        if fs::read_dir(&parent)
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .any(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                !name.starts_with('.') && name != self.sha256
            })
        {
            return Err(
                "This version is already installed with different content; publish a new version"
                    .into(),
            );
        }
        let target = parent.join(&self.sha256);
        if target.exists() {
            let existing = read(&target.join("library.toml"))?;
            if existing.sha256 != self.sha256 {
                return Err("Installed library integrity mismatch".into());
            }
            return Ok(target);
        }
        let temp = parent.join(format!(
            ".install-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|e| e.to_string())?
                .as_nanos()
        ));
        fs::create_dir(&temp).map_err(|e| e.to_string())?;
        let result = (|| {
            fs::write(
                temp.join("library.toml"),
                toml::to_string(&self.manifest).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            for (export, source) in self.manifest.exports.iter().zip(&self.sources) {
                let file = temp.join(&export.file);
                fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
                fs::write(file, source).map_err(|e| e.to_string())?;
            }
            if read(&temp.join("library.toml"))?.sha256 != self.sha256 {
                return Err("Staged library integrity mismatch".into());
            }
            fs::rename(&temp, &target).map_err(|e| e.to_string())?;
            Ok(target)
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(&temp);
        }
        result
    }
}
/// Whether a verified export is a FUNCTION rather than a FUNCTION_BLOCK (Studio 0.999.178).
pub fn is_function(source: &str) -> bool {
    st_language::lex(source, st_language::Dialect::Portable)
        .iter()
        .find(|token| matches!(token.kind, st_language::Kind::Keyword | st_language::Kind::Identifier))
        .is_some_and(|token| source[token.bytes.clone()].eq_ignore_ascii_case("FUNCTION"))
}
impl Package {
    /// The project object kind of export `index`.
    pub fn export_kind(&self, index: usize) -> crate::objects::Kind {
        if self.sources.get(index).is_some_and(|source| is_function(source)) {
            crate::objects::Kind::Function
        } else {
            crate::objects::Kind::FunctionBlock
        }
    }
}
pub fn installed(root: &Path) -> Result<Vec<Package>, String> {
    if !root.exists() {
        return Ok(vec![]);
    }
    let mut packages = Vec::new();
    for id in fs::read_dir(root).map_err(|e| e.to_string())?.take(129) {
        for version in fs::read_dir(id.map_err(|e| e.to_string())?.path())
            .map_err(|e| e.to_string())?
            .take(65)
        {
            for digest in fs::read_dir(version.map_err(|e| e.to_string())?.path())
                .map_err(|e| e.to_string())?
                .take(65)
            {
                let path = digest.map_err(|e| e.to_string())?.path();
                if path
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with('.'))
                {
                    continue;
                }
                let package = read(&path.join("library.toml"))?;
                if path.file_name().and_then(|x| x.to_str()) != Some(&package.sha256) {
                    return Err("Repository hash directory mismatch".into());
                }
                packages.push(package);
                if packages.len() > 128 {
                    return Err("Repository exceeds 128 versions".into());
                }
            }
        }
    }
    packages.sort_by(|a, b| {
        (&a.manifest.name, &a.manifest.version, &a.sha256).cmp(&(
            &b.manifest.name,
            &b.manifest.version,
            &b.sha256,
        ))
    });
    Ok(packages)
}
