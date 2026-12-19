//! `compiler.build` and `compiler.operation` for the `openplc-v4` toolchain: the packaged
//! STruC++ build script runs as a separate process on a worker thread, so the adapter
//! keeps answering while it compiles. One build at a time.
use plc_runtime_client::{
    validate_program, width, Artifact, BuildJob, BuildOperation, BuildRequest, BuildResult,
    ErrorKind, OperationRequest, OperationState, RpcError, Symbol, SymbolTable,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Instant,
};

pub const TOOLCHAIN: &str = "openplc-v4";
const PACKAGE_ID: &str = "org.procerion.openplc";
const SCRIPT: &str = "build-openplc-test.ps1";
const MAX_IO_CONFIG_BYTES: u64 = 256 * 1024;
const MAX_DEBUG_MAP_BYTES: u64 = 64 * 1024 * 1024;

/// Runs one build, passing every line of output to `line`. `Err` holds what the toolchain
/// reported when it failed.
pub trait Toolchain: Send + Sync {
    fn run(&self, job: &Job, line: &mut dyn FnMut(&str)) -> Result<(), String>;
}

/// A validated build with the inputs the build script expects.
pub struct Job {
    pub source: PathBuf,
    pub output: PathBuf,
    pub cache: PathBuf,
    pub task: plc_runtime_client::Task,
    /// Directory holding `modbus_master.json`, when the program owns Modbus I/O.
    pub protocol_config: Option<PathBuf>,
}

/// The build script installed next to the adapter executable in the package.
pub struct Script(PathBuf);

impl Script {
    pub fn packaged() -> Option<Self> {
        if !cfg!(windows) {
            return None;
        }
        let path = std::env::current_exe()
            .ok()?
            .parent()?
            .join("toolchain")
            .join(SCRIPT);
        path.is_file().then_some(Self(path))
    }
}

/// Windows PowerShell's path provider does not accept verbatim paths.
fn plain(path: &Path) -> String {
    path.to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_owned()
}

impl Toolchain for Script {
    fn run(&self, job: &Job, line: &mut dyn FnMut(&str)) -> Result<(), String> {
        use std::io::{BufRead, Read};
        let mut command = std::process::Command::new("powershell.exe");
        command.env_remove("PSModulePath");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        command
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(plain(&self.0))
            .arg("-SourceFile")
            .arg(plain(&job.source))
            .arg("-OutputRoot")
            .arg(plain(&job.output))
            .arg("-ToolRoot")
            .arg(plain(&job.cache))
            .arg("-TaskIntervalMs")
            .arg(job.task.interval_ms.to_string())
            .arg("-ProgramInstance")
            .arg(&job.task.instance)
            .arg("-TaskName")
            .arg(&job.task.name);
        if let Some(directory) = &job.protocol_config {
            command.arg("-ProtocolConfigRoot").arg(plain(directory));
        }
        let mut child = command
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|error| format!("{} {error}", procerion_i18n::tr("Could not start the build script:")))?;
        let mut stderr = child.stderr.take().unwrap();
        let errors = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = stderr.read_to_end(&mut bytes);
            String::from_utf8_lossy(&bytes).into_owned()
        });
        let mut reader = std::io::BufReader::new(child.stdout.take().unwrap());
        let mut bytes = Vec::new();
        while reader.read_until(b'\n', &mut bytes).is_ok_and(|n| n > 0) {
            line(String::from_utf8_lossy(&bytes).trim_end());
            bytes.clear();
        }
        let status = child.wait().map_err(|error| error.to_string())?;
        let errors = errors.join().unwrap_or_default();
        for text in errors.lines() {
            line(text);
        }
        if status.success() {
            Ok(())
        } else {
            Err(format!("Byggeskriptet avsluttet med {status}"))
        }
    }
}

pub struct Builds {
    toolchain: Option<Arc<dyn Toolchain>>,
    current: Option<Arc<Mutex<BuildOperation>>>,
}

impl Default for Builds {
    fn default() -> Self {
        Self::new(Script::packaged().map(|script| Arc::new(script) as Arc<dyn Toolchain>))
    }
}

/// A stage from the build script in the user's language. The script writes English.
fn stage_text(stage: &str) -> String {
    match stage.strip_prefix("Compiling Structured Text with STruC++ ") {
        Some(version) => procerion_i18n::format("Compiling Structured Text with STruC++ {}", &[version]),
        None => procerion_i18n::tr(stage).to_owned(),
    }
}

/// A line of the build script's output in the user's language: a stage after its `[n/3]`
/// prefix, or a line the catalog knows (the script's own messages). Compiler diagnostics and
/// other lines stay as written.
fn translated_line(line: &str) -> String {
    let trimmed = line.trim();
    for prefix in ["[1/3] ", "[2/3] ", "[3/3] "] {
        if let Some(stage) = trimmed.strip_prefix(prefix) {
            return format!("{prefix}{}", stage_text(stage));
        }
    }
    match procerion_i18n::tr(trimmed) {
        same if same == trimmed => line.to_owned(),
        other => other.to_owned(),
    }
}

fn stage_of(line: &str) -> Option<&str> {
    ["[1/3] ", "[2/3] ", "[3/3] "]
        .iter()
        .find_map(|prefix| line.trim().strip_prefix(prefix))
        .filter(|stage| !stage.is_empty())
}

impl Builds {
    pub fn new(toolchain: Option<Arc<dyn Toolchain>>) -> Self {
        Self {
            toolchain,
            current: None,
        }
    }

    /// What `capabilities.compile.toolchains` announces.
    pub fn toolchains(&self) -> Vec<String> {
        self.toolchain
            .iter()
            .map(|_| TOOLCHAIN.to_owned())
            .collect()
    }

    pub fn start(&mut self, request: BuildRequest) -> Result<BuildOperation, RpcError> {
        let invalid = |error| RpcError::new(ErrorKind::InvalidRequest, error);
        request.validate().map_err(invalid)?;
        if let Some(current) = &self.current {
            let operation = current.lock().unwrap().clone();
            if operation.id == request.operation {
                return Ok(operation);
            }
            if operation.state == OperationState::Running {
                return Err(RpcError::new(ErrorKind::Busy, procerion_i18n::tr("A build is already running")));
            }
        }
        let toolchain = self
            .toolchain
            .clone()
            .filter(|_| request.job.toolchain == TOOLCHAIN)
            .ok_or_else(|| {
                RpcError::new(
                    ErrorKind::Unsupported,
                    procerion_i18n::format("The adapter does not build for {}", &[&request.job.toolchain]),
                )
            })?;
        let job = prepare(&request.job).map_err(invalid)?;
        let operation = Arc::new(Mutex::new(BuildOperation {
            id: request.operation,
            state: OperationState::Running,
            stage: procerion_i18n::tr("Starting build").into(),
            message: String::new(),
            log: String::new(),
            result: None,
        }));
        self.current = Some(operation.clone());
        let reply = operation.lock().unwrap().clone();
        std::thread::spawn(move || build(&*toolchain, &job, &operation));
        Ok(reply)
    }

    pub fn poll(&self, request: OperationRequest) -> Result<BuildOperation, RpcError> {
        self.current
            .as_ref()
            .map(|current| current.lock().unwrap().clone())
            .filter(|operation| operation.id == request.operation)
            .ok_or_else(|| RpcError::new(ErrorKind::InvalidRequest, "Ukjent byggeoperasjon"))
    }
}

/// Checks the host's paths and lays out the inputs the build script expects.
fn prepare(job: &BuildJob) -> Result<Job, String> {
    let source = PathBuf::from(&job.source);
    if !source.is_file() {
        return Err(procerion_i18n::tr("The source file does not exist").into());
    }
    let output = PathBuf::from(&job.output);
    if !output.is_dir() {
        return Err(procerion_i18n::tr("The build folder does not exist").into());
    }
    let cache = PathBuf::from(&job.cache);
    std::fs::create_dir_all(&cache)
        .map_err(|error| format!("{} {error}", procerion_i18n::tr("Could not create the tool folder:")))?;
    let protocol_config = match job.runtime_io.as_slice() {
        [] => None,
        [io] if io.protocol == "modbus" => {
            let file = Path::new(&io.path);
            let size = std::fs::metadata(file)
                .map_err(|_| procerion_i18n::tr("The Modbus configuration does not exist"))?
                .len();
            if size > MAX_IO_CONFIG_BYTES {
                return Err(procerion_i18n::tr("The Modbus configuration is larger than 256 KiB").into());
            }
            let directory = output.join("protocol-config");
            std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
            std::fs::copy(file, directory.join("modbus_master.json"))
                .map_err(|error| error.to_string())?;
            Some(directory)
        }
        _ => return Err(procerion_i18n::tr("The OpenPLC build supports only one Modbus configuration").into()),
    };
    Ok(Job {
        source,
        output,
        cache,
        task: job.task.clone(),
        protocol_config,
    })
}

fn build(toolchain: &dyn Toolchain, job: &Job, operation: &Mutex<BuildOperation>) {
    let started = Instant::now();
    let mut output = String::new();
    let result = toolchain.run(job, &mut |line| {
        output.push_str(&translated_line(line));
        output.push('\n');
        if let Some(stage) = stage_of(line) {
            operation.lock().unwrap().stage = stage_text(stage);
        }
    });
    let stage = operation.lock().unwrap().stage.clone();
    let mut log = format!(
        "Task name: {}\nTask instance: {}\nTask interval: {} ms\nBuild source: {}\nBuild directory: {}\n{output}Last build stage: {stage}\nElapsed: {} ms",
        job.task.name,
        job.task.instance,
        job.task.interval_ms,
        job.source.display(),
        job.output.display(),
        started.elapsed().as_millis()
    );
    let result = result.and_then(|()| {
        log.push_str("\nBuild stage: artifact verification");
        collect(&job.output)
    });
    match &result {
        Ok(_) => log.push_str(&format!(
            "\nArtifact and debug map verified. Total elapsed: {} ms",
            started.elapsed().as_millis()
        )),
        Err(error) => log.push_str(&format!("\n{error}")),
    }
    let log_path = job.output.join("build.log");
    let logged = std::fs::write(&log_path, &log).is_ok();
    let mut operation = operation.lock().unwrap();
    operation.log = if logged {
        log_path.to_string_lossy().into_owned()
    } else {
        String::new()
    };
    match result {
        Ok(result) => {
            operation.state = OperationState::Succeeded;
            operation.stage = procerion_i18n::tr("Build finished").into();
            operation.result = Some(result);
        }
        Err(error) => {
            operation.state = OperationState::Failed;
            operation.message = procerion_i18n::format("The build failed during “{}”: {}", &[&stage, &error.to_string()]);
        }
    }
}

/// Reads what the build script produced and writes the symbol table.
fn collect(output: &Path) -> Result<BuildResult, String> {
    #[derive(Deserialize)]
    struct Leaf {
        #[serde(rename = "arrayIdx")]
        array: u8,
        #[serde(rename = "elemIdx")]
        element: u16,
        path: String,
        #[serde(rename = "type")]
        kind: String,
        size: usize,
    }
    #[derive(Deserialize)]
    struct Map {
        md5: String,
        leaves: Vec<Leaf>,
    }
    let map_path = output.join("debug-map.json");
    if std::fs::metadata(&map_path).map_or(true, |m| m.len() > MAX_DEBUG_MAP_BYTES) {
        return Err(procerion_i18n::tr("The debug map is missing or too large").into());
    }
    let map: Map =
        serde_json::from_slice(&std::fs::read(&map_path).map_err(|error| error.to_string())?)
            .map_err(|error| format!("{} {error}", procerion_i18n::tr("Invalid debug map:")))?;
    validate_program(&map.md5)?;
    let zip = output.join("program.zip");
    let bytes = std::fs::read(&zip).map_err(|_| procerion_i18n::tr("The build has no program.zip"))?;
    let table = SymbolTable {
        schema_version: 1,
        runtime: PACKAGE_ID.into(),
        program: map.md5.clone(),
        symbols: map
            .leaves
            .into_iter()
            // STRING stays out: this plugin does not carry it (variables.strings is false).
            .filter(|leaf| leaf.kind != "STRING" && width(&leaf.kind) == Some(leaf.size))
            .map(|leaf| Symbol {
                path: leaf.path,
                kind: leaf.kind,
                address: serde_json::json!({"array": leaf.array, "element": leaf.element}),
            })
            .collect(),
        retained: None,
    };
    let table_path = output.join("symbols.json");
    std::fs::write(
        &table_path,
        serde_json::to_vec(&table).map_err(|error| error.to_string())?,
    )
    .map_err(|error| format!("{} {error}", procerion_i18n::tr("Could not write the symbol table:")))?;
    Ok(BuildResult {
        artifact: Artifact {
            path: zip.to_string_lossy().into_owned(),
            sha256: format!("{:x}", Sha256::digest(&bytes)),
            program: map.md5,
        },
        symbol_table: table_path.to_string_lossy().into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use plc_runtime_client::{RuntimeIo, Task};

    /// Writes what the real script writes, or fails like a compile error.
    struct Fake {
        fail: bool,
    }

    impl Toolchain for Fake {
        fn run(&self, job: &Job, line: &mut dyn FnMut(&str)) -> Result<(), String> {
            line("[1/3] Compiling Structured Text with STruC++ 0.7.0");
            if self.fail {
                line("Main.st:3: undefined variable X");
                return Err("Byggeskriptet avsluttet med exit code: 1".into());
            }
            assert!(job
                .protocol_config
                .as_ref()
                .unwrap()
                .join("modbus_master.json")
                .is_file());
            std::fs::write(job.output.join("program.zip"), b"PK\x03\x04zip").unwrap();
            std::fs::write(
                job.output.join("debug-map.json"),
                r#"{"md5":"0f1e2d3c4b5a69788796a5b4c3d2e1f0","leaves":[
                {"arrayIdx":0,"elemIdx":3,"path":"MAININSTANCE.RUN","type":"BOOL","size":1},
                {"arrayIdx":1,"elemIdx":0,"path":"MAININSTANCE.NAME","type":"STRING","size":127}]}"#,
            )
            .unwrap();
            line("[3/3] Packaging generated runtime sources");
            Ok(())
        }
    }

    fn request(name: &str, operation: &str) -> BuildRequest {
        let root =
            std::env::temp_dir().join(format!("procerion-compiler-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("Main.st"), "PROGRAM Main END_PROGRAM").unwrap();
        std::fs::write(root.join("modbus.json"), "{}").unwrap();
        let path = |file: &str| root.join(file).to_string_lossy().into_owned();
        BuildRequest {
            operation: operation.into(),
            job: BuildJob {
                toolchain: TOOLCHAIN.into(),
                source: path("Main.st"),
                output: root.to_string_lossy().into_owned(),
                cache: path("cache"),
                task: Task {
                    name: "MainTask".into(),
                    instance: "MainInstance".into(),
                    interval_ms: 100,
                },
                runtime_io: vec![RuntimeIo {
                    protocol: "modbus".into(),
                    path: path("modbus.json"),
                }],
                target: None,
                files: Vec::new(),
            },
        }
    }

    fn finish(builds: &Builds, id: &str) -> BuildOperation {
        for _ in 0..500 {
            let operation = builds
                .poll(OperationRequest {
                    operation: id.into(),
                })
                .unwrap();
            if operation.state != OperationState::Running {
                return operation;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("build did not finish");
    }

    #[test]
    fn a_build_yields_a_hashed_artifact_and_a_symbol_table_of_readable_variables() {
        let mut builds = Builds::new(Some(Arc::new(Fake { fail: false })));
        assert_eq!(builds.toolchains(), [TOOLCHAIN]);
        let started = builds.start(request("ok", "op-1")).unwrap();
        assert_eq!(started.state, OperationState::Running);
        let done = finish(&builds, "op-1");
        let result = done.result.clone().expect("result");
        assert_eq!(result.artifact.program, "0f1e2d3c4b5a69788796a5b4c3d2e1f0");
        assert_eq!(
            result.artifact.sha256,
            format!("{:x}", Sha256::digest(b"PK\x03\x04zip"))
        );
        let table: SymbolTable =
            serde_json::from_slice(&std::fs::read(&result.symbol_table).unwrap()).unwrap();
        assert_eq!(table.runtime, PACKAGE_ID);
        assert_eq!(table.symbols.len(), 1, "STRING is not readable");
        assert_eq!(
            table.symbols[0].address,
            serde_json::json!({"array": 0, "element": 3})
        );
        let log = std::fs::read_to_string(&done.log).unwrap();
        assert!(log.contains("Task name: MainTask") && log.contains("verified"));
        done.validate("op-1").unwrap();
        assert_eq!(
            builds.start(request("ok", "op-1")).unwrap().state,
            OperationState::Succeeded,
            "the same operation id is not built twice"
        );
    }

    #[test]
    fn failed_and_refused_builds_are_reported_with_their_log() {
        let mut builds = Builds::new(Some(Arc::new(Fake { fail: true })));
        builds.start(request("fail", "op-2")).unwrap();
        let failed = finish(&builds, "op-2");
        assert_eq!(failed.state, OperationState::Failed);
        assert!(
            failed.message.contains("Compiling Structured Text"),
            "{}",
            failed.message
        );
        assert!(std::fs::read_to_string(&failed.log)
            .unwrap()
            .contains("undefined variable X"));

        let mut other = request("refuse", "op-3");
        other.job.toolchain = "codesys".into();
        assert!(builds.start(other).is_err());
        let mut missing = request("refuse", "op-4");
        missing.job.source.push_str(".missing");
        assert!(builds.start(missing).is_err());
        let mut none = Builds::new(None);
        assert!(none.toolchains().is_empty());
        assert!(none.start(request("refuse", "op-5")).is_err());
    }
}
