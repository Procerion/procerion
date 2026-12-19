//! Resolve application resources before catalogs, preferences or history are read.
use std::path::{Path, PathBuf};

fn resource_root(path: &Path) -> bool {
    // An installation has the installer's marker; a development tree has the OpenPLC package.
    if path.join(plc_studio::state::INSTALLED).is_file() {
        return true;
    }
    path.join("packages/org.procerion.openplc/package.toml")
        .is_file()
        && path.join("templates").is_dir()
        && path.join("libraries").is_dir()
}

fn resolve(working: &Path, executable: &Path) -> Option<PathBuf> {
    if resource_root(working) {
        return Some(working.to_owned());
    }
    executable
        .parent()?
        .ancestors()
        .find(|path| resource_root(path))
        .map(Path::to_owned)
}

pub fn initialize() {
    let (Ok(working), Ok(executable)) = (std::env::current_dir(), std::env::current_exe()) else {
        return;
    };
    if let Some(root) = resolve(&working, &executable) {
        if root != working {
            if let Err(error) = std::env::set_current_dir(&root) {
                eprintln!(
                    "Could not open Studio resource directory {}: {error}",
                    root.display()
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explorer_and_external_launches_find_history_and_device_packages() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let exe = root.join("target/openplc-milestone-preview/procerion.exe");
        let selected = resolve(exe.parent().unwrap(), &exe).unwrap();
        assert_eq!(selected, root);
        assert!(selected
            .join("packages/org.procerion.openplc/package.toml")
            .is_file());
        assert_eq!(resolve(Path::new("C:/unrelated"), &exe), Some(root.clone()));
        assert_eq!(resolve(&root, &exe), Some(root));
    }
    #[test]
    fn an_installation_is_found_by_its_marker() {
        let root = std::env::temp_dir().join(format!("procerion-installed-{}", std::process::id()));
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::write(root.join(plc_studio::state::INSTALLED), "format = 1\n").unwrap();
        let exe = root.join("bin/procerion.exe");
        assert_eq!(resolve(Path::new("C:/unrelated"), &exe), Some(root.clone()));
        std::fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    fn missing_resources_do_not_switch_to_an_arbitrary_directory() {
        assert!(resolve(
            Path::new("C:/missing-studio-data"),
            Path::new("C:/missing-studio/procerion.exe")
        )
        .is_none());
    }
}
