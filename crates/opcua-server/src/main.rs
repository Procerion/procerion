//! `procerion-opcua`: the OPC UA server the Procerion runtime starts beside itself for a program
//! with an OPC UA setup. The runtime gives the arguments; the login secret comes in
//! `PROCERION_RUNTIME_PASSWORD`, never as an argument, and is never logged.
use plc_runtime_client::opcua::{OpcuaSymbols, DEFAULT_PORT, MAX_INTERVAL_MS, MIN_INTERVAL_MS};
use plc_runtime_client::ConnectOptions;
use procerion_opcua::link::{LinkSettings, RuntimeLink};
use procerion_opcua::Settings;
use std::path::PathBuf;
use std::sync::Arc;

const USAGE: &str = "procerion-opcua --symbols FILE --endpoint tls://HOST:PORT --username NAME --adapter FILE --ca FILE --pki DIR --host HOST [--port N] [--interval-ms N] [--allow-writes] [--anonymous] [--security-none]";

struct Arguments {
    symbols: PathBuf,
    endpoint: String,
    username: String,
    adapter: PathBuf,
    ca: PathBuf,
    settings: Settings,
}

fn arguments() -> Result<Arguments, String> {
    let mut args = std::env::args().skip(1);
    let (mut symbols, mut endpoint, mut username, mut adapter, mut ca, mut pki, mut host) =
        (None, None, None, None, None, None, None);
    let (mut port, mut interval_ms) = (DEFAULT_PORT, 500u32);
    let (mut writes, mut anonymous, mut security_none) = (false, false, false);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--symbols" => symbols = Some(PathBuf::from(value()?)),
            "--endpoint" => endpoint = Some(value()?),
            "--username" => username = Some(value()?),
            "--adapter" => adapter = Some(PathBuf::from(value()?)),
            "--ca" => ca = Some(PathBuf::from(value()?)),
            "--pki" => pki = Some(PathBuf::from(value()?)),
            "--host" => host = Some(value()?),
            "--port" => {
                port = value()?
                    .parse()
                    .ok()
                    .filter(|p| *p != 0)
                    .ok_or("--port needs a port")?
            }
            "--interval-ms" => {
                interval_ms = value()?
                    .parse()
                    .ok()
                    .filter(|ms| (MIN_INTERVAL_MS..=MAX_INTERVAL_MS).contains(ms))
                    .ok_or(format!(
                        "--interval-ms must be {MIN_INTERVAL_MS}–{MAX_INTERVAL_MS}"
                    ))?
            }
            "--allow-writes" => writes = true,
            "--anonymous" => anonymous = true,
            "--security-none" => security_none = true,
            "--version" => {
                println!("procerion-opcua {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            _ => return Err(format!("Unrecognized option: {arg:?}\n{USAGE}")),
        }
    }
    fn need<T>(value: Option<T>, name: &str) -> Result<T, String> {
        value.ok_or_else(|| format!("{name} is missing\n{USAGE}"))
    }
    Ok(Arguments {
        symbols: need(symbols, "--symbols")?,
        endpoint: need(endpoint, "--endpoint")?,
        username: need(username, "--username")?,
        adapter: need(adapter, "--adapter")?,
        ca: need(ca, "--ca")?,
        settings: Settings {
            host: need(host, "--host")?,
            port,
            pki: need(pki, "--pki")?,
            writes,
            anonymous,
            security_none,
            interval_ms,
        },
    })
}

fn fail(message: impl std::fmt::Display) -> ! {
    eprintln!("procerion-opcua: {message}");
    std::process::exit(1);
}

#[tokio::main]
async fn main() {
    let arguments = arguments().unwrap_or_else(|e| fail(e));
    let password = std::env::var("PROCERION_RUNTIME_PASSWORD")
        .unwrap_or_else(|_| fail("PROCERION_RUNTIME_PASSWORD is not set"));
    let text = std::fs::read_to_string(&arguments.symbols)
        .unwrap_or_else(|e| fail(format!("{}: {e}", arguments.symbols.display())));
    let symbols: OpcuaSymbols = serde_json::from_str(&text)
        .unwrap_or_else(|e| fail(format!("{}: {e}", arguments.symbols.display())));
    let ca_pem = std::fs::read_to_string(&arguments.ca)
        .unwrap_or_else(|e| fail(format!("{}: {e}", arguments.ca.display())));
    let link = RuntimeLink::start(LinkSettings {
        adapter: arguments.adapter,
        options: ConnectOptions {
            endpoint: arguments.endpoint,
            username: arguments.username,
            password,
            ca_pem: Some(ca_pem),
            allow_loopback_http: false,
        },
        program: symbols.program.clone(),
        symbols: symbols.symbols.clone(),
        interval_ms: arguments.settings.interval_ms,
    });
    let settings = arguments.settings;
    let (server, _handle) =
        procerion_opcua::build(&settings, &symbols, Arc::new(link)).unwrap_or_else(|e| fail(e));
    procerion_opcua::keep_key_private(&settings.pki);
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", settings.port))
        .await
        .unwrap_or_else(|e| fail(format!("port {}: {e}", settings.port)));
    eprintln!(
        "procerion-opcua {}: {} with {} variables{}{}",
        env!("CARGO_PKG_VERSION"),
        settings.endpoint(),
        symbols.symbols.len(),
        if settings.writes {
            ", clients may write"
        } else {
            ""
        },
        if settings.security_none {
            ", also without security"
        } else {
            ""
        },
    );
    if let Err(error) = server.run_with(listener).await {
        fail(error);
    }
}
