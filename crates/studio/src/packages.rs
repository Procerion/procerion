//! Where Studio finds packages (Studio 0.999.267): first the packages that come with Studio,
//! in `packages/` of its resource folder, then the user's own package folder
//! (`PROCERION_PACKAGES`, else Documents/Procerion/Packages), where Studio installs. A newer
//! version in the user's folder is used instead of the one that comes with Studio (0.999.364),
//! except for the runtimes in [`OWN`], which belong to this very Studio.
use plc_catalog::{store::newer, RuntimeCatalog, RuntimePackage};
use std::path::{Path, PathBuf};

/// The packages that come with Studio, relative to its resource folder.
const BUILT_IN: &str = "packages";
/// Always the version that comes with Studio: it builds and updates the runtime with them.
pub const OWN: [&str; 2] = ["org.procerion.runtime", "org.procerion.openplc"];

/// The user's own package folder. Tests read it only when they set `PROCERION_PACKAGES`.
pub fn user_folder() -> Option<PathBuf> {
    if cfg!(test) && std::env::var_os("PROCERION_PACKAGES").is_none() {
        return None;
    }
    plc_catalog::user_packages_folder()
}

/// Every package Studio can use.
pub fn discover() -> RuntimeCatalog {
    let own = RuntimeCatalog::discover(Path::new(BUILT_IN));
    match user_folder() {
        Some(folder) => together(own, RuntimeCatalog::discover(&folder)),
        None => own,
    }
}

/// The packages that come with Studio with the user's: the newer of two with the same ID.
fn together(mut own: RuntimeCatalog, users: RuntimeCatalog) -> RuntimeCatalog {
    own.warnings.extend(users.warnings);
    for package in users.packages {
        match own.packages.iter_mut().find(|p| p.id == package.id) {
            None => own.packages.push(package),
            Some(first) if !OWN.contains(&first.id.as_str()) => {
                // An older one is left from before Studio brought a newer.
                if newer(&package.version, &first.version) {
                    *first = package;
                }
            }
            Some(first) => own.warnings.push(crate::i18n::format(
                "{} in {} is left out: this Studio uses the one it comes with",
                &[&first.id, &package.directory.display().to_string()],
            )),
        }
    }
    own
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
            assert_eq!(install_root(), PathBuf::from("packages"));
        }
        let folder = std::env::temp_dir().join("procerion-user-packages-test");
        assert!(within(&folder.join("org.example"), &folder));
        assert!(!within(Path::new("packages/org.example"), &folder));
    }

    #[test]
    fn the_newer_of_two_versions_is_used_but_the_runtime_is_studios_own() {
        let package = |id: &str, version: &str, folder: &str| RuntimePackage {
            id: id.into(),
            version: version.into(),
            directory: folder.into(),
            ..RuntimePackage::parse(
                "schema_version = 1\nid = \"org.example\"\nname = \"X\"\nversion = \"1.0.0\"\nkind = \"runtime\"\nstatus = \"planned\"\n",
            )
            .unwrap()
        };
        let catalog = |packages| RuntimeCatalog { packages, warnings: Vec::new() };
        let own = catalog(vec![
            package("org.a", "0.9.0", "own"),
            package("org.b", "0.9.0", "own"),
            package(OWN[0], "0.9.0", "own"),
        ]);
        let users = catalog(vec![
            package("org.a", "0.10.0", "user"),
            package("org.b", "0.8.0", "user"),
            package("org.c", "0.1.0", "user"),
            package(OWN[0], "9.0.0", "user"),
        ]);
        let all = together(own, users);
        let found: Vec<_> = all
            .packages
            .iter()
            .map(|p| (p.id.as_str(), p.directory.to_str().unwrap()))
            .collect();
        assert_eq!(found, [("org.a", "user"), ("org.b", "own"), (OWN[0], "own"), ("org.c", "user")]);
        assert_eq!(all.warnings.len(), 1);
    }
}
