//! Read-only API/TLS preflight through the real external adapter process.
use plc_runtime_client::{ConnectOptions, RpcClient};
use std::path::Path;
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 4 {
        return Err("Usage: probe <adapter> <endpoint> <public-ca.pem>".into());
    }
    let ca = if args[3] == "-" {
        None
    } else {
        Some(std::fs::read_to_string(&args[3]).map_err(|_| "Cannot read public CA")?)
    };
    let mut client = RpcClient::spawn(Path::new(&args[1]))?;
    let probe = client.probe(ConnectOptions {
        endpoint: args[2].clone(),
        username: String::new(),
        password: String::new(),
        ca_pem: ca,
        allow_loopback_http: false,
    })?;
    println!(
        "{}",
        serde_json::to_string_pretty(&probe).map_err(|e| e.to_string())?
    );
    Ok(())
}
