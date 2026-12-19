//! The OPC UA server on the PLC (runtime v0.73.0). A program package may carry an OPC UA setup,
//! [`plc_runtime_client::opcua::FILE`] (`opcua.json`). The runtime then writes the variables the
//! server may offer ([`plc_runtime_client::opcua::SYMBOLS`], from the program's variable table
//! and limited by the symbol configuration when the program has one) and starts
//! `procerion-opcua` next to itself (see [`crate::services`]).
//!
//! The server logs in on the control port as [`SERVICE_USER`] with a secret the runtime makes at
//! each start and gives it in its environment; that login may read, write, subscribe and check
//! its clients' user names and passwords. The server's own application certificate and the
//! client certificates it trusts or has refused lie in the certificate store's `pki/` folder,
//! where Studio's Certificates card shows and changes them.
use crate::services::Launch;
use plc_runtime_client::opcua::{OpcuaSetup, OpcuaSymbol, OpcuaSymbols, FILE, SYMBOLS};
use std::path::{Path, PathBuf};

/// The user the OPC UA server logs in as.
pub const SERVICE_USER: &str = "procerion-opcua";

/// The OPC UA setup in a program directory, if it has one.
pub fn settings(dir: &Path) -> Result<Option<OpcuaSetup>, String> {
    let path = dir.join(FILE);
    if !path.is_file() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let setup: OpcuaSetup =
        serde_json::from_str(&text).map_err(|e| format!("the OPC UA setup is invalid: {e}"))?;
    setup.check()?;
    Ok(Some(setup))
}

/// Writes the variables the server offers into the program directory: every elementary variable
/// of the program, or with a symbol configuration only those it names, writable where it says
/// read_write.
pub fn write_symbols(
    dir: &Path,
    symbols: Option<&crate::symbols::Symbols>,
) -> Result<usize, String> {
    let table = crate::toolchain::symbol_table(&dir.join(crate::bundle::DEBUG_MAP))?;
    let offered: Vec<OpcuaSymbol> = table
        .symbols
        .into_iter()
        .filter(|symbol| plc_runtime_client::ELEMENTARY_TYPES.contains(&symbol.kind.as_str()))
        .filter_map(|symbol| {
            let writable = match symbols {
                None => true,
                Some(symbols) => match symbols.access(&symbol.path)? {
                    crate::symbols::Access::Read => false,
                    crate::symbols::Access::ReadWrite => true,
                },
            };
            Some(OpcuaSymbol { symbol, writable })
        })
        .collect();
    let count = offered.len();
    let file = OpcuaSymbols {
        program: table.program,
        runtime: table.runtime,
        symbols: offered,
    };
    let text = serde_json::to_string(&file).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(SYMBOLS), text)
        .map_err(|e| format!("{}: {e}", dir.join(SYMBOLS).display()))?;
    Ok(count)
}

/// What the runtime knows to start the OPC UA server: its control port, the server and adapter
/// programs, the certificate store's folder and the login secret.
pub struct Host {
    control_port: u16,
    ca: Option<PathBuf>,
    pki: PathBuf,
    secret: String,
    server: Option<PathBuf>,
    adapter: Option<PathBuf>,
}

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Host")
            .field("control_port", &self.control_port)
            .field("pki", &self.pki)
            .finish_non_exhaustive()
    }
}

impl Host {
    /// For the control port `listen` with the certificates of `store` (the server checks the
    /// control port against the CA at the top of its chain); the store's `pki/` is in `base`.
    pub fn new(
        listen: &str,
        store: Option<&crate::certificate::Store>,
        base: &Path,
    ) -> Result<Self, String> {
        let control_port = listen
            .rsplit(':')
            .next()
            .and_then(|port| port.parse::<u16>().ok())
            .filter(|port| *port != 0)
            .ok_or_else(|| format!("control.listen {listen:?} has no port"))?;
        let ca = store
            .filter(|store| store.tls_files().is_some())
            .map(|store| store.anchor_file())
            .filter(|ca| ca.is_file());
        Ok(Self {
            control_port,
            ca,
            pki: base.join("pki"),
            secret: crate::hmi::random_secret(32)?,
            server: crate::services::beside_runtime("PROCERION_OPCUA", "procerion-opcua"),
            adapter: crate::services::beside_runtime(
                "PROCERION_RUNTIME_ADAPTER",
                "procerion-runtime-adapter",
            ),
        })
    }

    /// The server's login secret for this run of the runtime.
    pub fn secret(&self) -> &str {
        &self.secret
    }

    /// Checks that the server and the adapter it starts are installed, before a deploy changes
    /// anything.
    /// Whether the server and the adapter it starts lie beside the runtime.
    pub fn installed(&self) -> bool {
        [&self.server, &self.adapter]
            .iter()
            .all(|program| program.as_ref().is_some_and(|path| path.is_file()))
    }

    pub fn check(&self) -> Result<(), String> {
        for (program, name) in [
            (&self.server, "procerion-opcua"),
            (&self.adapter, "procerion-runtime-adapter"),
        ] {
            match program {
                Some(path) if path.is_file() => {}
                Some(path) => {
                    return Err(format!(
                        "the program has an OPC UA setup, but {} is missing (put {name} next to the runtime)",
                        path.display()
                    ))
                }
                None => return Err(format!("the place of {name} is unknown")),
            }
        }
        if self.ca.is_none() {
            return Err("the OPC UA server needs the control port's TLS certificate".into());
        }
        Ok(())
    }

    /// How to start the server for the program in `dir`, or `None` when it has no OPC UA setup.
    pub fn launch(&self, dir: &Path) -> Result<Option<Launch>, String> {
        let Some(setup) = settings(dir)? else {
            return Ok(None);
        };
        self.check()?;
        let host = setup.host.trim();
        let bracketed = if host.contains(':') && !host.starts_with('[') {
            format!("[{host}]")
        } else {
            host.to_owned()
        };
        let mut args: Vec<std::ffi::OsString> = vec![
            "--symbols".into(),
            dir.join(SYMBOLS).into(),
            "--endpoint".into(),
            format!("tls://{bracketed}:{}", self.control_port).into(),
            "--username".into(),
            SERVICE_USER.into(),
            "--adapter".into(),
            self.adapter.clone().unwrap().into(),
            "--ca".into(),
            self.ca.clone().unwrap().into(),
            "--pki".into(),
            self.pki.clone().into(),
            "--host".into(),
            host.into(),
            "--port".into(),
            setup.port.to_string().into(),
        ];
        if let Some(ms) = setup.interval_ms {
            args.push("--interval-ms".into());
            args.push(ms.to_string().into());
        }
        if setup.writes {
            args.push("--allow-writes".into());
        }
        if setup.anonymous {
            args.push("--anonymous".into());
        }
        if setup.security_none {
            args.push("--security-none".into());
        }
        Ok(Some(Launch {
            program: self.server.clone().unwrap(),
            args,
            env: vec![("PROCERION_RUNTIME_PASSWORD".into(), self.secret.clone())],
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(base: &Path) -> Host {
        let tls = base.join("tls");
        crate::certificate::issue(&tls, &["localhost".into()]).unwrap();
        let store = crate::certificate::Store::open(
            base,
            Some((Path::new("tls/server.pem"), Path::new("tls/server.key"))),
        )
        .unwrap();
        let mut host = Host::new("0.0.0.0:7400", Some(&store), base).unwrap();
        host.server = Some(tls.join("ca.pem"));
        host.adapter = Some(tls.join("ca.pem"));
        host
    }

    #[test]
    fn the_server_is_started_with_its_settings_and_its_secret_in_its_environment() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("program");
        std::fs::create_dir_all(&dir).unwrap();
        let host = host(base.path());
        assert_eq!(
            host.launch(&dir).unwrap(),
            None,
            "no OPC UA setup, no server"
        );
        std::fs::write(
            dir.join(FILE),
            r#"{"host":"192.168.10.90","writes":true,"anonymous":true,"interval_ms":250}"#,
        )
        .unwrap();
        let launch = host.launch(&dir).unwrap().unwrap();
        let args: Vec<String> = launch
            .args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let after = |name: &str| args[args.iter().position(|a| a == name).unwrap() + 1].clone();
        assert_eq!(after("--endpoint"), "tls://192.168.10.90:7400");
        assert_eq!(after("--username"), SERVICE_USER);
        assert_eq!(after("--port"), "4840");
        assert_eq!(after("--host"), "192.168.10.90");
        assert_eq!(after("--interval-ms"), "250");
        assert!(after("--ca").ends_with("control-ca.pem"));
        assert!(Path::new(&after("--pki")).ends_with("pki"));
        assert!(
            args.contains(&"--allow-writes".to_owned()) && args.contains(&"--anonymous".to_owned())
        );
        assert!(!args.contains(&"--security-none".to_owned()));
        assert_eq!(
            launch.env,
            vec![(
                "PROCERION_RUNTIME_PASSWORD".to_owned(),
                host.secret().to_owned()
            )]
        );
        assert!(!args.iter().any(|a| a.contains(host.secret())));
        std::fs::write(dir.join(FILE), r#"{"host":"pfc; rm -rf /"}"#).unwrap();
        assert!(host.launch(&dir).is_err());
    }

    #[test]
    fn the_symbol_configuration_limits_what_the_server_offers() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(crate::bundle::DEBUG_MAP),
            r#"{"md5":"0123456789abcdef0123456789abcdef","leaves":[
                {"arrayIdx":0,"elemIdx":0,"path":"MAIN.SPEED","type":"INT"},
                {"arrayIdx":0,"elemIdx":1,"path":"MAIN.SETPOINT","type":"REAL"},
                {"arrayIdx":0,"elemIdx":2,"path":"MAIN.HIDDEN","type":"BOOL"}]}"#,
        )
        .unwrap();
        let read = || -> OpcuaSymbols {
            serde_json::from_str(&std::fs::read_to_string(dir.path().join(SYMBOLS)).unwrap())
                .unwrap()
        };
        // Without a symbol configuration every variable is offered, writable.
        assert_eq!(write_symbols(dir.path(), None).unwrap(), 3);
        let file = read();
        assert_eq!(file.program, "0123456789abcdef0123456789abcdef");
        assert!(file.symbols.iter().all(|s| s.writable));
        let config: crate::symbols::SymbolConfig = serde_json::from_str(
            r#"{"format":1,"symbols":[{"path":"MAIN.SPEED","access":"read"},{"path":"MAIN.SETPOINT","access":"read_write"}]}"#,
        )
        .unwrap();
        let symbols = crate::symbols::Symbols::new(&config);
        assert_eq!(write_symbols(dir.path(), Some(&symbols)).unwrap(), 2);
        let offered: Vec<(String, bool)> = read()
            .symbols
            .into_iter()
            .map(|s| (s.symbol.path, s.writable))
            .collect();
        assert_eq!(
            offered,
            vec![
                ("MAIN.SPEED".to_owned(), false),
                ("MAIN.SETPOINT".to_owned(), true)
            ]
        );
    }
}
