// SPDX-License-Identifier: MIT
//! `example-tool`: the tool of the example package (Tools → Open in … in Studio).
//!
//! Studio starts a tool without a shell, with the arguments the package declares:
//! `--endpoint {endpoint} --device {device} --language {language}`. It never passes a
//! password. A real tool usually opens its own window for settings Studio does not cover;
//! this one is a console program that starts the package's device adapter (the file beside
//! it) through the same client Studio uses and prints the device's points once.
use plc_runtime_client::{ConnectOptions, RpcClient};
use std::{io::BufRead, path::PathBuf};

fn argument(name: &str) -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == name {
            return args.next();
        }
    }
    None
}

fn adapter() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let name = format!("example-device-adapter{}", std::env::consts::EXE_SUFFIX);
    let path = exe.parent().ok_or("No folder for the tool")?.join(name);
    path.is_file()
        .then_some(path)
        .ok_or_else(|| "The device adapter is not beside the tool".into())
}

fn run() -> Result<(), String> {
    let endpoint = argument("--endpoint").unwrap_or_else(|| "demo".into());
    let device = argument("--device").unwrap_or_default();
    println!("Example tool for {device} at {endpoint}");
    let mut client = RpcClient::spawn(&adapter()?).map_err(|e| e.message)?;
    let status = client
        .connect(ConnectOptions {
            endpoint,
            username: String::new(),
            password: String::new(),
            ca_pem: None,
            allow_loopback_http: false,
        })
        .map_err(|e| e.message)?;
    println!("{}", status.version);
    let points = client.points().map_err(|e| e.message)?;
    let readings = client
        .read_readings(&points.program, &points.symbols)
        .map_err(|e| e.message)?;
    for reading in readings {
        let quality = reading.quality.map(|q| q.as_str()).unwrap_or("-");
        println!("{:<20} {:>12}  {quality}", reading.path, reading.value.to_json().to_string());
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
    }
    // Studio opens the tool in its own console window; keep it open until the user is done.
    if !std::env::args().any(|a| a == "--no-wait") {
        println!("\nPress Enter to close.");
        let _ = std::io::stdin().lock().lines().next();
    }
}
