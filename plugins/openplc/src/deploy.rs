//! `runtime.prepare`, `runtime.commit` and `runtime.operation` on top of OpenPLC's upload
//! and on-runtime compilation. One deployment at a time; nothing is retried.
use crate::milestone::{read_package, DEPLOY_LIMIT};
use crate::Session;
use plc_runtime_client::{
    valid_id, CommitRequest, Operation, OperationRequest, OperationState, Plan, PrepareRequest,
    RunState, Snapshot,
};
use plc_runtime_client::{ErrorKind, RpcError};
use serde_json::Value;
use std::time::{Duration, Instant};

const PLAN_LIFETIME: Duration = Duration::from_secs(300);
const MAX_LOG_CHARS: usize = 4000;

/// What a deployment needs from the runtime; `Session` in production, a fake in tests.
pub trait Target {
    fn deploy_allowed(&self) -> bool;
    fn state(&mut self) -> Result<RunState, RpcError>;
    fn upload(&mut self, path: &str, sha256: &str) -> Result<(), RpcError>;
    /// OpenPLC's compilation-status reply.
    fn compilation(&mut self) -> Result<Value, RpcError>;
    fn start(&mut self) -> Result<Snapshot, RpcError>;
}

impl Target for Session {
    fn deploy_allowed(&self) -> bool {
        Session::deploy_allowed(self)
    }
    fn state(&mut self) -> Result<RunState, RpcError> {
        self.status().map(|snapshot| snapshot.state)
    }
    fn upload(&mut self, path: &str, sha256: &str) -> Result<(), RpcError> {
        Session::upload(self, path, sha256).map(|_| ())
    }
    fn compilation(&mut self) -> Result<Value, RpcError> {
        self.request("compilation-status", None)
    }
    fn start(&mut self) -> Result<Snapshot, RpcError> {
        Session::start(self)
    }
}

#[derive(Default)]
pub struct Deployments {
    plan: Option<(Plan, Instant)>,
    operation: Option<Operation>,
    plans: u64,
}

impl Deployments {
    fn running(&self) -> bool {
        self.operation
            .as_ref()
            .is_some_and(|operation| operation.state == OperationState::Running)
    }

    pub fn prepare(
        &mut self,
        target: &mut impl Target,
        request: PrepareRequest,
    ) -> Result<Plan, RpcError> {
        let artifact = request.artifact;
        artifact
            .validate()
            .map_err(|error| RpcError::new(ErrorKind::InvalidRequest, error))?;
        if artifact.program.len() != 32 || !artifact.program.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(RpcError::new(
                ErrorKind::InvalidRequest,
                procerion_i18n::tr("The program identity is not an OpenPLC build MD5"),
            ));
        }
        if !target.deploy_allowed() {
            return Err(RpcError::new(ErrorKind::Unsupported, procerion_i18n::tr(DEPLOY_LIMIT)));
        }
        if self.running() {
            return Err(RpcError::new(
                ErrorKind::Busy,
                procerion_i18n::tr("An upload is already running"),
            ));
        }
        read_package(&artifact.path, &artifact.sha256)?;
        target.state()?;
        self.plans += 1;
        let plan = Plan {
            id: format!("plan-{}", self.plans),
            artifact,
            requires_stop: true,
            replaces_program: true,
            rollback: false,
            expires_in_ms: PLAN_LIFETIME.as_millis() as u64,
        };
        self.plan = Some((plan.clone(), Instant::now()));
        Ok(plan)
    }

    pub fn commit(
        &mut self,
        target: &mut impl Target,
        request: CommitRequest,
    ) -> Result<Operation, RpcError> {
        let invalid = |error| RpcError::new(ErrorKind::InvalidRequest, error);
        valid_id(&request.plan).map_err(invalid)?;
        valid_id(&request.operation).map_err(invalid)?;
        if let Some(operation) = &self.operation {
            if operation.id == request.operation {
                return Ok(operation.clone());
            }
        }
        if self.running() {
            return Err(RpcError::new(ErrorKind::Busy, procerion_i18n::tr("Another upload is running")));
        }
        let plan = match self.plan.take() {
            Some((plan, created)) if plan.id == request.plan => {
                if created.elapsed() > PLAN_LIFETIME {
                    return Err(invalid(
                        procerion_i18n::tr("The upload plan has expired. Make a new plan.").into(),
                    ));
                }
                plan
            }
            other => {
                self.plan = other;
                return Err(invalid(
                    procerion_i18n::tr("Unknown or already used upload plan").into(),
                ));
            }
        };
        if !matches!(target.state()?, RunState::Empty | RunState::Stopped) {
            return Err(RpcError::new(
                ErrorKind::InvalidState,
                procerion_i18n::tr("Stop the runtime before the program is uploaded"),
            ));
        }
        target.upload(&plan.artifact.path, &plan.artifact.sha256)?;
        let operation = Operation {
            id: request.operation,
            state: OperationState::Running,
            stage: procerion_i18n::tr("Compiling on the runtime").into(),
            message: String::new(),
            snapshot: None,
        };
        self.operation = Some(operation.clone());
        Ok(operation)
    }

    pub fn poll(
        &mut self,
        target: &mut impl Target,
        request: OperationRequest,
    ) -> Result<Operation, RpcError> {
        let operation = self
            .operation
            .as_mut()
            .filter(|operation| operation.id == request.operation)
            .ok_or_else(|| {
                RpcError::new(ErrorKind::InvalidRequest, procerion_i18n::tr("Unknown upload operation"))
            })?;
        if operation.state != OperationState::Running {
            return Ok(operation.clone());
        }
        let status = target.compilation()?;
        match status.get("status").and_then(Value::as_str) {
            Some("UNZIPPING" | "COMPILING") => {}
            Some("SUCCESS") => match target.start() {
                Ok(snapshot) => {
                    operation.state = OperationState::Succeeded;
                    operation.stage = procerion_i18n::tr("The program is running").into();
                    operation.snapshot = Some(snapshot);
                }
                Err(error) => {
                    operation.state = OperationState::Failed;
                    operation.stage = procerion_i18n::tr("Start failed").into();
                    operation.message =
                        procerion_i18n::format("The program was built, but the runtime did not start: {}", &[&error.to_string()]);
                }
            },
            Some("FAILED") => {
                let logs = match status.get("logs") {
                    Some(Value::String(text)) => text.clone(),
                    Some(other) => other.to_string(),
                    None => String::new(),
                };
                operation.state = OperationState::Failed;
                operation.stage = procerion_i18n::tr("Building on the runtime failed").into();
                operation.message = procerion_i18n::format("Building on the runtime failed: {}", &[&(logs.chars().take(MAX_LOG_CHARS).collect::<String>()).to_string()]);
            }
            _ => {
                operation.state = OperationState::Failed;
                operation.stage = procerion_i18n::tr("Unknown build status").into();
                operation.message =
                    procerion_i18n::tr("Unexpected build status. Check the runtime before trying again.").into();
            }
        }
        Ok(operation.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plc_runtime_client::{Artifact, Capabilities};
    use serde_json::json;
    use sha2::{Digest, Sha256};

    struct Fake {
        allowed: bool,
        state: RunState,
        uploads: usize,
        compilation: Vec<Value>,
    }

    impl Target for Fake {
        fn deploy_allowed(&self) -> bool {
            self.allowed
        }
        fn state(&mut self) -> Result<RunState, RpcError> {
            Ok(self.state.clone())
        }
        fn upload(&mut self, _: &str, _: &str) -> Result<(), RpcError> {
            self.uploads += 1;
            Ok(())
        }
        fn compilation(&mut self) -> Result<Value, RpcError> {
            Ok(self.compilation.remove(0))
        }
        fn start(&mut self) -> Result<Snapshot, RpcError> {
            self.state = RunState::Running;
            Ok(Snapshot {
                version: "v4.3.1".into(),
                state: RunState::Running,
                capabilities: Capabilities::default(),
                test_server: false,
                target: None,
                services: Vec::new(),
                io: None,
                remote_io: Vec::new(),
                tasks: Vec::new(),
                drivers: Vec::new(),
                login: None,
            })
        }
    }

    fn package(name: &str) -> Artifact {
        let path = std::env::temp_dir().join(format!(
            "procerion-deploy-{name}-{}.zip",
            std::process::id()
        ));
        let bytes = b"PK\x03\x04 test program";
        std::fs::write(&path, bytes).unwrap();
        Artifact {
            path: path.to_string_lossy().into(),
            sha256: format!("{:x}", Sha256::digest(bytes)),
            program: "c".repeat(32),
        }
    }

    fn fake(compilation: Vec<Value>) -> Fake {
        Fake {
            allowed: true,
            state: RunState::Stopped,
            uploads: 0,
            compilation,
        }
    }

    #[test]
    fn a_plan_is_committed_once_and_polled_until_the_program_runs() {
        let artifact = package("commit");
        let mut target = fake(vec![
            json!({"status": "COMPILING"}),
            json!({"status": "SUCCESS"}),
        ]);
        let mut deployments = Deployments::default();
        let plan = deployments
            .prepare(
                &mut target,
                PrepareRequest {
                    artifact: artifact.clone(),
                },
            )
            .unwrap();
        assert!(plan.requires_stop && !plan.rollback);
        let commit = CommitRequest {
            plan: plan.id.clone(),
            keep_values: false,
            operation: "op-1".into(),
        };
        let started = deployments.commit(&mut target, commit.clone()).unwrap();
        assert_eq!(started.state, OperationState::Running);
        assert_eq!(deployments.commit(&mut target, commit).unwrap().id, "op-1");
        assert_eq!(target.uploads, 1, "a repeated commit must not upload again");
        let poll = || OperationRequest {
            operation: "op-1".into(),
        };
        let running = deployments.poll(&mut target, poll()).unwrap();
        assert_eq!(running.state, OperationState::Running);
        let done = deployments.poll(&mut target, poll()).unwrap();
        assert_eq!(done.state, OperationState::Succeeded);
        assert_eq!(done.snapshot.unwrap().state, RunState::Running);
        assert_eq!(
            deployments.poll(&mut target, poll()).unwrap().state,
            OperationState::Succeeded
        );
        let reused = CommitRequest {
            plan: plan.id,
            keep_values: false,
            operation: "op-2".into(),
        };
        assert!(deployments.commit(&mut target, reused).is_err());
        std::fs::remove_file(&artifact.path).unwrap();
    }

    #[test]
    fn deployments_refuse_running_runtimes_changed_packages_and_other_targets() {
        let artifact = package("refuse");
        let mut deployments = Deployments::default();
        let mut target = fake(vec![json!({"status": "FAILED", "logs": "line 3: error"})]);
        target.allowed = false;
        let request = || PrepareRequest {
            artifact: artifact.clone(),
        };
        assert_eq!(
            deployments.prepare(&mut target, request()).unwrap_err(),
            RpcError::new(ErrorKind::Unsupported, procerion_i18n::tr(DEPLOY_LIMIT))
        );
        target.allowed = true;
        let changed = PrepareRequest {
            artifact: Artifact {
                sha256: "0".repeat(64),
                ..artifact.clone()
            },
        };
        assert_eq!(
            deployments.prepare(&mut target, changed).unwrap_err().kind,
            Some(ErrorKind::ArtifactMismatch)
        );
        let plan = deployments.prepare(&mut target, request()).unwrap();
        target.state = RunState::Running;
        let commit = CommitRequest {
            plan: plan.id,
            keep_values: false,
            operation: "op-1".into(),
        };
        assert_eq!(
            deployments
                .commit(&mut target, commit.clone())
                .unwrap_err()
                .kind,
            Some(ErrorKind::InvalidState)
        );
        assert_eq!(target.uploads, 0);
        target.state = RunState::Stopped;
        let plan = deployments.prepare(&mut target, request()).unwrap();
        deployments
            .commit(
                &mut target,
                CommitRequest {
                    plan: plan.id,
                    ..commit
                },
            )
            .unwrap();
        let failed = deployments
            .poll(
                &mut target,
                OperationRequest {
                    operation: "op-1".into(),
                },
            )
            .unwrap();
        assert_eq!(failed.state, OperationState::Failed);
        assert!(failed.message.contains("line 3: error"));
        std::fs::remove_file(&artifact.path).unwrap();
    }
}
