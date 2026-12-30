//! The user's own templates (Studio 0.999.208): a folder Studio reads beside the built-in
//! templates, «Save as template» from the open project, and template packages
//! (`.procerion-template`) to send to another Procerion user, who installs them into their
//! own folder. Templates stay data: nothing in a package is run, and every file is checked
//! against the package's list (path and SHA-256) before the template is put in place.
use crate::project_templates::{Origin, Template};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};

/// The file extension of a template package.
pub const EXTENSION: &str = "procerion-template";
/// The list of files first in a package.
const PACKAGE_MANIFEST: &str = "procerion-template.toml";
const FORMAT: u32 = 1;
const MAX_FILES: usize = 256;
const MAX_TOTAL_BYTES: u64 = 96 * 1024 * 1024;
const MAX_PICTURE_BYTES: u64 = 8 * 1024 * 1024;
/// The longest name, description and category Save as template takes.
pub const MAX_NAME: usize = 80;
pub const MAX_DESCRIPTION: usize = 400;
pub const MAX_CATEGORY: usize = 60;

/// The user's template folder: `PROCERION_TEMPLATES`, else Documents/Procerion/Templates in
/// the home folder.
pub fn folder() -> Option<PathBuf> {
    if let Some(folder) = std::env::var_os("PROCERION_TEMPLATES").filter(|f| !f.is_empty()) {
        return Some(folder.into());
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    Some(
        PathBuf::from(home)
            .join("Documents")
            .join("Procerion")
            .join("Templates"),
    )
}

/// The folders Studio reads templates from: the built-in ones, then the user's.
pub fn roots() -> Vec<(PathBuf, Origin)> {
    let mut roots = vec![(PathBuf::from("templates"), Origin::BuiltIn)];
    if let Some(folder) = folder() {
        roots.push((folder, Origin::User));
    }
    roots
}

/// Opens a folder in the file manager, creating it first.
pub fn reveal(folder: &Path) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program)
        .arg(folder)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// What Save as template asks for.
#[derive(Clone, Debug, Default)]
pub struct Details {
    pub name: String,
    pub description: String,
    pub category: String,
    /// One line each on the template's card.
    pub highlights: Vec<String>,
    /// A PNG for the card, copied into the template.
    pub cover: Option<PathBuf>,
}

impl Details {
    /// What is wrong with the details, if anything.
    pub fn problem(&self) -> Option<String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Some("The template needs a name.".into());
        }
        if name.chars().count() > MAX_NAME {
            return Some(format!("The name is longer than {MAX_NAME} characters."));
        }
        if self.description.trim().chars().count() > MAX_DESCRIPTION {
            return Some(format!(
                "The description is longer than {MAX_DESCRIPTION} characters."
            ));
        }
        if self.category.trim().chars().count() > MAX_CATEGORY {
            return Some(format!(
                "The category is longer than {MAX_CATEGORY} characters."
            ));
        }
        let lines = self.lines();
        if lines.len() > 12 || lines.iter().any(|line| line.chars().count() > 160) {
            return Some("At most 12 highlights of at most 160 characters each.".into());
        }
        if let Some(cover) = &self.cover {
            if let Err(error) = check_picture(cover) {
                return Some(error);
            }
        }
        None
    }

    /// The highlights without empty lines.
    pub fn lines(&self) -> Vec<String> {
        self.highlights
            .iter()
            .map(|line| line.trim().to_owned())
            .filter(|line| !line.is_empty())
            .collect()
    }
}

fn check_picture(path: &Path) -> Result<(), String> {
    let size = std::fs::metadata(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .len();
    if size > MAX_PICTURE_BYTES {
        return Err("The picture is larger than 8 MiB.".into());
    }
    let format = image::ImageReader::open(path)
        .and_then(|reader| reader.with_guessed_format())
        .map_err(|e| e.to_string())?
        .format();
    if format != Some(image::ImageFormat::Png) {
        return Err("The picture must be a PNG file.".into());
    }
    let (width, height) = image::image_dimensions(path).map_err(|e| e.to_string())?;
    if width > 4096 || height > 4096 {
        return Err("The picture is larger than 4096 × 4096 pixels.".into());
    }
    Ok(())
}

/// Lower-case letters, digits and hyphens from `text`, at most 40, for folder names and ids.
pub fn slug(text: &str) -> String {
    let mut slug = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'æ' => 'e',
            'ø' => 'o',
            'å' | 'ä' | 'à' | 'á' => 'a',
            'ö' | 'ó' => 'o',
            'ü' | 'ú' => 'u',
            'é' | 'è' => 'e',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
        if slug.len() >= 40 {
            break;
        }
    }
    let slug = slug.trim_end_matches('-').to_owned();
    if slug.is_empty() {
        "template".into()
    } else {
        slug
    }
}

/// A new template id: `user.<name>-<eight hex digits>`, so two people's templates of the
/// same name never clash.
pub fn new_id(name: &str) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let digest = Sha256::digest(format!("{name}\n{now}\n{}", std::process::id()));
    format!("user.{}-{}", slug(name), hex(&digest[..4]))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// The project file as a template holds it: without where it connects (address, user,
/// profile name and CA of the project and of every device; passwords are never in a project
/// file), and, unless `keep_information`, without the project information about the
/// customer and the plant (customer, site, responsible, contact, revision, status, notes and
/// the embedded documents). The project's name and description stay.
pub fn for_template(text: &str, keep_information: bool) -> Result<String, String> {
    let mut project: toml::Value = toml::from_str(text).map_err(|e| e.to_string())?;
    if !keep_information {
        if let Some(toml::Value::Table(information)) = project.get_mut("information") {
            for key in [
                "customer",
                "site",
                "responsible",
                "contact",
                "revision",
                "status",
                "notes",
            ] {
                if information.contains_key(key) {
                    information.insert(key.into(), toml::Value::String(String::new()));
                }
            }
            information.remove("documents");
        }
    }
    // The diagrams of a project made from the template are its own.
    if let Some(information) = project.get_mut("information").and_then(toml::Value::as_table_mut) {
        information.remove("diagrams");
    }
    for object in project.get_mut("objects").and_then(toml::Value::as_array_mut).into_iter().flatten() {
        for (kind, parts) in [("fbd", "networks"), ("ladder", "rungs")] {
            let parts = object.get_mut(kind).and_then(|d| d.get_mut(parts)).and_then(toml::Value::as_array_mut);
            parts.into_iter().flatten().filter_map(toml::Value::as_table_mut).for_each(|part| drop(part.remove("uid")));
        }
        if let Some(chart) = object.get_mut("sfc").and_then(toml::Value::as_table_mut) {
            chart.remove("uid");
        }
    }
    let clear = |connection: Option<&mut toml::Value>| {
        if let Some(toml::Value::Table(table)) = connection {
            for key in ["name", "endpoint", "username", "ca_path", "ca_pem"] {
                if table.contains_key(key) {
                    table.insert(key.into(), toml::Value::String(String::new()));
                }
            }
            if table.contains_key("remember_password") {
                table.insert("remember_password".into(), toml::Value::Boolean(false));
            }
        }
    };
    clear(project.get_mut("connection"));
    if let Some(toml::Value::Array(devices)) = project.get_mut("devices") {
        for device in devices {
            clear(device.get_mut("connection"));
            // What was measured belongs to the plant, not to the template.
            if let Some(table) = device.as_table_mut().filter(|_| !keep_information) {
                table.remove("commissioning");
            }
        }
    }
    toml::to_string(&project).map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct Written<'a> {
    schema_version: u32,
    id: &'a str,
    name: &'a str,
    description: &'a str,
    category: &'a str,
    order: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    cover_image: Option<&'a str>,
    project: &'a str,
    highlights: &'a [String],
}

/// Saves `project` (a project file, see [`for_template`]) as a new template in
/// `root`: a folder named after the template with `template.toml`, the project file and
/// the cover picture. The template is read back before it is put in place.
pub fn save(root: &Path, details: &Details, project: &str) -> Result<Template, String> {
    if let Some(problem) = details.problem() {
        return Err(problem);
    }
    if project.len() as u64 > plc_studio::visu_project::MAX_PROJECT_BYTES {
        return Err("The project is too large for a template.".into());
    }
    std::fs::create_dir_all(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let name = details.name.trim();
    let id = new_id(name);
    let base = slug(name);
    let staging = unique(root, &format!(".saving-{base}"));
    let result = (|| {
        std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
        let file = format!("{base}.procerion");
        std::fs::write(staging.join(&file), project).map_err(|e| e.to_string())?;
        if let Some(cover) = &details.cover {
            std::fs::copy(cover, staging.join("cover.png")).map_err(|e| e.to_string())?;
        }
        let lines = details.lines();
        let manifest = Written {
            schema_version: 1,
            id: &id,
            name,
            description: details.description.trim(),
            category: details.category.trim(),
            order: 500,
            cover_image: details.cover.is_some().then_some("cover.png"),
            project: &file,
            highlights: &lines,
        };
        let text = toml::to_string(&manifest).map_err(|e| e.to_string())?;
        std::fs::write(staging.join("template.toml"), text).map_err(|e| e.to_string())?;
        Template::load(&staging.join("template.toml"))?;
        let target = unique(root, &base);
        std::fs::rename(&staging, &target).map_err(|e| e.to_string())?;
        let mut template = Template::load(&target.join("template.toml"))?;
        template.origin = Origin::User;
        Ok(template)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    result
}

/// `root/name`, or `root/name-2` and so on when it is taken.
fn unique(root: &Path, name: &str) -> PathBuf {
    let mut path = root.join(name);
    let mut n = 2;
    while path.exists() {
        path = root.join(format!("{name}-{n}"));
        n += 1;
    }
    path
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PackageManifest {
    format: u32,
    id: String,
    name: String,
    #[serde(default)]
    studio_version: String,
    files: Vec<PackageFile>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PackageFile {
    path: String,
    size: u64,
    sha256: String,
}

/// The files of a template folder, as relative paths with forward slashes: links and
/// hidden files are left out.
fn files_of(root: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let mut files = Vec::new();
    let mut folders = vec![(String::new(), root.to_owned())];
    while let Some((prefix, folder)) = folders.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(&folder)
            .map_err(|e| format!("{}: {e}", folder.display()))?
            .filter_map(Result::ok)
            .collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let kind = entry.file_type().map_err(|e| e.to_string())?;
            let relative = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            if kind.is_dir() {
                folders.push((relative, entry.path()));
            } else if kind.is_file() {
                files.push((relative, entry.path()));
            }
            if files.len() > MAX_FILES {
                return Err(format!("The template has more than {MAX_FILES} files."));
            }
        }
    }
    files.sort();
    Ok(files)
}

/// Writes `template` as a package: its files with a list of their sizes and SHA-256.
pub fn export(template: &Template, package: &Path) -> Result<(), String> {
    let files = files_of(&template.root)?;
    let mut contents = Vec::new();
    let mut total = 0;
    for (relative, path) in &files {
        let bytes = std::fs::read(path).map_err(|e| format!("{relative}: {e}"))?;
        total += bytes.len() as u64;
        if total > MAX_TOTAL_BYTES {
            return Err("The template is larger than 96 MiB.".into());
        }
        contents.push((relative.clone(), bytes));
    }
    let manifest = PackageManifest {
        format: FORMAT,
        id: template.manifest.id.clone(),
        name: template.manifest.name.clone(),
        studio_version: env!("CARGO_PKG_VERSION").into(),
        files: contents
            .iter()
            .map(|(path, bytes)| PackageFile {
                path: path.clone(),
                size: bytes.len() as u64,
                sha256: sha256(bytes),
            })
            .collect(),
    };
    let partial = package.with_extension(format!("{EXTENSION}.partial"));
    let result = (|| -> Result<(), String> {
        let file = std::fs::File::create(&partial).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .large_file(true);
        let error = |e: zip::result::ZipError| e.to_string();
        zip.start_file(PACKAGE_MANIFEST, options).map_err(error)?;
        zip.write_all(
            toml::to_string(&manifest)
                .map_err(|e| e.to_string())?
                .as_bytes(),
        )
        .map_err(|e| e.to_string())?;
        for (path, bytes) in &contents {
            zip.start_file(path.as_str(), options).map_err(error)?;
            zip.write_all(bytes).map_err(|e| e.to_string())?;
        }
        zip.finish()
            .map_err(error)?
            .flush()
            .map_err(|e| e.to_string())
    })()
    .and_then(|()| std::fs::rename(&partial, package).map_err(|e| e.to_string()));
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    result
}

/// What a package holds, shown before it is installed.
#[derive(Clone, Debug)]
pub struct Inspected {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub files: usize,
    pub bytes: u64,
    /// Whether the template has a whole project (rather than ST sources).
    pub project: bool,
    /// The user's template with the same id, which installing replaces.
    pub replaces: Option<PathBuf>,
    /// A built-in template has the id: the package cannot be installed.
    pub built_in: bool,
}

/// A relative path inside a template, from a package: plain names only.
fn safe(path: &str) -> Result<&Path, String> {
    let relative = Path::new(path);
    if path.is_empty()
        || path.contains(['\\', ':'])
        || path.len() > 240
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        || path.split('/').any(|part| part.starts_with('.'))
    {
        return Err(format!("The package names an unsafe file: {path}"));
    }
    Ok(relative)
}

fn read_manifest(archive: &mut zip::ZipArchive<std::fs::File>) -> Result<PackageManifest, String> {
    let bytes = read_entry(archive, PACKAGE_MANIFEST, 1024 * 1024)?;
    let manifest: PackageManifest = toml::from_str(
        std::str::from_utf8(&bytes).map_err(|_| "The package list is not text.".to_owned())?,
    )
    .map_err(|e| format!("Not a template package: {e}"))?;
    if manifest.format != FORMAT {
        return Err(format!(
            "The package uses format {}; this Studio reads format {FORMAT}.",
            manifest.format
        ));
    }
    if manifest.files.is_empty() || manifest.files.len() > MAX_FILES {
        return Err("The package has no files or too many.".into());
    }
    if manifest.files.iter().map(|f| f.size).sum::<u64>() > MAX_TOTAL_BYTES {
        return Err("The package is larger than 96 MiB.".into());
    }
    let mut seen = std::collections::BTreeSet::new();
    for file in &manifest.files {
        safe(&file.path)?;
        if !seen.insert(file.path.to_ascii_lowercase()) {
            return Err(format!("The package lists {} twice.", file.path));
        }
    }
    if !manifest.files.iter().any(|f| f.path == "template.toml") {
        return Err("The package has no template.toml.".into());
    }
    Ok(manifest)
}

fn read_entry(
    archive: &mut zip::ZipArchive<std::fs::File>,
    name: &str,
    limit: u64,
) -> Result<Vec<u8>, String> {
    let file = archive
        .by_name(name)
        .map_err(|_| format!("The package has no {name}."))?;
    if file.size() > limit {
        return Err(format!("{name} in the package is too large."));
    }
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{name}: {e}"))?;
    if bytes.len() as u64 > limit {
        return Err(format!("{name} in the package is too large."));
    }
    Ok(bytes)
}

fn open(package: &Path) -> Result<(zip::ZipArchive<std::fs::File>, PackageManifest), String> {
    let file = std::fs::File::open(package).map_err(|e| format!("{}: {e}", package.display()))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Not a template package: {e}"))?;
    let manifest = read_manifest(&mut archive)?;
    Ok((archive, manifest))
}

/// The user's template in `root` with `id`, if there is one.
fn installed(root: &Path, id: &str) -> Option<PathBuf> {
    let (templates, _) = crate::project_templates::discover(root);
    templates
        .into_iter()
        .find(|t| t.manifest.id == id)
        .map(|t| t.root)
}

/// Reads what a package holds, without installing it. `built_in` are the ids of the
/// built-in templates.
pub fn inspect(package: &Path, root: &Path, built_in: &[String]) -> Result<Inspected, String> {
    let (mut archive, manifest) = open(package)?;
    let text = read_entry(&mut archive, "template.toml", 1024 * 1024)?;
    let template: crate::project_templates::Manifest = toml::from_str(
        std::str::from_utf8(&text).map_err(|_| "template.toml is not text.".to_owned())?,
    )
    .map_err(|e| format!("template.toml: {e}"))?;
    if template.id != manifest.id {
        return Err("The package list and template.toml name different templates.".into());
    }
    Ok(Inspected {
        replaces: if root.is_dir() {
            installed(root, &template.id)
        } else {
            None
        },
        built_in: built_in.contains(&template.id),
        id: template.id,
        name: template.name,
        description: template.description,
        category: template.category,
        files: manifest.files.len(),
        bytes: manifest.files.iter().map(|f| f.size).sum(),
        project: template.project.is_some(),
    })
}

/// Installs a package into `root`: each listed file is read, checked against its size and
/// SHA-256 and written to a new folder, the template is read and checked there, and then it
/// takes its place (replacing the user's template with the same id when `replace`).
pub fn install(
    package: &Path,
    root: &Path,
    built_in: &[String],
    replace: bool,
) -> Result<Template, String> {
    let (mut archive, manifest) = open(package)?;
    if built_in.contains(&manifest.id) {
        return Err(format!(
            "A template delivered with Studio has the id {}.",
            manifest.id
        ));
    }
    std::fs::create_dir_all(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let existing = installed(root, &manifest.id);
    if existing.is_some() && !replace {
        return Err(format!(
            "The template {} is already installed.",
            manifest.name
        ));
    }
    let base = slug(&manifest.id.replace('.', "-"));
    let staging = unique(root, &format!(".installing-{base}"));
    let result = (|| {
        for file in &manifest.files {
            let relative = safe(&file.path)?;
            let bytes = read_entry(&mut archive, &file.path, file.size)?;
            if bytes.len() as u64 != file.size || sha256(&bytes) != file.sha256 {
                return Err(format!("{} in the package is damaged.", file.path));
            }
            let path = staging.join(relative);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
        }
        let template = Template::load(&staging.join("template.toml"))?;
        if template.manifest.id != manifest.id {
            return Err("The package list and template.toml name different templates.".into());
        }
        // The old template goes aside first, and comes back if the new one cannot take its
        // place.
        let aside = existing
            .as_ref()
            .map(|old| (old.clone(), unique(root, &format!(".replaced-{base}"))));
        if let Some((old, aside)) = &aside {
            std::fs::rename(old, aside).map_err(|e| e.to_string())?;
        }
        let target = match &existing {
            Some(old) => old.clone(),
            None => unique(root, &base),
        };
        if let Err(error) = std::fs::rename(&staging, &target) {
            if let Some((old, aside)) = &aside {
                let _ = std::fs::rename(aside, old);
            }
            return Err(error.to_string());
        }
        if let Some((_, aside)) = &aside {
            let _ = std::fs::remove_dir_all(aside);
        }
        let mut template = Template::load(&target.join("template.toml"))?;
        template.origin = Origin::User;
        Ok(template)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    result
}

/// Deletes one of the user's templates: only a folder in `root` holding a template.toml.
pub fn delete(template: &Template, root: &Path) -> Result<(), String> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    if template.origin != Origin::User
        || template.root.parent() != Some(root.as_path())
        || !template.root.join("template.toml").is_file()
    {
        return Err("Only templates in your own template folder can be deleted.".into());
    }
    std::fs::remove_dir_all(&template.root).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary(name: &str) -> PathBuf {
        static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let folder = std::env::temp_dir().join(format!(
            "procerion-user-templates-{name}-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn brewing() -> Template {
        let root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/11-brewing/template.toml");
        Template::load(&root).unwrap()
    }

    fn details() -> Details {
        Details {
            name: "Mitt bryggeri".into(),
            description: "Bryggedag med to kar.".into(),
            category: "Brewing".into(),
            highlights: vec!["Two vessels".into(), "  ".into(), "An HMI".into()],
            cover: Some(brewing().root.join("cover.png")),
        }
    }

    #[test]
    fn names_become_slugs_and_ids_are_new_each_time() {
        assert_eq!(slug("Mitt bryggeri (v2)"), "mitt-bryggeri-v2");
        assert_eq!(slug("Ølbrygging på Østre"), "olbrygging-pa-ostre");
        assert_eq!(slug("…"), "template");
        assert!(slug(&"x".repeat(100)).len() <= 40);
        let (a, b) = (new_id("Brew"), new_id("Brew"));
        assert!(a.starts_with("user.brew-"), "{a}");
        assert_ne!(a, b);
    }

    #[test]
    fn a_template_leaves_the_connections_out() {
        let text = r#"
schema_version = 16
main = ""

[connection]
name = "Lab"
adapter = "org.procerion.runtime"
endpoint = "tls://192.168.10.90:4840"
username = "admin"
ca_path = ""
ca_pem = "-----BEGIN CERTIFICATE-----"
loopback_http = false
remember_password = true

[[devices]]
id = 1
name = "Brewery"

[devices.connection]
name = "PFC"
adapter = "org.procerion.runtime"
endpoint = "tls://10.0.0.5:4840"
username = "lab"
ca_path = "ca.pem"
ca_pem = ""
loopback_http = false
remember_password = false
"#;
        let clean = for_template(text, true).unwrap();
        for secret in [
            "192.168.10.90",
            "10.0.0.5",
            "admin",
            "\"lab\"",
            "BEGIN CERTIFICATE",
            "ca.pem",
            "\"Lab\"",
            "PFC",
        ] {
            assert!(!clean.contains(secret), "{secret} in {clean}");
        }
        assert!(clean.contains("org.procerion.runtime"), "the adapter stays");
        assert!(
            clean.contains("name = \"Brewery\""),
            "the device keeps its name"
        );
    }

    #[test]
    fn the_customer_and_the_plant_stay_out_unless_asked_for() {
        let text = r#"
schema_version = 16
main = ""

[information]
id = "prj-1"
name = "Bryggeri"
customer = "Ola Nordmann"
site = "Storgata 1"
contact = "ola@example.com"
notes = "Nøkkel under matta"
description = "Bryggedag"

[[information.documents]]
name = "tegning.pdf"
"#;
        let clean = for_template(text, false).unwrap();
        for private in ["Ola", "Storgata", "example.com", "matta", "tegning"] {
            assert!(!clean.contains(private), "{private} in {clean}");
        }
        assert!(clean.contains("Bryggeri") && clean.contains("Bryggedag"));
        assert!(for_template(text, true).unwrap().contains("Ola Nordmann"));
    }

    #[test]
    fn a_project_is_saved_as_a_template_and_read_back() {
        let root = temporary("save");
        let project = std::fs::read_to_string(brewing().root.join("Brewing.procerion")).unwrap();
        let saved = save(&root, &details(), &project).unwrap();
        assert_eq!(saved.origin, Origin::User);
        assert_eq!(saved.manifest.name, "Mitt bryggeri");
        assert_eq!(saved.manifest.highlights, vec!["Two vessels", "An HMI"]);
        assert_eq!(saved.manifest.cover_image.as_deref(), Some("cover.png"));
        assert_eq!(saved.root.file_name().unwrap(), "mitt-bryggeri");
        assert!(saved
            .prepare(
                &crate::project_templates::Choices::defaults(&saved.manifest),
                &[]
            )
            .unwrap()
            .project
            .is_some());
        // The same name again gets a folder and an id of its own.
        let again = save(&root, &details(), &project).unwrap();
        assert_eq!(again.root.file_name().unwrap(), "mitt-bryggeri-2");
        assert_ne!(again.manifest.id, saved.manifest.id);
        // Both are found in the user's folder, after the built-in ones.
        let (templates, errors) = crate::project_templates::discover_all(
            &[
                (
                    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates"),
                    Origin::BuiltIn,
                ),
                (root.clone(), Origin::User),
            ],
            |_, _| {},
        );
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(
            templates
                .iter()
                .filter(|t| t.origin == Origin::User)
                .count(),
            2
        );
        assert!(templates
            .iter()
            .any(|t| t.origin == Origin::BuiltIn && t.manifest.id == "org.procerion.brewing"));
        // Nothing half-made is left behind.
        assert!(std::fs::read_dir(&root).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with('.')));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn wrong_details_are_refused_before_anything_is_written() {
        let root = temporary("refuse");
        let mut wrong = details();
        wrong.name = " ".into();
        assert!(save(&root, &wrong, "").err().unwrap().contains("name"));
        let mut wrong = details();
        wrong.highlights = vec!["x".into(); 13];
        assert!(wrong.problem().is_some());
        let mut wrong = details();
        wrong.cover = Some(brewing().root.join("template.toml"));
        assert!(wrong.problem().unwrap().contains("PNG"));
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_package_carries_a_template_to_another_user() {
        let work = temporary("package");
        let package = work.join("brew.procerion-template");
        export(&brewing(), &package).unwrap();
        // The receiver: a template of their own, not a built-in one.
        let mine = work.join("mine");
        let built_in = vec!["org.procerion.runtime-starter".to_owned()];
        let seen = inspect(&package, &mine, &built_in).unwrap();
        assert_eq!(seen.id, "org.procerion.brewing");
        assert!(seen.project && !seen.built_in && seen.replaces.is_none());
        assert!(seen.files >= 10, "{seen:?}");
        let installed = install(&package, &mine, &built_in, false).unwrap();
        assert_eq!(installed.origin, Origin::User);
        assert_eq!(
            std::fs::read(installed.root.join("Brewing.procerion")).unwrap(),
            std::fs::read(brewing().root.join("Brewing.procerion")).unwrap()
        );
        assert!(
            installed.root.join("src/FB_Brewday.st").is_file(),
            "folders come along"
        );
        // Again: only when replacing, and then in the same folder.
        assert!(install(&package, &mine, &built_in, false)
            .err()
            .unwrap()
            .contains("already installed"));
        assert_eq!(
            inspect(&package, &mine, &built_in).unwrap().replaces,
            Some(installed.root.clone())
        );
        let replaced = install(&package, &mine, &built_in, true).unwrap();
        assert_eq!(replaced.root, installed.root);
        assert_eq!(std::fs::read_dir(&mine).unwrap().count(), 1);
        // A package with a built-in template's id is not installed.
        let built_in = vec!["org.procerion.brewing".to_owned()];
        assert!(inspect(&package, &mine, &built_in).unwrap().built_in);
        assert!(install(&package, &work.join("other"), &built_in, false).is_err());
        // And it can be deleted again, but only from the user's folder.
        delete(&replaced, &mine).unwrap();
        assert!(delete(&brewing(), &mine).is_err());
        let _ = std::fs::remove_dir_all(work);
    }

    /// A package whose file does not match its list, or that names a path outside the
    /// template, is refused, and nothing is left in the folder.
    #[test]
    fn a_damaged_or_unsafe_package_is_refused() {
        let work = temporary("damaged");
        let write = |name: &str, files: &[(&str, &[u8])], listed: &[(&str, &[u8])]| {
            let path = work.join(name);
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
            let options = zip::write::SimpleFileOptions::default();
            let manifest = PackageManifest {
                format: 1,
                id: "user.x-1".into(),
                name: "X".into(),
                studio_version: String::new(),
                files: listed
                    .iter()
                    .map(|(p, b)| PackageFile {
                        path: (*p).into(),
                        size: b.len() as u64,
                        sha256: sha256(b),
                    })
                    .collect(),
            };
            zip.start_file(PACKAGE_MANIFEST, options).unwrap();
            zip.write_all(toml::to_string(&manifest).unwrap().as_bytes())
                .unwrap();
            for (p, b) in files {
                zip.start_file(*p, options).unwrap();
                zip.write_all(b).unwrap();
            }
            zip.finish().unwrap();
            path
        };
        let manifest = b"schema_version = 1\nid = \"user.x-1\"\nname = \"X\"\ndescription = \"\"\nmain = \"Main.st\"\n";
        let good = write(
            "good.zip",
            &[
                ("template.toml", manifest),
                ("Main.st", b"PROGRAM Main\nEND_PROGRAM\n"),
            ],
            &[
                ("template.toml", manifest),
                ("Main.st", b"PROGRAM Main\nEND_PROGRAM\n"),
            ],
        );
        let mine = work.join("mine");
        install(&good, &mine, &[], false).unwrap();
        let damaged = write(
            "damaged.zip",
            &[
                ("template.toml", manifest),
                ("Main.st", b"PROGRAM Evil\nEND_PROGRAM\n"),
            ],
            &[
                ("template.toml", manifest),
                ("Main.st", b"PROGRAM Main\nEND_PROGRAM\n"),
            ],
        );
        let other = work.join("other");
        assert!(install(&damaged, &other, &[], false)
            .err()
            .unwrap()
            .contains("damaged"));
        assert_eq!(std::fs::read_dir(&other).unwrap().count(), 0);
        for path in ["../evil.st", "/etc/evil", "a\\b", "C:/x", ".hidden"] {
            let unsafe_package = write(
                "unsafe.zip",
                &[("template.toml", manifest)],
                &[("template.toml", manifest), (path, b"x")],
            );
            assert!(
                inspect(&unsafe_package, &other, &[])
                    .unwrap_err()
                    .contains("unsafe"),
                "{path}"
            );
        }
        let missing = write("missing.zip", &[("Main.st", b"x")], &[("Main.st", b"x")]);
        assert!(inspect(&missing, &other, &[])
            .unwrap_err()
            .contains("template.toml"));
        let _ = std::fs::remove_dir_all(work);
    }
}
