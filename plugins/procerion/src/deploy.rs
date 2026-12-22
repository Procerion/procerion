//! `runtime.prepare`, `runtime.commit` and `runtime.operation` for the Procerion runtime. The
//! program package goes to the runtime in pieces of at most 512 KiB: commit starts the upload,
//! and each `runtime.operation` poll sends more, so no call blocks the host for long. The last
//! poll asks the runtime to check, load and swap in the program.
use crate::Link;
use base64::Engine;
use plc_runtime_client::{
    Artifact, CommitRequest, ErrorKind, Operation, OperationRequest, OperationState, Plan,
    PrepareRequest, RpcError, Snapshot,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::time::{Duration, Instant};

const PLAN_LIFETIME: Duration = Duration::from_secs(60);
/// How long one poll may spend sending before it answers the host.
const SEND_BUDGET: Duration = Duration::from_secs(2);

struct Prepared {
    plan: Plan,
    created: Instant,
}

struct Transfer {
    operation: Operation,
    /// Online change: the runtime carries every value over (API v1.47).
    keep_values: bool,
    bytes: Vec<u8>,
    upload: String,
    chunk: usize,
    sent: usize,
}

#[derive(Default)]
pub(crate) struct Deployments {
    prepared: Option<Prepared>,
    transfer: Option<Transfer>,
    next_plan: u64,
}

fn invalid(message: impl Into<String>) -> RpcError {
    RpcError::new(ErrorKind::InvalidRequest, message)
}

/// Reads the package and checks it against the artifact the host sent.
fn package(artifact: &Artifact) -> Result<(Vec<u8>, procerion_runtime::bundle::Header), RpcError> {
    artifact.validate().map_err(invalid)?;
    let path = std::path::Path::new(&artifact.path);
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| {
            file.take(procerion_runtime::bundle::MAX_BYTES + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(|e| invalid(procerion_i18n::format("Could not read the build: {}", &[&e.to_string()])))?;
    if bytes.len() as u64 > procerion_runtime::bundle::MAX_BYTES {
        return Err(invalid(procerion_i18n::tr("The program package is too large")));
    }
    if format!("{:x}", Sha256::digest(&bytes)) != artifact.sha256 {
        return Err(RpcError::new(
            ErrorKind::ArtifactMismatch,
            procerion_i18n::tr("The build has changed since it was made (SHA-256 does not match)"),
        ));
    }
    let header = procerion_runtime::bundle::header(path).map_err(|e| {
        RpcError::new(
            ErrorKind::ArtifactMismatch,
            procerion_i18n::format("Not a program package: {}", &[&e.to_string()]),
        )
    })?;
    if header.program != artifact.program {
        return Err(RpcError::new(
            ErrorKind::ArtifactMismatch,
            procerion_i18n::tr("The program package is for a different program than the build"),
        ));
    }
    Ok((bytes, header))
}

impl Deployments {
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn prepare(
        &mut self,
        link: &Link,
        request: PrepareRequest,
    ) -> Result<Plan, RpcError> {
        if !link.remote.deploy {
            return Err(RpcError::new(
                ErrorKind::Unsupported,
                procerion_i18n::tr("The runtime does not take programs (no program folder)"),
            ));
        }
        let (_, header) = package(&request.artifact)?;
        if header.target != link.remote.target {
            return Err(RpcError::new(
                ErrorKind::Unsupported,
                procerion_i18n::format("The program is built for {}, the runtime is {}. Build again while Studio is connected to the runtime.", &[&(header.target).to_string(), &(link.remote.target).to_string()]),
            ));
        }
        self.next_plan += 1;
        let plan = Plan {
            id: format!("plan-{}", self.next_plan),
            replaces_program: !link.remote.program.is_empty()
                && link.remote.program != request.artifact.program,
            artifact: request.artifact,
            // The runtime swaps the program between two scans and starts the new one.
            requires_stop: false,
            // A program that does not load or fit is refused and the old one runs on, but a
            // program that loads is not rolled back later.
            rollback: false,
            expires_in_ms: PLAN_LIFETIME.as_millis() as u64,
        };
        self.prepared = Some(Prepared {
            plan: plan.clone(),
            created: Instant::now(),
        });
        Ok(plan)
    }

    pub(crate) fn commit(
        &mut self,
        link: &mut Link,
        request: CommitRequest,
        arrived: &mut Vec<Value>,
    ) -> std::io::Result<Result<Operation, RpcError>> {
        if let Some(transfer) = self
            .transfer
            .as_ref()
            .filter(|t| t.operation.id == request.operation)
        {
            return Ok(Ok(transfer.operation.clone()));
        }
        if let Err(error) = plc_runtime_client::valid_id(&request.operation) {
            return Ok(Err(invalid(error)));
        }
        if self
            .transfer
            .as_ref()
            .is_some_and(|t| t.operation.state == OperationState::Running)
        {
            return Ok(Err(RpcError::new(
                ErrorKind::Busy,
                procerion_i18n::tr("An upload is already running"),
            )));
        }
        let plan = match self.prepared.take() {
            Some(p) if p.plan.id == request.plan && p.created.elapsed() < PLAN_LIFETIME => p.plan,
            _ => return Ok(Err(invalid(procerion_i18n::tr("The plan is unknown, used or expired")))),
        };
        if request.keep_values && !link.remote.keep_values {
            return Ok(Err(RpcError::new(
                ErrorKind::Unsupported,
                procerion_i18n::tr("The runtime cannot keep the values during an upload (online change needs runtime v0.87.0)"),
            )));
        }
        let (bytes, header) = match package(&plan.artifact) {
            Ok(package) => package,
            Err(error) => return Ok(Err(error)),
        };
        let begin = json!({
            "program": header.program,
            "target": header.target,
            "size": bytes.len(),
            "sha256": plan.artifact.sha256,
        });
        let reply = match link.call("procerion.deploy.begin", begin, arrived)? {
            Ok(reply) => reply,
            Err(error) => return Ok(Err(error)),
        };
        let (Some(upload), Some(chunk)) = (
            reply.get("upload").and_then(Value::as_str),
            reply.get("max_chunk_bytes").and_then(Value::as_u64),
        ) else {
            return Ok(Err(procerion_i18n::tr("The runtime did not answer with an upload").into()));
        };
        let operation = Operation {
            id: request.operation,
            state: OperationState::Running,
            stage: procerion_i18n::tr("Sending the program (0 %)").into(),
            message: String::new(),
            snapshot: None,
        };
        self.transfer = Some(Transfer {
            operation: operation.clone(),
            keep_values: request.keep_values,
            bytes,
            upload: upload.to_owned(),
            chunk: (chunk as usize).clamp(1024, 512 * 1024),
            sent: 0,
        });
        Ok(Ok(operation))
    }

    /// Sends the next pieces, or finishes when all are sent. The outer error is a broken
    /// connection: the outcome is then unknown.
    pub(crate) fn poll(
        &mut self,
        link: &mut Link,
        request: OperationRequest,
        arrived: &mut Vec<Value>,
    ) -> std::io::Result<Result<Operation, RpcError>> {
        let Some(transfer) = self
            .transfer
            .as_mut()
            .filter(|t| t.operation.id == request.operation)
        else {
            return Ok(Err(invalid(procerion_i18n::tr("Unknown operation"))));
        };
        if transfer.operation.state != OperationState::Running {
            return Ok(Ok(transfer.operation.clone()));
        }
        let started = Instant::now();
        while transfer.sent < transfer.bytes.len() && started.elapsed() < SEND_BUDGET {
            let end = (transfer.sent + transfer.chunk).min(transfer.bytes.len());
            let data = base64::engine::general_purpose::STANDARD
                .encode(&transfer.bytes[transfer.sent..end]);
            let chunk = json!({"upload": transfer.upload, "offset": transfer.sent, "data": data});
            if let Err(error) = link.call("procerion.deploy.chunk", chunk, arrived)? {
                transfer.operation.state = OperationState::Failed;
                transfer.operation.message = procerion_i18n::format("The transfer was interrupted: {}", &[&error.to_string()]);
                return Ok(Ok(transfer.operation.clone()));
            }
            transfer.sent = end;
        }
        let percent = transfer.sent * 100 / transfer.bytes.len().max(1);
        transfer.operation.stage = procerion_i18n::format("Sending the program ({} %)", &[&percent.to_string()]);
        if transfer.sent < transfer.bytes.len() {
            return Ok(Ok(transfer.operation.clone()));
        }
        transfer.operation.stage = procerion_i18n::tr("The runtime checks and swaps the program").into();
        let finish = if transfer.keep_values {
            json!({"upload": transfer.upload, "keep": "all"})
        } else {
            json!({"upload": transfer.upload})
        };
        match link.call("procerion.deploy.finish", finish, arrived)? {
            Ok(reply) => match serde_json::from_value::<Snapshot>(reply) {
                Ok(snapshot) => {
                    link.remote.program = transfer.operation_program();
                    transfer.operation.state = OperationState::Succeeded;
                    transfer.operation.stage = procerion_i18n::tr("The program is running").into();
                    transfer.operation.snapshot = Some(snapshot);
                }
                Err(_) => {
                    transfer.operation.state = OperationState::Failed;
                    transfer.operation.message =
                        procerion_i18n::tr("The runtime answered without a valid status; refresh the status").into();
                }
            },
            Err(error) => {
                transfer.operation.state = OperationState::Failed;
                transfer.operation.message = error.message;
            }
        }
        transfer.bytes = Vec::new();
        Ok(Ok(transfer.operation.clone()))
    }
}

impl Transfer {
    fn operation_program(&self) -> String {
        procerion_runtime::bundle::header_of(&self.bytes)
            .map(|h| h.program)
            .unwrap_or_default()
    }
}
