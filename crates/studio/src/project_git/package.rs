//! Project packages: one file that carries a project and its Git history to another
//! technician. A package is a zip archive with a manifest, the saved project file and, when
//! the project is in a Git repository, a Git bundle of its branches and tags.
use super::*;
use serde::{Deserialize, Serialize};
use std::io::Write;

/// File extension of a project package.
pub(crate) const EXTENSION: &str = "procerionpkg";
const MANIFEST: &str = "package.toml";
const HISTORY: &str = "history.bundle";
const FORMAT: u32 = 1;
/// Largest Git history a package carries.
const MAX_HISTORY_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_MANIFEST_BYTES: u64 = 256 * 1024;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: u32,
    studio_version: String,
    /// The project file's name, which is also its entry in the archive.
    project: String,
    project_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    git: Option<History>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct History {
    /// The project file inside the repository, with `/` separators.
    path: String,
    /// The checked-out branch; `None` for a detached HEAD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    branch: Option<String>,
    head: String,
    /// The branch's upstream: remote name and merge reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    upstream: Option<(String, String)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    remotes: Vec<(String, String)>,
    /// The saved project differs from the last commit.
    changed: bool,
    bundle_sha256: String,
}

/// What an export put in the package.
#[derive(Debug)]
pub(crate) struct Exported {
    pub package: PathBuf,
    pub history: Option<String>,
    pub skipped_remotes: Vec<String>,
}

/// What opening a package produced.
#[derive(Debug)]
pub(crate) struct Opened {
    pub project: PathBuf,
    pub history: Option<String>,
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// A remote address without credentials, or `None` when it cannot be shared safely.
fn shareable_remote(name: &str, url: &str) -> Option<String> {
    let url = url.trim();
    let clean = match url.split_once("://") {
        Some((scheme @ ("http" | "https"), rest)) => match rest.split_once('/') {
            Some((authority, path)) => {
                let host = authority
                    .rsplit_once('@')
                    .map_or(authority, |(_, host)| host);
                format!("{scheme}://{host}/{path}")
            }
            None => return None,
        },
        _ => url.to_owned(),
    };
    remote::validate(name, &clean).ok().map(|()| clean)
}

/// A relative path inside a new folder: plain components only, never `.git`.
fn safe_relative(path: &str) -> Result<PathBuf, String> {
    let mut relative = PathBuf::new();
    for part in path.split('/') {
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.eq_ignore_ascii_case(".git")
            || part.contains(['\\', ':', '\0'])
            || part.chars().any(char::is_control)
        {
            return Err(format!("The package names an unsafe project path: {path}"));
        }
        relative.push(part);
    }
    if relative.as_os_str().is_empty() || relative.extension().is_none_or(|e| e != "procerion") {
        return Err("The package does not name a .procerion project file.".into());
    }
    Ok(relative)
}

fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(limit + 1).read_to_end(&mut bytes))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if bytes.len() as u64 > limit {
        return Err(format!("{} is too large.", path.display()));
    }
    Ok(bytes)
}

/// Writes a package of the saved project at `project` to `package`.
pub(crate) fn export(project: &Path, package: &Path) -> Result<Exported, String> {
    let bytes = read_limited(project, plc_studio::visu_project::MAX_PROJECT_BYTES)?;
    let name = project
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or("The project has no file name.")?;
    let scratch = tempdir("export")?;
    let mut skipped_remotes = Vec::new();
    let mut summary = None;
    let mut bundle = None;
    let git = match inspect(project)? {
        Some(info) if info.head.is_some() => {
            let file = scratch.join(HISTORY);
            let mut command = git(&info.root);
            command
                .args(["bundle", "create", "--quiet"])
                .arg(&file)
                .args(["HEAD", "--branches", "--tags"]);
            checked(run(command, Instant::now() + Duration::from_secs(300))?)?;
            let history = read_limited(&file, MAX_HISTORY_BYTES)?;
            let remotes = info
                .remotes
                .iter()
                .filter_map(|(name, url)| match shareable_remote(name, url) {
                    Some(url) => Some((name.clone(), url)),
                    None => {
                        skipped_remotes.push(name.clone());
                        None
                    }
                })
                .collect::<Vec<_>>();
            let branch = (info.branch != "Detached HEAD").then(|| info.branch.clone());
            summary = Some(format!(
                "{} · {} · {} remote(s)",
                branch.as_deref().unwrap_or("detached HEAD"),
                readable_size(history.len() as u64),
                remotes.len()
            ));
            let entry = History {
                path: info.relative.to_string_lossy().replace('\\', "/"),
                branch,
                head: info.head.clone().unwrap_or_default(),
                upstream: info
                    .upstream
                    .clone()
                    .filter(|(remote, _)| remotes.iter().any(|(name, _)| name == remote)),
                remotes,
                changed: !info.tracked || !info.status.trim().is_empty(),
                bundle_sha256: sha256(&history),
            };
            bundle = Some(history);
            Some(entry)
        }
        _ => None,
    };
    let manifest = Manifest {
        format: FORMAT,
        studio_version: env!("CARGO_PKG_VERSION").into(),
        project: name.clone(),
        project_sha256: sha256(&bytes),
        git,
    };
    let partial = package.with_extension(format!("{EXTENSION}.partial"));
    let result = (|| -> Result<(), String> {
        let file = std::fs::File::create(&partial).map_err(|error| error.to_string())?;
        let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
        let deflated = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let stored = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .large_file(true);
        let error = |error: zip::result::ZipError| error.to_string();
        zip.start_file(MANIFEST, deflated).map_err(error)?;
        zip.write_all(
            toml::to_string(&manifest)
                .map_err(|error| error.to_string())?
                .as_bytes(),
        )
        .map_err(|error| error.to_string())?;
        zip.start_file(name.as_str(), deflated).map_err(error)?;
        zip.write_all(&bytes).map_err(|error| error.to_string())?;
        if let Some(history) = &bundle {
            // Git bundles are already compressed.
            zip.start_file(HISTORY, stored).map_err(error)?;
            zip.write_all(history).map_err(|error| error.to_string())?;
        }
        zip.finish()
            .map_err(error)?
            .flush()
            .map_err(|error| error.to_string())
    })()
    .and_then(|()| std::fs::rename(&partial, package).map_err(|error| error.to_string()));
    let _ = std::fs::remove_dir_all(&scratch);
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    result?;
    Ok(Exported {
        package: package.to_owned(),
        history: summary,
        skipped_remotes,
    })
}

fn tempdir(purpose: &str) -> Result<PathBuf, String> {
    static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let directory = std::env::temp_dir().join(format!(
        "procerion-package-{purpose}-{}-{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    Ok(directory)
}

fn readable_size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.0} KB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

fn entry(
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
        .map_err(|error| format!("Could not read {name}: {error}"))?;
    if bytes.len() as u64 > limit {
        return Err(format!("{name} in the package is too large."));
    }
    Ok(bytes)
}

/// The folder a package suggests: the project's name inside `parent`.
pub(crate) fn suggested_folder(package: &Path, parent: &Path) -> PathBuf {
    parent.join(
        package
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Project".into()),
    )
}

/// Unpacks `package` into `folder`, which must be new or empty. With Git history the folder
/// becomes a repository on the saved branch, with the saved remotes and upstream.
pub(crate) fn open(package: &Path, folder: &Path) -> Result<Opened, String> {
    if folder.exists()
        && std::fs::read_dir(folder)
            .map_err(|error| error.to_string())?
            .next()
            .is_some()
    {
        return Err(format!(
            "{} is not empty. Choose a new or empty folder.",
            folder.display()
        ));
    }
    let file = std::fs::File::open(package).map_err(|error| error.to_string())?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|error| format!("Not a project package: {error}"))?;
    let manifest: Manifest = toml::from_str(
        std::str::from_utf8(&entry(&mut archive, MANIFEST, MAX_MANIFEST_BYTES)?)
            .map_err(|_| "The package manifest is not text.")?,
    )
    .map_err(|error| format!("Invalid package manifest: {error}"))?;
    if manifest.format != FORMAT {
        return Err(format!(
            "The package uses format {}; this Studio reads format {FORMAT}.",
            manifest.format
        ));
    }
    let own = safe_relative(&manifest.project)?;
    if own.components().count() != 1 {
        return Err("The package names an unsafe project file.".into());
    }
    let project = entry(
        &mut archive,
        &manifest.project,
        plc_studio::visu_project::MAX_PROJECT_BYTES,
    )?;
    if sha256(&project) != manifest.project_sha256 {
        return Err("The project file in the package is damaged.".into());
    }
    let Some(history) = &manifest.git else {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        let path = folder.join(own);
        std::fs::write(&path, &project).map_err(|error| error.to_string())?;
        return Ok(Opened {
            project: path,
            history: None,
        });
    };
    let relative = safe_relative(&history.path)?;
    if !valid_id(&history.head)
        || history
            .branch
            .as_deref()
            .is_some_and(|branch| !valid_branch(branch))
    {
        return Err("The package names an invalid Git revision.".into());
    }
    let remotes = history
        .remotes
        .iter()
        .map(|(name, url)| {
            remote::validate(name, url)
                .map(|()| (name.clone(), url.clone()))
                .map_err(|error| format!("Remote {name}: {error}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let bundle = entry(&mut archive, HISTORY, MAX_HISTORY_BYTES)?;
    if sha256(&bundle) != history.bundle_sha256 {
        return Err("The Git history in the package is damaged.".into());
    }
    let scratch = tempdir("open")?;
    let result =
        restore(folder, &scratch.join(HISTORY), &bundle, history, &remotes).and_then(|()| {
            let path = folder.join(&relative);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            std::fs::write(&path, &project).map_err(|error| error.to_string())?;
            Ok(path)
        });
    let _ = std::fs::remove_dir_all(&scratch);
    let path = result?;
    Ok(Opened {
        project: path,
        history: Some(format!(
            "{} · {} remote(s){}",
            history.branch.as_deref().unwrap_or("detached HEAD"),
            remotes.len(),
            if history.changed {
                " · the project has changes that were not committed"
            } else {
                ""
            }
        )),
    })
}

fn valid_branch(branch: &str) -> bool {
    !branch.is_empty()
        && branch.len() <= 255
        && !branch.starts_with(['-', '/', '.'])
        && !branch.ends_with(['/', '.'])
        && !branch.contains("..")
        && !branch.contains("//")
        && !branch.ends_with(".lock")
        && branch
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_./".contains(&byte))
}

fn restore(
    folder: &Path,
    file: &Path,
    bundle: &[u8],
    history: &History,
    remotes: &[(String, String)],
) -> Result<(), String> {
    std::fs::write(file, bundle).map_err(|error| error.to_string())?;
    std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(300);
    let step = |args: &[&str], extra: Option<&Path>| -> Result<(), String> {
        let mut command = git(folder);
        command.args(args);
        if let Some(extra) = extra {
            command.arg(extra);
        }
        checked(run(command, deadline)?).map(|_| ())
    };
    step(&["init", "--quiet"], None)?;
    let mut command = git(folder);
    command
        .args([
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.file.allow=always",
        ])
        .args(["fetch", "--quiet", "--update-head-ok", "--no-tags"])
        .arg(file)
        .args(["+refs/heads/*:refs/heads/*", "+refs/tags/*:refs/tags/*"]);
    checked(run(command, deadline)?)?;
    match &history.branch {
        Some(branch) => step(&["checkout", "--quiet", "--force", branch], None)?,
        None => step(
            &["checkout", "--quiet", "--force", "--detach", &history.head],
            None,
        )?,
    }
    for (name, url) in remotes {
        step(&["remote", "add", "--", name, url], None)?;
    }
    if let (Some(branch), Some((remote, merge))) = (&history.branch, &history.upstream) {
        if merge.starts_with("refs/heads/") && valid_branch(&merge["refs/heads/".len()..]) {
            step(
                &["config", &format!("branch.{branch}.remote"), remote],
                None,
            )?;
            step(&["config", &format!("branch.{branch}.merge"), merge], None)?;
        }
    }
    Ok(())
}

enum Done {
    Exported(Exported),
    Opened(Opened),
}

/// A package export or unpacking running in the background.
#[derive(Default)]
pub(crate) struct Job(Option<mpsc::Receiver<Result<Done, String>>>);

impl Job {
    pub(crate) fn busy(&self) -> bool {
        self.0.is_some()
    }
    fn start(&mut self, work: impl FnOnce() -> Result<Done, String> + Send + 'static) {
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(work());
        });
        self.0 = Some(receiver);
    }
}

impl crate::Studio {
    pub(crate) fn export_project_package(&mut self) {
        let Some(project) = self.project_path.clone() else {
            self.project_message =
                crate::i18n::tr("Lagre prosjektet før du eksporterer en pakke.").into();
            return;
        };
        if self.has_unsaved_changes() {
            self.project_message =
                crate::i18n::tr("Lagre prosjektet før du eksporterer en pakke.").into();
            return;
        }
        let name = format!(
            "{}.{EXTENSION}",
            project
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Project".into())
        );
        let Some(package) = rfd::FileDialog::new()
            .add_filter(crate::i18n::tr("Procerion-prosjektpakke"), &[EXTENSION])
            .set_file_name(name)
            .save_file()
        else {
            return;
        };
        self.project_message = crate::i18n::tr("Eksporterer prosjektpakke …").into();
        self.project_package
            .start(move || export(&project, &package).map(Done::Exported));
    }
    pub(crate) fn open_project_package(&mut self) {
        if self.instances.iter().any(|d| d.runtime.busy()) || self.runtime.busy() {
            self.project_message = "Vent til runtime-operasjonen er ferdig.".into();
            return;
        }
        let Some(package) = rfd::FileDialog::new()
            .add_filter(crate::i18n::tr("Procerion-prosjektpakke"), &[EXTENSION])
            .pick_file()
        else {
            return;
        };
        let Some(parent) = rfd::FileDialog::new()
            .set_title(crate::i18n::tr("Velg mappen prosjektet skal pakkes ut i"))
            .pick_folder()
        else {
            return;
        };
        let folder = suggested_folder(&package, &parent);
        self.project_message = format!("{} {}", crate::i18n::tr("Pakker ut til"), folder.display());
        self.project_package
            .start(move || open(&package, &folder).map(Done::Opened));
    }
    pub(crate) fn project_package_tick(&mut self, ctx: &egui::Context) {
        let Some(receiver) = &self.project_package.0 else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("The package operation stopped unexpectedly.".into())
            }
        };
        self.project_package.0 = None;
        self.project_message = match result {
            Ok(Done::Exported(done)) => {
                let mut message = format!(
                    "{} {}",
                    crate::i18n::tr("Prosjektpakke lagret:"),
                    done.package.display()
                );
                match done.history {
                    Some(history) => message.push_str(&format!(" · Git: {history}")),
                    None => message.push_str(&format!(
                        " · {}",
                        crate::i18n::tr(
                            "Prosjektet ligger ikke i et Git-repo; pakken har ingen historikk."
                        )
                    )),
                }
                if !done.skipped_remotes.is_empty() {
                    message.push_str(&format!(
                        " · {} {}",
                        crate::i18n::tr("Remote uten gyldig adresse ble utelatt:"),
                        done.skipped_remotes.join(", ")
                    ));
                }
                message
            }
            Ok(Done::Opened(done)) => {
                self.pending_open = Some(done.project.clone());
                match done.history {
                    Some(history) => format!(
                        "{} {} · Git: {history}",
                        crate::i18n::tr("Pakket ut:"),
                        done.project.display()
                    ),
                    None => format!(
                        "{} {}",
                        crate::i18n::tr("Pakket ut:"),
                        done.project.display()
                    ),
                }
            }
            Err(error) => format!("{} {error}", crate::i18n::tr("Prosjektpakke:")),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git_in(directory: &Path, args: &[&str]) -> String {
        let mut command = git(directory);
        command.args(args);
        text(checked(run(command, Instant::now() + Duration::from_secs(30)).unwrap()).unwrap())
            .unwrap()
    }

    #[test]
    fn remotes_lose_credentials_and_paths_stay_inside_the_folder() {
        assert_eq!(
            shareable_remote("origin", "https://user:token@host/team/repo.git").as_deref(),
            Some("https://host/team/repo.git")
        );
        assert_eq!(
            shareable_remote("origin", "git@host:team/repo.git").as_deref(),
            Some("git@host:team/repo.git")
        );
        assert!(shareable_remote("origin", "ext::sh -c evil").is_none());
        assert!(shareable_remote("origin", "C:/repos/local").is_none());
        assert!(safe_relative("Blink/Blink.procerion").is_ok());
        for bad in [
            "../Blink.procerion",
            "/Blink.procerion",
            ".git/hooks/x.procerion",
            "a\\..\\b.procerion",
            "C:/x.procerion",
            "notes.txt",
        ] {
            assert!(safe_relative(bad).is_err(), "{bad}");
        }
        assert!(valid_branch("feature/zone-2"));
        assert!(!valid_branch("--upload-pack=x"));
        assert!(!valid_branch("a..b"));
    }

    #[test]
    fn a_package_carries_the_project_and_its_history_to_a_new_folder() {
        let root = tempdir("test").unwrap();
        let repository = root.join("repo");
        std::fs::create_dir_all(repository.join("Blink")).unwrap();
        git_in(&repository, &["init", "--quiet", "--initial-branch=main"]);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.invalid"),
        ] {
            git_in(&repository, &["config", key, value]);
        }
        let project = repository.join("Blink/Blink.procerion");
        std::fs::write(&project, "schema_version = 4\n# first\n").unwrap();
        git_in(&repository, &["add", "--", "Blink/Blink.procerion"]);
        git_in(&repository, &["commit", "--quiet", "-m", "First"]);
        git_in(&repository, &["checkout", "--quiet", "-b", "zone-2"]);
        std::fs::write(&project, "schema_version = 4\n# second\n").unwrap();
        git_in(&repository, &["commit", "--quiet", "-am", "Second"]);
        git_in(
            &repository,
            &[
                "remote",
                "add",
                "origin",
                "https://user:secret@git.example.invalid/plc/blink.git",
            ],
        );
        git_in(&repository, &["config", "branch.zone-2.remote", "origin"]);
        git_in(
            &repository,
            &["config", "branch.zone-2.merge", "refs/heads/zone-2"],
        );
        std::fs::write(&project, "schema_version = 4\n# saved, not committed\n").unwrap();

        let package = root.join("Blink.procerionpkg");
        let exported = export(&project, &package).unwrap();
        assert!(exported.history.unwrap().contains("zone-2"));
        assert!(exported.skipped_remotes.is_empty());
        let raw = std::fs::read(&package).unwrap();
        assert!(!raw.windows(6).any(|window| window == b"secret"));

        let target = root.join("colleague/Blink");
        let opened = open(&package, &target).unwrap();
        assert_eq!(opened.project, target.join("Blink/Blink.procerion"));
        assert!(opened.history.unwrap().contains("not committed"));
        assert_eq!(
            std::fs::read_to_string(&opened.project).unwrap(),
            "schema_version = 4\n# saved, not committed\n"
        );
        assert_eq!(
            git_in(&target, &["symbolic-ref", "--short", "HEAD"]).trim(),
            "zone-2"
        );
        assert_eq!(
            git_in(&target, &["log", "--format=%s", "main"]).trim(),
            "First",
            "every branch comes along"
        );
        assert_eq!(
            git_in(&target, &["log", "--format=%s"])
                .lines()
                .collect::<Vec<_>>(),
            ["Second", "First"]
        );
        assert_eq!(
            git_in(&target, &["remote", "get-url", "origin"]).trim(),
            "https://git.example.invalid/plc/blink.git"
        );
        assert_eq!(
            git_in(&target, &["config", "branch.zone-2.merge"]).trim(),
            "refs/heads/zone-2"
        );
        assert!(git_in(&target, &["status", "--porcelain"]).contains("Blink.procerion"));

        assert!(open(&package, &target).unwrap_err().contains("not empty"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_project_outside_git_is_packaged_alone_and_a_damaged_package_is_refused() {
        let root = tempdir("plain").unwrap();
        let project = root.join("Visu.procerion");
        std::fs::write(&project, "schema_version = 4\n").unwrap();
        let package = root.join("Visu.procerionpkg");
        let exported = export(&project, &package).unwrap();
        assert!(
            exported.history.is_none(),
            "the temp folder is not a repository"
        );
        let target = suggested_folder(&package, &root.join("out"));
        assert_eq!(target, root.join("out/Visu"));
        let opened = open(&package, &target).unwrap();
        assert!(opened.history.is_none());
        assert_eq!(opened.project, target.join("Visu.procerion"));
        assert_eq!(
            std::fs::read_to_string(&opened.project).unwrap(),
            "schema_version = 4\n"
        );

        let mut text = std::fs::read(&package).unwrap();
        let length = text.len();
        text.truncate(length / 2);
        std::fs::write(&package, &text).unwrap();
        assert!(open(&package, &root.join("broken")).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
