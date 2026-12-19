//! Installing an extension's service on the runtime (adapter 0.11.0, plugin API v1.44): Studio
//! gives the package file with `runtime.extensions.install`, the adapter sends it in pieces.
use base64::Engine;
use plc_runtime_client::extensions as contract;
use plc_runtime_client::RpcError;
use serde_json::{json, Value};
use std::path::Path;

/// Uploads the extension package in `file` over the link.
pub(crate) fn send(
    link: &mut crate::Link,
    file: &Path,
    arrived: &mut Vec<Value>,
) -> std::io::Result<Result<Value, RpcError>> {
    use sha2::{Digest, Sha256};
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(error) => return Ok(Err(format!("{}: {error}", file.display()).into())),
    };
    let header = match contract::read_header(&bytes) {
        Ok((header, _)) => header,
        Err(error) => return Ok(Err(error.into())),
    };
    let begin = contract::InstallBegin {
        id: header.id,
        version: header.version,
        target: header.target,
        size: bytes.len() as u64,
        sha256: format!("{:x}", Sha256::digest(&bytes)),
    };
    let begin = serde_json::to_value(&begin).unwrap_or_default();
    let reply = match link.call(contract::BEGIN_METHOD, begin, arrived)? {
        Ok(reply) => reply,
        Err(error) => return Ok(Err(error)),
    };
    let (Some(upload), Some(chunk)) = (
        reply
            .get("upload")
            .and_then(Value::as_str)
            .map(str::to_owned),
        reply.get("max_chunk_bytes").and_then(Value::as_u64),
    ) else {
        return Ok(Err(procerion_i18n::tr(
            "The runtime did not answer with an upload",
        )
        .into()));
    };
    let chunk = (chunk as usize).clamp(1024, 512 * 1024);
    let mut sent = 0;
    while sent < bytes.len() {
        let end = (sent + chunk).min(bytes.len());
        let data = base64::engine::general_purpose::STANDARD.encode(&bytes[sent..end]);
        let piece = json!({"upload": upload, "offset": sent, "data": data});
        if let Err(error) = link.call(contract::CHUNK_METHOD, piece, arrived)? {
            return Ok(Err(error));
        }
        sent = end;
    }
    link.call(contract::FINISH_METHOD, json!({"upload": upload}), arrived)
}
