//! Where Studio keeps what it writes: settings, recent projects, layouts, the audit log,
//! recovery files, builds, toolchains and the device catalogue (Studio 0.999.324).
//!
//! Studio reads its resources (packages, templates, libraries, themes, scripts) from the
//! resource folder it changes into at start (`startup.rs`). An installed Studio cannot write
//! there (`C:\Program Files\Procerion`), so what it writes goes to a folder of the user's:
//!
//! - `PROCERION_STATE` when set;
//! - `%LOCALAPPDATA%\Procerion` (Linux `$XDG_DATA_HOME/procerion`, macOS
//!   `~/Library/Application Support/Procerion`) when the resource folder has the installer's
//!   marker [`INSTALLED`];
//! - otherwise `.studio` in the resource folder, as in a development tree or an unpacked
//!   archive.
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The file the installer puts in the resource folder.
pub const INSTALLED: &str = "procerion-install.toml";

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// The folder for what Studio writes (relative `.studio` outside an installation).
pub fn dir() -> &'static Path {
    DIR.get_or_init(|| {
        choose(
            &resources(),
            std::env::var_os("PROCERION_STATE").map(PathBuf::from),
            user_data(),
        )
    })
}

/// Studio's resource folder: the one it works in, or for a program started elsewhere, such as
/// Procerion Visu, the installation it lies in.
fn resources() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_owned))
        .filter(|folder| folder.join(INSTALLED).is_file())
        .unwrap_or_else(|| ".".into())
}

/// A file or folder in [`dir`], for example `path("recent-projects.toml")`.
pub fn path(relative: impl AsRef<Path>) -> PathBuf {
    dir().join(relative)
}

/// Creates [`dir`] (and parents), for a file written straight into it.
pub fn create() -> std::io::Result<()> {
    std::fs::create_dir_all(dir())
}

fn choose(resources: &Path, environment: Option<PathBuf>, user: Option<PathBuf>) -> PathBuf {
    if let Some(folder) = environment.filter(|f| !f.as_os_str().is_empty()) {
        return folder;
    }
    if resources.join(INSTALLED).is_file() {
        if let Some(folder) = user {
            return folder;
        }
    }
    PathBuf::from(".studio")
}

/// The user's own data folder for Procerion, if the platform names one.
fn user_data() -> Option<PathBuf> {
    let variable = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        variable("LOCALAPPDATA").map(|base| base.join("Procerion"))
    } else if cfg!(target_os = "macos") {
        variable("HOME").map(|home| home.join("Library/Application Support/Procerion"))
    } else {
        variable("XDG_DATA_HOME")
            .or_else(|| variable("HOME").map(|home| home.join(".local/share")))
            .map(|base| base.join("procerion"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_installation_writes_to_the_users_folder_and_a_development_tree_to_its_own() {
        let folder = std::env::temp_dir().join(format!("procerion-state-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let user = Some(PathBuf::from("C:/Users/someone/AppData/Local/Procerion"));
        // A development tree or an unpacked archive: .studio beside the resources.
        assert_eq!(choose(&folder, None, user.clone()), PathBuf::from(".studio"));
        // Installed: the user's folder.
        std::fs::write(folder.join(INSTALLED), "format = 1\n").unwrap();
        assert_eq!(choose(&folder, None, user.clone()), user.clone().unwrap());
        // Without a user folder, still somewhere.
        assert_eq!(choose(&folder, None, None), PathBuf::from(".studio"));
        // The environment decides first.
        assert_eq!(choose(&folder, Some(PathBuf::from("D:/state")), user.clone()), PathBuf::from("D:/state"));
        assert_eq!(choose(&folder, Some(PathBuf::new()), user.clone()), user.unwrap());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
