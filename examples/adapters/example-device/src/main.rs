// SPDX-License-Identifier: MIT
//! `example-device-adapter`: the process Studio starts for the example package.
//!
//! The protocol is JSON-RPC 2.0 over stdin/stdout, one message per `Content-Length` frame.
//! Stdout carries only protocol messages; anything else (logs) goes to stderr, without
//! passwords or other secrets.
use example_device_adapter::{Adapter, Device, Simulated};
use plc_runtime_client::{read_frame, write_frame, ErrorKind, RpcError};
use serde_json::{json, Value};
use std::io;

fn main() -> io::Result<()> {
    // Replace the simulation with your own device: open a connection to `endpoint` here.
    let mut adapter = Adapter::new(Box::new(|endpoint| {
        Ok(Box::new(Simulated::started_now(endpoint)) as Box<dyn Device>)
    }));
    let mut stdin = io::stdin().lock();
    let mut stdout = io::stdout().lock();
    while let Some(request) = read_frame(&mut stdin)? {
        // A notification (no id) needs no answer; the host sends none this adapter knows.
        let Some(id) = request.get("id").cloned() else {
            continue;
        };
        let method = request.get("method").and_then(Value::as_str).unwrap_or("");
        let result = if request.get("jsonrpc").and_then(Value::as_str) == Some("2.0") && id.is_u64() {
            adapter.dispatch(method, request.get("params").cloned().unwrap_or(Value::Null))
        } else {
            Err(RpcError::new(ErrorKind::InvalidRequest, "Invalid JSON-RPC request"))
        };
        let reply = match result {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err(error) => json!({"jsonrpc": "2.0", "id": id, "error": error.to_json()}),
        };
        write_frame(&mut stdout, &reply)?;
    }
    Ok(())
}
