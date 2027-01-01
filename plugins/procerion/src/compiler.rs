//! `compiler.build` and `compiler.operation` for the `procerion-strucpp` toolchain: STruC++
//! turns the ST source into C++, a C++ compiler builds the program library, and the result is
//! packed as a program package (`program.prcpkg`) with a symbol table. The build runs on a
//! worker thread, so the adapter keeps answering. One build at a time.
//!
//! Node.js runs STruC++: the one on this PC, or one fetched into the tool cache from the verified
//! release when there is none (Windows, adapter 0.11.16).
//!
//! Tools: STruC++ from `PROCERION_COMPILER` or the host's tool cache (installed there from the
//! verified release on first use), and `zig c++` (Clang) from `PROCERION_ZIG` or the tool cache
//! (installed there from the verified release on first use): for this PC itself on Windows
//! (adapter 0.10.0), Linux (adapter 0.11.4) and macOS (adapter 0.11.5), and for a Linux platform other than this PC's, so a program is built with
//! GPL-compatible tools only, as the STruC++ Runtime Library Exception asks. `PROCERION_CXX`
//! names a g++ instead (Linux, a vendor SDK), and Visual C++ is used only when
//! `PROCERION_VCVARS` names its `vcvars64.bat`. `PROCERION_TARGET` names the platform when
//! cross-compiling (`linux-arm` for WAGO PFC200).
use plc_runtime_client::{
    Artifact, BuildJob, BuildOperation, BuildRequest, BuildResult, ErrorKind, OperationRequest,
    OperationState, RpcError,
};
use procerion_runtime::bundle;
use procerion_runtime::toolchain::{symbol_table, zig_target, Cxx, TaskSettings, Toolchain};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub const TOOLCHAIN: &str = "procerion-strucpp";

/// The Zig release `install-zig.ps1` and `install-toolchain.mjs` install.
const ZIG: &str = "0.17.1";

/// Shown when Node.js is missing and the adapter cannot fetch it.
const NO_NODE: &str = "Node.js 22 or newer is missing. Install it from https://nodejs.org and build again.";

/// This PC in the names of Zig's release archives, when the installers have a verified release
/// for it (Windows and Linux on x86-64, Linux on ARM64, macOS).
fn zig_host() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("x86_64-windows"),
        ("linux", "x86_64") => Some("x86_64-linux"),
        ("linux", "aarch64") => Some("aarch64-linux"),
        ("macos", "x86_64") => Some("x86_64-macos"),
        ("macos", "aarch64") => Some("aarch64-macos"),
        _ => None,
    }
}

/// Where the build scripts (`compile-openplc.mjs` and its modules, the installers) are.
#[derive(Clone, Debug)]
pub struct Tools {
    pub scripts: PathBuf,
}

impl Tools {
    /// `PROCERION_SCRIPTS`, or `toolchain/` next to the adapter in its package.
    pub fn find() -> Option<Self> {
        let scripts = std::env::var_os("PROCERION_SCRIPTS")
            .map(PathBuf::from)
            .or_else(|| Some(std::env::current_exe().ok()?.parent()?.join("toolchain")))?;
        scripts
            .join("compile-openplc.mjs")
            .is_file()
            .then_some(Self { scripts })
    }

    /// Node.js 22 or newer: this PC's, or the tool cache's, fetched there on Windows.
    fn node(&self, cache: &Path, log: &mut String, stage: &dyn Fn(&str)) -> Result<PathBuf, String> {
        if let Some(node) = plc_runtime_client::node::find(cache) {
            return Ok(node);
        }
        if !cfg!(all(windows, target_arch = "x86_64")) {
            return Err(procerion_i18n::tr(NO_NODE).into());
        }
        stage(procerion_i18n::tr("Fetching Node.js (the first build only)"));
        log.push_str("Installing Node.js in the tool cache\n");
        self.install("node", cache, None, log)?;
        plc_runtime_client::node::find(cache).ok_or_else(|| procerion_i18n::tr(NO_NODE).into())
    }

    fn strucpp(&self, cache: &Path, node: &Path, log: &mut String, stage: &dyn Fn(&str)) -> Result<PathBuf, String> {
        if let Some(path) = std::env::var_os("PROCERION_COMPILER") {
            return Ok(path.into());
        }
        let package = cache.join("strucpp-0.8.1/node_modules/strucpp");
        if package.join("dist/index.js").is_file() {
            return Ok(package);
        }
        stage(procerion_i18n::tr("Fetching STruC++ (the first build only)"));
        log.push_str("Installing STruC++ 0.8.1 in the tool cache\n");
        self.install("strucpp", cache, Some(node), log)?;
        if !package.join("dist/index.js").is_file() {
            return Err("STruC++ could not be installed; see the log".into());
        }
        Ok(package)
    }

    /// Installs `tool` (`node`, `strucpp` or `zig`) in the tool cache with the verified installer in
    /// `scripts`: `install-<tool>.ps1` on Windows, `install-toolchain.mjs` (Node) elsewhere.
    fn install(&self, tool: &str, cache: &Path, node: Option<&Path>, log: &mut String) -> Result<(), String> {
        let script = if cfg!(windows) {
            format!("install-{tool}.ps1")
        } else {
            "install-toolchain.mjs".to_owned()
        };
        let mut command = if cfg!(windows) {
            let mut command = std::process::Command::new("powershell.exe");
            command
                .env_remove("PSModulePath")
                .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
                .arg(self.scripts.join(&script))
                .arg("-ToolRoot")
                .arg(cache);
            command
        } else {
            let mut command = std::process::Command::new(node.unwrap_or(Path::new("node")));
            command.arg(self.scripts.join(&script)).arg(tool).arg(cache);
            command
        };
        // npm lies beside a fetched Node.js, which is not on the PATH.
        if let Some(folder) = node.and_then(Path::parent).filter(|f| f.is_absolute()) {
            let path = std::env::var_os("PATH").unwrap_or_default();
            let folders = std::iter::once(folder.to_owned()).chain(std::env::split_paths(&path));
            if let Ok(path) = std::env::join_paths(folders) {
                command.env("PATH", path);
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let output = command
            .output()
            .map_err(|e| format!("could not run {script}: {e}"))?;
        log.push_str(&String::from_utf8_lossy(&output.stdout));
        log.push_str(&String::from_utf8_lossy(&output.stderr));
        if !output.status.success() {
            return Err(format!("{script} failed; see the log"));
        }
        Ok(())
    }

    /// Zig: `PROCERION_ZIG`, or the tool cache.
    fn zig(&self, cache: &Path, node: &Path, log: &mut String, stage: &dyn Fn(&str)) -> Result<PathBuf, String> {
        if let Some(path) = std::env::var_os("PROCERION_ZIG") {
            return Ok(path.into());
        }
        let Some(host) = zig_host() else {
            return Err("Zig is missing: set PROCERION_ZIG or PROCERION_CXX".into());
        };
        let program = if cfg!(windows) { "zig.exe" } else { "zig" };
        let zig = cache.join(format!("zig-{ZIG}/zig-{host}-{ZIG}/{program}"));
        if zig.is_file() {
            return Ok(zig);
        }
        stage(procerion_i18n::tr("Fetching the C++ compiler Zig (the first build only, takes a few minutes)"));
        log.push_str(&format!("Installing Zig {ZIG} in the tool cache\n"));
        self.install("zig", cache, Some(node), log)?;
        if !zig.is_file() {
            return Err("Zig could not be installed; see the log".into());
        }
        Ok(zig)
    }

    /// The C++ compiler for `platform`.
    fn cxx(&self, platform: &str, cache: &Path, node: &Path, log: &mut String, stage: &dyn Fn(&str)) -> Result<Cxx, String> {
        if let Some(compiler) = std::env::var_os("PROCERION_CXX") {
            return Ok(Cxx::Gcc {
                compiler: compiler.into(),
            });
        }
        if platform != bundle::current_target() {
            if zig_target(platform).is_none() {
                return Err(format!(
                    "no cross compiler for {platform}: set PROCERION_CXX"
                ));
            }
            return Ok(Cxx::Zig {
                zig: self.zig(cache, node, log, stage)?,
                platform: platform.into(),
            });
        }
        if let Some(vcvars) = std::env::var_os("PROCERION_VCVARS") {
            return Ok(Cxx::Msvc {
                vcvars: vcvars.into(),
            });
        }
        if zig_host().is_some() && zig_target(platform).is_some() {
            return Ok(Cxx::Zig {
                zig: self.zig(cache, node, log, stage)?,
                platform: platform.into(),
            });
        }
        Ok(Cxx::Gcc {
            compiler: "g++".into(),
        })
    }
}

pub struct Builds {
    tools: Option<Tools>,
    current: Option<Arc<Mutex<BuildOperation>>>,
}

impl Default for Builds {
    fn default() -> Self {
        Self::new(Tools::find())
    }
}

impl Builds {
    pub fn new(tools: Option<Tools>) -> Self {
        Self {
            tools,
            current: None,
        }
    }

    /// What `capabilities.compile.toolchains` announces.
    pub fn toolchains(&self) -> Vec<String> {
        self.tools.iter().map(|_| TOOLCHAIN.to_owned()).collect()
    }

    pub fn start(&mut self, request: BuildRequest) -> Result<BuildOperation, RpcError> {
        let invalid = |error: String| RpcError::new(ErrorKind::InvalidRequest, error);
        request.validate().map_err(invalid)?;
        if let Some(current) = &self.current {
            let operation = current.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if operation.id == request.operation {
                return Ok(operation);
            }
            if operation.state == OperationState::Running {
                return Err(RpcError::new(ErrorKind::Busy, procerion_i18n::tr("A build is already running")));
            }
        }
        let tools = self
            .tools
            .clone()
            .filter(|_| request.job.toolchain == TOOLCHAIN)
            .ok_or_else(|| {
                RpcError::new(
                    ErrorKind::Unsupported,
                    procerion_i18n::format("The adapter does not build for {}", &[&(request.job.toolchain).to_string()]),
                )
            })?;
        if !request.job.runtime_io.is_empty() {
            return Err(RpcError::new(
                ErrorKind::Unsupported,
                procerion_i18n::tr("The Procerion runtime has no runtime I/O configuration in the build"),
            ));
        }
        procerion_runtime::bundle::check_extras(request.job.files.iter().map(|f| f.name.as_str()))
            .map_err(|e| RpcError::new(ErrorKind::Unsupported, e))?;
        if let Some(file) = request
            .job
            .files
            .iter()
            .find(|f| !Path::new(&f.path).is_file())
        {
            return Err(invalid(procerion_i18n::format("{} does not exist", &[&(file.path).to_string()])));
        }
        if !Path::new(&request.job.source).is_file() {
            return Err(invalid(procerion_i18n::tr("The source file does not exist").into()));
        }
        if !Path::new(&request.job.output).is_dir() {
            return Err(invalid(procerion_i18n::tr("The build folder does not exist").into()));
        }
        let operation = Arc::new(Mutex::new(BuildOperation {
            id: request.operation.clone(),
            state: OperationState::Running,
            stage: procerion_i18n::tr("Starting build").into(),
            message: String::new(),
            log: String::new(),
            result: None,
        }));
        self.current = Some(operation.clone());
        let reply = operation.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let job = request.job;
        std::thread::spawn(move || build(&tools, &job, &operation));
        Ok(reply)
    }

    pub fn poll(&self, request: OperationRequest) -> Result<BuildOperation, RpcError> {
        self.current
            .as_ref()
            .map(|current| current.lock().unwrap_or_else(|e| e.into_inner()).clone())
            .filter(|operation| operation.id == request.operation)
            .ok_or_else(|| RpcError::new(ErrorKind::InvalidRequest, procerion_i18n::tr("Unknown build operation")))
    }
}

/// The platform the program is built for: the connected runtime's, which Studio passes in the
/// job (plugin API v1.7), else `PROCERION_TARGET`, else this PC's.
pub fn target(job: &BuildJob) -> String {
    job.target
        .clone()
        .or_else(|| std::env::var("PROCERION_TARGET").ok())
        .unwrap_or_else(bundle::current_target)
}

fn build(tools: &Tools, job: &BuildJob, operation: &Mutex<BuildOperation>) {
    let started = Instant::now();
    let set_stage = |stage: &str| {
        operation.lock().unwrap_or_else(|e| e.into_inner()).stage = stage.into();
    };
    let output = PathBuf::from(&job.output);
    let target = target(job);
    let mut log = format!(
        "Toolchain: {TOOLCHAIN}\nTarget: {}\nTask name: {}\nTask instance: {}\nTask interval: {} ms\nBuild source: {}\nBuild directory: {}\n",
        target,
        job.task.name,
        job.task.instance,
        job.task.interval_ms,
        job.source,
        job.output
    );
    let result = (|| -> Result<BuildResult, String> {
        set_stage(procerion_i18n::tr("Preparing STruC++ and the C++ compiler"));
        let cache = Path::new(&job.cache);
        let node = tools.node(cache, &mut log, &set_stage)?;
        let strucpp = tools.strucpp(cache, &node, &mut log, &set_stage)?;
        let cxx = tools.cxx(&target, cache, &node, &mut log, &set_stage)?;
        log.push_str(&format!("C++ compiler: {cxx:?}\n"));
        let toolchain = Toolchain {
            node,
            strucpp,
            scripts: tools.scripts.clone(),
            cxx,
        };
        set_stage(procerion_i18n::tr("Compiling ST with STruC++ and C++"));
        let task = TaskSettings {
            interval_ms: u64::from(job.task.interval_ms),
            instance: job.task.instance.clone(),
            name: job.task.name.clone(),
        };
        let built = toolchain.build(Path::new(&job.source), &output, &task)?;
        log.push_str(&built.log);
        set_stage(procerion_i18n::tr("Packaging the program"));
        let table = symbol_table(&built.debug_map)?;
        let table_path = output.join("symbols.json");
        std::fs::write(
            &table_path,
            serde_json::to_vec(&table).map_err(|e| e.to_string())?,
        )
        .map_err(|e| format!("could not write the symbol table: {e}"))?;
        let package = output.join("program.prcpkg");
        let extras: Vec<(&str, &Path)> = job
            .files
            .iter()
            .map(|f| (f.name.as_str(), Path::new(&f.path)))
            .collect();
        let header =
            bundle::write_with(&package, &target, &built.library, &built.debug_map, &extras)?;
        let bytes = std::fs::read(&package).map_err(|e| e.to_string())?;
        log.push_str(&format!(
            "Program package: {} bytes, {} readable variables\n",
            bytes.len(),
            table.symbols.len()
        ));
        Ok(BuildResult {
            artifact: Artifact {
                path: package.to_string_lossy().into_owned(),
                sha256: format!("{:x}", Sha256::digest(&bytes)),
                program: header.program,
            },
            symbol_table: table_path.to_string_lossy().into_owned(),
        })
    })();
    let stage = operation
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .stage
        .clone();
    match &result {
        Ok(_) => log.push_str(&format!(
            "Build finished in {} ms\n",
            started.elapsed().as_millis()
        )),
        Err(error) => log.push_str(&format!("{error}\nLast build stage: {stage}\n")),
    }
    let log_path = output.join("build.log");
    let logged = std::fs::write(&log_path, &log).is_ok();
    let mut operation = operation.lock().unwrap_or_else(|e| e.into_inner());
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
            let first = error.lines().next().unwrap_or_default().to_owned();
            operation.message = procerion_i18n::format("The build failed during “{}”: {}", &[&stage.to_string(), &first.to_string()]);
        }
    }
}
