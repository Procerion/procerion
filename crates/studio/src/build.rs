use std::path::{Path, PathBuf};

/// The `[build] toolchain` this module builds for. The package's plugin compiles; Studio
/// validates the source first and checks what the plugin returns.
pub const TOOLCHAIN: &str = "openplc-v4";
/// Toolchains whose ST Studio checks the same way: both compile with STruC++ 0.7.0 and the
/// same generated configuration. `procerion-strucpp` is the Procerion runtime's.
pub const TOOLCHAINS: &[&str] = &[TOOLCHAIN, "procerion-strucpp"];
const MAX_LOG_BYTES: u64 = 4 * 1024 * 1024;
const MAX_SYMBOL_TABLE_BYTES: u64 = 64 * 1024 * 1024;
pub use plc_studio::watch_data::Variable;
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Artifact {
    pub runtime_io: Option<crate::runtime_io::Config>,
    pub task: crate::task::Settings,
    pub source: String,
    pub zip: String,
    pub sha256: String,
    pub md5: String,
    pub variables: Vec<Variable>,
    pub log: String,
    /// The platform it was built for, for example `linux-arm`; none for this PC.
    #[serde(default)]
    pub target: Option<String>,
    /// The RETAIN and PERSISTENT variables the runtime keeps (plugin API v1.31); none when
    /// the compiler plugin does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retained: Option<Vec<String>>,
    /// The extensions whose services the program package runs on the PLC (`services.json`,
    /// plugin API v1.44), as (id, lowest version): installed on the PLC before an upload.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<(String, String)>,
}

impl Artifact {
    /// Whether a path of the build is a global variable's, also a member of it (`Power.U1`): it
    /// does not begin with the instance of a program a task calls.
    pub fn is_global(&self, path: &str) -> bool {
        let root = path.split(['.', '[']).next().unwrap_or(path);
        root.len() == path.len()
            || !(root.eq_ignore_ascii_case(&self.task.instance)
                || self.task.entries().iter().any(|call| call.instance.eq_ignore_ascii_case(root)))
    }
}

/// Where the last build of a device in a project is remembered, so Watch works after the
/// project is opened again without a new build.
fn last_builds() -> PathBuf {
    plc_studio::state::path("last-builds")
}

/// The file name for a project file and device.
pub fn last_build_key(project: &Path, device: u64) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(format!("{}\n{device}", project.display()).as_bytes());
    format!("{digest:x}")[..32].to_owned()
}

/// Remembers a device's last build (the symbol table and where the program package lies).
pub fn remember(key: &str, artifact: &Artifact) -> Result<(), String> {
    remember_in(&last_builds(), key, artifact)
}

fn remember_in(directory: &Path, key: &str, artifact: &Artifact) -> Result<(), String> {
    std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    let text = serde_json::to_string(artifact).map_err(|e| e.to_string())?;
    let path = directory.join(format!("{key}.json"));
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&temp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&temp, &path).map_err(|e| e.to_string())
}

/// The last build of a device, if its program package is still there unchanged.
pub fn recall(key: &str) -> Option<Artifact> {
    recall_in(&last_builds(), key)
}

fn recall_in(directory: &Path, key: &str) -> Option<Artifact> {
    use sha2::Digest;
    let text = read_limited(&directory.join(format!("{key}.json")), 16 * 1024 * 1024).ok()?;
    let artifact: Artifact = serde_json::from_slice(&text).ok()?;
    let zip = std::fs::read(&artifact.zip).ok()?;
    (format!("{:x}", sha2::Sha256::digest(&zip)) == artifact.sha256).then_some(artifact)
}
/// The installed OpenPLC package plugin, for tests that build with the real compiler.
#[cfg(test)]
fn test_compiler() -> PathBuf {
    let mut package = plc_catalog::RuntimePackage::parse(include_str!(
        "../../../packages/org.procerion.openplc/package.toml"
    ))
    .unwrap();
    package.directory =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/org.procerion.openplc");
    package.executable().unwrap_or_default()
}
#[cfg(test)]
pub fn compile(source: String) -> Result<Artifact, String> {
    compile_with_task(source, crate::task::Settings::default())
}
#[cfg(test)]
pub fn compile_with_task(source: String, task: crate::task::Settings) -> Result<Artifact, String> {
    compile_with_progress(source, task, |_| {})
}
#[cfg(test)]
pub fn compile_with_progress(
    source: String,
    task: crate::task::Settings,
    progress: impl FnMut(&str),
) -> Result<Artifact, String> {
    compile_with_io(source, task, None, &test_compiler(), progress)
}
/// An absolute path PowerShell-based toolchains accept (no verbatim prefix).
fn absolute(path: &Path) -> Result<PathBuf, String> {
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    Ok(PathBuf::from(
        path.to_string_lossy().trim_start_matches(r"\\?\"),
    ))
}
fn read_limited(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > max {
        return Err(format!("{} er for stor", path.display()));
    }
    std::fs::read(path).map_err(|e| e.to_string())
}
/// Builds `source` with the compiler plugin at `compiler` for the OpenPLC toolchain.
#[cfg(test)]
pub fn compile_with_io(
    source: String,
    task: crate::task::Settings,
    runtime_io: Option<crate::runtime_io::Config>,
    compiler: &Path,
    progress: impl FnMut(&str),
) -> Result<Artifact, String> {
    compile_with_toolchain(source, task, runtime_io, compiler, TOOLCHAIN, None, Vec::new(), progress)
}
/// Builds `source` with the compiler plugin at `compiler` for `toolchain`, one of
/// [`TOOLCHAINS`]. `target` is the connected runtime's platform (plugin API v1.7); `None` leaves
/// it to the plugin. `package` are extra files (name, content) for the program package (plugin
/// API v1.8), for example the KNX bus setup.
#[allow(clippy::too_many_arguments)]
/// Gzip of `bytes` (the project copy in a package).
pub fn gzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    use std::io::Write;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(bytes).map_err(|e| e.to_string())?;
    encoder.finish().map_err(|e| e.to_string())
}

/// The project text from a gzip copy, at most `limit` bytes unpacked.
pub fn gunzip(bytes: &[u8], limit: u64) -> Result<String, String> {
    use std::io::Read;
    let mut text = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .take(limit + 1)
        .read_to_end(&mut text)
        .map_err(|e| e.to_string())?;
    if text.len() as u64 > limit {
        return Err(crate::i18n::tr("Prosjektkopien er større enn en prosjektfil kan være.").into());
    }
    String::from_utf8(text).map_err(|e| e.to_string())
}

pub fn compile_with_toolchain(
    source: String,
    task: crate::task::Settings,
    runtime_io: Option<crate::runtime_io::Config>,
    compiler: &Path,
    toolchain: &str,
    target: Option<String>,
    package: Vec<(String, String)>,
    mut progress: impl FnMut(&str),
) -> Result<Artifact, String> {
    if !TOOLCHAINS.contains(&toolchain) {
        return Err(format!("Studio bygger ikke for byggekjeden «{toolchain}»."));
    }
    progress("Local source validation");
    if let Some(config) = &runtime_io {
        config
            .validate_source(&source)
            .map_err(|error| format!("Build stage: runtime I/O validation\n{error}"))?;
    }
    task.validate()
        .map_err(|error| format!("Build stage: local validation\n{error}"))?;
    if source.len() > 1_000_000 {
        return Err("ST-kilden er for stor.".into());
    }
    let issues = crate::build_diagnostics::preflight(&source);
    if !issues.is_empty() {
        return Err(format!(
            "Build stage: local validation\n{}",
            crate::build_diagnostics::log(&issues)
        ));
    }
    progress("Preparing build directory");
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let root = plc_studio::state::path(format!("editor-builds/{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let root = absolute(&root)?;
    let cache = &plc_studio::state::path("toolchains");
    std::fs::create_dir_all(cache).map_err(|e| e.to_string())?;
    let cache = absolute(cache)?;
    let file = root.join("Main.st");
    std::fs::write(&file, &source).map_err(|e| e.to_string())?;
    let mut io = Vec::new();
    if let Some(config) = runtime_io.as_ref().filter(|config| config.enabled) {
        let directory = root.join("runtime-io");
        std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        let path = directory.join("modbus_master.json");
        std::fs::write(&path, &config.json).map_err(|e| e.to_string())?;
        progress("Including runtime-owned Modbus I/O configuration");
        io.push(plc_runtime_client::RuntimeIo {
            protocol: "modbus".into(),
            path: path.to_string_lossy().into(),
        });
    }
    let services = package
        .iter()
        .find(|(name, _)| name == plc_runtime_client::extensions::SETUP_FILE)
        .map(|(_, text)| serde_json::from_str::<plc_runtime_client::extensions::ServiceSetup>(text))
        .transpose()
        .map_err(|error| format!("Build stage: services\n{error}"))?
        .map(|setup| setup.services.into_iter().map(|s| (s.id, s.version)).collect())
        .unwrap_or_default();
    let mut files = Vec::new();
    if !package.is_empty() {
        let directory = root.join("package");
        std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        for (name, text) in &package {
            let path = directory.join(name);
            if name == plc_runtime_client::project_copy::FILE {
                // The project copy goes compressed; the runtime keeps it as it comes.
                std::fs::write(&path, gzip(text.as_bytes())?).map_err(|e| e.to_string())?;
            } else {
                std::fs::write(&path, text).map_err(|e| e.to_string())?;
            }
            files.push(plc_runtime_client::PackageFile {
                name: name.clone(),
                path: path.to_string_lossy().into(),
            });
        }
        progress("Including the signal bus setup in the program package");
    }
    let job = plc_runtime_client::BuildJob {
        toolchain: toolchain.into(),
        source: file.to_string_lossy().into(),
        output: root.to_string_lossy().into(),
        cache: cache.to_string_lossy().into(),
        task: plc_runtime_client::Task {
            name: task.name.clone(),
            instance: task.instance.clone(),
            interval_ms: task.interval_ms,
        },
        runtime_io: io,
        target: target.clone(),
        files,
    };
    progress("Starting compiler plugin");
    let build = plc_runtime_client::RpcClient::spawn(compiler)
        .and_then(|mut plugin| plugin.build(&job, &mut progress))
        .map_err(|error| format!("Build stage: compiler plugin\n{error}"))?;
    let mut log = if build.log.is_empty() {
        "The compiler plugin wrote no build log.".to_owned()
    } else {
        read_limited(Path::new(&build.log), MAX_LOG_BYTES)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_else(|error| format!("Build log unavailable: {error}"))
    };
    let result = match build.result {
        Ok(result) => result,
        Err(error) => return Err(format!("{log}\n{error}")),
    };
    progress("Verifying artifact and debug map");
    let verified = verify(&root, &result);
    let (variables, retained) = match verified {
        Ok(verified) => verified,
        Err(error) => {
            return Err(format!(
                "{log}\nBuild stage: artifact verification\n{error}"
            ))
        }
    };
    log.push_str(&format!(
        "\nStudio verified artifact hash and symbol table ({} readable variables).",
        variables.len()
    ));
    Ok(Artifact {
        runtime_io,
        task,
        source,
        zip: result.artifact.path,
        sha256: result.artifact.sha256,
        md5: result.artifact.program,
        variables,
        log,
        target,
        retained,
        services,
    })
}
/// Deletes the folder of a build nobody keeps (a test run, a build from the command line).
pub fn discard(artifact: &Artifact) {
    let builds = plc_studio::state::path("editor-builds");
    let Ok(builds) = absolute(&builds) else { return };
    let ours = format!("{}-", std::process::id());
    // The folder this process made for the build, whatever lies between it and the package.
    let folder = Path::new(&artifact.zip).ancestors().find(|p| p.parent() == Some(builds.as_path()));
    if let Some(folder) = folder.filter(|f| f.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&ours))) {
        let _ = std::fs::remove_dir_all(folder);
    }
}
/// Deletes the folders of every build this process has made since `started`, also those that
/// failed: a command keeps none of them.
pub fn discard_since(started: std::time::SystemTime) {
    let started = started.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(u128::MAX);
    let ours = format!("{}-", std::process::id());
    let folders = std::fs::read_dir(plc_studio::state::path("editor-builds")).into_iter().flatten().flatten();
    for folder in folders {
        let name = folder.file_name().to_string_lossy().into_owned();
        // The number of an older process can come back: the time tells its folders from ours.
        if name.strip_prefix(&ours).and_then(|at| at.parse::<u128>().ok()).is_some_and(|at| at >= started) {
            let _ = std::fs::remove_dir_all(folder.path());
        }
    }
}
/// Checks that the plugin's artifact and symbol table lie in the build directory, that the
/// artifact has the reported hash and that the symbols belong to it.
fn verify(
    root: &Path,
    result: &plc_runtime_client::BuildResult,
) -> Result<(Vec<Variable>, Option<Vec<String>>), String> {
    use sha2::Digest;
    let inside = |path: &str| {
        absolute(Path::new(path))
            .ok()
            .filter(|path| path.starts_with(root))
            .ok_or_else(|| format!("{path} ligger ikke i byggekatalogen"))
    };
    let zip = std::fs::read(inside(&result.artifact.path)?).map_err(|e| e.to_string())?;
    if format!("{:x}", sha2::Sha256::digest(&zip)) != result.artifact.sha256 {
        return Err("Bygget har en annen SHA-256 enn pluginen oppga".into());
    }
    let table: plc_runtime_client::SymbolTable = serde_json::from_slice(&read_limited(
        &inside(&result.symbol_table)?,
        MAX_SYMBOL_TABLE_BYTES,
    )?)
    .map_err(|error| format!("{} {error}", crate::i18n::tr("Ugyldig symboltabell:")))?;
    if table.schema_version != 1 || table.program != result.artifact.program {
        return Err("Symboltabellen hører ikke til bygget".into());
    }
    if let Some(retained) = &table.retained {
        if retained.len() > 65_536 {
            return Err("Symboltabellen hører ikke til bygget".into());
        }
    }
    Ok((
        table
            .symbols
            .iter()
            .filter_map(Variable::from_symbol)
            .collect(),
        table.retained,
    ))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_build_is_remembered_while_its_package_is_unchanged() {
        use sha2::Digest;
        let dir = std::env::temp_dir().join(format!("procerion-last-build-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let zip = dir.join("program.zip");
        std::fs::write(&zip, b"package").unwrap();
        let artifact = Artifact {
            runtime_io: None,
            task: Default::default(),
            source: "PROGRAM Main END_PROGRAM".into(),
            zip: zip.to_string_lossy().into(),
            sha256: format!("{:x}", sha2::Sha256::digest(b"package")),
            md5: "program-1".into(),
            variables: Vec::new(),
            log: "log".into(),
            target: Some("linux-arm".into()),
            retained: None,
            services: Vec::new(),
        };
        let key = last_build_key(Path::new("C:/projects/Blink.procerion"), 7);
        assert_eq!(key.len(), 32);
        assert_ne!(key, last_build_key(Path::new("C:/projects/Blink.procerion"), 8));
        let memory = dir.join("last-builds");
        assert_eq!(recall_in(&memory, &key), None);
        remember_in(&memory, &key, &artifact).unwrap();
        assert_eq!(recall_in(&memory, &key), Some(artifact.clone()));
        // A changed or missing package is not used.
        std::fs::write(&zip, b"other").unwrap();
        assert_eq!(recall_in(&memory, &key), None);
        std::fs::remove_file(&zip).unwrap();
        assert_eq!(recall_in(&memory, &key), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_known_toolchains_are_built_and_no_plugin_starts_otherwise() {
        let mut stages = Vec::new();
        let Err(error) = compile_with_toolchain(
            "PROGRAM Main END_PROGRAM".into(),
            Default::default(),
            None,
            Path::new("not-started"),
            "vendor-x",
            None,
            Vec::new(),
            |stage| stages.push(stage.to_owned()),
        ) else {
            panic!("built for an unknown toolchain");
        };
        assert!(error.contains("vendor-x"), "{error}");
        assert!(stages.is_empty());
        assert!(TOOLCHAINS.contains(&"procerion-strucpp") && TOOLCHAINS.contains(&TOOLCHAIN));
    }

    #[test]
    fn preflight_progress_never_starts_external_build_for_unfinished_declaration() {
        let mut stages = Vec::new();
        let error = compile_with_progress(
            "VAR_GLOBAL Motor: END_VAR PROGRAM Main END_PROGRAM".into(),
            Default::default(),
            |stage| stages.push(stage.to_owned()),
        )
        .err()
        .unwrap();
        assert_eq!(stages, ["Local source validation"]);
        assert!(error.contains("Build stage: local validation"));
        assert!(error.contains("Compiler was not started"));
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_build_reports_stages_and_preserves_final_log() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let mut stages = Vec::new();
        let result = compile_with_progress(
            "PROGRAM ProgressTest VAR Flag:BOOL; END_VAR Flag:=NOT Flag; END_PROGRAM".into(),
            Default::default(),
            |stage| stages.push(stage.to_owned()),
        );
        let broken = format!(
            "{}PROGRAM Broken VAR Flag:BOOL; END_VAR Flag:='wrong'; END_PROGRAM",
            crate::build_diagnostics::marker("Broken", Some(7))
        );
        let failure = compile_with_progress(broken, Default::default(), |_| {});
        std::env::set_current_dir(previous).unwrap();
        let error = failure.err().expect("invalid BOOL assignment must fail");
        assert!(error.contains("PROCERION_DIAGNOSTIC "));
        assert!(error.contains("Broken"));
        assert!(error.contains("Last build stage: Compiling Structured Text"));
        let artifact = result.unwrap();
        assert_eq!(stages.first().unwrap(), "Local source validation");
        assert!(stages
            .iter()
            .any(|stage| stage == "Starting compiler plugin"));
        assert_eq!(stages.last().unwrap(), "Verifying artifact and debug map");
        for step in [
            "[1/3] Compiling",
            "[2/3] Validating debug map",
            "[3/3] Packaging",
        ] {
            assert!(
                artifact.log.contains(step),
                "polling may skip short stages, the log may not"
            );
        }
        assert!(artifact.log.contains("Artifact and debug map verified"));
        assert!(artifact.log.contains("Studio verified artifact hash"));
        assert!(std::path::Path::new(&artifact.zip).is_file());
    }

    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run in isolation"]
    fn real_build_includes_explicit_runtime_io() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let config = crate::runtime_io::tests::config();
        let result = compile_with_io(
            "PROGRAM Main VAR A AT %QX0.0:BOOL; B AT %QX0.1:BOOL; END_VAR A:=NOT A; B:=NOT A; END_PROGRAM".into(),
            Default::default(), Some(config.clone()), &test_compiler(), |_| {});
        std::env::set_current_dir(previous).unwrap();
        let artifact = result.unwrap();
        assert_eq!(artifact.runtime_io, Some(config));
        assert!(artifact
            .log
            .contains("Including explicit runtime Modbus configuration"));
        println!("Runtime I/O artifact: {}", artifact.zip);
    }

    #[test]
    fn wrong_dint_source_binding_stops_before_external_build() {
        let mut config = crate::runtime_io::Config::import(
            include_str!("../tests/fixtures/modbus-source/modbus_master.json").into(),
        )
        .unwrap();
        config.enabled = true;
        let mut stages = Vec::new();
        let result = compile_with_io(
            "PROGRAM Main VAR Wrong AT %ID100:REAL; END_VAR END_PROGRAM".into(),
            Default::default(),
            Some(config),
            Path::new("unused"),
            |stage| stages.push(stage.to_owned()),
        );
        let error = result
            .err()
            .expect("DINT type mismatch must block the compiler");
        assert!(error.contains("runtime I/O validation"));
        assert!(error.contains("DINT declaration AT %ID100"));
        assert_eq!(stages, ["Local source validation"]);
    }
    #[test]
    #[ignore = "requires installed compiler and PROCERION_TEST_ROOT; run alone, no runtime traffic"]
    fn real_modbus_source_build_includes_dint_recipe() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let mut config = crate::runtime_io::Config::import(
            include_str!("../tests/fixtures/modbus-source/modbus_master.json").into(),
        )
        .unwrap();
        config.enabled = true;
        let source = format!(
            "{}\n{}",
            include_str!("../tests/fixtures/modbus-source/FB_LINK_WATCH.st"),
            include_str!("../tests/fixtures/modbus-source/Main.st")
        );
        let result = compile_with_io(
            source,
            Default::default(),
            Some(config.clone()),
            &test_compiler(),
            |_| {},
        );
        std::env::set_current_dir(previous).unwrap();
        let artifact = result.unwrap();
        assert_eq!(artifact.runtime_io, Some(config.clone()));
        assert!(artifact
            .log
            .contains("Including explicit runtime Modbus configuration"));
        assert!(std::path::Path::new(&artifact.zip).is_file());
        println!("Modbus source artifact: {}", artifact.zip);
        let types = artifact
            .variables
            .iter()
            .filter(|variable| variable.kind == "DINT")
            .count();
        assert!(
            types >= 11,
            "Located DINTs must remain visible in the debug map"
        );
    }
    #[test]
    fn incomplete_gvl_stops_before_external_build() {
        let source = format!(
            "{}VAR_GLOBAL\nMotor :\nEND_VAR\nPROGRAM Main END_PROGRAM",
            crate::build_diagnostics::marker("GVL", Some(0))
        );
        let error = match compile(source) {
            Err(error) => error,
            Ok(_) => panic!("unfinished declaration must fail"),
        };
        assert!(error.contains("GVL:2:1"));
        assert!(error.contains("Compiler was not started"));
    }

    #[test]
    #[ignore = "requires separately installed compiler and project working directory"]
    fn editor_build_produces_matching_artifact() {
        std::env::set_current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .unwrap();
        let linked =
            compile(include_str!("../../../examples/st/linked-program.st").into()).unwrap();
        assert!(linked
            .variables
            .iter()
            .any(|v| v.path.ends_with("COUNTER.COUNT")));
        let artifact = compile(include_str!("../../../examples/blink/src/Main.st").into()).unwrap();
        assert!(std::path::Path::new(&artifact.zip).is_file());
        assert!(artifact
            .variables
            .iter()
            .any(|v| v.path == "MAININSTANCE.COUNTER" && v.kind == "INT"));
        assert_eq!(artifact.md5.len(), 32);
        let mut document = crate::networks::Document::default();
        document.networks[0].graph = crate::fbd::Graph::default();
        let source = crate::fbd_compile::to_st(&document, "FbdLogic").unwrap();
        let artifact = compile(source).unwrap();
        assert_eq!(artifact.variables.len(), 3);
        assert!(artifact.variables.iter().all(|v| v.kind == "BOOL"));
        for kind in [
            crate::fbd::BlockKind::Sr,
            crate::fbd::BlockKind::Rs,
            crate::fbd::BlockKind::Rising,
            crate::fbd::BlockKind::Falling,
            crate::fbd::BlockKind::Xor,
            crate::fbd::BlockKind::Nand,
            crate::fbd::BlockKind::Nor,
            crate::fbd::BlockKind::Ton,
            crate::fbd::BlockKind::Tof,
            crate::fbd::BlockKind::Tp,
            crate::fbd::BlockKind::Ctu,
            crate::fbd::BlockKind::Ctd,
        ] {
            let graph = &mut document.networks[0].graph;
            graph.blocks[1].kind = kind;
            graph.wires.retain(|w| w.pin == 0);
            if kind.inputs() == 2 {
                graph.wires.push(crate::fbd::Wire {
                    from_pin: 0,
                    from: 1,
                    to: 2,
                    pin: 1,
                    feedback: false,
                    inverted: false,
                });
            }
            let source = crate::fbd_compile::to_st(&document, "FbdLogic").unwrap();
            assert!(!compile(source).unwrap().variables.is_empty());
        }
        let graph = &mut document.networks[0].graph;
        graph.blocks[1].kind = crate::fbd::BlockKind::Not;
        graph.wires.retain(|w| w.pin == 0);
        graph
            .connect(crate::fbd::Wire {
                from_pin: 0,
                from: 2,
                to: 2,
                pin: 0,
                feedback: true,
                inverted: false,
            })
            .unwrap();
        assert!(
            !compile(crate::fbd_compile::to_st(&document, "FeedbackLogic").unwrap())
                .unwrap()
                .variables
                .is_empty()
        );
        let graph = &mut document.networks[0].graph;
        *graph = crate::fbd::Graph::default();
        graph.blocks[0].binding = "Enable".into();
        graph.blocks[2].binding = "Lamp".into();
        let source = crate::fbd_compile::with_declarations(
            &document,
            "BoundLogic",
            "VAR Enable : BOOL := TRUE; Lamp : BOOL; END_VAR",
        )
        .unwrap();
        let artifact = compile(source).unwrap();
        assert!(artifact
            .variables
            .iter()
            .any(|v| v.path == "MAININSTANCE.LAMP"));
        let graph = &mut document.networks[0].graph;
        *graph = crate::fbd::Graph::default();
        graph.blocks[1].kind = crate::fbd::BlockKind::And;
        graph.blocks[1].input_count = 4;
        for pin in 1..4 {
            graph.wires.push(crate::fbd::Wire {
                from_pin: 0,
                from: 1,
                to: 2,
                pin,
                feedback: false,
                inverted: false,
            });
        }
        assert!(
            !compile(crate::fbd_compile::to_st(&document, "FourInputs").unwrap())
                .unwrap()
                .variables
                .is_empty()
        );
    }
    #[test]
    fn device_point_addresses_are_kept_as_the_plugin_gave_them() {
        let symbol = plc_runtime_client::Symbol {
            path: "Plant.TS".into(),
            kind: "LREAL".into(),
            address: serde_json::json!({"object": 8388609}),
        };
        let variable = Variable::from_symbol(&symbol).unwrap();
        assert_eq!(variable.size, 8);
        assert_eq!(variable.symbol(), symbol);
        let text = serde_json::to_string(&variable).unwrap();
        assert!(text.contains("\"object\":8388609"));
        let back: Variable = serde_json::from_str(&text).unwrap();
        assert_eq!(back, variable);
        // An older remembered build has no address field.
        let old: Variable = serde_json::from_str(r#"{"arrayIdx":1,"elemIdx":2,"path":"A","type":"BOOL","size":1}"#).unwrap();
        assert_eq!(old.address, None);
    }
    #[test]
    fn debug_map_leaves_become_plugin_api_symbols() {
        let variable = Variable {
            address: None,
            array: 2,
            element: 7,
            path: "RES0.MAIN.ET".into(),
            kind: "TIME".into(),
            size: 8,
        };
        let symbol = variable.symbol();
        assert_eq!(symbol.path, "RES0.MAIN.ET");
        assert_eq!(symbol.kind, "TIME");
        assert_eq!(
            symbol.address,
            serde_json::json!({"array": 2, "element": 7})
        );
        let back = Variable::from_symbol(&symbol).unwrap();
        assert_eq!((back.array, back.element, back.size), (2, 7, 8));
        let mut other = symbol.clone();
        other.address = serde_json::json!({"array": 256, "element": 0});
        assert!(Variable::from_symbol(&other).is_none());
        other.address = symbol.address.clone();
        other.kind = "WSTRING".into();
        assert!(Variable::from_symbol(&other).is_none());
        other.kind = "STRING".into();
        assert_eq!(Variable::from_symbol(&other).unwrap().size, plc_runtime_client::STRING_IMAGE_BYTES, "STRING from plugin API v1.13");
    }
}
