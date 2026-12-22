//! Plugin API v1.2 program deployment: `runtime.prepare`, `runtime.commit` and
//! `runtime.operation`.
//!
//! Every call returns quickly; a deployment that takes minutes (the runtime compiles the
//! program) is followed by polling its operation. Nothing here is retried automatically.
use crate::Snapshot;
use serde::{Deserialize, Serialize};

pub const PREPARE_METHOD: &str = "runtime.prepare";
pub const COMMIT_METHOD: &str = "runtime.commit";
pub const OPERATION_METHOD: &str = "runtime.operation";
/// How long a host waits for one deployment before it reports the outcome as unknown.
pub const MAX_DEPLOY_SECONDS: u64 = 600;

/// A built program on the host's file system. Plugins run on the same machine as the
/// host, so `path` is local to both.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artifact {
    pub path: String,
    /// SHA-256 of the file, lowercase hex.
    pub sha256: String,
    /// Identity of the program inside the artifact; the same value `runtime.read` uses.
    pub program: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrepareRequest {
    pub artifact: Artifact,
}

/// What committing the artifact will do. A plan is only valid for its plugin process and
/// until it expires.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub id: String,
    pub artifact: Artifact,
    /// The runtime must be stopped (or empty) before commit.
    pub requires_stop: bool,
    /// The running application is replaced.
    pub replaces_program: bool,
    /// The plugin can restore the previous program if the deployment fails.
    pub rollback: bool,
    pub expires_in_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitRequest {
    pub plan: String,
    /// Online change (v1.47): the new program takes over the values of every variable with the
    /// same path and type. Only sent to a plugin with `capabilities.keep_values`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_values: bool,
    /// Chosen by the host. Committing an operation id again returns that operation
    /// instead of deploying twice.
    pub operation: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationRequest {
    pub operation: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationState {
    Running,
    Succeeded,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Operation {
    pub id: String,
    pub state: OperationState,
    /// Short, human-readable step such as "Compiling on the runtime".
    pub stage: String,
    #[serde(default)]
    pub message: String,
    /// Runtime status after a successful deployment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<Snapshot>,
}

fn token(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

impl Artifact {
    pub fn validate(&self) -> Result<(), String> {
        if self.path.trim().is_empty() || self.path.len() > 4096 {
            return Err(procerion_i18n::tr("Invalid path to the build").into());
        }
        if self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(procerion_i18n::tr("The build's SHA-256 must be 64 lowercase hexadecimal characters").into());
        }
        crate::validate_program(&self.program)
    }
}

pub fn valid_id(id: &str) -> Result<(), String> {
    token(id)
        .then_some(())
        .ok_or_else(|| procerion_i18n::tr("Invalid plan or operation ID").into())
}

impl Operation {
    pub fn validate(&self, id: &str) -> Result<(), String> {
        if self.id != id {
            return Err(procerion_i18n::tr("The answer is for another operation").into());
        }
        if self.state == OperationState::Succeeded && self.snapshot.is_none() {
            return Err(procerion_i18n::tr("Successful upload has no runtime status").into());
        }
        Ok(())
    }
}

/// An operation that is followed by polling until it leaves `running`.
pub(crate) trait Tracked: serde::de::DeserializeOwned {
    fn check(&self, id: &str) -> Result<(), String>;
    fn state(&self) -> OperationState;
    fn stage(&self) -> &str;
}

impl Tracked for Operation {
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

/// A new host-chosen operation id.
pub(crate) fn operation_id() -> String {
    format!(
        "op-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    )
}

/// Sends `start`, then polls `poll` every `interval` until operation `id` is no longer
/// running, reporting each new stage. Every error, including a lost call, goes through
/// `lost`; nothing is retried.
#[allow(clippy::too_many_arguments)]
pub(crate) fn follow<O: Tracked>(
    start: (&str, serde_json::Value),
    poll: &str,
    id: &str,
    limit: std::time::Duration,
    interval: std::time::Duration,
    progress: &mut dyn FnMut(&str),
    lost: &dyn Fn(String) -> String,
    call: &mut dyn FnMut(&str, serde_json::Value) -> Result<serde_json::Value, crate::RpcError>,
) -> Result<O, crate::RpcError> {
    let lost = |error: crate::RpcError| error.map_message(lost);
    let mut request = start;
    let started = std::time::Instant::now();
    let mut stage = String::new();
    loop {
        let operation: O =
            serde_json::from_value(call(request.0, request.1.clone()).map_err(lost)?)
                .map_err(|error| lost(procerion_i18n::format("Invalid operation status: {}", &[&error.to_string()]).into()))?;
        operation.check(id).map_err(|error| lost(error.into()))?;
        if operation.stage() != stage {
            stage = operation.stage().to_owned();
            progress(&stage);
        }
        if operation.state() != OperationState::Running {
            return Ok(operation);
        }
        if started.elapsed() > limit {
            return Err(lost(crate::RpcError::new(
                crate::ErrorKind::Unavailable,
                procerion_i18n::format("The operation had not finished after {} minutes", &[&(limit.as_secs() / 60).to_string()]),
            )));
        }
        std::thread::sleep(interval);
        request = (poll, serde_json::json!({ "operation": id }));
    }
}

/// Prepares, commits and polls one deployment through `call`, reporting each new stage.
/// A failed or lost call is reported, never retried: the runtime may already have the
/// program, so the user must check its status first.
pub(crate) fn run(
    artifact: &Artifact,
    keep_values: bool,
    mut progress: impl FnMut(&str),
    interval: std::time::Duration,
    mut call: impl FnMut(&str, serde_json::Value) -> Result<serde_json::Value, crate::RpcError>,
) -> Result<Snapshot, crate::RpcError> {
    use crate::{ErrorKind, RpcError};
    artifact
        .validate()
        .map_err(|error| RpcError::new(ErrorKind::InvalidRequest, error))?;
    let request = serde_json::to_value(PrepareRequest {
        artifact: artifact.clone(),
    })
    .map_err(|_| procerion_i18n::tr("Invalid upload request"))?;
    let plan: Plan = serde_json::from_value(call(PREPARE_METHOD, request)?)
        .map_err(|error| procerion_i18n::format("Invalid upload plan: {}", &[&error.to_string()]))?;
    valid_id(&plan.id)?;
    if &plan.artifact != artifact {
        return Err(RpcError::new(
            ErrorKind::ArtifactMismatch,
            procerion_i18n::tr("The upload plan is for another build"),
        ));
    }
    let id = operation_id();
    let unknown = |error: String| {
        procerion_i18n::format("{}. The outcome of the upload is unknown; check the runtime status before trying again.", &[&error.to_string()])
    };
    let commit = serde_json::to_value(CommitRequest {
        plan: plan.id,
        keep_values,
        operation: id.clone(),
    })
    .map_err(|_| procerion_i18n::tr("Invalid upload request"))?;
    let operation: Operation = follow(
        (COMMIT_METHOD, commit),
        OPERATION_METHOD,
        &id,
        std::time::Duration::from_secs(MAX_DEPLOY_SECONDS),
        interval,
        &mut progress,
        &unknown,
        &mut call,
    )?;
    match operation.state {
        OperationState::Failed if operation.message.is_empty() => Err(RpcError::new(
            ErrorKind::Failed,
            procerion_i18n::format("The upload failed: {}", &[&(operation.stage).to_string()]),
        )),
        OperationState::Failed => Err(RpcError::new(ErrorKind::Failed, operation.message)),
        _ => operation
            .snapshot
            .ok_or_else(|| unknown(procerion_i18n::tr("Runtime status is missing").into()).into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn artifact() -> Artifact {
        Artifact {
            path: "C:/build/program.zip".into(),
            sha256: "a".repeat(64),
            program: "0f1e2d3c4b5a69788796a5b4c3d2e1f0".into(),
        }
    }

    #[test]
    fn artifacts_need_a_path_a_lowercase_digest_and_a_program() {
        artifact().validate().unwrap();
        for broken in [
            Artifact {
                path: " ".into(),
                ..artifact()
            },
            Artifact {
                sha256: "A".repeat(64),
                ..artifact()
            },
            Artifact {
                sha256: "a".repeat(63),
                ..artifact()
            },
            Artifact {
                program: String::new(),
                ..artifact()
            },
        ] {
            assert!(broken.validate().is_err(), "{broken:?}");
        }
        valid_id("op-1_2.3").unwrap();
        assert!(valid_id("op 1").is_err());
        assert!(valid_id(&"x".repeat(65)).is_err());
    }

    #[test]
    fn operations_must_answer_the_request_and_carry_status_on_success() {
        let operation = Operation {
            id: "op-1".into(),
            state: OperationState::Succeeded,
            stage: "Started".into(),
            message: String::new(),
            snapshot: None,
        };
        assert!(operation.validate("op-1").is_err());
        let running = Operation {
            state: OperationState::Running,
            ..operation
        };
        running.validate("op-1").unwrap();
        assert!(running.validate("op-2").is_err());
    }

    /// Answers like a plugin: a plan, then `stages` polls, then `last` for the operation.
    fn plugin(
        stages: usize,
        last: serde_json::Value,
        calls: &mut Vec<String>,
    ) -> impl FnMut(&str, serde_json::Value) -> Result<serde_json::Value, crate::RpcError> + '_
    {
        let mut operation = String::new();
        move |method, params| {
            calls.push(method.into());
            match method {
                PREPARE_METHOD => Ok(serde_json::json!({
                    "id": "plan-1", "artifact": params["artifact"], "requires_stop": true,
                    "replaces_program": true, "rollback": false, "expires_in_ms": 1000
                })),
                COMMIT_METHOD | OPERATION_METHOD => {
                    if method == COMMIT_METHOD {
                        assert_eq!(params["plan"], "plan-1");
                        operation = params["operation"].as_str().unwrap().into();
                    } else {
                        assert_eq!(params["operation"], operation.as_str());
                    }
                    let polls = calls.iter().filter(|c| *c == OPERATION_METHOD).count();
                    let mut answer = if polls < stages {
                        serde_json::json!({"state": "running", "stage": format!("Steg {}", polls.min(1))})
                    } else {
                        last.clone()
                    };
                    answer["id"] = operation.clone().into();
                    Ok(answer)
                }
                other => Err(format!("ukjent {other}").into()),
            }
        }
    }

    fn snapshot() -> serde_json::Value {
        serde_json::json!({
            "version": "v4.3.1", "state": "RUNNING", "test_server": false,
            "capabilities": {"status": true, "start_stop": true, "deploy": true, "debug": false}
        })
    }

    #[test]
    fn deployments_poll_until_the_runtime_reports_an_outcome() {
        let zero = std::time::Duration::ZERO;
        let mut calls = Vec::new();
        let mut stages = Vec::new();
        let done =
            serde_json::json!({"state": "succeeded", "stage": "Kjører", "snapshot": snapshot()});
        let snapshot = run(
            &artifact(),
            false,
            |s| stages.push(s.to_owned()),
            zero,
            plugin(3, done, &mut calls),
        )
        .unwrap();
        assert!(snapshot.capabilities.deploy);
        assert_eq!(stages, ["Steg 0", "Steg 1", "Kjører"]);
        assert_eq!(
            calls,
            [
                PREPARE_METHOD,
                COMMIT_METHOD,
                OPERATION_METHOD,
                OPERATION_METHOD,
                OPERATION_METHOD
            ]
        );

        let failed =
            serde_json::json!({"state": "failed", "stage": "Bygging feilet", "message": "line 3"});
        let error = run(
            &artifact(),
            false,
            |_| {},
            zero,
            plugin(1, failed, &mut Vec::new()),
        )
        .unwrap_err();
        assert_eq!(
            error,
            crate::RpcError::new(crate::ErrorKind::Failed, "line 3")
        );

        let mut calls = Vec::new();
        let mut lost = plugin(usize::MAX, serde_json::Value::Null, &mut calls);
        let error = run(
            &artifact(),
            false,
            |_| {},
            zero,
            |method, params| {
                if method == OPERATION_METHOD {
                    return Err(crate::RpcError::new(
                        crate::ErrorKind::Lost,
                        "Pluginen svarte ikke",
                    ));
                }
                lost(method, params)
            },
        )
        .unwrap_err();
        assert!(error.message.contains("unknown"), "{error}");
        assert_eq!(
            error.kind,
            Some(crate::ErrorKind::Lost),
            "the kind survives the wrapping"
        );
        drop(lost);
        assert_eq!(
            calls,
            [PREPARE_METHOD, COMMIT_METHOD],
            "no retry after a lost call"
        );

        let wrong = |method: &str, params: serde_json::Value| {
            let mut plan = serde_json::json!({
                "id": "plan-1", "artifact": params["artifact"], "requires_stop": true,
                "replaces_program": true, "rollback": false, "expires_in_ms": 1000
            });
            plan["artifact"]["sha256"] = "b".repeat(64).into();
            assert_eq!(method, PREPARE_METHOD);
            Ok(plan)
        };
        assert_eq!(
            run(&artifact(), false, |_| {}, zero, wrong).unwrap_err().kind,
            Some(crate::ErrorKind::ArtifactMismatch)
        );
    }
}
