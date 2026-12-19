use plc_runtime_client::{read_frame, write_frame, ErrorKind, RpcError};
use procerion_runtime_adapter::Adapter;
use serde_json::{json, Value};
use std::{io, sync::mpsc, time::Duration};

/// Host requests are read on their own thread, so the main loop can pass on subscription
/// updates from the runtime between them. Requests are handled one at a time, in order.
fn main() -> io::Result<()> {
    plc_runtime_client::adapter_language(&[procerion_runtime_adapter::CATALOG]);
    let (requests, incoming) = mpsc::sync_channel::<io::Result<Option<Value>>>(1);
    std::thread::spawn(move || {
        let mut stdin = io::stdin().lock();
        loop {
            let frame = read_frame(&mut stdin);
            let done = !matches!(frame, Ok(Some(_)));
            if requests.send(frame).is_err() || done {
                break;
            }
        }
    });
    let mut adapter = Adapter::new(procerion_runtime_adapter::compiler::Builds::default());
    let mut stdout = io::stdout().lock();
    loop {
        let frame = if adapter.is_connected() {
            match incoming.try_recv() {
                Ok(frame) => Some(frame),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
            }
        } else {
            match incoming.recv() {
                Ok(frame) => Some(frame),
                Err(_) => return Ok(()),
            }
        };
        match frame {
            Some(frame) => {
                let Some(request) = frame? else {
                    return Ok(());
                };
                let mut notifications = Vec::new();
                let reply = respond(&mut adapter, &request, &mut notifications);
                for notification in notifications {
                    write_frame(&mut stdout, &notification)?;
                }
                write_frame(&mut stdout, &reply)?;
            }
            None => {
                for notification in adapter.poll(Duration::from_millis(20)) {
                    write_frame(&mut stdout, &notification)?;
                }
            }
        }
    }
}

fn respond(adapter: &mut Adapter, request: &Value, notifications: &mut Vec<Value>) -> Value {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let method = request.get("method").and_then(Value::as_str).unwrap_or("");
    let result = if request.get("jsonrpc").and_then(Value::as_str) == Some("2.0") && id.is_u64() {
        adapter.dispatch(
            method,
            request.get("params").cloned().unwrap_or(Value::Null),
            notifications,
        )
    } else {
        Err(RpcError::new(
            ErrorKind::InvalidRequest,
            procerion_i18n::tr("Invalid JSON-RPC request"),
        ))
    };
    match result {
        Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
        Err(error) => json!({"jsonrpc":"2.0","id":id,"error":error.to_json()}),
    }
}
