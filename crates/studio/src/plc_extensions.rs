//! Extensions on the PLC (plugin API v1.44, runtime v0.79.0): before an upload whose program
//! package runs services of extensions (`services.json`), Studio installs each extension the
//! PLC lacks, or has in an older version than the package Studio has, from the package's
//! `bin/service/<platform>/` folder (see `plc_catalog::ServicePackage`).
use plc_catalog::{RuntimeCatalog, RuntimePackage};
use plc_runtime_client::extensions::{self, ExtensionList};
use plc_runtime_client::{ErrorKind, RpcClient, RpcError};
use std::path::Path;

/// This computer's platform as the runtime names it (`windows-x86_64` …).
pub fn this_platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// The service package with `id`.
pub fn package<'a>(catalog: &'a RuntimeCatalog, id: &str) -> Option<&'a RuntimePackage> {
    catalog
        .packages
        .iter()
        .find(|p| p.id == id && p.service.is_some())
}

/// What to do for one extension the program uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    /// The PLC has it in a version that is new enough, and Studio has none newer.
    Keep,
    /// Install the package's version.
    Install(String),
    /// Neither the PLC nor Studio has a version that is new enough: why.
    Missing(String),
}

/// What to do for the extension `id`, which the program needs in `need` or newer, given the
/// version on the PLC and the package's.
pub fn plan(id: &str, need: &str, on_plc: Option<&str>, in_studio: Option<&str>) -> Plan {
    let usable = |version: &str| need.is_empty() || extensions::at_least(version, need);
    match (on_plc, in_studio.filter(|v| usable(v))) {
        (Some(have), Some(offered)) if extensions::at_least(have, offered) => Plan::Keep,
        (_, Some(offered)) => Plan::Install(offered.to_owned()),
        (Some(have), None) if usable(have) => Plan::Keep,
        (Some(have), None) => Plan::Missing(crate::i18n::format(
            "The program needs the extension {} {} or newer; the PLC has {} and Studio has no newer package.",
            &[id, need, have],
        )),
        (None, None) => Plan::Missing(crate::i18n::format(
            "The program needs the extension {}, which is neither on the PLC nor among Studio's packages (Extensions).",
            &[id],
        )),
    }
}

/// The extension package (`PRCEXT1`) of a service package for `platform`.
pub fn package_bytes(package: &RuntimePackage, platform: &str) -> Result<Vec<u8>, String> {
    let (folder, program) = package.service_files(platform)?;
    let mut files = Vec::new();
    collect(&folder, "", &program, &mut files)?;
    extensions::write_package(
        &package.id,
        &package.version,
        platform,
        package.name_in("en"),
        &program,
        &files,
    )
}

fn collect(
    folder: &Path,
    prefix: &str,
    program: &str,
    files: &mut Vec<(String, Vec<u8>, bool)>,
) -> Result<(), String> {
    let mut entries: Vec<_> = std::fs::read_dir(folder)
        .map_err(|e| format!("{}: {e}", folder.display()))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
        let path = entry.path();
        if path.is_dir() {
            if !prefix.is_empty() {
                return Err(crate::i18n::format(
                    "{}: a service has files at most one folder deep",
                    &[&path.display().to_string()],
                ));
            }
            collect(&path, &format!("{name}/"), program, files)?;
        } else {
            let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            files.push((name.clone(), bytes, name == program));
        }
    }
    Ok(())
}

/// Installs on the connected PLC what the program's services need, before the upload.
pub fn prepare(
    rpc: &mut RpcClient,
    services: &[(String, String)],
    platform: &str,
    mut progress: impl FnMut(&str),
) -> Result<(), RpcError> {
    if services.is_empty() {
        return Ok(());
    }
    let failed = |message: String| RpcError::new(ErrorKind::Failed, message);
    let list: ExtensionList = match rpc.call(extensions::LIST_METHOD, serde_json::json!({})) {
        Ok(value) => serde_json::from_value(value).map_err(|e| failed(e.to_string()))?,
        Err(error) if error.kind == Some(ErrorKind::Unsupported) => {
            return Err(failed(crate::i18n::tr("The program uses services of extensions, which the connected runtime cannot run (runtime v0.79.0 or newer). Update the runtime.").into()));
        }
        Err(error) => return Err(error),
    };
    let catalog = crate::packages::discover();
    for (id, need) in services {
        let on_plc = list
            .extensions
            .iter()
            .find(|e| &e.id == id)
            .map(|e| e.version.as_str());
        let package = package(&catalog, id);
        match plan(id, need, on_plc, package.map(|p| p.version.as_str())) {
            Plan::Keep => {}
            Plan::Missing(why) => return Err(failed(why)),
            Plan::Install(version) => {
                let package = package.expect("a plan to install has a package");
                progress(&crate::i18n::format(
                    "Installing the extension {} {} on the PLC",
                    &[id, &version],
                ));
                let bytes = package_bytes(package, platform).map_err(failed)?;
                let file = std::env::temp_dir().join(format!(
                    "procerion-extension-{}-{}.prcext",
                    std::process::id(),
                    id
                ));
                std::fs::write(&file, &bytes)
                    .map_err(|e| failed(format!("{}: {e}", file.display())))?;
                let outcome = rpc.call(
                    extensions::INSTALL_METHOD,
                    serde_json::json!({ "file": file }),
                );
                let _ = std::fs::remove_file(&file);
                outcome?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_extension_is_installed_when_the_plc_lacks_it_or_has_an_older_one() {
        assert_eq!(
            plan("x", "0.1.0", None, Some("0.2.0")),
            Plan::Install("0.2.0".into())
        );
        assert_eq!(
            plan("x", "0.1.0", Some("0.1.0"), Some("0.2.0")),
            Plan::Install("0.2.0".into())
        );
        assert_eq!(plan("x", "0.1.0", Some("0.2.0"), Some("0.2.0")), Plan::Keep);
        assert_eq!(plan("x", "0.1.0", Some("0.3.0"), Some("0.2.0")), Plan::Keep);
        assert_eq!(plan("x", "0.1.0", Some("0.1.5"), None), Plan::Keep);
        assert!(matches!(
            plan("x", "0.2.0", Some("0.1.0"), None),
            Plan::Missing(_)
        ));
        assert!(matches!(
            plan("x", "0.2.0", None, Some("0.1.0")),
            Plan::Missing(_)
        ));
        assert!(matches!(plan("x", "", None, None), Plan::Missing(_)));
    }

    #[test]
    fn a_service_package_becomes_an_extension_package_with_its_program() {
        let root =
            std::env::temp_dir().join(format!("procerion-service-package-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let folder = root.join("bin/service/linux-arm");
        std::fs::create_dir_all(folder.join("data")).unwrap();
        std::fs::write(folder.join("procerion-x"), b"program").unwrap();
        std::fs::write(folder.join("data/table.json"), b"{}").unwrap();
        let mut package = plc_catalog::RuntimePackage::parse(
            "schema_version = 1\nid = \"org.example.x\"\nname = \"X\"\nversion = \"0.2.0\"\nkind = \"service\"\nstatus = \"service-ready\"\n[service]\nprogram = \"procerion-x\"\n",
        )
        .unwrap();
        package.directory = root.clone();
        assert!(package.service_files("windows-x86_64").is_err());
        let bytes = package_bytes(&package, "linux-arm").unwrap();
        let (header, _) = extensions::read_header(&bytes).unwrap();
        assert_eq!(
            (
                header.id.as_str(),
                header.version.as_str(),
                header.target.as_str()
            ),
            ("org.example.x", "0.2.0", "linux-arm")
        );
        assert_eq!(header.program, "procerion-x");
        let names: Vec<_> = header
            .files
            .iter()
            .map(|f| (f.name.as_str(), f.executable))
            .collect();
        assert_eq!(names, [("data/table.json", false), ("procerion-x", true)]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
