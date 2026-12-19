//! Plugin API v1.3 compilation: `compiler.build` and `compiler.operation`.
//!
//! A build can take minutes (the first one may install the compiler), so `compiler.build`
//! only starts it and the host polls the operation. Builds only write into the output
//! directory the host gives, so a failed or lost build is never more than a failed build.
use crate::deploy::{follow, operation_id, valid_id, Artifact, OperationState, Tracked};
use serde::{Deserialize, Serialize};

pub const BUILD_METHOD: &str = "compiler.build";
pub const BUILD_OPERATION_METHOD: &str = "compiler.operation";
/// How long a host waits for one build.
pub const MAX_BUILD_SECONDS: u64 = 600;
const MAX_PATH_CHARS: usize = 4096;
const MAX_RUNTIME_IO_FILES: usize = 16;
const MAX_PACKAGE_FILES: usize = 16;

/// What a compiler plugin builds. Missing means it builds nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Compile {
    /// Toolchain names, matching `[build] toolchain` in package manifests.
    pub toolchains: Vec<String>,
    /// File names the plugin can put in the program package besides the program (v1.8), for
    /// example the signal bus setup. A host sends only these in `compiler.build{files}`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub package_files: Vec<String>,
}

impl Compile {
    pub fn is_empty(&self) -> bool {
        self.toolchains.is_empty()
    }
}

/// The cyclic task the program runs in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub name: String,
    pub instance: String,
    pub interval_ms: u32,
}

/// A runtime-owned I/O configuration file that is built into the program, such as a
/// Modbus master configuration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeIo {
    pub protocol: String,
    pub path: String,
}

/// What to build. Paths are local to host and plugin, which run on the same machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildJob {
    pub toolchain: String,
    /// Structured Text source file.
    pub source: String,
    /// Empty directory for the artifact, the symbol table and the log.
    pub output: String,
    /// Directory where the plugin may keep downloaded tools between builds.
    pub cache: String,
    pub task: Task,
    #[serde(default)]
    pub runtime_io: Vec<RuntimeIo>,
    /// The platform to build for, from the connected runtime's `Snapshot::target` (v1.7).
    /// Missing: the plugin's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Files to put in the program package as they are (v1.8), each named in the plugin's
    /// `capabilities.compile.package_files`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<PackageFile>,
}

/// One extra file for the program package: its name in the package and where it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageFile {
    pub name: String,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildRequest {
    /// Chosen by the host. Starting an operation id again returns that operation.
    pub operation: String,
    #[serde(flatten)]
    pub job: BuildJob,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildResult {
    /// The deployable program, ready for `runtime.prepare`.
    pub artifact: Artifact,
    /// Path of a symbol table file (`SymbolTable`) for `artifact.program`.
    pub symbol_table: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BuildOperation {
    pub id: String,
    pub state: OperationState,
    pub stage: String,
    #[serde(default)]
    pub message: String,
    /// Path of the build log, when there is one.
    #[serde(default)]
    pub log: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<BuildResult>,
}

fn path(text: &str, what: &str) -> Result<(), String> {
    (!text.trim().is_empty() && text.chars().count() <= MAX_PATH_CHARS)
        .then_some(())
        .ok_or_else(|| procerion_i18n::format("Invalid path for {}", &[what]))
}

fn identifier(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && text.len() <= 64
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

impl Task {
    pub fn validate(&self) -> Result<(), String> {
        if !identifier(&self.name) || !identifier(&self.instance) {
            return Err(procerion_i18n::tr("Task and instance names must be IEC identifiers of at most 64 characters").into());
        }
        if !(1..=60_000).contains(&self.interval_ms) {
            return Err(procerion_i18n::tr("The task interval must be between 1 and 60000 ms").into());
        }
        Ok(())
    }
}

impl BuildJob {
    pub fn validate(&self) -> Result<(), String> {
        valid_id(&self.toolchain).map_err(|_| procerion_i18n::tr("Invalid toolchain name").to_string())?;
        path(&self.source, "kildefilen")?;
        path(&self.output, "byggekatalogen")?;
        path(&self.cache, procerion_i18n::tr("the tool folder"))?;
        self.task.validate()?;
        if let Some(target) = &self.target {
            valid_target(target)?;
        }
        if self.runtime_io.len() > MAX_RUNTIME_IO_FILES {
            return Err(procerion_i18n::tr("Too many I/O configurations").into());
        }
        for io in &self.runtime_io {
            valid_id(&io.protocol).map_err(|_| procerion_i18n::tr("Invalid I/O protocol").to_string())?;
            path(&io.path, procerion_i18n::tr("the I/O configuration"))?;
        }
        if self.files.len() > MAX_PACKAGE_FILES {
            return Err(procerion_i18n::tr("Too many files for the program package").into());
        }
        for (i, file) in self.files.iter().enumerate() {
            let plain = !file.name.is_empty()
                && file.name.len() <= 64
                && !file.name.starts_with('.')
                && file
                    .name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
            if !plain {
                return Err(procerion_i18n::format("Invalid file name in the program package: {}", &[&(file.name).to_string()]));
            }
            if self.files[..i].iter().any(|f| f.name == file.name) {
                return Err(procerion_i18n::format("{} appears twice in the program package", &[&(file.name).to_string()]));
            }
            path(&file.path, procerion_i18n::tr("the program package file"))?;
        }
        Ok(())
    }
}

/// A platform name: `{os}-{arch}`, lower case, for example `linux-arm` or `windows-x86_64`.
pub fn valid_target(target: &str) -> Result<(), String> {
    // The schema's pattern: ^[a-z0-9_]+(-[a-z0-9_]+)+$, at most 32 characters.
    let ok = target.len() <= 32
        && target.split('-').count() >= 2
        && target.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        });
    if ok {
        Ok(())
    } else {
        Err(procerion_i18n::tr("Invalid target platform").into())
    }
}

impl BuildRequest {
    pub fn validate(&self) -> Result<(), String> {
        valid_id(&self.operation)?;
        self.job.validate()
    }
}

impl BuildOperation {
    pub fn validate(&self, id: &str) -> Result<(), String> {
        if self.id != id {
            return Err(procerion_i18n::tr("The answer is for another operation").into());
        }
        if !self.log.is_empty() {
            path(&self.log, procerion_i18n::tr("the build log"))?;
        }
        match (&self.state, &self.result) {
            (OperationState::Succeeded, None) => Err(procerion_i18n::tr("Successful build has no result").into()),
            (OperationState::Succeeded, Some(result)) => {
                result.artifact.validate()?;
                path(&result.symbol_table, "symboltabellen")
            }
            _ => Ok(()),
        }
    }
}

impl Tracked for BuildOperation {
    fn check(&self, id: &str) -> Result<(), String> {
        self.validate(id)
    }
    fn state(&self) -> OperationState {
        self.state
    }
    fn stage(&self) -> &str {
        &self.stage
    }
}

/// The outcome of a build that ran to the end. `log` is the plugin's log path, if any.
#[derive(Clone, Debug)]
pub struct Build {
    pub result: Result<BuildResult, String>,
    pub log: String,
}

/// Starts and polls one build through `call`. `Err` means the build could not be followed
/// to the end; a build that failed is `Ok` with an `Err` result and usually a log.
pub(crate) fn run(
    job: &BuildJob,
    mut progress: impl FnMut(&str),
    interval: std::time::Duration,
    mut call: impl FnMut(&str, serde_json::Value) -> Result<serde_json::Value, crate::RpcError>,
) -> Result<Build, crate::RpcError> {
    job.validate()
        .map_err(|error| crate::RpcError::new(crate::ErrorKind::InvalidRequest, error))?;
    let id = operation_id();
    let request = serde_json::to_value(BuildRequest {
        operation: id.clone(),
        job: job.clone(),
    })
    .map_err(|_| procerion_i18n::tr("Invalid build request"))?;
    let lost = |error: String| procerion_i18n::format("{}. The build was cancelled.", &[&error.to_string()]);
    let operation: BuildOperation = follow(
        (BUILD_METHOD, request),
        BUILD_OPERATION_METHOD,
        &id,
        std::time::Duration::from_secs(MAX_BUILD_SECONDS),
        interval,
        &mut progress,
        &lost,
        &mut call,
    )?;
    let result = match operation.result {
        Some(result) if operation.state == OperationState::Succeeded => Ok(result),
        _ if operation.message.is_empty() => Err(procerion_i18n::format("The build failed: {}", &[&(operation.stage).to_string()])),
        _ => Err(operation.message),
    };
    Ok(Build {
        result,
        log: operation.log,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn job() -> BuildJob {
        BuildJob {
            toolchain: "openplc-v4".into(),
            source: "C:/build/Main.st".into(),
            output: "C:/build".into(),
            cache: "C:/cache".into(),
            task: Task {
                name: "MainTask".into(),
                instance: "MainInstance".into(),
                interval_ms: 100,
            },
            runtime_io: vec![RuntimeIo {
                protocol: "modbus".into(),
                path: "C:/build/io/modbus_master.json".into(),
            }],
            target: None,
            files: Vec::new(),
        }
    }

    #[test]
    fn jobs_need_paths_a_valid_task_and_named_protocols() {
        job().validate().unwrap();
        let mut broken = vec![job(), job(), job(), job(), job()];
        broken[0].source = " ".into();
        broken[1].task.name = "1Task".into();
        broken[2].task.interval_ms = 0;
        broken[3].runtime_io[0].protocol = "mod bus".into();
        broken[4].toolchain = String::new();
        for job in broken {
            assert!(job.validate().is_err(), "{job:?}");
        }
        let request = serde_json::to_value(BuildRequest {
            operation: "op-1".into(),
            job: job(),
        })
        .unwrap();
        assert_eq!(request["operation"], "op-1");
        assert_eq!(request["task"]["interval_ms"], 100);
    }

    fn plugin(last: Value) -> impl FnMut(&str, Value) -> Result<Value, crate::RpcError> {
        let mut id = String::new();
        let mut polls = 0;
        move |method, params| {
            if method == BUILD_METHOD {
                assert_eq!(params["toolchain"], "openplc-v4");
                id = params["operation"].as_str().unwrap().into();
            } else {
                assert_eq!(method, BUILD_OPERATION_METHOD);
                assert_eq!(params["operation"], id.as_str());
                polls += 1;
            }
            let mut answer = if polls < 2 {
                json!({"state": "running", "stage": "Kompilerer"})
            } else {
                last.clone()
            };
            answer["id"] = id.clone().into();
            Ok(answer)
        }
    }

    #[test]
    fn builds_are_polled_to_a_result_or_a_logged_failure() {
        let zero = std::time::Duration::ZERO;
        let mut stages = Vec::new();
        let done = json!({"state": "succeeded", "stage": "Ferdig", "log": "C:/build/build.log",
            "result": {"artifact": {"path": "C:/build/program.zip", "sha256": "a".repeat(64),
            "program": "0f1e2d3c4b5a69788796a5b4c3d2e1f0"}, "symbol_table": "C:/build/symbols.json"}});
        let build = run(&job(), |s| stages.push(s.to_owned()), zero, plugin(done)).unwrap();
        assert_eq!(stages, ["Kompilerer", "Ferdig"]);
        assert_eq!(build.log, "C:/build/build.log");
        assert_eq!(build.result.unwrap().symbol_table, "C:/build/symbols.json");

        let failed = json!({"state": "failed", "stage": "Kompilering feilet",
            "message": "Main.st:3: error", "log": "C:/build/build.log"});
        let build = run(&job(), |_| {}, zero, plugin(failed)).unwrap();
        assert_eq!(build.result.unwrap_err(), "Main.st:3: error");
        assert_eq!(build.log, "C:/build/build.log");

        let empty = json!({"state": "succeeded", "stage": "Ferdig"});
        let error = run(&job(), |_| {}, zero, plugin(empty)).unwrap_err();
        assert!(error.message.contains("has no result"), "{error}");
    }
}
