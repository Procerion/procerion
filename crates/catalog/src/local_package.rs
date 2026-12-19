//! Bounded passive inspection and local installation of schema-1 package folders.
use crate::{RuntimeCatalog, RuntimePackage};
use std::{
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_FILES: usize = 512;
static NEXT: AtomicU64 = AtomicU64::new(1);

pub struct Candidate {
    pub package: RuntimePackage,
    pub source: PathBuf,
    pub total_bytes: usize,
    pub executable_ready: Result<(), String>,
    files: Vec<(PathBuf, Vec<u8>)>,
}
fn regular_metadata(path: &Path) -> Result<fs::Metadata, String> {
    let metadata = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    let linked = metadata.file_type().is_symlink();
    #[cfg(windows)]
    let linked = {
        use std::os::windows::fs::MetadataExt;
        linked || metadata.file_attributes() & 0x400 != 0
    };
    if linked {
        return Err(procerion_i18n::format("Links/junctions are not allowed: {}", &[&(path.display()).to_string()]));
    }
    Ok(metadata)
}
impl Candidate {
    pub fn inspect(manifest: &Path) -> Result<Self, String> {
        if manifest.file_name().is_none_or(|n| n != "package.toml") {
            return Err(procerion_i18n::tr("Choose package.toml in its own package folder").into());
        }
        if !regular_metadata(manifest)?.is_file() {
            return Err(procerion_i18n::tr("The manifest must be a regular file").into());
        }
        let source = manifest.parent().ok_or(procerion_i18n::tr("The package folder is missing"))?;
        if !regular_metadata(source)?.is_dir() {
            return Err(procerion_i18n::tr("The package folder is invalid").into());
        }
        let source = source.canonicalize().map_err(|e| e.to_string())?;
        let mut files = Vec::new();
        let mut total_bytes = 0;
        collect(&source, &source, 0, &mut total_bytes, &mut files, &mut 0)?;
        let manifest = files
            .iter()
            .find(|(p, _)| p == Path::new("package.toml"))
            .ok_or(procerion_i18n::tr("The manifest is missing"))?;
        if manifest.1.len() > 2 * 1024 * 1024 {
            return Err(procerion_i18n::tr("The manifest exceeds 2 MiB").into());
        }
        let mut package = RuntimePackage::parse(
            std::str::from_utf8(&manifest.1).map_err(|_| procerion_i18n::tr("The manifest requires UTF-8"))?,
        )?;
        // Schema 1 discovery uses one installed directory per package ID.
        if package.id.starts_with('.')
            || !Path::new(&package.id)
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
        {
            return Err(procerion_i18n::tr("The package ID cannot be used as an installation folder").into());
        }
        package.directory = source.clone();
        for path in package.executables.values() {
            let path = Path::new(path);
            if path.as_os_str().is_empty()
                || !path.components().all(|c| matches!(c, Component::Normal(_)))
            {
                return Err(procerion_i18n::tr("The executable path must be relative and inside the package").into());
            }
        }
        let executable_ready = package
            .executables
            .get(std::env::consts::OS)
            .ok_or_else(|| procerion_i18n::tr("No adapter for this operating system").into())
            .and_then(|p| {
                if files.iter().any(|(file, _)| file == Path::new(p)) {
                    Ok(())
                } else {
                    Err(procerion_i18n::tr("The adapter file is missing. Build or install the right package first.").into())
                }
            });
        Ok(Self {
            package,
            source,
            total_bytes,
            files,
            executable_ready,
        })
    }
    pub fn file_count(&self) -> usize {
        self.files.len()
    }
    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.files.iter().map(|(p, _)| p.as_path())
    }
    pub fn install(&self, root: &Path) -> Result<PathBuf, String> {
        if self.package.id.is_empty()
            || self.package.id.starts_with('.')
            || !self
                .package
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        {
            return Err(procerion_i18n::tr("Invalid package ID for installation").into());
        }
        if root.exists() {
            regular_metadata(root)?;
        }
        fs::create_dir_all(root).map_err(|e| e.to_string())?;
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        if RuntimeCatalog::discover(&root)
            .packages
            .iter()
            .any(|p| p.id == self.package.id)
        {
            return Err(procerion_i18n::tr("The package ID is already installed. Updating/overwriting is not available yet.").into());
        }
        let destination = root.join(&self.package.id);
        if destination.exists() {
            return Err(procerion_i18n::tr("The installation folder already exists; nothing is overwritten").into());
        }
        let staging = root.join(format!(
            ".install-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&staging).map_err(|e| e.to_string())?;
        let result = (|| {
            for (relative, bytes) in &self.files {
                let path = staging.join(relative);
                fs::create_dir_all(path.parent().ok_or(procerion_i18n::tr("Invalid file path"))?)
                    .map_err(|e| e.to_string())?;
                fs::write(&path, bytes).map_err(|e| e.to_string())?;
                #[cfg(unix)]
                if self
                    .package
                    .executables
                    .values()
                    .any(|p| Path::new(p) == relative)
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
                        .map_err(|e| e.to_string())?;
                }
            }
            // Rename publishes only a complete package. No package process is executed.
            if destination.exists() {
                return Err(procerion_i18n::tr("The package was installed by another process; try again").into());
            }
            fs::rename(&staging, &destination).map_err(|e| e.to_string())?;
            Ok(destination)
        })();
        if result.is_err()
            && staging.parent() == Some(root.as_path())
            && staging
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with(".install-"))
        {
            let _ = fs::remove_dir_all(&staging);
        }
        result
    }
}
fn collect(
    root: &Path,
    directory: &Path,
    depth: usize,
    total: &mut usize,
    files: &mut Vec<(PathBuf, Vec<u8>)>,
    visited: &mut usize,
) -> Result<(), String> {
    if depth > 12 {
        return Err(procerion_i18n::tr("The package has too many folder levels").into());
    }
    let mut entries: Vec<_> = fs::read_dir(directory)
        .map_err(|e| e.to_string())?
        .take(1025)
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    *visited += entries.len();
    if *visited > 1024 {
        return Err(procerion_i18n::tr("Too many entries in the package folder").into());
    }
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let metadata = regular_metadata(&path)?;
        if metadata.is_dir() {
            collect(root, &path, depth + 1, total, files, visited)?;
        } else if metadata.is_file() {
            if files.len() >= MAX_FILES || metadata.len() > (MAX_BYTES - *total) as u64 {
                return Err(procerion_i18n::tr("The package exceeds 512 files or 64 MiB").into());
            }
            let mut bytes = Vec::new();
            fs::File::open(&path)
                .map_err(|e| e.to_string())?
                .take((MAX_BYTES - *total + 1) as u64)
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            *total += bytes.len();
            if *total > MAX_BYTES {
                return Err(procerion_i18n::tr("The package exceeds 64 MiB").into());
            }
            files.push((
                path.strip_prefix(root).map_err(|e| e.to_string())?.into(),
                bytes,
            ));
        } else {
            return Err(procerion_i18n::tr("The package can only contain regular files and folders").into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "procerion-install-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let temp = std::env::temp_dir().canonicalize().unwrap();
            let path = self.0.canonicalize().unwrap();
            assert!(
                path.starts_with(&temp)
                    && path
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("procerion-install-test-")
            );
            let _ = fs::remove_dir_all(path);
        }
    }
    fn source(root: &Path, id: &str) -> PathBuf {
        let dir = root.join("source");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("package.toml"), format!("schema_version=1\nid='{id}'\nname='Test'\nversion='1.0.0'\nkind='runtime'\nstatus='metadata-only'\n")).unwrap();
        fs::write(dir.join("README.md"), "Previewed content").unwrap();
        dir
    }
    #[test]
    fn installation_uses_previewed_snapshot_and_never_overwrites() {
        let temp = Temp::new();
        let dir = source(&temp.0, "org.example.test");
        let candidate = Candidate::inspect(&dir.join("package.toml")).unwrap();
        fs::write(dir.join("README.md"), "Changed after preview").unwrap();
        let root = temp.0.join("installed");
        let installed = candidate.install(&root).unwrap();
        assert_eq!(
            fs::read_to_string(installed.join("README.md")).unwrap(),
            "Previewed content"
        );
        assert_eq!(RuntimeCatalog::discover(&root).packages.len(), 1);
        assert!(candidate.install(&root).is_err());
    }
    #[test]
    fn traversal_ids_and_executable_paths_are_rejected() {
        let temp = Temp::new();
        let dir = source(&temp.0, "..");
        assert!(Candidate::inspect(&dir.join("package.toml")).is_err());
        let text = fs::read_to_string(dir.join("package.toml"))
            .unwrap()
            .replace("id='..'", "id='valid'")
            + "\n[executables]\nwindows='../outside.exe'\n";
        fs::write(dir.join("package.toml"), text).unwrap();
        assert!(Candidate::inspect(&dir.join("package.toml")).is_err());
    }
    #[test]
    fn oversized_package_is_rejected_without_reading_the_file() {
        let temp = Temp::new();
        let dir = source(&temp.0, "valid");
        fs::File::create(dir.join("large.bin"))
            .unwrap()
            .set_len(MAX_BYTES as u64 + 1)
            .unwrap();
        assert!(Candidate::inspect(&dir.join("package.toml")).is_err());
    }
    #[test]
    fn incomplete_staging_folders_are_not_discovered() {
        let temp = Temp::new();
        let dir = temp.0.join(".install-test");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("package.toml"), "invalid").unwrap();
        let catalog = RuntimeCatalog::discover(&temp.0);
        assert!(catalog.packages.is_empty());
        assert!(catalog.warnings.is_empty());
    }
}
