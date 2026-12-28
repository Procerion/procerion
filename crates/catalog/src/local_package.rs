//! Bounded passive inspection and local installation of schema-1 package folders.
use crate::{RuntimeCatalog, RuntimePackage};
use std::{
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// A package has its programs for every platform, so it is larger than one computer needs.
const MAX_BYTES: usize = 256 * 1024 * 1024;
const MAX_FILES: usize = 512;
static NEXT: AtomicU64 = AtomicU64::new(1);

pub struct Candidate {
    pub package: RuntimePackage,
    pub source: PathBuf,
    pub total_bytes: usize,
    pub executable_ready: Result<(), String>,
    /// What the package tells the extension page (`store.toml`).
    pub info: crate::store::Info,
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
        Self::from_files(files, total_bytes, source)
    }
    /// A package as a zip with one folder, as the releases have it.
    pub fn inspect_zip(file: &Path) -> Result<Self, String> {
        if !regular_metadata(file)?.is_file() {
            return Err(procerion_i18n::tr("Choose a regular file").into());
        }
        let bytes = fs::read(file).map_err(|e| e.to_string())?;
        Self::from_zip(&bytes, file)
    }
    pub fn from_zip(bytes: &[u8], source: &Path) -> Result<Self, String> {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
        if archive.len() > 1024 {
            return Err(procerion_i18n::tr("Too many entries in the package folder").into());
        }
        let mut files: Vec<(PathBuf, Vec<u8>)> = Vec::new();
        let mut total_bytes = 0;
        let mut top: Option<std::ffi::OsString> = None;
        for at in 0..archive.len() {
            let mut entry = archive.by_index(at).map_err(|e| e.to_string())?;
            let name = entry.name().map_err(|e| e.to_string())?.replace('\\', "/");
            let path = Path::new(&name);
            // Only plain names: no root, drive, `..` or link out of the folder.
            if name.contains(':') || !path.components().all(|c| matches!(c, Component::Normal(_))) || entry.is_symlink() {
                return Err(procerion_i18n::format("The package has a file outside its folder: {}", &[&name]));
            }
            if entry.is_dir() {
                continue;
            }
            let mut parts = path.components();
            let first = parts.next().map(|c| c.as_os_str().to_owned());
            let inside = parts.as_path().to_owned();
            if inside.as_os_str().is_empty() || top.as_ref().is_some_and(|t| Some(t) != first.as_ref()) {
                return Err(procerion_i18n::tr("The zip must have one folder with package.toml in it").into());
            }
            top = first;
            if files.len() >= MAX_FILES {
                return Err(procerion_i18n::tr("The package exceeds 512 files or 256 MiB").into());
            }
            let mut bytes = Vec::new();
            (&mut entry)
                .take((MAX_BYTES - total_bytes + 1) as u64)
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            total_bytes += bytes.len();
            if total_bytes > MAX_BYTES {
                return Err(procerion_i18n::tr("The package exceeds 512 files or 256 MiB").into());
            }
            if files.iter().any(|(p, _)| p == &inside) {
                return Err(procerion_i18n::format("The package has a file twice: {}", &[&name]));
            }
            files.push((inside, bytes));
        }
        Self::from_files(files, total_bytes, source.to_owned())
    }
    fn from_files(files: Vec<(PathBuf, Vec<u8>)>, total_bytes: usize, source: PathBuf) -> Result<Self, String> {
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
        let info = files
            .iter()
            .find(|(p, _)| p == Path::new(crate::store::INFO_FILE))
            .and_then(|(_, bytes)| std::str::from_utf8(bytes).ok())
            .and_then(|text| crate::store::Info::parse(text).ok())
            .unwrap_or_default()
            .or_from(&package);
        Ok(Self {
            info,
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
        self.put(root, false)
    }
    /// Installs the package, in place of the version of it that is there. The old one stays
    /// until the new one is written, and comes back when it cannot be put in place.
    pub fn install_over(&self, root: &Path) -> Result<PathBuf, String> {
        self.put(root, true)
    }
    fn put(&self, root: &Path, replace: bool) -> Result<PathBuf, String> {
        if !crate::store::valid_id(&self.package.id) {
            return Err(procerion_i18n::tr("Invalid package ID for installation").into());
        }
        if root.exists() {
            regular_metadata(root)?;
        }
        fs::create_dir_all(root).map_err(|e| e.to_string())?;
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        let destination = root.join(&self.package.id);
        let installed = RuntimeCatalog::discover(&root).packages.into_iter().find(|p| p.id == self.package.id);
        // The installed one lies in the folder with its ID; anything else is not ours to touch.
        let old = match installed {
            Some(old) if replace && old.directory == destination => true,
            Some(_) => return Err(procerion_i18n::tr("The package ID is already installed.").into()),
            None if destination.exists() => {
                return Err(procerion_i18n::tr("The installation folder already exists; nothing is overwritten").into());
            }
            None => false,
        };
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
                    || crate::store::is_program(bytes)
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
                        .map_err(|e| e.to_string())?;
                }
            }
            // Rename publishes only a complete package. No package process is executed.
            if old {
                let aside = move_aside(&destination, &root)?;
                if let Err(error) = fs::rename(&staging, &destination) {
                    let _ = fs::rename(&aside, &destination);
                    return Err(error.to_string());
                }
                let _ = fs::remove_dir_all(&aside);
                return Ok(destination);
            }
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
/// Moves a package's folder out of the way, which fails while one of its programs runs.
fn move_aside(folder: &Path, root: &Path) -> Result<PathBuf, String> {
    let aside = root.join(format!(".removed-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    fs::rename(folder, &aside).map_err(|e| {
        procerion_i18n::format(
            "The extension is in use. Close its windows and the scope views that use it, and try again. ({})",
            &[&e.to_string()],
        )
    })?;
    Ok(aside)
}
/// Removes an installed package: the folder with its ID straight below `root`, nothing else.
pub fn uninstall(package: &RuntimePackage, root: &Path) -> Result<(), String> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let folder = package.directory.canonicalize().map_err(|e| e.to_string())?;
    let ours = folder.parent() == Some(root.as_path())
        && folder.file_name().is_some_and(|n| n.to_str() == Some(package.id.as_str()))
        && crate::store::valid_id(&package.id);
    if !ours || !regular_metadata(&package.directory)?.is_dir() {
        return Err(procerion_i18n::tr("Only a package in the package folder, in the folder with its ID, can be removed").into());
    }
    let aside = move_aside(&folder, &root)?;
    let _ = fs::remove_dir_all(aside);
    Ok(())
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
                return Err(procerion_i18n::tr("The package exceeds 512 files or 256 MiB").into());
            }
            let mut bytes = Vec::new();
            fs::File::open(&path)
                .map_err(|e| e.to_string())?
                .take((MAX_BYTES - *total + 1) as u64)
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            *total += bytes.len();
            if *total > MAX_BYTES {
                return Err(procerion_i18n::tr("The package exceeds 512 files or 256 MiB").into());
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
    fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write;
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, bytes) in entries {
            writer.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            writer.write_all(bytes).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }
    fn manifest(version: &str) -> String {
        format!("schema_version=1\nid='org.example.test'\nname='Test'\nversion='{version}'\nkind='runtime'\nstatus='metadata-only'\n")
    }
    #[test]
    fn a_zip_is_installed_updated_and_removed() {
        let temp = Temp::new();
        let root = temp.0.join("installed");
        let package = |version: &str, extra: &str| {
            let bytes = zip(&[
                ("org.example.test/package.toml", manifest(version).as_bytes()),
                ("org.example.test/store.toml", b"summary = 'A test'\ncategory = 'plc'\n"),
                (extra, b"content"),
            ]);
            Candidate::from_zip(&bytes, Path::new("test.zip")).unwrap()
        };
        let old = package("1.0.0", "org.example.test/bin/old.txt");
        assert_eq!(old.info.summary, "A test");
        let folder = old.install(&root).unwrap();
        assert!(folder.join("bin/old.txt").is_file());
        let new = package("1.1.0", "org.example.test/bin/new.txt");
        assert!(new.install(&root).is_err());
        new.install_over(&root).unwrap();
        assert!(folder.join("bin/new.txt").is_file() && !folder.join("bin/old.txt").exists());
        let found = RuntimeCatalog::discover(&root).packages;
        assert_eq!(found[0].version, "1.1.0");
        // Only below the folder packages are installed in.
        assert!(uninstall(&found[0], &temp.0).is_err());
        uninstall(&found[0], &root).unwrap();
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    }
    #[test]
    fn a_zip_cannot_write_outside_its_folder() {
        let good = manifest("1.0.0");
        for name in ["org.example.test/../../evil", "/evil", "C:/evil", "other/evil", "evil", "org.example.test/..\\evil"] {
            let bytes = zip(&[("org.example.test/package.toml", good.as_bytes()), (name, b"x")]);
            assert!(Candidate::from_zip(&bytes, Path::new("test.zip")).is_err(), "{name}");
        }
        assert!(Candidate::from_zip(b"no zip", Path::new("test.zip")).is_err());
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
