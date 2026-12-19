use plc_runtime_client::{read_frame, write_frame};
use procerion_openplc::Adapter;
use serde_json::{json, Value};
use std::{
    io,
    sync::mpsc,
    time::{Duration, Instant},
};

/// Requests are read on their own thread so the main loop can sample subscriptions
/// between them. Requests are still handled one at a time, in order.
fn main() -> io::Result<()> {
    plc_runtime_client::adapter_language(&[procerion_openplc::CATALOG]);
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
    let mut adapter = Adapter::default();
    let mut stdout = io::stdout().lock();
    loop {
        let next = match adapter.next_sample() {
            Some(due) => {
                let wait = due.saturating_duration_since(Instant::now());
                match incoming.recv_timeout(wait) {
                    Ok(frame) => Some(frame),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                }
            }
            None => match incoming.recv() {
                Ok(frame) => Some(frame),
                Err(_) => return Ok(()),
            },
        };
        match next {
            Some(frame) => {
                let Some(request) = frame? else {
                    return Ok(());
                };
                write_frame(&mut stdout, &respond(&mut adapter, &request))?;
            }
            None => {
                for update in adapter.sample(Instant::now()) {
                    let notification = json!({
                        "jsonrpc": "2.0",
                        "method": plc_runtime_client::UPDATE_NOTIFICATION,
                        "params": update,
                    });
                    write_frame(&mut stdout, &notification)?;
                }
                // Never spin if a read returns faster than the clock advances.
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }
}

fn respond(adapter: &mut Adapter, request: &Value) -> Value {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let method = request.get("method").and_then(Value::as_str).unwrap_or("");
    let result = if request.get("jsonrpc").and_then(Value::as_str) == Some("2.0") && id.is_u64() {
        adapter.dispatch(
            method,
            request.get("params").cloned().unwrap_or(Value::Null),
        )
    } else {
        Err(plc_runtime_client::RpcError::new(
            plc_runtime_client::ErrorKind::InvalidRequest,
            procerion_i18n::tr("Invalid JSON-RPC request"),
        ))
    };
    match result {
        Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
        Err(error) => json!({"jsonrpc":"2.0","id":id,"error":error.to_json()}),
    }
}
