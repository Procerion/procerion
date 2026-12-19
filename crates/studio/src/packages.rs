//! Where Studio finds packages (Studio 0.999.267): first the packages that come with Studio,
//! in `packages/` of its resource folder, then the user's own package folder
//! (`PROCERION_PACKAGES`, else Documents/Procerion/Packages), where Studio installs. A package
//! in the user's folder cannot replace one that comes with Studio.
use plc_catalog::{RuntimeCatalog, RuntimePackage};
use std::path::{Path, PathBuf};

/// The packages that come with Studio, relative to its resource folder.
const BUILT_IN: &str = "packages";

/// The user's own package folder. Tests read it only when they set `PROCERION_PACKAGES`.
pub fn user_folder() -> Option<PathBuf> {
    if cfg!(test) && std::env::var_os("PROCERION_PACKAGES").is_none() {
        return None;
    }
    plc_catalog::user_packages_folder()
}

/// The folders Studio reads packages from, in order.
pub fn roots() -> Vec<PathBuf> {
    let mut roots = vec![PathBuf::from(BUILT_IN)];
    roots.extend(user_folder());
    roots
}

/// Every package Studio can use.
pub fn discover() -> RuntimeCatalog {
    RuntimeCatalog::discover_all(&roots())
}

/// Where a package is installed: the user's folder, or beside Studio's own packages when
/// there is no home folder.
pub fn install_root() -> PathBuf {
    user_folder().unwrap_or_else(|| PathBuf::from(BUILT_IN))
}

/// Whether the user installed the package (it is in the user's folder).
pub fn installed_by_user(package: &RuntimePackage) -> bool {
    user_folder().is_some_and(|folder| within(&package.directory, &folder))
}

fn within(path: &Path, folder: &Path) -> bool {
    match (path.canonicalize(), folder.canonicalize()) {
        (Ok(path), Ok(folder)) => path.starts_with(folder),
        _ => path.starts_with(folder),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studios_own_packages_come_first_and_tests_leave_the_users_folder_alone() {
        if std::env::var_os("PROCERION_PACKAGES").is_none() {
            assert_eq!(roots(), [PathBuf::from("packages")]);
            assert_eq!(install_root(), PathBuf::from("packages"));
        }
        let folder = std::env::temp_dir().join("procerion-user-packages-test");
        assert!(within(&folder.join("org.example"), &folder));
        assert!(!within(Path::new("packages/org.example"), &folder));
    }
}
