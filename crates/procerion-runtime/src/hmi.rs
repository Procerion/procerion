//! The HMI gateway on the PLC (runtime v0.17.0). A program package may carry an HMI setup,
//! [`SETUP`] (`hmi.json`: the gateway settings and the HMIs). The runtime then writes the
//! program's symbol table for the gateway ([`SYMBOLS`], from the program's own variable table)
//! and starts `procerion-hmi-gateway` next to itself (see [`crate::services`]); browsers on
//! the network open the HMIs at `https://<plc>:<port>/<hmi id>` (before runtime v0.72.0 plain
//! `http://`): the gateway serves with the control port's certificate and key and takes a
//! renewed certificate for the next connection.
//!
//! The gateway logs in on the control port as [`SERVICE_USER`] with a secret the runtime makes
//! at each start and gives it in its environment; that login may only read, write and
//! subscribe. The panels' access token is made by the runtime the first time, kept in
//! [`TOKEN_FILE`] beside the configuration (readable by the runtime's user only) and given to
//! the gateway in its environment; logged-in users read or renew it over the control port.
//! Neither secret is ever passed as an argument or logged.
use crate::services::Launch;
use serde::Deserialize;
use std::path::{Path, PathBuf};

pub const SETUP: &str = "hmi.json";
pub const SYMBOLS: &str = "hmi-symbols.json";
/// The user the HMI gateway logs in as.
pub const SERVICE_USER: &str = "procerion-hmi";
/// The panels' access token, beside the runtime configuration.
pub const TOKEN_FILE: &str = "hmi-token";
/// Where the gateway finds the access token.
pub const TOKEN_VARIABLE: &str = "PROCERION_HMI_TOKEN";
/// The control-port method that shows (or renews) the access token to a logged-in user.
pub const TOKEN_METHOD: &str = "procerion.hmi.token";
pub const DEFAULT_PORT: u16 = 8790;
const MIN_TOKEN_CHARS: usize = 16;

/// What `hmi.json` says about the gateway.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// The name or address Studio reaches the runtime at: the control port's certificate is
    /// made for it, so the gateway connects to it too.
    pub host: String,
    /// The port browsers open the HMIs at.
    #[serde(default = "default_port")]
    pub port: u16,
    /// The HMIs' buttons and inputs may write to the program.
    #[serde(default)]
    pub writes: bool,
    #[serde(default)]
    pub interval_ms: Option<u64>,
}

fn default_port() -> u16 {
    DEFAULT_PORT
}

impl Settings {
    fn check(&self) -> Result<(), String> {
        let host = self.host.trim();
        if host.is_empty()
            || host.len() > 253
            || !host.chars().all(|c| c.is_ascii_alphanumeric() || ".-:[]".contains(c))
        {
            return Err(format!("the HMI setup names an invalid host {:?}", self.host));
        }
        if self.port == 0 {
            return Err("the HMI setup names port 0".into());
        }
        if self.interval_ms.is_some_and(|ms| !(100..=60_000).contains(&ms)) {
            return Err("the HMI setup's interval must be 100–60000 ms".into());
        }
        Ok(())
    }
}

/// The gateway settings of the HMI setup in a program directory, if it has one.
pub fn settings(dir: &Path) -> Result<Option<Settings>, String> {
    #[derive(Deserialize)]
    struct Setup {
        gateway: Settings,
        hmis: Vec<serde_json::Value>,
    }
    let path = dir.join(SETUP);
    if !path.is_file() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let setup: Setup = serde_json::from_str(&text).map_err(|e| format!("the HMI setup is invalid: {e}"))?;
    if setup.hmis.is_empty() {
        return Err("the HMI setup has no HMI".into());
    }
    setup.gateway.check()?;
    Ok(Some(setup.gateway))
}

/// Writes the symbol table the gateway reads values by into the program directory, from the
/// program's variable table.
pub fn write_symbols(dir: &Path) -> Result<(), String> {
    let table = crate::toolchain::symbol_table(&dir.join(crate::bundle::DEBUG_MAP))?;
    let text = serde_json::to_string(&table).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(SYMBOLS), text).map_err(|e| format!("{}: {e}", dir.join(SYMBOLS).display()))
}

/// A secret of `bytes` random bytes, as URL-safe base64.
pub(crate) fn random_secret(bytes: usize) -> Result<String, String> {
    use base64::Engine;
    let mut buffer = vec![0u8; bytes];
    getrandom::getrandom(&mut buffer).map_err(|e| format!("no random numbers: {e}"))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buffer))
}

/// What the runtime knows to start the HMI gateway: its control port, the gateway and adapter
/// programs, and the two secrets.
/// The gateway's journal beside the token: alarms, writes and operator logins.
pub const JOURNAL: &str = "hmi-journal.jsonl";

pub struct Host {
    control_port: u16,
    ca: Option<PathBuf>,
    /// The certificate and key the gateway serves the panels with.
    serve: Option<(PathBuf, PathBuf)>,
    secret: String,
    token_file: PathBuf,
    gateway: Option<PathBuf>,
    adapter: Option<PathBuf>,
}

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Host").field("control_port", &self.control_port).field("ca", &self.ca).finish_non_exhaustive()
    }
}

impl Host {
    /// For the control port `listen` (an address:port) with the certificates of `store`: the
    /// gateway checks the control port against the CA at the top of its chain and serves the
    /// panels with the same certificate. The token is kept in `base`.
    pub fn new(listen: &str, store: Option<&crate::certificate::Store>, base: &Path) -> Result<Self, String> {
        let control_port = listen
            .rsplit(':')
            .next()
            .and_then(|port| port.parse::<u16>().ok())
            .filter(|port| *port != 0)
            .ok_or_else(|| format!("control.listen {listen:?} has no port"))?;
        let serve = store
            .and_then(|store| store.tls_files())
            .map(|(certificate, key)| (certificate.to_owned(), key.to_owned()));
        let ca = store.filter(|_| serve.is_some()).map(|store| store.anchor_file()).filter(|ca| ca.is_file());
        Ok(Self {
            control_port,
            ca,
            serve,
            secret: random_secret(32)?,
            token_file: base.join(TOKEN_FILE),
            gateway: crate::services::beside_runtime("PROCERION_HMI_GATEWAY", "procerion-hmi-gateway"),
            adapter: crate::services::beside_runtime("PROCERION_RUNTIME_ADAPTER", "procerion-runtime-adapter"),
        })
    }

    /// The gateway's login secret for this run of the runtime.
    pub fn secret(&self) -> &str {
        &self.secret
    }

    /// Checks that the gateway and the adapter it starts are installed, before a deploy changes
    /// anything.
    pub fn check(&self) -> Result<(), String> {
        for (program, name) in [(&self.gateway, "procerion-hmi-gateway"), (&self.adapter, "procerion-runtime-adapter")] {
            match program {
                Some(path) if path.is_file() => {}
                Some(path) => {
                    return Err(format!(
                        "the program has an HMI setup, but {} is missing (put {name} next to the runtime)",
                        path.display()
                    ))
                }
                None => return Err(format!("the place of {name} is unknown")),
            }
        }
        if self.ca.is_none() {
            return Err("the HMI gateway needs the control port's TLS certificate with its ca.pem".into());
        }
        Ok(())
    }

    /// How to start the gateway for the program in `dir`, or `None` when it has no HMI setup.
    pub fn launch(&self, dir: &Path) -> Result<Option<Launch>, String> {
        let Some(settings) = settings(dir)? else {
            return Ok(None);
        };
        self.check()?;
        let token = self.token(false)?;
        let host = settings.host.trim();
        let host = if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host.to_owned() };
        let mut args: Vec<std::ffi::OsString> = vec![
            "--hmis".into(),
            dir.join(SETUP).into(),
            "--symbols".into(),
            dir.join(SYMBOLS).into(),
            "--endpoint".into(),
            format!("tls://{host}:{}", self.control_port).into(),
            "--username".into(),
            SERVICE_USER.into(),
            "--adapter".into(),
            self.adapter.clone().unwrap().into(),
            "--ca".into(),
            self.ca.clone().unwrap().into(),
            "--listen".into(),
            format!("0.0.0.0:{}", settings.port).into(),
            // Alarms, writes and operator logins, beside the token (rotated at 10 MiB).
            "--journal".into(),
            self.token_file.with_file_name(JOURNAL).into(),
        ];
        if let Some((certificate, key)) = &self.serve {
            args.extend(["--tls-certificate".into(), certificate.into(), "--tls-key".into(), key.into()]);
        }
        if let Some(ms) = settings.interval_ms {
            args.push("--interval-ms".into());
            args.push(ms.to_string().into());
        }
        if settings.writes {
            args.push("--allow-writes".into());
        }
        Ok(Some(Launch {
            program: self.gateway.clone().unwrap(),
            args,
            env: vec![
                ("PROCERION_RUNTIME_PASSWORD".into(), self.secret.clone()),
                (TOKEN_VARIABLE.into(), token),
            ],
        }))
    }

    /// The panels' access token: the kept one, or a new one the first time or when `renew`.
    pub fn token(&self, renew: bool) -> Result<String, String> {
        if !renew {
            if let Ok(text) = std::fs::read_to_string(&self.token_file) {
                let token = text.trim();
                if token.chars().count() >= MIN_TOKEN_CHARS {
                    return Ok(token.to_owned());
                }
            }
        }
        let token = random_secret(24)?;
        write_private(&self.token_file, &token)?;
        Ok(token)
    }
}

/// Writes `text` to `path`, readable and writable by the runtime's user only.
pub(crate) fn write_private(path: &Path, text: &str) -> Result<(), String> {
    let temporary = path.with_extension("new");
    let _ = std::fs::remove_file(&temporary);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let failed = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut file = options.open(&temporary).map_err(failed)?;
    std::io::Write::write_all(&mut file, text.as_bytes()).map_err(failed)?;
    file.sync_all().map_err(failed)?;
    drop(file);
    std::fs::rename(&temporary, path).map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(dir: &Path, gateway: &str) {
        std::fs::write(dir.join(SETUP), format!(r#"{{"gateway":{gateway},"hmis":[{{"id":"visu"}}]}}"#)).unwrap();
    }

    fn host(base: &Path) -> Host {
        let tls = base.join("tls");
        crate::certificate::issue(&tls, &["localhost".into()]).unwrap();
        let store = crate::certificate::Store::open(
            base,
            Some((Path::new("tls/server.pem"), Path::new("tls/server.key"))),
        )
        .unwrap();
        let mut host = Host::new("0.0.0.0:7400", Some(&store), base).unwrap();
        // Any existing files stand in for the programs.
        host.gateway = Some(tls.join("ca.pem"));
        host.adapter = Some(tls.join("ca.pem"));
        host
    }

    #[test]
    fn the_gateway_is_started_with_its_settings_and_secrets_in_its_environment() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("program");
        std::fs::create_dir_all(&dir).unwrap();
        let host = host(base.path());
        assert_eq!(host.launch(&dir).unwrap(), None, "no HMI setup, no gateway");
        program(&dir, r#"{"host":"192.168.10.90","writes":true,"interval_ms":250}"#);
        let launch = host.launch(&dir).unwrap().unwrap();
        let args: Vec<String> = launch.args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        let after = |name: &str| args[args.iter().position(|a| a == name).unwrap() + 1].clone();
        assert_eq!(after("--endpoint"), "tls://192.168.10.90:7400");
        assert_eq!(after("--username"), SERVICE_USER);
        assert_eq!(after("--listen"), "0.0.0.0:8790");
        assert!(after("--journal").ends_with(JOURNAL));
        assert_eq!(after("--interval-ms"), "250");
        // The panels get the control port's certificate; the control port is checked against
        // the CA at the top of its chain.
        assert!(after("--tls-certificate").ends_with("server.pem"));
        assert!(after("--tls-key").ends_with("server.key"));
        assert!(after("--ca").ends_with("control-ca.pem"));
        assert_eq!(
            std::fs::read_to_string(after("--ca")).unwrap().replace('\r', ""),
            std::fs::read_to_string(base.path().join("tls/ca.pem")).unwrap().replace('\r', "")
        );
        assert!(args.contains(&"--allow-writes".to_owned()));
        // The secrets are in the environment, never in the arguments.
        let token = host.token(false).unwrap();
        assert!(token.len() >= MIN_TOKEN_CHARS);
        assert!(launch.env.contains(&("PROCERION_RUNTIME_PASSWORD".into(), host.secret().to_owned())));
        assert!(launch.env.contains(&(TOKEN_VARIABLE.into(), token.clone())));
        assert!(!args.iter().any(|a| a.contains(host.secret()) || a.contains(&token)));
        // The token is kept, and renewed on request.
        assert_eq!(host.token(false).unwrap(), token);
        let renewed = host.token(true).unwrap();
        assert_ne!(renewed, token);
        assert_eq!(std::fs::read_to_string(base.path().join(TOKEN_FILE)).unwrap(), renewed);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(base.path().join(TOKEN_FILE)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn a_broken_or_incomplete_setup_is_refused() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path();
        program(dir, r#"{"host":"pfc; rm -rf /"}"#);
        assert!(settings(dir).unwrap_err().contains("invalid host"));
        program(dir, r#"{"host":"pfc","port":0}"#);
        assert!(settings(dir).is_err());
        program(dir, r#"{"host":"pfc","interval_ms":5}"#);
        assert!(settings(dir).is_err());
        program(dir, r#"{"host":"fe80::1"}"#);
        assert_eq!(settings(dir).unwrap().unwrap().port, DEFAULT_PORT);
        std::fs::write(dir.join(SETUP), r#"{"gateway":{"host":"pfc"},"hmis":[]}"#).unwrap();
        assert!(settings(dir).unwrap_err().contains("no HMI"));
        // A missing gateway program is reported before anything changes.
        let mut host = host(base.path());
        host.gateway = Some(base.path().join("no-such-gateway"));
        assert!(host.check().unwrap_err().contains("missing"));
    }
}
